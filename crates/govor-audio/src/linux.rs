use std::ffi::CString;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_core::ASR_SAMPLE_RATE;
use pulseaudio::{AsPlaybackSource as _, Client, protocol};
use tracing::{debug, warn};

use crate::resample::{compute_rms, is_likely_speech};
use crate::{AudioChunk, AudioDevice, AudioError, synthesize_chime};

/// Enumerates PulseAudio / PipeWire-Pulse input sources (skipping output `.monitor` sources).
pub fn list_input_devices() -> Result<Vec<AudioDevice>, AudioError> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| AudioError::Unavailable(e.to_string()))?;

    rt.block_on(async {
        let client = Client::from_env(c"govor-devices")
            .map_err(|e| AudioError::Unavailable(e.to_string()))?;
        let default_source = client
            .server_info()
            .await
            .ok()
            .and_then(|i| i.default_source_name)
            .map(|c| c.to_string_lossy().to_string());
        let sources = client
            .list_sources()
            .await
            .map_err(|e| AudioError::Stream(e.to_string()))?;
        let mut devices = Vec::new();
        for s in sources {
            let name = s.name.to_string_lossy().to_string();
            if name.ends_with(".monitor") {
                continue;
            }
            let desc = s
                .description
                .map(|c| c.to_string_lossy().to_string())
                .unwrap_or_else(|| name.clone());
            let is_default = default_source.as_deref() == Some(name.as_str());
            devices.push(AudioDevice {
                id: name,
                name: desc,
                is_default,
            });
        }
        Ok(devices)
    })
}

/// Plays a subtle start or stop chime asynchronously over PulseAudio / PipeWire-Pulse.
pub fn play_chime(is_start: bool) {
    let _ = thread::Builder::new()
        .name("govor-chime".to_string())
        .spawn(move || {
            let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            else {
                return;
            };
            let _ = rt.block_on(async {
                let client = Client::from_env(c"govor-chime").ok()?;
                let sample_rate = 48_000u32;
                let samples = synthesize_chime(is_start, sample_rate);
                let mut bytes = Vec::with_capacity(samples.len() * 4);
                for s in samples {
                    bytes.extend_from_slice(&s.to_le_bytes());
                }
                let cursor = Arc::new(Mutex::new(0usize));
                let cur_cb = Arc::clone(&cursor);
                let total = bytes.len();
                let params = protocol::PlaybackStreamParams {
                    sample_spec: protocol::SampleSpec {
                        format: protocol::SampleFormat::Float32Le,
                        sample_rate,
                        channels: 1,
                    },
                    channel_map: protocol::ChannelMap::new([protocol::ChannelPosition::Mono]),
                    ..Default::default()
                };
                let stream = client
                    .create_playback_stream(
                        params,
                        (move |buf: &mut [u8]| {
                            let mut pos = cur_cb.lock().unwrap_or_else(|e| e.into_inner());
                            if *pos >= total {
                                return 0;
                            }
                            let n = buf.len().min(total - *pos);
                            buf[..n].copy_from_slice(&bytes[*pos..*pos + n]);
                            *pos += n;
                            n
                        })
                        .as_playback_source(),
                    )
                    .await
                    .ok()?;
                let _ = tokio::time::sleep(Duration::from_millis(180)).await;
                let _ = stream.delete().await;
                Some(())
            });
        });
}

/// Active Linux capture stream powered by pure-Rust `pulseaudio 0.3.2` (works on PipeWire-Pulse & PulseAudio).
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
                let rt = match tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                {
                    Ok(rt) => rt,
                    Err(e) => {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                };
                rt.block_on(async move {
                    let client = match Client::from_env(c"govor-capture") {
                        Ok(c) => c,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("audio server unavailable: {e}")));
                            return;
                        }
                    };
                    let source_name = source_id.and_then(|s| CString::new(s).ok());
                    let params = protocol::RecordStreamParams {
                        source_name,
                        sample_spec: protocol::SampleSpec {
                            format: protocol::SampleFormat::Float32Le,
                            sample_rate: ASR_SAMPLE_RATE,
                            channels: 1,
                        },
                        channel_map: protocol::ChannelMap::new([protocol::ChannelPosition::Mono]),
                        // Low-latency sizing per Phase 0 D-008 (~20 ms fragments).
                        buffer_attr: protocol::stream::BufferAttr {
                            fragment_size: 1280,
                            ..Default::default()
                        },
                        flags: protocol::stream::StreamFlags {
                            adjust_latency: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    };

                    let cb_tx = chunks_tx.clone();
                    let stream = match client
                        .create_record_stream(params, move |bytes: &[u8]| {
                            let mut samples = Vec::with_capacity(bytes.len() / 4);
                            for c in bytes.chunks_exact(4) {
                                samples.push(f32::from_le_bytes([c[0], c[1], c[2], c[3]]));
                            }
                            if samples.is_empty() {
                                return;
                            }
                            let rms = compute_rms(&samples);
                            let duration_ms =
                                ((samples.len() as u64) * 1000) / u64::from(ASR_SAMPLE_RATE);
                            let _ = cb_tx.send(Ok(AudioChunk {
                                samples,
                                rms,
                                duration_ms: duration_ms.max(1),
                                is_speech: is_likely_speech(rms),
                            }));
                        })
                        .await
                    {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = ready_tx.send(Err(format!("failed to open microphone: {e}")));
                            return;
                        }
                    };

                    let _ = ready_tx.send(Ok(()));
                    debug!("pulseaudio capture stream opened");

                    // Wait for stop signal while polling server health for disconnect recovery.
                    loop {
                        if stop_rx.try_recv().is_ok() {
                            break;
                        }
                        tokio::time::sleep(Duration::from_millis(40)).await;
                        if let Err(e) = client.stat().await {
                            warn!(%e, "audio server disconnected mid-recording");
                            let _ = chunks_tx
                                .send(Err("Microphone or audio server disconnected".to_string()));
                            break;
                        }
                    }

                    let _ = stream.delete().await;
                });
            })
            .map_err(|e| AudioError::Stream(e.to_string()))?;

        match ready_rx.recv_timeout(Duration::from_secs(3)) {
            Ok(Ok(())) => Ok(Self { stop_tx, chunks_rx }),
            Ok(Err(e)) => Err(AudioError::Stream(e)),
            Err(_) => Err(AudioError::Unavailable(
                "timed out starting audio capture".to_string(),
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
