use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use govor_core::models_manifest::{
    LID_CHECKPOINTS_SECS, decide_lid, lang_codes_equal, normalize_lang_code,
};
use govor_core::pipeline::Word;
use tinyasr::{DEFAULT_BEAM, Models, Options, Session, Transcription};
use tracing::{info, warn};

use crate::threads::recommended_threads;

const MAX_LID_BUFFER_SAMPLES: usize = 25 * 16_000;

/// Request payload for offline file transcription (CLI / History retry).
#[derive(Debug, Clone)]
pub struct TranscribeOfflineRequest {
    pub id: String,
    pub lang: String,
    pub samples: Vec<f32>,
    pub context_phrases: Vec<String>,
    pub asr_path: PathBuf,
    pub vad_path: PathBuf,
    pub para_path: Option<PathBuf>,
}

/// Commands processed exclusively on the dedicated ASR OS thread.
pub enum AsrCommand {
    Preload {
        asr_path: PathBuf,
        vad_path: PathBuf,
        para_path: Option<PathBuf>,
    },
    LoadLid {
        lid_path: PathBuf,
        vad_path: PathBuf,
    },
    Start {
        id: String,
        lang: String,
        asr_path: PathBuf,
        /// Map from normalized language code to local `.tzf` model path so
        /// `tinylid` can switch languages and reload the matching model.
        lang_paths: HashMap<String, PathBuf>,
        vad_path: PathBuf,
        para_path: Option<PathBuf>,
        context_phrases: Vec<String>,
        auto_detect_candidates: Vec<String>,
        fallback_language: String,
        live_preview: bool,
        live_preview_low_cpu: bool,
    },
    PushAudio {
        samples: Vec<f32>,
    },
    Finish,
    Cancel,
    TranscribeOffline(TranscribeOfflineRequest),
    SetIdleUnload {
        minutes: u32,
    },
    Shutdown,
}

/// Completed ASR result (text is kept only inside this return value; never logged).
#[derive(Debug, Clone)]
pub struct AsrResult {
    pub id: String,
    pub language: String,
    pub language_confident: bool,
    pub words: Vec<Word>,
    pub release_to_asr_ms: u64,
}

/// Events emitted from the dedicated ASR worker thread.
#[derive(Debug, Clone)]
pub enum AsrEvent {
    PartialPreview {
        id: String,
        text: String,
    },
    PreviewDisabledSlow {
        reason: String,
    },
    LanguageSwitched {
        id: String,
        language: String,
    },
    Completed(AsrResult),
    Error {
        id: Option<String>,
        message: String,
        corrupt_path: Option<PathBuf>,
    },
    ModelsUnloadedIdle,
}

/// Thread-safe handle communicating with the single dedicated ASR thread.
#[derive(Clone)]
pub struct AsrHandle {
    tx: Sender<AsrCommand>,
    rx: Receiver<AsrEvent>,
    _thread_alive: Arc<()>,
}

impl AsrHandle {
    pub fn spawn() -> (Self, JoinHandle<()>) {
        let (cmd_tx, cmd_rx) = unbounded();
        let (evt_tx, evt_rx) = unbounded();
        let alive = Arc::new(());
        let join = thread::Builder::new()
            .name("govor-asr".to_string())
            .spawn(move || worker_loop(cmd_rx, evt_tx))
            .unwrap_or_else(|e| panic!("failed to spawn ASR thread: {e}"));
        (
            Self {
                tx: cmd_tx,
                rx: evt_rx,
                _thread_alive: alive,
            },
            join,
        )
    }

    pub fn send(&self, cmd: AsrCommand) {
        let _ = self.tx.send(cmd);
    }

    pub fn receiver(&self) -> &Receiver<AsrEvent> {
        &self.rx
    }
}

struct CachedModel {
    path: PathBuf,
    models: Models,
    last_used: Instant,
}

struct StartJob {
    id: String,
    lang: String,
    asr_path: PathBuf,
    lang_paths: HashMap<String, PathBuf>,
    vad_path: PathBuf,
    para_path: Option<PathBuf>,
    context_phrases: Vec<String>,
    auto_candidates: Vec<String>,
    fallback_lang: String,
    live_preview: bool,
    live_preview_low_cpu: bool,
}

enum StreamOutcome {
    Finished {
        words: Vec<Word>,
        lang: String,
        confident: bool,
        release_to_asr_ms: u64,
    },
    SwitchLanguage {
        new_lang: String,
        confident: bool,
        buffered_audio: Vec<f32>,
        next_checkpoint: usize,
        finish_after_replay: bool,
        release_started: Option<Instant>,
    },
    Cancelled,
    Shutdown,
}

fn convert_words(raw: Vec<tinyasr::Word>) -> Vec<Word> {
    raw.into_iter()
        .map(|w| Word {
            text: w.text,
            start: w.start,
            end: w.end,
            join: w.join,
        })
        .collect()
}

fn join_preview_words(words: &[tinyasr::Word]) -> String {
    let mut s = String::new();
    for w in words {
        if !s.is_empty() && !w.join && !s.ends_with('\n') && !s.ends_with(' ') {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    s
}

fn load_or_fetch_model(
    cache: &mut Vec<CachedModel>,
    asr_path: &Path,
    vad_path: &Path,
    para_path: Option<&Path>,
) -> Result<usize, String> {
    if let Some(idx) = cache.iter().position(|c| c.path == asr_path) {
        cache[idx].last_used = Instant::now();
        return Ok(idx);
    }
    let t0 = Instant::now();
    let threads = recommended_threads();
    let mut models = Models::load_file(asr_path, vad_path).map_err(|e| e.to_string())?;
    if let Some(para) = para_path {
        let _ = models.set_para_file(Some(para));
    }
    models.set_threads(threads);
    info!(
        elapsed_ms = t0.elapsed().as_millis() as u64,
        threads, "loaded TinyASR model"
    );

    // Keep at most 2 most recently used models in memory (~120 MiB each).
    if cache.len() >= 2
        && let Some((oldest_idx, _)) = cache.iter().enumerate().min_by_key(|(_, c)| c.last_used)
    {
        cache.remove(oldest_idx);
    }
    cache.push(CachedModel {
        path: asr_path.to_path_buf(),
        models,
        last_used: Instant::now(),
    });
    Ok(cache.len() - 1)
}

/// Streams audio directly into a long-lived `Transcription` (and optional persistent `Session`)
/// held on the stack for the duration of the recording so post-release latency stays < 1 s.
#[allow(clippy::too_many_arguments)]
fn stream_recording(
    models: &Models,
    lid_model: Option<&tinyasr::lid::Model>,
    job: &StartJob,
    active_lang: &str,
    initial_confident: bool,
    initial_buffer: Vec<f32>,
    mut next_checkpoint: usize,
    finish_immediately: bool,
    initial_release_started: Option<Instant>,
    live_preview_enabled: &mut bool,
    rx: &Receiver<AsrCommand>,
    tx: &Sender<AsrEvent>,
) -> Result<StreamOutcome, String> {
    let mut trans = Transcription::new(models, active_lang, DEFAULT_BEAM)?;
    if !job.context_phrases.is_empty() {
        let refs: Vec<&str> = job
            .context_phrases
            .iter()
            .take(64)
            .map(String::as_str)
            .collect();
        trans.set_context_phrases(&refs, 0.0);
    }

    let preview_start = Instant::now();
    let mut session = if *live_preview_enabled {
        let opts = Options {
            clock: Some(Box::new(move || preview_start.elapsed().as_secs_f64())),
            beam: 1,
            low_cpu: job.live_preview_low_cpu,
            ..Default::default()
        };
        match Session::new(models, active_lang, opts) {
            Ok(mut s) => {
                if !job.context_phrases.is_empty() {
                    let refs: Vec<&str> = job
                        .context_phrases
                        .iter()
                        .take(64)
                        .map(String::as_str)
                        .collect();
                    s.set_context_phrases(&refs, 0.0);
                }
                Some(s)
            }
            Err(_) => None,
        }
    } else {
        None
    };

    let mut words: Vec<Word> = Vec::new();
    let mut buffered_audio = initial_buffer;
    let keep_buffer = job.auto_candidates.len() > 1;
    let mut committed_preview: Vec<tinyasr::Word> = Vec::new();

    // Replay audio captured before a `tinylid` language switch.
    if !buffered_audio.is_empty() {
        for chunk in buffered_audio.chunks(1600) {
            trans.push(chunk);
            for piece in trans.by_ref() {
                words.extend(convert_words(piece));
            }
            if let Some(ref mut s) = session {
                for ev in s.push(chunk) {
                    if let tinyasr::Event::Commit(ws) = ev {
                        committed_preview.extend(ws);
                    }
                }
            }
        }
    }

    if finish_immediately {
        let release_t0 = initial_release_started.unwrap_or_else(Instant::now);
        trans.finish();
        for piece in trans {
            words.extend(convert_words(piece));
        }
        return Ok(StreamOutcome::Finished {
            words,
            lang: active_lang.to_string(),
            confident: initial_confident,
            release_to_asr_ms: release_t0.elapsed().as_millis() as u64,
        });
    }

    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(25)) {
            Ok(c) => c,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(RecvTimeoutError::Disconnected) => return Ok(StreamOutcome::Shutdown),
        };

        match cmd {
            AsrCommand::PushAudio { samples } => {
                if keep_buffer && buffered_audio.len() < MAX_LID_BUFFER_SAMPLES {
                    let room = MAX_LID_BUFFER_SAMPLES - buffered_audio.len();
                    buffered_audio.extend_from_slice(&samples[..samples.len().min(room)]);
                }

                // Feed final `Transcription` incrementally during recording.
                trans.push(&samples);
                for piece in trans.by_ref() {
                    words.extend(convert_words(piece));
                }

                // Optional live preview via persistent `Session`.
                if let Some(ref mut s) = session {
                    let t_prev = Instant::now();
                    let events = s.push(&samples);
                    let elapsed = t_prev.elapsed();
                    let audio_dur = Duration::from_secs_f32(samples.len() as f32 / 16_000.0);
                    if elapsed > audio_dur.mul_f32(1.8).max(Duration::from_millis(700)) {
                        session = None;
                        *live_preview_enabled = false;
                        let _ = tx.send(AsrEvent::PreviewDisabledSlow {
                            reason: "Live preview turned off because it fell behind real time"
                                .to_string(),
                        });
                    } else {
                        let mut open_text = String::new();
                        let mut changed = false;
                        for ev in events {
                            match ev {
                                tinyasr::Event::Commit(ws) => {
                                    committed_preview.extend(ws);
                                    changed = true;
                                }
                                tinyasr::Event::Partial { open, tail } => {
                                    open_text = join_preview_words(
                                        &open.into_iter().chain(tail).collect::<Vec<_>>(),
                                    );
                                    changed = true;
                                }
                                tinyasr::Event::Replace(ws) => {
                                    committed_preview = ws;
                                    open_text.clear();
                                    changed = true;
                                }
                                tinyasr::Event::Eou { .. } => {}
                            }
                        }
                        if changed {
                            let mut full = join_preview_words(&committed_preview);
                            if !open_text.is_empty() {
                                if !full.is_empty() {
                                    full.push(' ');
                                }
                                full.push_str(&open_text);
                            }
                            if !full.is_empty() {
                                let _ = tx.send(AsrEvent::PartialPreview {
                                    id: job.id.clone(),
                                    text: full,
                                });
                            }
                        }
                    }
                }

                // Periodic `tinylid` checks at 1, 2, 5, 10, 20 s of audio.
                if keep_buffer
                    && let Some(lid) = lid_model
                    && next_checkpoint < LID_CHECKPOINTS_SECS.len()
                {
                    let speech_secs = buffered_audio.len() as f32 / 16_000.0;
                    if speech_secs >= LID_CHECKPOINTS_SECS[next_checkpoint] {
                        next_checkpoint += 1;
                        let refs: Vec<&str> =
                            job.auto_candidates.iter().map(String::as_str).collect();
                        let detected = lid.detect(&buffered_audio, &refs);
                        let dec = decide_lid(
                            detected.as_ref().map(|(l, p)| (l.as_str(), *p)),
                            speech_secs,
                            false,
                            &job.fallback_lang,
                        );
                        if dec.confident && !lang_codes_equal(&dec.language, active_lang) {
                            let _ = tx.send(AsrEvent::LanguageSwitched {
                                id: job.id.clone(),
                                language: dec.language.clone(),
                            });
                            return Ok(StreamOutcome::SwitchLanguage {
                                new_lang: dec.language,
                                confident: true,
                                buffered_audio,
                                next_checkpoint,
                                finish_after_replay: false,
                                release_started: None,
                            });
                        }
                    }
                }
            }
            AsrCommand::Finish => {
                let release_t0 = Instant::now();
                // Final `tinylid` check on end of recording (0.40 end threshold).
                if keep_buffer
                    && let Some(lid) = lid_model
                    && !buffered_audio.is_empty()
                {
                    let refs: Vec<&str> = job.auto_candidates.iter().map(String::as_str).collect();
                    let detected = lid.detect(&buffered_audio, &refs);
                    let speech_secs = buffered_audio.len() as f32 / 16_000.0;
                    let dec = decide_lid(
                        detected.as_ref().map(|(l, p)| (l.as_str(), *p)),
                        speech_secs,
                        true,
                        &job.fallback_lang,
                    );
                    if !lang_codes_equal(&dec.language, active_lang) {
                        let _ = tx.send(AsrEvent::LanguageSwitched {
                            id: job.id.clone(),
                            language: dec.language.clone(),
                        });
                        return Ok(StreamOutcome::SwitchLanguage {
                            new_lang: dec.language,
                            confident: dec.confident,
                            buffered_audio,
                            next_checkpoint,
                            finish_after_replay: true,
                            release_started: Some(release_t0),
                        });
                    }
                    trans.finish();
                    for piece in trans {
                        words.extend(convert_words(piece));
                    }
                    return Ok(StreamOutcome::Finished {
                        words,
                        lang: dec.language,
                        confident: dec.confident,
                        release_to_asr_ms: release_t0.elapsed().as_millis() as u64,
                    });
                }

                trans.finish();
                for piece in trans {
                    words.extend(convert_words(piece));
                }
                return Ok(StreamOutcome::Finished {
                    words,
                    lang: active_lang.to_string(),
                    confident: initial_confident || !keep_buffer,
                    release_to_asr_ms: release_t0.elapsed().as_millis() as u64,
                });
            }
            AsrCommand::Cancel => return Ok(StreamOutcome::Cancelled),
            AsrCommand::Shutdown => return Ok(StreamOutcome::Shutdown),
            _ => {}
        }
    }
}

fn run_job_with_switches(
    cache: &mut Vec<CachedModel>,
    lid_model: Option<&tinyasr::lid::Model>,
    job: StartJob,
    rx: &Receiver<AsrCommand>,
    tx: &Sender<AsrEvent>,
) -> bool {
    let mut active_lang = job.lang.clone();
    let mut active_path = job.asr_path.clone();
    let mut confident = job.auto_candidates.len() <= 1;
    let mut buffered = Vec::new();
    let mut next_checkpoint = 0usize;
    let mut finish_immediately = false;
    let mut release_started = None;
    let mut live_preview = job.live_preview;

    loop {
        let idx = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            load_or_fetch_model(cache, &active_path, &job.vad_path, job.para_path.as_deref())
        })) {
            Ok(Ok(i)) => i,
            Ok(Err(message)) => {
                let _ = tx.send(AsrEvent::Error {
                    id: Some(job.id),
                    message,
                    corrupt_path: Some(active_path),
                });
                return false;
            }
            Err(_) => {
                let _ = tx.send(AsrEvent::Error {
                    id: Some(job.id),
                    message: "ASR model loader panicked and was recovered".to_string(),
                    corrupt_path: None,
                });
                return false;
            }
        };

        let models = &cache[idx].models;
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            stream_recording(
                models,
                lid_model,
                &job,
                &active_lang,
                confident,
                std::mem::take(&mut buffered),
                next_checkpoint,
                finish_immediately,
                release_started,
                &mut live_preview,
                rx,
                tx,
            )
        }));

        match outcome {
            Ok(Ok(StreamOutcome::Finished {
                words,
                lang,
                confident: is_conf,
                release_to_asr_ms,
            })) => {
                info!(
                    lang = %normalize_lang_code(&lang),
                    release_to_asr_ms,
                    word_count = words.len(),
                    "streaming transcription completed"
                );
                let _ = tx.send(AsrEvent::Completed(AsrResult {
                    id: job.id,
                    language: lang,
                    language_confident: is_conf,
                    words,
                    release_to_asr_ms,
                }));
                return false;
            }
            Ok(Ok(StreamOutcome::SwitchLanguage {
                new_lang,
                confident: is_conf,
                buffered_audio,
                next_checkpoint: nc,
                finish_after_replay,
                release_started: rs,
            })) => {
                let key = normalize_lang_code(&new_lang);
                active_path = job
                    .lang_paths
                    .get(&key)
                    .cloned()
                    .unwrap_or_else(|| active_path.clone());
                active_lang = new_lang;
                confident = is_conf;
                buffered = buffered_audio;
                next_checkpoint = nc;
                finish_immediately = finish_after_replay;
                release_started = rs;
            }
            Ok(Ok(StreamOutcome::Cancelled)) => return false,
            Ok(Ok(StreamOutcome::Shutdown)) => return true,
            Ok(Err(message)) => {
                let _ = tx.send(AsrEvent::Error {
                    id: Some(job.id),
                    message,
                    corrupt_path: Some(active_path),
                });
                return false;
            }
            Err(_) => {
                let _ = tx.send(AsrEvent::Error {
                    id: Some(job.id),
                    message: "ASR panicked and was recovered safely".to_string(),
                    corrupt_path: None,
                });
                return false;
            }
        }
    }
}

fn worker_loop(rx: Receiver<AsrCommand>, tx: Sender<AsrEvent>) {
    let mut cache: Vec<CachedModel> = Vec::with_capacity(2);
    let mut lid_model: Option<tinyasr::lid::Model> = None;
    let mut idle_unload_mins: u32 = 10;
    let mut last_activity = Instant::now();

    loop {
        let cmd = match rx.recv_timeout(Duration::from_millis(100)) {
            Ok(c) => Some(c),
            Err(RecvTimeoutError::Timeout) => None,
            Err(RecvTimeoutError::Disconnected) => break,
        };

        if let Some(cmd) = cmd {
            last_activity = Instant::now();
            match cmd {
                AsrCommand::Shutdown => break,
                AsrCommand::SetIdleUnload { minutes } => idle_unload_mins = minutes,
                AsrCommand::Preload {
                    asr_path,
                    vad_path,
                    para_path,
                } => {
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        load_or_fetch_model(&mut cache, &asr_path, &vad_path, para_path.as_deref())
                    }));
                    if let Ok(Err(message)) = res {
                        let _ = tx.send(AsrEvent::Error {
                            id: None,
                            message,
                            corrupt_path: Some(asr_path),
                        });
                    }
                }
                AsrCommand::LoadLid { lid_path, vad_path } => {
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let mut lid =
                            tinyasr::lid::Model::from_file(&lid_path).map_err(|e| e.to_string())?;
                        let vad_bytes = std::fs::read(&vad_path).map_err(|e| e.to_string())?;
                        lid.set_vad(&vad_bytes).map_err(|e| e.to_string())?;
                        Ok::<_, String>(lid)
                    }));
                    match res {
                        Ok(Ok(m)) => {
                            lid_model = Some(m);
                            info!("loaded tinylid model with Silero VAD");
                        }
                        Ok(Err(message)) => warn!(%message, "failed to load tinylid"),
                        Err(_) => warn!("tinylid loader panicked"),
                    }
                }
                AsrCommand::Start {
                    id,
                    lang,
                    asr_path,
                    lang_paths,
                    vad_path,
                    para_path,
                    context_phrases,
                    auto_detect_candidates,
                    fallback_language,
                    live_preview,
                    live_preview_low_cpu,
                } => {
                    let job = StartJob {
                        id,
                        lang,
                        asr_path,
                        lang_paths,
                        vad_path,
                        para_path,
                        context_phrases,
                        auto_candidates: auto_detect_candidates,
                        fallback_lang: fallback_language,
                        live_preview,
                        live_preview_low_cpu,
                    };
                    if run_job_with_switches(&mut cache, lid_model.as_ref(), job, &rx, &tx) {
                        break;
                    }
                    last_activity = Instant::now();
                }
                AsrCommand::TranscribeOffline(req) => {
                    let t0 = Instant::now();
                    let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        let idx = load_or_fetch_model(
                            &mut cache,
                            &req.asr_path,
                            &req.vad_path,
                            req.para_path.as_deref(),
                        )?;
                        let model = &cache[idx].models;
                        let mut trans = Transcription::new(model, &req.lang, DEFAULT_BEAM)?;
                        if !req.context_phrases.is_empty() {
                            let refs: Vec<&str> = req
                                .context_phrases
                                .iter()
                                .take(64)
                                .map(String::as_str)
                                .collect();
                            trans.set_context_phrases(&refs, 0.0);
                        }
                        let mut words = Vec::new();
                        for chunk in req.samples.chunks(1600) {
                            trans.push(chunk);
                            for piece in trans.by_ref() {
                                words.extend(convert_words(piece));
                            }
                        }
                        let tail = vec![0.0f32; 4000];
                        trans.push(&tail);
                        trans.finish();
                        for piece in trans {
                            words.extend(convert_words(piece));
                        }
                        Ok::<_, String>(words)
                    }));
                    match res {
                        Ok(Ok(words)) => {
                            let _ = tx.send(AsrEvent::Completed(AsrResult {
                                id: req.id,
                                language: req.lang,
                                language_confident: true,
                                words,
                                release_to_asr_ms: t0.elapsed().as_millis() as u64,
                            }));
                        }
                        Ok(Err(message)) => {
                            let _ = tx.send(AsrEvent::Error {
                                id: Some(req.id),
                                message,
                                corrupt_path: Some(req.asr_path),
                            });
                        }
                        Err(_) => {
                            let _ = tx.send(AsrEvent::Error {
                                id: Some(req.id),
                                message: "ASR transcription panicked and was recovered".to_string(),
                                corrupt_path: None,
                            });
                        }
                    }
                }
                AsrCommand::PushAudio { .. } | AsrCommand::Finish | AsrCommand::Cancel => {}
            }
        } else if idle_unload_mins > 0
            && !cache.is_empty()
            && last_activity.elapsed() >= Duration::from_secs(u64::from(idle_unload_mins) * 60)
        {
            cache.clear();
            info!("unloaded TinyASR models after idle timeout");
            let _ = tx.send(AsrEvent::ModelsUnloadedIdle);
        }
    }
}
