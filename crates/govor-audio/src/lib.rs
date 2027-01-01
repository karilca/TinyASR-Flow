//! Cross-platform audio capture, 16 kHz mono resampling, chimes, and crash-safe WAV recording.

pub mod recorder;
pub mod resample;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

use thiserror::Error;

pub use recorder::CrashSafeWavWriter;
pub use resample::{compute_rms, downmix_to_mono, resample_linear_to_16k, resample_to_16k};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDevice {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

#[derive(Debug, Clone)]
pub struct AudioChunk {
    /// Mono 16 kHz `f32` samples in `[-1.0, 1.0]`.
    pub samples: Vec<f32>,
    pub rms: f32,
    pub duration_ms: u64,
    pub is_speech: bool,
}

#[derive(Debug, Error)]
pub enum AudioError {
    #[error("audio backend unavailable: {0}")]
    Unavailable(String),
    #[error("audio stream error: {0}")]
    Stream(String),
    #[error("recording file I/O error: {0}")]
    Io(#[from] std::io::Error),
}

#[cfg(target_os = "linux")]
pub use linux::{AudioCapture, list_input_devices, play_chime};
#[cfg(target_os = "windows")]
pub use windows::{AudioCapture, list_input_devices, play_chime};

/// Synthesizes a subtle sine chime (f32 mono at 48 kHz) for start/stop feedback.
pub fn synthesize_chime(is_start: bool, sample_rate: u32) -> Vec<f32> {
    let dur_secs = if is_start { 0.08 } else { 0.07 };
    let total = (sample_rate as f32 * dur_secs) as usize;
    let freq_start = if is_start { 520.0 } else { 440.0 };
    let freq_end = if is_start { 680.0 } else { 340.0 };
    let mut out = Vec::with_capacity(total);
    let mut phase = 0.0f32;
    for i in 0..total {
        let t = i as f32 / total.max(1) as f32;
        let freq = freq_start + (freq_end - freq_start) * t;
        phase += std::f32::consts::TAU * freq / sample_rate as f32;
        let env = (std::f32::consts::PI * t).sin();
        out.push(phase.sin() * env * 0.14);
    }
    out
}

/// Reads a WAV file into mono 16 kHz `f32` samples for CLI offline transcription.
pub fn read_wav_16k_mono(path: &std::path::Path) -> Result<Vec<f32>, AudioError> {
    let mut reader = hound::WavReader::open(path).map_err(|e| AudioError::Stream(e.to_string()))?;
    let spec = reader.spec();
    let channels = spec.channels as usize;
    let raw: Vec<f32> = match spec.sample_format {
        hound::SampleFormat::Float => reader
            .samples::<f32>()
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| AudioError::Stream(e.to_string()))?,
        hound::SampleFormat::Int => {
            let max_val = (1i64 << (spec.bits_per_sample.saturating_sub(1))) as f32;
            reader
                .samples::<i32>()
                .map(|s| s.map(|v| v as f32 / max_val))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| AudioError::Stream(e.to_string()))?
        }
    };
    let mono = downmix_to_mono(&raw, channels);
    if spec.sample_rate == govor_core::ASR_SAMPLE_RATE {
        Ok(mono)
    } else {
        Ok(resample_to_16k(&mono, spec.sample_rate))
    }
}
