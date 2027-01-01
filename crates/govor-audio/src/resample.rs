use rubato::audioadapter_buffers::direct::SequentialSliceOfVecs;
use rubato::{Fft, FixedSync, Resampler};

/// Downmixes interleaved multi-channel PCM samples into mono.
pub fn downmix_to_mono(samples: &[f32], channels: usize) -> Vec<f32> {
    if channels <= 1 {
        return samples.to_vec();
    }
    let mut out = Vec::with_capacity(samples.len() / channels);
    for frame in samples.chunks_exact(channels) {
        let sum: f32 = frame.iter().copied().sum();
        out.push(sum / channels as f32);
    }
    out
}

/// Resamples mono PCM from `source_rate` to `16_000` Hz using `rubato::Fft`
/// (with linear fallback for very short trailing chunks or unsupported ratios).
pub fn resample_to_16k(mono: &[f32], source_rate: u32) -> Vec<f32> {
    if mono.is_empty() || source_rate == 0 || source_rate == govor_core::ASR_SAMPLE_RATE {
        return mono.to_vec();
    }

    let chunk_size = 1024usize;
    if mono.len() >= chunk_size
        && let Ok(mut resampler) = Fft::<f32>::new(
            source_rate as usize,
            govor_core::ASR_SAMPLE_RATE as usize,
            chunk_size,
            1,
            FixedSync::Input,
        )
    {
        let mut out = Vec::with_capacity(
            (mono.len() as f64 * govor_core::ASR_SAMPLE_RATE as f64 / source_rate as f64) as usize
                + 64,
        );
        let mut pos = 0usize;
        let out_max = resampler.output_frames_max();
        let mut out_buf = vec![vec![0.0f32; out_max]];

        while pos + chunk_size <= mono.len() {
            let slice = [mono[pos..pos + chunk_size].to_vec()];
            if let (Ok(in_ad), Ok(mut out_ad)) = (
                SequentialSliceOfVecs::new(&slice, 1, chunk_size),
                SequentialSliceOfVecs::new_mut(&mut out_buf, 1, out_max),
            ) && let Ok((_, produced)) = resampler.process_into_buffer(&in_ad, &mut out_ad, None)
            {
                out.extend(out_buf[0][..produced].iter().map(|s| s.clamp(-1.0, 1.0)));
            }
            pos += chunk_size;
        }

        if pos < mono.len() {
            out.extend(resample_linear_to_16k(&mono[pos..], source_rate));
        }
        return out;
    }

    resample_linear_to_16k(mono, source_rate)
}

/// Linear interpolation resampler used for short trailing fragments.
pub fn resample_linear_to_16k(mono: &[f32], source_rate: u32) -> Vec<f32> {
    if mono.is_empty() || source_rate == 0 || source_rate == govor_core::ASR_SAMPLE_RATE {
        return mono.to_vec();
    }
    let ratio = source_rate as f64 / govor_core::ASR_SAMPLE_RATE as f64;
    let out_len = ((mono.len() as f64) / ratio).floor() as usize;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let src_pos = i as f64 * ratio;
        let idx = src_pos.floor() as usize;
        let frac = (src_pos - idx as f64) as f32;
        let s0 = mono[idx];
        let s1 = mono.get(idx + 1).copied().unwrap_or(s0);
        out.push((s0 + (s1 - s0) * frac).clamp(-1.0, 1.0));
    }
    out
}

/// Computes root-mean-square energy of a PCM slice.
pub fn compute_rms(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum_sq: f32 = samples.iter().map(|s| s * s).sum();
    (sum_sq / samples.len() as f32).sqrt()
}

/// Lightweight energy check used for short-tap filtering (TinyASR uses Silero VAD for decoding).
pub fn is_likely_speech(rms: f32) -> bool {
    rms >= 0.012
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downmix_and_rubato_resample_48k_to_16k() {
        let stereo: Vec<f32> = (0..9600)
            .map(|i| if i % 2 == 0 { 0.5 } else { -0.5 })
            .collect();
        let mono = downmix_to_mono(&stereo, 2);
        assert_eq!(mono.len(), 4800);
        assert!(mono.iter().all(|v| v.abs() < 1e-6));

        let tone: Vec<f32> = (0..48_000)
            .map(|i| (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5)
            .collect();
        let out = resample_to_16k(&tone, 48_000);
        assert!((out.len() as i64 - 16_000).abs() < 100);
        assert!(compute_rms(&out) > 0.25);
    }
}
