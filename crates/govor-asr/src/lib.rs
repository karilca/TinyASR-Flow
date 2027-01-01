//! TinyASR runtime wrapper, model manager, and dedicated ASR worker thread.

pub mod manager;
pub mod threads;
pub mod worker;

pub use manager::{DownloadProgress, ModelManager, ModelStatus};
pub use worker::{AsrCommand, AsrEvent, AsrHandle, AsrResult, TranscribeOfflineRequest};

/// Returns the vendored TinyASR library version (`10`).
pub fn lib_version() -> u32 {
    tinyasr::version()
}

/// Runs a synchronous offline transcription over 16 kHz mono PCM samples (used by `govor-cli`).
pub fn transcribe_offline_sync(
    asr_path: &std::path::Path,
    vad_path: &std::path::Path,
    para_path: Option<&std::path::Path>,
    lang: &str,
    samples: &[f32],
    context_phrases: &[String],
) -> Result<(Vec<govor_core::pipeline::Word>, u64, u64), String> {
    let t_load = std::time::Instant::now();
    let mut models = tinyasr::Models::load_file(asr_path, vad_path).map_err(|e| e.to_string())?;
    if let Some(p) = para_path {
        let _ = models.set_para_file(Some(p));
    }
    models.set_threads(threads::recommended_threads());
    let load_ms = t_load.elapsed().as_millis() as u64;

    let t_asr = std::time::Instant::now();
    let mut tr = tinyasr::Transcription::new(&models, lang, tinyasr::DEFAULT_BEAM)?;
    if !context_phrases.is_empty() {
        let refs: Vec<&str> = context_phrases
            .iter()
            .take(64)
            .map(String::as_str)
            .collect();
        tr.set_context_phrases(&refs, 0.0);
    }
    let mut words = Vec::new();
    for chunk in samples.chunks(1600) {
        tr.push(chunk);
        for piece in tr.by_ref() {
            words.extend(piece.into_iter().map(|w| govor_core::pipeline::Word {
                text: w.text,
                start: w.start,
                end: w.end,
                join: w.join,
                pause_before_secs: None,
                pause_after_secs: None,
            }));
        }
    }
    let tail = vec![0.0f32; 4000];
    tr.push(&tail);
    tr.finish();
    for piece in tr {
        words.extend(piece.into_iter().map(|w| govor_core::pipeline::Word {
            text: w.text,
            start: w.start,
            end: w.end,
            join: w.join,
            pause_before_secs: None,
            pause_after_secs: None,
        }));
    }
    govor_core::pipeline::annotate_audio_pauses(&mut words, samples);
    let asr_ms = t_asr.elapsed().as_millis() as u64;
    Ok((words, load_ms, asr_ms))
}
