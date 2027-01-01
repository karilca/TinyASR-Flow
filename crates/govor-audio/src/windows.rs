use std::thread;

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_core::ASR_SAMPLE_RATE;

use crate::resample::{compute_rms, downmix_to_mono, is_likely_speech, resample_to_16k};
use crate::{AudioChunk, AudioDevice, AudioError, synthesize_chime};

pub fn list_input_devices() -> Result<Vec<AudioDevice>, AudioError> {
    let host = cpal::default_host();
    let default_name = host
        .default_input_device()
        .and_then(|d| d.description().ok().map(|desc| desc.name().to_string()));
    let devices = host
        .input_devices()
        .map_err(|e| AudioError::Unavailable(e.to_string()))?;
    let mut out = Vec::new();
    for dev in devices {
        if let Ok(desc) = dev.description() {
            let name = desc.name().to_string();
            let is_default = default_name.as_deref() == Some(name.as_str());
            out.push(AudioDevice {
                id: name.clone(),
                name,
                is_default,
            });
        }
    }
    Ok(out)
}

pub fn play_chime(is_start: bool) {
    let _ = thread::Builder::new()
        .name("govor-chime".to_string())
        .spawn(move || {
            let host = cpal::default_host();
            let Some(dev) = host.default_output_device() else {
                return;
            };
            let Ok(config) = dev.default_output_config() else {
                return;
            };
            let sr = config.sample_rate();
            let ch = config.channels() as usize;
            let samples = synthesize_chime(is_start, sr);
            let mut pos = 0usize;
            if let Ok(stream) = dev.build_output_stream(
                config.into(),
                move |data: &mut [f32], _| {
                    for frame in data.chunks_mut(ch) {
                        let s = samples.get(pos).copied().unwrap_or(0.0);
                        pos += 1;
                        for v in frame {
                            *v = s;
                        }
                    }
                },
                |_| {},
                None,
            ) {
                let _ = stream.play();
                thread::sleep(std::time::Duration::from_millis(160));
            }
        });
}

pub struct AudioCapture {
    stop_tx: Sender<()>,
    chunks_rx: Receiver<Result<AudioChunk, String>>,
}

impl AudioCapture {
    pub fn start(source_id: Option<String>) -> Result<Self, AudioError> {
        let (stop_tx, stop_rx) = unbounded::<()>();
        let (chunks_tx, chunks_rx) = unbounded::<Result<AudioChunk, String>>();
        let (ready_tx, ready_rx) = unbounded::<Result<(), String>>();

        thread::Builder::new()
            .name("govor-audio".to_string())
            .spawn(move || {
                let host = cpal::default_host();
                let device = if let Some(ref wanted) = source_id {
                    host.input_devices()
                        .ok()
                        .and_then(|mut it| {
                            it.find(|d| {
                                d.description()
                                    .is_ok_and(|desc| desc.name() == wanted.as_str())
                            })
                        })
                        .or_else(|| host.default_input_device())
                } else {
                    host.default_input_device()
                };
                let Some(device) = device else {
                    let _ = ready_tx.send(Err("No microphone found".to_string()));
                    return;
                };
                let Ok(config) = device.default_input_config() else {
                    let _ = ready_tx.send(Err("Could not read microphone format".to_string()));
                    return;
                };
                let sr = config.sample_rate();
                let ch = config.channels() as usize;
                let tx_data = chunks_tx.clone();
                let tx_err = chunks_tx;
                let stream = match device.build_input_stream(
                    config.into(),
                    move |data: &[f32], _| {
                        let mono = downmix_to_mono(data, ch);
                        let resampled = resample_to_16k(&mono, sr);
                        if resampled.is_empty() {
                            return;
                        }
                        let rms = compute_rms(&resampled);
                        let duration_ms =
                            ((resampled.len() as u64) * 1000) / u64::from(ASR_SAMPLE_RATE);
                        let _ = tx_data.send(Ok(AudioChunk {
                            samples: resampled,
                            rms,
                            duration_ms: duration_ms.max(1),
                            is_speech: is_likely_speech(rms),
                        }));
                    },
                    move |err| {
                        let _ = tx_err.send(Err(format!("Microphone disconnected: {err}")));
                    },
                    None,
                ) {
                    Ok(s) => s,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                if let Err(e) = stream.play() {
                    let _ = ready_tx.send(Err(e.to_string()));
                    return;
                }
                let _ = ready_tx.send(Ok(()));
                let _ = stop_rx.recv();
            })
            .map_err(|e| AudioError::Stream(e.to_string()))?;

        match ready_rx.recv_timeout(std::time::Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(Self { stop_tx, chunks_rx }),
            Ok(Err(e)) => Err(AudioError::Stream(e)),
            Err(_) => Err(AudioError::Unavailable(
                "timed out opening WASAPI microphone".to_string(),
            )),
        }
    }

    pub fn receiver(&self) -> &Receiver<Result<AudioChunk, String>> {
        &self.chunks_rx
    }

    pub fn stop(self) {
        let _ = self.stop_tx.send(());
    }
}
