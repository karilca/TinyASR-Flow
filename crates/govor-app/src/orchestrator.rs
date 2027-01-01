use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;
use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_asr::{AsrCommand, AsrEvent, AsrHandle, DownloadProgress, ModelManager, ModelStatus};
use govor_audio::{AudioCapture, CrashSafeWavWriter};
use govor_core::config::AppConfig;
use govor_core::ipc::{IpcCommand, IpcResponse};
use govor_core::models_manifest::{ManifestEntry, normalize_lang_code};
use govor_core::pipeline::{
    DictEntry as CoreDictEntry, SnippetDef, finish_post_ai_pipeline, run_pre_ai_pipeline,
    top_context_phrases,
};
use govor_core::state::{AppState, Effect, InputEvent, RecordingMode, StateMachine};
use govor_platform::{HotkeyEvent, HotkeyListener, OverlayAction, OverlayTheme, OverlayView};
use govor_store::{HistoryEntry, Store};
use tracing::{info, warn};

/// Download status surfaced in the UI without blocking.
#[derive(Debug, Clone)]
pub enum DownloadUiEvent {
    Progress(DownloadProgress),
    LanguageReady { lang: String },
    Failed { lang: String, error: String },
}

/// Snapshot consumed by `eframe` on each repaint.
pub struct Orchestrator {
    pub store: Store,
    pub config: AppConfig,
    pub state_machine: StateMachine,
    pub manifest: Vec<ManifestEntry>,
    pub model_manager: ModelManager,
    pub asr: AsrHandle,
    _asr_join: JoinHandle<()>,
    #[cfg(target_os = "linux")]
    hotkeys: Option<govor_platform::linux::x11_hotkeys::X11HotkeyListener>,
    #[cfg(target_os = "windows")]
    hotkeys: Option<govor_platform::windows::hooks::WindowsHotkeyListener>,
    #[cfg(target_os = "linux")]
    overlay: Option<govor_platform::linux::x11_overlay::X11OverlayHandle>,
    #[cfg(target_os = "windows")]
    overlay: Option<govor_platform::windows::overlay::WindowsOverlayHandle>,
    #[cfg(target_os = "linux")]
    tray: Option<govor_platform::linux::tray::LinuxTrayHandle>,
    #[cfg(target_os = "windows")]
    tray: Option<govor_platform::windows::tray::WindowsTrayHandle>,
    ipc_rx: Receiver<(IpcCommand, Sender<IpcResponse>)>,
    dl_tx: Sender<DownloadUiEvent>,
    dl_rx: Receiver<DownloadUiEvent>,
    manifest_tx: Sender<Vec<ManifestEntry>>,
    manifest_rx: Receiver<Vec<ManifestEntry>>,
    capture: Option<AudioCapture>,
    wav_writer: Option<CrashSafeWavWriter>,
    active_job_id: Option<String>,
    active_audio_path: Option<PathBuf>,
    active_app_id: Option<String>,
    active_started_at: Option<Instant>,
    tail_deadline: Option<Instant>,
    levels: VecDeque<f32>,
    pub last_dictation: String,
    pub last_press_enter: bool,
    pub last_error: Option<String>,
    pub status_banner: String,
    pub download_progress: Option<DownloadProgress>,
    pub downloading_lang: Option<String>,
    pub live_preview_text: String,
    pub quit_requested: bool,
    pub show_window_requested: bool,
    pub undo_deadline: Option<Instant>,
    pub warning_text: Option<String>,
    pub recovered_count: usize,
    pending_retry_ids: std::collections::HashSet<String>,
    mic_test_capture: Option<AudioCapture>,
    pub mic_test_level: f32,
    pub ai_models: Vec<String>,
    pub ai_status: String,
    pub update_status: String,
    update_tx: Sender<String>,
    update_rx: Receiver<String>,
    ai_tx: Sender<AiUiEvent>,
    ai_rx: Receiver<AiUiEvent>,
}

/// Async AI events returned to the UI thread without blocking.
pub enum AiUiEvent {
    Models {
        models: Vec<String>,
        status: String,
    },
    CleanupDone {
        id: String,
        pre: Box<govor_core::pipeline::PreAiResult>,
        text: String,
        app_id: Option<String>,
        language: String,
        duration_ms: u64,
        audio_path: Option<PathBuf>,
        fallback_note: Option<String>,
    },
    CommandDone {
        text: Result<String, String>,
    },
}

impl Orchestrator {
    pub fn new(
        store: Store,
        config: AppConfig,
        ipc_rx: Receiver<(IpcCommand, Sender<IpcResponse>)>,
    ) -> anyhow::Result<Self> {
        let model_manager = ModelManager::default_location()?;
        let manifest = model_manager.load_cached_manifest().unwrap_or_default();
        let (asr, asr_join) = AsrHandle::spawn();
        asr.send(AsrCommand::SetIdleUnload {
            minutes: config.idle_unload_minutes,
        });

        #[cfg(target_os = "linux")]
        let hotkeys = if !govor_platform::linux::is_wayland() {
            govor_platform::linux::x11_hotkeys::X11HotkeyListener::start(
                config.push_to_talk.clone(),
                config.hands_free.clone(),
                config.double_tap_hands_free,
                config.command_mode.clone(),
                config.paste_last.clone(),
                config.switch_language.clone(),
            )
            .ok()
        } else {
            None
        };
        #[cfg(target_os = "windows")]
        let hotkeys = govor_platform::windows::hooks::WindowsHotkeyListener::start(
            config.push_to_talk.clone(),
        )
        .ok();

        #[cfg(target_os = "linux")]
        let overlay =
            if !govor_platform::linux::is_wayland() || std::env::var_os("DISPLAY").is_some() {
                Some(govor_platform::linux::x11_overlay::X11OverlayHandle::spawn(
                    config.overlay_x.zip(config.overlay_y),
                ))
            } else {
                None
            };
        #[cfg(target_os = "windows")]
        let overlay = Some(
            govor_platform::windows::overlay::WindowsOverlayHandle::spawn(
                config.overlay_x.zip(config.overlay_y),
            ),
        );

        #[cfg(target_os = "linux")]
        let tray = govor_platform::linux::tray::LinuxTrayHandle::spawn(
            config.active_language.clone(),
            config.selected_languages.clone(),
        );
        #[cfg(target_os = "windows")]
        let tray = govor_platform::windows::tray::WindowsTrayHandle::spawn();

        let (dl_tx, dl_rx) = unbounded();
        let (manifest_tx, manifest_rx) = unbounded();
        let (ai_tx, ai_rx) = unbounded();
        let (update_tx, update_rx) = unbounded();

        let this = Self {
            store,
            config,
            state_machine: StateMachine::new(),
            manifest,
            model_manager,
            asr,
            _asr_join: asr_join,
            hotkeys,
            overlay,
            tray,
            ipc_rx,
            dl_tx,
            dl_rx,
            manifest_tx,
            manifest_rx,
            capture: None,
            wav_writer: None,
            active_job_id: None,
            active_audio_path: None,
            active_app_id: None,
            active_started_at: None,
            tail_deadline: None,
            levels: VecDeque::with_capacity(24),
            last_dictation: String::new(),
            last_press_enter: false,
            last_error: None,
            status_banner: "Ready".to_string(),
            download_progress: None,
            downloading_lang: None,
            live_preview_text: String::new(),
            quit_requested: false,
            show_window_requested: false,
            undo_deadline: None,
            warning_text: None,
            recovered_count: 0,
            pending_retry_ids: std::collections::HashSet::new(),
            mic_test_capture: None,
            mic_test_level: 0.0,
            ai_models: Vec::new(),
            ai_status: "Not checked".to_string(),
            update_status: String::new(),
            update_tx,
            update_rx,
            ai_tx,
            ai_rx,
        };

        this.refresh_manifest_async(false);
        this.sync_overlay();
        Ok(this)
    }

    pub fn refresh_manifest_async(&self, force: bool) {
        let mgr = self.model_manager.clone();
        let tx = self.manifest_tx.clone();
        let _ = thread::Builder::new()
            .name("govor-manifest".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                if let Ok(entries) = rt.block_on(mgr.fetch_manifest(force)) {
                    let _ = tx.send(entries);
                }
            });
    }

    pub fn start_mic_test(&mut self) {
        self.stop_mic_test();
        if let Ok(cap) = AudioCapture::start(self.config.microphone_id.clone()) {
            self.mic_test_capture = Some(cap);
        }
    }

    pub fn stop_mic_test(&mut self) {
        if let Some(cap) = self.mic_test_capture.take() {
            cap.stop();
        }
        self.mic_test_level = 0.0;
    }

    pub fn is_testing_mic(&self) -> bool {
        self.mic_test_capture.is_some()
    }

    pub fn check_updates_now(&mut self) {
        if !self.config.check_updates {
            self.update_status = "Update checks disabled in Settings.".to_string();
            return;
        }
        if let Ok(endpoint) = std::env::var("GOVOR_UPDATE_URL")
            && !endpoint.trim().is_empty()
        {
            let tx = self.update_tx.clone();
            self.update_status = "Checking for updates…".to_string();
            let _ = thread::Builder::new()
                .name("govor-updater".to_string())
                .spawn(move || {
                    let msg = match crate::updater::check_for_update_blocking(&endpoint) {
                        Some((ver, url)) => format!("Update available: v{ver} ({url})"),
                        None => format!("Up to date (v{}) or offline.", env!("CARGO_PKG_VERSION")),
                    };
                    let _ = tx.send(msg);
                });
        } else {
            self.update_status = format!(
                "v{} installed (set GOVOR_UPDATE_URL to check a release feed).",
                env!("CARGO_PKG_VERSION")
            );
        }
    }

    pub fn refresh_ai_models(&mut self) {
        let cfg = govor_ai::AiConfig {
            endpoint: self.config.ai_endpoint.clone(),
            model: self.config.ai_model.clone(),
            allow_remote: self.config.allow_remote_ai,
        };
        let tx = self.ai_tx.clone();
        self.ai_status = "Checking…".to_string();
        let _ = thread::Builder::new()
            .name("govor-ai-models".to_string())
            .spawn(move || {
                let engine = match govor_ai::LocalOpenAiEngine::new(cfg) {
                    Ok(e) => e,
                    Err(e) => {
                        let _ = tx.send(AiUiEvent::Models {
                            models: Vec::new(),
                            status: e.to_string(),
                        });
                        return;
                    }
                };
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                match rt.block_on(govor_ai::TextEngine::list_models(&engine)) {
                    Ok(models) => {
                        let status = if models.is_empty() {
                            "Connected (no models installed yet)".to_string()
                        } else {
                            format!("Connected ({} model(s))", models.len())
                        };
                        let _ = tx.send(AiUiEvent::Models { models, status });
                    }
                    Err(_) => {
                        let _ = tx.send(AiUiEvent::Models {
                            models: Vec::new(),
                            status: govor_ai::setup_instructions().to_string(),
                        });
                    }
                }
            });
    }

    pub fn run_transform_on_selection(&mut self, instruction: String) {
        let selected = govor_platform::read_selection_text();
        let cfg = govor_ai::AiConfig {
            endpoint: self.config.ai_endpoint.clone(),
            model: self.config.ai_model.clone(),
            allow_remote: self.config.allow_remote_ai,
        };
        let tx = self.ai_tx.clone();
        self.status_banner = "Running transform…".to_string();
        let _ = thread::Builder::new()
            .name("govor-ai-cmd".to_string())
            .spawn(move || {
                let engine = match govor_ai::LocalOpenAiEngine::new(cfg) {
                    Ok(e) => e,
                    Err(e) => {
                        let _ = tx.send(AiUiEvent::CommandDone {
                            text: Err(e.to_string()),
                        });
                        return;
                    }
                };
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let res = rt
                    .block_on(govor_ai::TextEngine::command(
                        &engine,
                        &instruction,
                        selected.as_deref(),
                    ))
                    .map_err(|e| e.to_string());
                let _ = tx.send(AiUiEvent::CommandDone { text: res });
            });
    }

    pub fn download_lid_model(&mut self) {
        let mgr = self.model_manager.clone();
        let entries = self.manifest.clone();
        let asr = self.asr.clone();
        let tx = self.dl_tx.clone();
        let _ = thread::Builder::new()
            .name("govor-lid-dl".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let result = rt.block_on(async {
                    let list = if entries.is_empty() {
                        mgr.fetch_manifest(true).await?
                    } else {
                        entries
                    };
                    let cb_tx = tx.clone();
                    mgr.ensure_lid_ready(&list, &move |p| {
                        let _ = cb_tx.send(DownloadUiEvent::Progress(p));
                    })
                    .await
                });
                match result {
                    Ok((lid_path, vad_path)) => {
                        asr.send(AsrCommand::LoadLid { lid_path, vad_path });
                        let _ = tx.send(DownloadUiEvent::LanguageReady {
                            lang: "tinylid".to_string(),
                        });
                    }
                    Err(e) => {
                        let _ = tx.send(DownloadUiEvent::Failed {
                            lang: "tinylid".to_string(),
                            error: e.to_string(),
                        });
                    }
                }
            });
    }

    pub fn download_language(&mut self, lang: String) {
        if self.downloading_lang.is_some() {
            return;
        }
        let mgr = self.model_manager.clone();
        let entries = self.manifest.clone();
        let tx = self.dl_tx.clone();
        self.downloading_lang = Some(lang.clone());
        self.status_banner = format!("Downloading {} model…", lang.to_ascii_uppercase());

        let _ = thread::Builder::new()
            .name("govor-model-dl".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = tx.send(DownloadUiEvent::Failed {
                        lang,
                        error: "failed to create download runtime".to_string(),
                    });
                    return;
                };
                let result = rt.block_on(async {
                    let list = if entries.is_empty() {
                        mgr.fetch_manifest(true).await?
                    } else {
                        entries
                    };
                    let cb_tx = tx.clone();
                    mgr.ensure_language_ready(&list, &lang, &move |p| {
                        let _ = cb_tx.send(DownloadUiEvent::Progress(p));
                    })
                    .await
                });
                match result {
                    Ok(_) => {
                        let _ = tx.send(DownloadUiEvent::LanguageReady { lang });
                    }
                    Err(e) => {
                        let _ = tx.send(DownloadUiEvent::Failed {
                            lang,
                            error: e.to_string(),
                        });
                    }
                }
            });
    }

    pub fn is_language_ready(&self, lang: &str) -> bool {
        let resolved = self.model_manager.resolve_entries(&self.manifest);
        let Some(entry) = resolved.get(&normalize_lang_code(lang)) else {
            return false;
        };
        let Some(vad) = resolved.get("silero-vad") else {
            return false;
        };
        matches!(
            self.model_manager.status_for(entry),
            ModelStatus::Ready(_) | ModelStatus::UpdateAvailable { .. }
        ) && matches!(
            self.model_manager.status_for(vad),
            ModelStatus::Ready(_) | ModelStatus::UpdateAvailable { .. }
        )
    }

    pub fn save_config(&self) {
        let _ = self.store.save_config(&self.config);
        if let Some(ref hk) = self.hotkeys {
            hk.update_bindings(
                self.config.push_to_talk.clone(),
                self.config.hands_free.clone(),
                self.config.double_tap_hands_free,
                self.config.command_mode.clone(),
                self.config.paste_last.clone(),
                self.config.switch_language.clone(),
            );
        }
        self.asr.send(AsrCommand::SetIdleUnload {
            minutes: self.config.idle_unload_minutes,
        });
    }

    pub fn cycle_language(&mut self) {
        if self.config.selected_languages.len() <= 1 {
            return;
        }
        let cur = self.config.active_language.clone();
        let idx = self
            .config
            .selected_languages
            .iter()
            .position(|l| l.eq_ignore_ascii_case(&cur))
            .unwrap_or(0);
        let next = self.config.selected_languages[(idx + 1) % self.config.selected_languages.len()]
            .clone();
        self.config.active_language = next;
        self.save_config();
        self.status_banner = format!(
            "Language: {}",
            self.config.active_language.to_ascii_uppercase()
        );
        self.sync_tray();
        self.sync_overlay();
    }

    pub fn paste_last(&mut self) {
        if self.last_dictation.is_empty() {
            return;
        }
        if let Err(e) = govor_platform::inject_text(&self.last_dictation, false) {
            self.last_error = Some(e.to_string());
        }
    }

    /// Re-runs offline transcription on a saved/recovered WAV file for a History entry.
    pub fn retry_history_entry(&mut self, entry_id: &str, audio_path: &str, lang: &str) {
        let Ok((asr_path, vad_path, para_path)) =
            self.model_manager.resolve_local_paths(&self.manifest, lang)
        else {
            self.last_error = Some(format!(
                "Model for {} is not downloaded yet.",
                lang.to_ascii_uppercase()
            ));
            return;
        };
        let samples = match govor_audio::read_wav_16k_mono(std::path::Path::new(audio_path)) {
            Ok(s) => s,
            Err(e) => {
                self.last_error = Some(format!("Could not read saved recording: {e}"));
                return;
            }
        };
        let context_phrases: Vec<String> = self
            .store
            .list_dictionary()
            .unwrap_or_default()
            .into_iter()
            .take(64)
            .map(|d| d.write_as)
            .collect();
        self.pending_retry_ids.insert(entry_id.to_string());
        self.status_banner = format!("Retrying in {}…", lang.to_ascii_uppercase());
        self.asr.send(AsrCommand::TranscribeOffline(
            govor_asr::TranscribeOfflineRequest {
                id: entry_id.to_string(),
                lang: lang.to_string(),
                samples,
                context_phrases,
                asr_path,
                vad_path,
                para_path,
            },
        ));
    }

    pub fn trigger_input(&mut self, event: InputEvent) {
        let effects = self.state_machine.handle(event);
        for effect in effects {
            self.apply_effect(effect);
        }
        self.sync_tray();
        self.sync_overlay();
    }

    fn apply_effect(&mut self, effect: Effect) {
        match effect {
            Effect::ClearError => {
                self.last_error = None;
                self.warning_text = None;
            }
            Effect::StartAudioCapture => {
                let lang = self.config.active_language.clone();
                let Ok((asr_path, vad_path, para_path)) = self
                    .model_manager
                    .resolve_local_paths(&self.manifest, &lang)
                else {
                    let msg = format!(
                        "Model for {} is not downloaded yet.",
                        lang.to_ascii_uppercase()
                    );
                    let _ = self.state_machine.handle(InputEvent::ErrorOccurred {
                        message: msg.clone(),
                    });
                    self.last_error = Some(msg);
                    self.status_banner = "Download model first".to_string();
                    return;
                };

                let job_id = uuid::Uuid::new_v4().to_string();
                let wav_path = self.store.recordings_dir().join(format!("{job_id}.wav"));
                let writer =
                    CrashSafeWavWriter::create(&wav_path, govor_core::ASR_SAMPLE_RATE).ok();
                let capture = match AudioCapture::start(self.config.microphone_id.clone()) {
                    Ok(c) => c,
                    Err(e) => {
                        let msg = e.to_string();
                        let _ = self.state_machine.handle(InputEvent::ErrorOccurred {
                            message: msg.clone(),
                        });
                        self.last_error = Some(msg);
                        return;
                    }
                };

                let active_app = govor_platform::active_app();
                self.active_app_id = active_app.available.then_some(active_app.app_id);
                self.active_job_id = Some(job_id.clone());
                self.active_audio_path = Some(wav_path);
                self.active_started_at = Some(Instant::now());
                self.levels.clear();
                self.live_preview_text.clear();
                self.capture = Some(capture);
                self.wav_writer = writer;

                let candidates = if self.config.auto_detect_language
                    && self.config.selected_languages.len() > 1
                {
                    let resolved = self.model_manager.resolve_entries(&self.manifest);
                    govor_core::models_manifest::lid_candidates(
                        &self.config.selected_languages,
                        &resolved,
                    )
                } else {
                    Vec::new()
                };

                let core_dict: Vec<CoreDictEntry> = self
                    .store
                    .list_dictionary()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|d| CoreDictEntry {
                        write_as: d.write_as,
                        heard_as: d.heard_as,
                        language: d.language,
                        uses: d.uses,
                    })
                    .collect();
                let dict_phrases = top_context_phrases(&core_dict, 64);

                let mut lang_paths = std::collections::HashMap::new();
                for code in &self.config.selected_languages {
                    if let Ok((p, _, _)) =
                        self.model_manager.resolve_local_paths(&self.manifest, code)
                    {
                        lang_paths.insert(normalize_lang_code(code), p);
                    }
                }

                self.asr.send(AsrCommand::Start {
                    id: job_id,
                    lang,
                    asr_path,
                    lang_paths,
                    vad_path,
                    para_path,
                    context_phrases: dict_phrases,
                    auto_detect_candidates: candidates,
                    fallback_language: self.config.last_confident_language.clone(),
                    live_preview: self.config.live_preview_enabled,
                    live_preview_low_cpu: self.config.live_preview_low_cpu,
                });
                self.status_banner = "Recording…".to_string();
            }
            Effect::PlayStartChime => {
                if self.config.play_sounds {
                    govor_audio::play_chime(true);
                }
            }
            Effect::PlayStopChime => {
                if self.config.play_sounds {
                    govor_audio::play_chime(false);
                }
            }
            Effect::StartFinalTail { tail_ms } => {
                self.tail_deadline = Some(Instant::now() + Duration::from_millis(tail_ms));
                self.status_banner = "Finalizing…".to_string();
            }
            Effect::StopAudioCapture => {
                self.tail_deadline = None;
                if let Some(cap) = self.capture.take() {
                    cap.stop();
                }
                if let Some(w) = self.wav_writer.take() {
                    let _ = w.finish();
                }
            }
            Effect::FinishAsr { .. } => {
                self.asr.send(AsrCommand::Finish);
                self.status_banner = "Transcribing…".to_string();
            }
            Effect::AbortActiveWork { offer_undo } => {
                self.asr.send(AsrCommand::Cancel);
                self.active_job_id = None;
                self.active_audio_path = None;
                self.live_preview_text.clear();
                if offer_undo {
                    self.undo_deadline = Some(Instant::now() + Duration::from_secs(4));
                    self.status_banner = "Cancelled".to_string();
                } else {
                    self.status_banner = "Ready".to_string();
                }
            }
            Effect::BeginInject => {
                let text = self.last_dictation.clone();
                match govor_platform::inject_text(&text, self.last_press_enter) {
                    Ok(()) => {
                        self.status_banner = "Pasted".to_string();
                    }
                    Err(e) => {
                        warn!(%e, "text injection failed; saved in history with copy fallback");
                        self.last_error = Some(format!("Paste failed: {e}"));
                        let _ = govor_platform::set_clipboard_text(&text);
                    }
                }
                self.last_press_enter = false;
                let _ = self.state_machine.handle(InputEvent::InjectCompleted);
            }
            Effect::WarnApproachingLimit => {
                self.warning_text = Some("1 minute left (20 min limit)".to_string());
                self.status_banner = "19 min elapsed — 1 min remaining".to_string();
            }
            Effect::ShowError { message } => {
                self.last_error = Some(message.clone());
                self.status_banner = message;
            }
            Effect::ReturnIdle => {
                if self.undo_deadline.is_none() {
                    self.status_banner = "Ready".to_string();
                }
            }
        }
    }

    /// Non-blocking poll called on every UI tick to drain all channels.
    pub fn tick(&mut self) {
        // Manifest updates
        while let Ok(entries) = self.manifest_rx.try_recv() {
            self.manifest = entries;
        }

        // Mic test live meter drain
        if let Some(ref cap) = self.mic_test_capture {
            for chunk in cap.receiver().try_iter().flatten() {
                self.mic_test_level = chunk.rms;
            }
        }

        // Model downloads
        while let Ok(ev) = self.dl_rx.try_recv() {
            match ev {
                DownloadUiEvent::Progress(p) => {
                    self.download_progress = Some(p);
                }
                DownloadUiEvent::LanguageReady { lang } => {
                    self.download_progress = None;
                    self.downloading_lang = None;
                    self.status_banner = format!("{} model ready", lang.to_ascii_uppercase());
                }
                DownloadUiEvent::Failed { lang, error } => {
                    self.download_progress = None;
                    self.downloading_lang = None;
                    self.last_error = Some(format!("Download failed ({lang}): {error}"));
                }
            }
        }

        // Global hotkeys
        let hk_events: Vec<HotkeyEvent> = self
            .hotkeys
            .as_ref()
            .map(|h| h.receiver().try_iter().collect())
            .unwrap_or_default();
        for ev in hk_events {
            match ev {
                HotkeyEvent::PushToTalkDown => {
                    self.trigger_input(InputEvent::HotkeyPressed {
                        mode: RecordingMode::PushToTalk,
                    });
                }
                HotkeyEvent::PushToTalkUp => {
                    self.trigger_input(InputEvent::HotkeyReleased {
                        mode: RecordingMode::PushToTalk,
                    });
                }
                HotkeyEvent::HandsFreeToggle => {
                    self.trigger_input(InputEvent::ToggleHandsFree);
                }
                HotkeyEvent::CommandModeDown => {
                    self.trigger_input(InputEvent::HotkeyPressed {
                        mode: RecordingMode::Command,
                    });
                }
                HotkeyEvent::CommandModeUp => {
                    self.trigger_input(InputEvent::HotkeyReleased {
                        mode: RecordingMode::Command,
                    });
                }
                HotkeyEvent::PasteLast => self.paste_last(),
                HotkeyEvent::SwitchLanguage => self.cycle_language(),
                HotkeyEvent::Cancel => {
                    if self.state_machine.is_active() {
                        self.trigger_input(InputEvent::Cancel);
                    }
                }
            }
        }

        // Tray commands
        let tray_cmds: Vec<govor_platform::TrayCommand> = self
            .tray
            .as_ref()
            .map(|t| t.receiver().try_iter().collect())
            .unwrap_or_default();
        for cmd in tray_cmds {
            match cmd {
                govor_platform::TrayCommand::ShowWindow => self.show_window_requested = true,
                govor_platform::TrayCommand::ToggleDictation => {
                    self.trigger_input(InputEvent::ToggleHandsFree);
                }
                govor_platform::TrayCommand::SwitchLanguage(lang) => {
                    self.config.active_language = lang;
                    self.save_config();
                    self.sync_tray();
                }
                govor_platform::TrayCommand::Quit => self.quit_requested = true,
            }
        }

        // Overlay click actions
        #[cfg(target_os = "linux")]
        let ovl_actions: Vec<OverlayAction> = self
            .overlay
            .as_ref()
            .map(|o| o.action_receiver().try_iter().collect())
            .unwrap_or_default();
        #[cfg(target_os = "windows")]
        let ovl_actions: Vec<OverlayAction> = Vec::new();
        for act in ovl_actions {
            match act {
                OverlayAction::Stop => self.trigger_input(InputEvent::ToggleHandsFree),
                OverlayAction::Cancel => self.trigger_input(InputEvent::Cancel),
                OverlayAction::ToggleLanguage => self.cycle_language(),
                OverlayAction::CopyLast => {
                    let _ = govor_platform::set_clipboard_text(&self.last_dictation);
                }
                OverlayAction::Dismiss => {
                    self.undo_deadline = None;
                    self.trigger_input(InputEvent::DismissError);
                }
                OverlayAction::Undo => {
                    self.undo_deadline = None;
                    self.status_banner = "Ready".to_string();
                }
                _ => {}
            }
        }

        // IPC commands from `govor-cli`
        let ipc_items: Vec<(IpcCommand, Sender<IpcResponse>)> = self.ipc_rx.try_iter().collect();
        for (cmd, reply_tx) in ipc_items {
            let msg = match cmd {
                IpcCommand::Toggle => {
                    self.trigger_input(InputEvent::ToggleHandsFree);
                    "toggled"
                }
                IpcCommand::Start => {
                    self.trigger_input(InputEvent::ToggleHandsFree);
                    "started"
                }
                IpcCommand::Stop => {
                    if self.state_machine.is_active() {
                        self.trigger_input(InputEvent::ToggleHandsFree);
                    }
                    "stopped"
                }
                IpcCommand::Cancel => {
                    self.trigger_input(InputEvent::Cancel);
                    "cancelled"
                }
                IpcCommand::Status => "ok",
            };
            let _ = reply_tx.send(IpcResponse {
                ok: true,
                state: format!("{:?}", self.state_machine.state()),
                message: msg.to_string(),
            });
        }

        // Audio chunks
        let audio_items: Vec<Result<govor_audio::AudioChunk, String>> = self
            .capture
            .as_ref()
            .map(|c| c.receiver().try_iter().collect())
            .unwrap_or_default();
        for item in audio_items {
            match item {
                Ok(chunk) => {
                    if let Some(ref mut w) = self.wav_writer {
                        let _ = w.append(&chunk.samples);
                    }
                    self.levels.push_back(chunk.rms);
                    if self.levels.len() > 24 {
                        self.levels.pop_front();
                    }
                    self.asr.send(AsrCommand::PushAudio {
                        samples: chunk.samples,
                    });
                    self.trigger_input(InputEvent::AudioChunkReceived {
                        duration_ms: chunk.duration_ms,
                        is_speech: chunk.is_speech,
                    });
                }
                Err(msg) => {
                    self.trigger_input(InputEvent::ErrorOccurred { message: msg });
                }
            }
        }

        // Check post-release tail expiry
        if let Some(deadline) = self.tail_deadline
            && Instant::now() >= deadline
        {
            self.tail_deadline = None;
            self.trigger_input(InputEvent::TailComplete);
        }

        // Expire undo banner
        if let Some(deadline) = self.undo_deadline
            && Instant::now() >= deadline
        {
            self.undo_deadline = None;
            self.sync_overlay();
        }

        // ASR events
        let asr_events: Vec<AsrEvent> = self.asr.receiver().try_iter().collect();
        for ev in asr_events {
            match ev {
                AsrEvent::PartialPreview { text, .. } => {
                    self.live_preview_text = text;
                }
                AsrEvent::PreviewDisabledSlow { reason } => {
                    self.config.live_preview_enabled = false;
                    self.save_config();
                    self.status_banner = reason;
                }
                AsrEvent::LanguageSwitched { language, .. } => {
                    info!(lang = %language, "tinylid switched active language");
                    self.config.active_language = language;
                    self.sync_overlay();
                }
                AsrEvent::Completed(res) => {
                    let core_dict: Vec<CoreDictEntry> = self
                        .store
                        .list_dictionary()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|d| CoreDictEntry {
                            write_as: d.write_as,
                            heard_as: d.heard_as,
                            language: d.language,
                            uses: d.uses,
                        })
                        .collect();
                    let snippets: Vec<SnippetDef> = self
                        .store
                        .list_snippets()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|s| SnippetDef {
                            trigger: s.trigger,
                            body: s.body,
                        })
                        .collect();
                    let pre = run_pre_ai_pipeline(
                        &res.words,
                        &res.language,
                        self.config.cleanup_level,
                        &core_dict,
                        &snippets,
                        self.config.allow_press_enter_command,
                    );
                    if self.pending_retry_ids.remove(&res.id) {
                        let pipeline = finish_post_ai_pipeline(&pre, &pre.protected_text, None);
                        self.last_press_enter = pipeline.press_enter_after;
                        let _ = self
                            .store
                            .update_history_text(&res.id, &pipeline.final_text);
                        if !pipeline.final_text.trim().is_empty() {
                            self.last_dictation = pipeline.final_text;
                        }
                        self.status_banner = "Retry complete".to_string();
                        self.live_preview_text.clear();
                        continue;
                    }

                    let duration_ms = self
                        .active_started_at
                        .take()
                        .map(|t| t.elapsed().as_millis() as u64)
                        .unwrap_or(0);
                    let audio_path = self.active_audio_path.take();
                    if res.language_confident {
                        self.config.last_confident_language = res.language.clone();
                        self.save_config();
                    }

                    // Route Command Mode through local AI when triggered via Command shortcut.
                    let in_command_mode = matches!(
                        self.state_machine.state(),
                        AppState::Processing {
                            mode: RecordingMode::Command
                        }
                    );
                    if in_command_mode && self.config.ai_enabled && !pre.raw_text.trim().is_empty()
                    {
                        if let Some(ref p) = audio_path
                            && !self.config.keep_audio_on_success
                        {
                            let _ = std::fs::remove_file(p);
                        }
                        self.run_transform_on_selection(pre.raw_text);
                        self.live_preview_text.clear();
                        continue;
                    }

                    // Route Medium / High cleanup through optional local AI (always falling back to Light).
                    let use_ai = self.config.ai_enabled
                        && !self.config.ai_model.trim().is_empty()
                        && matches!(
                            self.config.cleanup_level,
                            govor_core::config::CleanupLevel::Medium
                                | govor_core::config::CleanupLevel::High
                        )
                        && !pre.protected_text.trim().is_empty();
                    if use_ai {
                        let mode = match self.config.cleanup_level {
                            govor_core::config::CleanupLevel::High => govor_ai::CleanupMode::High,
                            _ => govor_ai::CleanupMode::Medium,
                        };
                        let style = self.config.style_for_app(self.active_app_id.as_deref());
                        let cfg = govor_ai::AiConfig {
                            endpoint: self.config.ai_endpoint.clone(),
                            model: self.config.ai_model.clone(),
                            allow_remote: self.config.allow_remote_ai,
                        };
                        let placeholders: Vec<String> = pre.snippets.keys().cloned().collect();
                        let dict_terms: Vec<String> =
                            core_dict.into_iter().map(|d| d.write_as).collect();
                        let fallback_text = pre.protected_text.clone();
                        let lang_clone = res.language.clone();
                        let app_id = self.active_app_id.take();
                        let id = res.id;
                        let tx = self.ai_tx.clone();
                        self.status_banner = "Cleaning with local AI…".to_string();
                        self.live_preview_text.clear();
                        let _ = thread::Builder::new()
                            .name("govor-ai-clean".to_string())
                            .spawn(move || {
                                let (text, fallback_note) =
                                    match govor_ai::LocalOpenAiEngine::new(cfg) {
                                        Ok(engine) => {
                                            match tokio::runtime::Builder::new_current_thread()
                                                .enable_all()
                                                .build()
                                            {
                                                Ok(rt) => match rt.block_on(
                                                    govor_ai::TextEngine::cleanup(
                                                        &engine,
                                                        &fallback_text,
                                                        &lang_clone,
                                                        mode,
                                                        style,
                                                        &placeholders,
                                                        &dict_terms,
                                                    ),
                                                ) {
                                                    Ok(cleaned) => (cleaned, None),
                                                    Err(e) => (
                                                        fallback_text,
                                                        Some(format!("AI fallback to Light: {e}")),
                                                    ),
                                                },
                                                Err(e) => (
                                                    fallback_text,
                                                    Some(format!("AI runtime error: {e}")),
                                                ),
                                            }
                                        }
                                        Err(e) => (
                                            fallback_text,
                                            Some(format!("AI blocked/invalid: {e}")),
                                        ),
                                    };
                                let _ = tx.send(AiUiEvent::CleanupDone {
                                    id,
                                    pre: Box::new(pre),
                                    text,
                                    app_id,
                                    language: lang_clone,
                                    duration_ms,
                                    audio_path,
                                    fallback_note,
                                });
                            });
                        continue;
                    }

                    let pipeline = finish_post_ai_pipeline(&pre, &pre.protected_text, None);
                    self.last_press_enter = pipeline.press_enter_after;

                    // Persist before attempting paste so no dictation is ever lost.
                    if !pipeline.final_text.trim().is_empty() {
                        let keep_audio = self.config.keep_audio_on_success;
                        let saved_audio = if keep_audio {
                            audio_path.as_ref().map(|p| p.to_string_lossy().to_string())
                        } else {
                            if let Some(ref p) = audio_path {
                                let _ = std::fs::remove_file(p);
                            }
                            None
                        };
                        let _ = self.store.insert_history(&HistoryEntry {
                            id: res.id,
                            created_at: Utc::now(),
                            app_id: self.active_app_id.take(),
                            language: res.language,
                            duration_ms,
                            raw_text: pipeline.raw_text,
                            final_text: pipeline.final_text.clone(),
                            audio_path: saved_audio,
                            status: "ok".to_string(),
                        });
                        self.last_dictation = pipeline.final_text;
                        self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                    } else {
                        if let Some(ref p) = audio_path {
                            let _ = std::fs::remove_file(p);
                        }
                        self.trigger_input(InputEvent::AsrCompleted { has_text: false });
                    }
                    self.live_preview_text.clear();
                }
                AsrEvent::Error {
                    message,
                    corrupt_path,
                    ..
                } => {
                    if let Some(p) = corrupt_path {
                        self.model_manager.delete_model_file(&p);
                    }
                    self.trigger_input(InputEvent::ErrorOccurred { message });
                }
                AsrEvent::ModelsUnloadedIdle => {
                    self.status_banner = "Models unloaded (idle)".to_string();
                }
            }
        }

        // Drain update check results
        while let Ok(msg) = self.update_rx.try_recv() {
            self.update_status = msg;
        }

        // Drain async AI results
        let ai_events: Vec<AiUiEvent> = self.ai_rx.try_iter().collect();
        for ev in ai_events {
            match ev {
                AiUiEvent::Models { models, status } => {
                    self.ai_models = models;
                    self.ai_status = status;
                }
                AiUiEvent::CleanupDone {
                    id,
                    pre,
                    text,
                    app_id,
                    language,
                    duration_ms,
                    audio_path,
                    fallback_note,
                } => {
                    if let Some(note) = fallback_note {
                        warn!(%note, "AI cleanup fell back to Light result");
                        self.status_banner = note;
                    }
                    let pipeline = finish_post_ai_pipeline(&pre, &text, None);
                    self.last_press_enter = pipeline.press_enter_after;
                    if !pipeline.final_text.trim().is_empty() {
                        let saved_audio = if self.config.keep_audio_on_success {
                            audio_path.as_ref().map(|p| p.to_string_lossy().to_string())
                        } else {
                            if let Some(ref p) = audio_path {
                                let _ = std::fs::remove_file(p);
                            }
                            None
                        };
                        let _ = self.store.insert_history(&HistoryEntry {
                            id,
                            created_at: Utc::now(),
                            app_id,
                            language,
                            duration_ms,
                            raw_text: pipeline.raw_text,
                            final_text: pipeline.final_text.clone(),
                            audio_path: saved_audio,
                            status: "ok".to_string(),
                        });
                        self.last_dictation = pipeline.final_text;
                        self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                    } else {
                        self.trigger_input(InputEvent::AsrCompleted { has_text: false });
                    }
                }
                AiUiEvent::CommandDone { text } => match text {
                    Ok(output) => {
                        self.last_dictation = output;
                        self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                    }
                    Err(err) => {
                        self.trigger_input(InputEvent::ErrorOccurred {
                            message: format!("Command Mode failed: {err}"),
                        });
                    }
                },
            }
        }

        let _ = Arc::new(());
    }

    fn sync_tray(&self) {
        #[cfg(target_os = "linux")]
        if let Some(ref tray) = self.tray {
            tray.set_status(
                self.state_machine.is_active(),
                &self.config.active_language,
                &self.config.selected_languages,
            );
        }
    }

    fn sync_overlay(&self) {
        let Some(ref overlay) = self.overlay else {
            return;
        };
        let theme = if govor_platform::system_prefers_dark() {
            OverlayTheme::Dark
        } else {
            OverlayTheme::Light
        };
        let view = match self.state_machine.state() {
            AppState::Idle => {
                if self.undo_deadline.is_some() {
                    OverlayView::UndoNotice {
                        message: "Dictation cancelled".to_string(),
                    }
                } else if self.config.show_idle_bar {
                    OverlayView::Idle {
                        language: self.config.active_language.clone(),
                    }
                } else {
                    OverlayView::Hidden
                }
            }
            AppState::Recording {
                mode, elapsed_ms, ..
            } => OverlayView::Recording {
                language: self.config.active_language.clone(),
                levels: self.levels.iter().copied().collect(),
                hands_free: *mode == RecordingMode::HandsFree,
                elapsed_secs: elapsed_ms / 1000,
                warning: self.warning_text.clone(),
                preview: (!self.live_preview_text.is_empty())
                    .then(|| self.live_preview_text.clone()),
            },
            AppState::Finalizing { .. }
            | AppState::Processing { .. }
            | AppState::Injecting { .. } => OverlayView::Processing {
                language: self.config.active_language.clone(),
                phase: 0.0,
            },
            AppState::Error { message } => OverlayView::Error {
                message: message.clone(),
                can_copy: !self.last_dictation.is_empty(),
            },
        };
        overlay.update(view, theme);
    }
}

impl Drop for Orchestrator {
    fn drop(&mut self) {
        if let Some(cap) = self.capture.take() {
            cap.stop();
        }
        if let Some(w) = self.wav_writer.take() {
            let _ = w.finish();
        }
        if let Some(ref ovl) = self.overlay {
            ovl.shutdown();
        }
        self.asr.send(AsrCommand::Shutdown);
    }
}
