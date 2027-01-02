use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::Utc;
use crossbeam_channel::{Receiver, Select, Sender, TryRecvError, unbounded};
use govor_asr::{AsrCommand, AsrEvent, AsrHandle, DownloadProgress, ModelManager, ModelStatus};
use govor_audio::{AudioCapture, CrashSafeWavWriter};
use govor_core::config::{AppConfig, ThemeMode};
use govor_core::ipc::{IpcCommand, IpcResponse};
use govor_core::models_manifest::{ManifestEntry, normalize_lang_code};
use govor_core::pipeline::{
    CursorContext, DictEntry as CoreDictEntry, SnippetDef, consecutive_dictation_context,
    finish_post_ai_pipeline, run_pre_ai_pipeline, top_context_phrases,
};
use govor_core::state::{AppState, Effect, InputEvent, RecordingMode, StateMachine};
use govor_platform::{HotkeyEvent, HotkeyListener, OverlayAction, OverlayTheme, OverlayView};
use govor_store::{HistoryEntry, Store};
use tracing::{info, warn};

/// Download status surfaced in the UI without blocking.
#[derive(Debug, Clone)]
pub enum DownloadUiEvent {
    Progress(DownloadProgress),
    LanguageReady,
    Failed { lang: String, error: String },
}

/// Lightweight model availability summary for UI rendering.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiModelStatus {
    Missing,
    Ready,
    UpdateAvailable,
}

/// Read-only snapshot published by the dedicated orchestrator thread for `eframe`.
#[derive(Debug, Clone)]
pub struct UiSnapshot {
    pub config: AppConfig,
    pub config_rev: u64,
    pub manifest: Vec<ManifestEntry>,
    pub model_statuses: HashMap<String, UiModelStatus>,
    pub ready_languages: HashSet<String>,
    pub last_dictation: String,
    pub last_error: Option<String>,
    /// Work in progress worth naming; empty when there is none.
    pub status_banner: String,
    pub download_progress: Option<DownloadProgress>,
    pub downloading_lang: Option<String>,
    pub live_preview_text: String,
    pub phase: UiPhase,
    pub elapsed_secs: u64,
    /// Recent microphone RMS values (dictation or microphone test), newest last.
    pub levels: Vec<f32>,
    /// Shortcut already in use that was pressed while a new one was being recorded.
    pub suspended_hit: Option<HotkeyEvent>,
    pub undo_visible: bool,
    pub warning_text: Option<String>,
    pub recovered_count: usize,
    pub is_testing_mic: bool,
    pub ai_models: Vec<String>,
    /// Locale key (`ai-…`) or a raw client error.
    pub ai_status: String,
    pub update_status: String,
    pub update_url: Option<String>,
}

/// What the dictation pipeline is doing, for the status line and the Dictate page.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiPhase {
    Ready,
    Recording,
    Processing,
}

/// Microphone levels kept for the waveform; enough for the widest page column.
const LEVEL_HISTORY: usize = 110;

impl UiSnapshot {
    pub fn is_language_ready(&self, lang: &str) -> bool {
        self.ready_languages.contains(&normalize_lang_code(lang))
    }

    pub fn model_status(&self, lang: &str) -> UiModelStatus {
        self.model_statuses
            .get(&normalize_lang_code(lang))
            .copied()
            .unwrap_or(UiModelStatus::Missing)
    }
}

/// Window lifecycle commands sent from the orchestrator thread to `eframe`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowCommand {
    Show,
    Quit,
}

/// Saved metadata for a cancelled recording eligible for Undo within 4 seconds.
#[derive(Debug, Clone)]
struct CancelledRecording {
    id: String,
    audio_path: PathBuf,
    lang: String,
    app_id: Option<String>,
    window_id: Option<u64>,
    duration_ms: u64,
}

/// Metadata saved while a Command Mode request runs against local AI.
#[derive(Debug, Clone)]
pub struct CommandJobMeta {
    pub id: String,
    pub instruction: String,
    pub app_id: Option<String>,
    pub window_id: Option<u64>,
    pub language: String,
    pub duration_ms: u64,
}

/// Commands sent from the UI thread to the dedicated orchestrator thread.
#[derive(Debug)]
pub enum UiCommand {
    TriggerInput(InputEvent),
    UpdateConfig(Box<AppConfig>),
    RefreshManifest {
        force: bool,
    },
    DownloadLanguage(String),
    DownloadLid,
    StartMicTest,
    StopMicTest,
    /// Pastes a text from the window into the active application.
    PasteText(String),
    RetryHistory {
        id: String,
        audio_path: String,
        lang: String,
    },
    CheckUpdates,
    RefreshAiModels,
    RunTransform(String),
    UndoCancel,
    ClearUndo,
    ClearRecovered,
    ClearLastDictation,
    /// Closes the error or warning shown in the window.
    DismissNotice,
    /// Ignores global shortcuts while a new one is being recorded in Settings.
    SuspendHotkeys(bool),
    Shutdown,
}

/// Handle held by the `eframe` UI thread to talk to the background orchestrator thread.
pub struct OrchestratorHandle {
    cmd_tx: Sender<UiCommand>,
    window_cmd_rx: Receiver<WindowCommand>,
    snapshot: Arc<Mutex<UiSnapshot>>,
    ui_ctx: Arc<Mutex<Option<egui::Context>>>,
    has_tray: bool,
    join: Option<JoinHandle<()>>,
}

impl OrchestratorHandle {
    pub fn send(&self, cmd: UiCommand) {
        let _ = self.cmd_tx.send(cmd);
    }

    pub fn snapshot(&self) -> UiSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn drain_window_cmds(&self) -> Vec<WindowCommand> {
        self.window_cmd_rx.try_iter().collect()
    }

    pub fn set_ui_context(&self, ctx: egui::Context) {
        let mut g = self.ui_ctx.lock().unwrap_or_else(|e| e.into_inner());
        *g = Some(ctx);
    }

    pub fn has_tray(&self) -> bool {
        self.has_tray
    }

    pub fn trigger_input(&self, event: InputEvent) {
        self.send(UiCommand::TriggerInput(event));
    }

    pub fn save_config(&self, config: AppConfig) {
        self.send(UiCommand::UpdateConfig(Box::new(config)));
    }

    pub fn shutdown(&mut self) {
        let _ = self.cmd_tx.send(UiCommand::Shutdown);
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

impl Drop for OrchestratorHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Async AI events returned to the orchestrator thread without blocking.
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
        window_id: Option<u64>,
        language: String,
        duration_ms: u64,
        audio_path: Option<PathBuf>,
        fallback_note: Option<String>,
    },
    CommandDone {
        meta: Option<CommandJobMeta>,
        text: Result<String, String>,
    },
}

/// Spawns the dedicated `"govor-orch"` OS thread owning hotkeys, tray, overlay, audio, and ASR.
pub fn spawn_orchestrator(
    store: Arc<Mutex<Store>>,
    config: AppConfig,
    ipc_rx: Receiver<(IpcCommand, Sender<IpcResponse>)>,
    recovered_count: usize,
) -> anyhow::Result<OrchestratorHandle> {
    let mut orch = Orchestrator::new(store, config, ipc_rx)?;
    orch.recovered_count = recovered_count;
    let has_tray = orch.has_tray();
    let initial_snapshot = orch.build_snapshot();
    let snapshot = Arc::new(Mutex::new(initial_snapshot));
    let ui_ctx: Arc<Mutex<Option<egui::Context>>> = Arc::new(Mutex::new(None));
    let (cmd_tx, cmd_rx) = unbounded();
    let (window_cmd_tx, window_cmd_rx) = unbounded();

    let snap_bg = Arc::clone(&snapshot);
    let ctx_bg = Arc::clone(&ui_ctx);
    let join = thread::Builder::new()
        .name("govor-orch".to_string())
        .spawn(move || {
            orch.run_loop(cmd_rx, window_cmd_tx, snap_bg, ctx_bg);
        })
        .map_err(|e| anyhow::anyhow!("failed to spawn orchestrator thread: {e}"))?;

    Ok(OrchestratorHandle {
        cmd_tx,
        window_cmd_rx,
        snapshot,
        ui_ctx,
        has_tray,
        join: Some(join),
    })
}

/// Core runtime state machine and event dispatcher living exclusively on `"govor-orch"`.
pub struct Orchestrator {
    pub store: Arc<Mutex<Store>>,
    pub config: AppConfig,
    config_rev: u64,
    pub state_machine: StateMachine,
    pub manifest: Vec<ManifestEntry>,
    pub model_manager: ModelManager,
    pub asr: AsrHandle,
    asr_alive: bool,
    _asr_join: JoinHandle<()>,
    #[cfg(target_os = "linux")]
    hotkeys: Option<govor_platform::linux::LinuxHotkeyListener>,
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
    ipc_alive: bool,
    dl_tx: Sender<DownloadUiEvent>,
    dl_rx: Receiver<DownloadUiEvent>,
    manifest_tx: Sender<Vec<ManifestEntry>>,
    manifest_rx: Receiver<Vec<ManifestEntry>>,
    capture: Option<AudioCapture>,
    wav_writer: Option<CrashSafeWavWriter>,
    active_job_id: Option<String>,
    active_audio_path: Option<PathBuf>,
    active_app_id: Option<String>,
    active_window_id: Option<u64>,
    last_target_window_id: Option<u64>,
    active_started_at: Option<Instant>,
    tail_deadline: Option<Instant>,
    levels: VecDeque<f32>,
    last_injected_window_id: Option<u64>,
    last_injected_activity_seq: u64,
    last_injected_text: String,
    cancelled_recording: Option<CancelledRecording>,
    pending_undo_jobs: HashMap<String, CancelledRecording>,
    pub last_dictation: String,
    pub last_press_enter: bool,
    pub last_error: Option<String>,
    pub status_banner: String,
    pub download_progress: Option<DownloadProgress>,
    pub downloading_lang: Option<String>,
    pub live_preview_text: String,
    pub quit_requested: bool,
    pub show_window_requested: bool,
    shutdown_requested: bool,
    pub undo_deadline: Option<Instant>,
    pub warning_text: Option<String>,
    pub recovered_count: usize,
    pending_retry_ids: HashSet<String>,
    mic_test_capture: Option<AudioCapture>,
    hotkeys_suspended: bool,
    suspended_hit: Option<HotkeyEvent>,
    pub ai_models: Vec<String>,
    pub ai_status: String,
    pub update_status: String,
    /// Page of the newer release, when the last check found one.
    update_url: Option<String>,
    update_tx: Sender<(String, Option<String>)>,
    update_rx: Receiver<(String, Option<String>)>,
    ai_tx: Sender<AiUiEvent>,
    ai_rx: Receiver<AiUiEvent>,
}

impl Orchestrator {
    pub fn new(
        store: Arc<Mutex<Store>>,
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
        let (hotkeys, hk_warning) = match govor_platform::linux::LinuxHotkeyListener::start(
            config.push_to_talk.clone(),
            config.hands_free.clone(),
            config.double_tap_hands_free,
            config.command_mode.clone(),
            config.paste_last.clone(),
            config.switch_language.clone(),
        ) {
            Ok(h) => (Some(h), None),
            Err(e) => {
                let msg = if govor_platform::linux::is_wayland() {
                    govor_platform::linux::wayland::wayland_fallback_guidance().to_string()
                } else {
                    crate::i18n::tr(
                        &config.ui_language,
                        "error-hotkeys",
                        &[("error", &e.to_string())],
                    )
                };
                (None, Some(msg))
            }
        };
        #[cfg(not(target_os = "linux"))]
        let hk_warning: Option<String> = None;
        #[cfg(target_os = "windows")]
        let hotkeys = govor_platform::windows::hooks::WindowsHotkeyListener::start(
            config.push_to_talk.clone(),
            config.hands_free.clone(),
            config.double_tap_hands_free,
            config.command_mode.clone(),
            config.paste_last.clone(),
            config.switch_language.clone(),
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
        let tray = govor_platform::windows::tray::WindowsTrayHandle::spawn(
            config.active_language.clone(),
            config.selected_languages.clone(),
        );

        let (dl_tx, dl_rx) = unbounded();
        let (manifest_tx, manifest_rx) = unbounded();
        let (ai_tx, ai_rx) = unbounded();
        let (update_tx, update_rx) = unbounded();

        let this = Self {
            store,
            config,
            config_rev: 0,
            state_machine: StateMachine::new(),
            manifest,
            model_manager,
            asr,
            asr_alive: true,
            _asr_join: asr_join,
            hotkeys,
            overlay,
            tray,
            ipc_rx,
            ipc_alive: true,
            dl_tx,
            dl_rx,
            manifest_tx,
            manifest_rx,
            capture: None,
            wav_writer: None,
            active_job_id: None,
            active_audio_path: None,
            active_app_id: None,
            active_window_id: None,
            last_target_window_id: None,
            active_started_at: None,
            tail_deadline: None,
            levels: VecDeque::with_capacity(24),
            last_injected_window_id: None,
            last_injected_activity_seq: 0,
            last_injected_text: String::new(),
            cancelled_recording: None,
            pending_undo_jobs: HashMap::new(),
            last_dictation: String::new(),
            last_press_enter: false,
            last_error: None,
            status_banner: String::new(),
            download_progress: None,
            downloading_lang: None,
            live_preview_text: String::new(),
            quit_requested: false,
            show_window_requested: false,
            shutdown_requested: false,
            undo_deadline: None,
            warning_text: hk_warning,
            recovered_count: 0,
            pending_retry_ids: HashSet::new(),
            mic_test_capture: None,
            hotkeys_suspended: false,
            suspended_hit: None,
            ai_models: Vec::new(),
            ai_status: "ai-not-checked".to_string(),
            update_status: String::new(),
            update_url: None,
            update_tx,
            update_rx,
            ai_tx,
            ai_rx,
        };

        let mut this = this;
        if this.config.auto_detect_language {
            this.try_load_lid_from_cache();
        }
        this.refresh_manifest_async(false);
        this.sync_overlay();
        Ok(this)
    }

    fn try_load_lid_from_cache(&mut self) {
        match self.model_manager.resolve_lid_local_paths(&self.manifest) {
            Ok((lid_path, vad_path)) => {
                self.asr.send(AsrCommand::LoadLid { lid_path, vad_path });
            }
            Err(_) => {
                self.warning_text = Some(self.tr("error-lid-missing", &[]));
            }
        }
    }

    fn discard_cancelled_recording(&mut self) {
        if let Some(rec) = self.cancelled_recording.take() {
            let _ = std::fs::remove_file(&rec.audio_path);
        }
    }

    fn trigger_undo_cancel(&mut self) {
        self.undo_deadline = None;
        let Some(rec) = self.cancelled_recording.take() else {
            self.status_banner.clear();
            self.sync_overlay();
            return;
        };
        let Ok((asr_path, vad_path, para_path)) = self
            .model_manager
            .resolve_local_paths(&self.manifest, &rec.lang)
        else {
            let _ = std::fs::remove_file(&rec.audio_path);
            self.last_error = Some(self.missing_model_message(&rec.lang));
            self.sync_overlay();
            return;
        };
        let samples = match govor_audio::read_wav_16k_mono(&rec.audio_path) {
            Ok(s) => s,
            Err(e) => {
                let _ = std::fs::remove_file(&rec.audio_path);
                self.last_error =
                    Some(self.tr("error-read-recording", &[("error", &e.to_string())]));
                self.sync_overlay();
                return;
            }
        };
        let context_phrases: Vec<String> = self.with_store(|s| {
            s.list_dictionary()
                .unwrap_or_default()
                .into_iter()
                .take(64)
                .map(|d| d.write_as)
                .collect()
        });
        let id = rec.id.clone();
        let lang = rec.lang.clone();
        self.pending_undo_jobs.insert(id.clone(), rec);
        self.status_banner = self.tr("status-transcribing", &[]);
        self.asr.send(AsrCommand::TranscribeOffline(
            govor_asr::TranscribeOfflineRequest {
                id,
                lang,
                samples,
                context_phrases,
                asr_path,
                vad_path,
                para_path,
            },
        ));
        self.sync_overlay();
    }

    pub fn has_tray(&self) -> bool {
        self.tray.is_some()
    }

    fn tr(&self, key: &str, args: &[(&str, &str)]) -> String {
        crate::i18n::tr(&self.config.ui_language, key, args)
    }

    fn language_in_text(&self, code: &str) -> String {
        let i18n = crate::i18n::I18n::from_system_or_config(&self.config.ui_language);
        crate::ui::format::language_in_text(code, &i18n)
    }

    fn missing_model_message(&self, lang: &str) -> String {
        let name = self.language_in_text(lang);
        self.tr("error-model-missing", &[("lang", &name)])
    }

    fn with_store<R>(&self, f: impl FnOnce(&Store) -> R) -> R {
        let g = self.store.lock().unwrap_or_else(|e| e.into_inner());
        f(&g)
    }

    fn activity_seq(&self) -> u64 {
        #[cfg(target_os = "linux")]
        {
            self.hotkeys.as_ref().map(|h| h.activity_seq()).unwrap_or(0)
        }
        #[cfg(target_os = "windows")]
        {
            self.hotkeys.as_ref().map(|h| h.activity_seq()).unwrap_or(0)
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        {
            0
        }
    }

    fn set_suppress_activity(&self, suppress: bool) {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if let Some(ref hk) = self.hotkeys {
            hk.set_suppress_activity(suppress);
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = suppress;
    }

    fn resolve_cursor_context_for(&self, curr_window_id: Option<u64>) -> Option<CursorContext> {
        if let Some(ctx) = govor_platform::read_cursor_context() {
            return Some(ctx);
        }
        consecutive_dictation_context(
            self.last_injected_window_id,
            curr_window_id,
            self.last_injected_activity_seq,
            self.activity_seq(),
            &self.last_injected_text,
        )
    }

    fn inject_and_record(
        &mut self,
        text: &str,
        press_enter: bool,
        target_window_id: Option<u64>,
    ) -> Result<govor_platform::InjectReport, govor_platform::PlatformError> {
        self.set_suppress_activity(true);
        let res = govor_platform::inject_text(text, press_enter);
        self.set_suppress_activity(false);
        if let Ok(ref report) = res
            && (report.clipboard_requested || report.fallback_typed)
        {
            self.last_injected_window_id = target_window_id
                .or_else(|| (report.target_window != 0).then_some(report.target_window));
            self.last_injected_activity_seq = self.activity_seq();
            self.last_injected_text = text.to_string();
        }
        res
    }

    fn run_loop(
        &mut self,
        ui_cmd_rx: Receiver<UiCommand>,
        window_cmd_tx: Sender<WindowCommand>,
        snapshot: Arc<Mutex<UiSnapshot>>,
        ui_ctx: Arc<Mutex<Option<egui::Context>>>,
    ) {
        let mut ui_alive = true;
        while !self.shutdown_requested {
            if !self.wait_for_event(&ui_cmd_rx, ui_alive) {
                continue;
            }
            let dirty = self.process_pending(&ui_cmd_rx, &mut ui_alive);

            let mut wake_ui = dirty;
            if self.show_window_requested {
                self.show_window_requested = false;
                let _ = window_cmd_tx.send(WindowCommand::Show);
                wake_ui = true;
            }
            if self.quit_requested {
                self.quit_requested = false;
                let _ = window_cmd_tx.send(WindowCommand::Quit);
                wake_ui = true;
            }

            if dirty {
                let snap = self.build_snapshot();
                *snapshot.lock().unwrap_or_else(|e| e.into_inner()) = snap;
            }
            if wake_ui && let Some(ctx) = ui_ctx.lock().unwrap_or_else(|e| e.into_inner()).as_ref()
            {
                ctx.request_repaint();
            }

            if !ui_alive && !self.ipc_alive {
                break;
            }
        }
        self.shutdown();
    }

    /// Blocks inside the OS kernel until any event receiver becomes ready or a deadline fires.
    /// Zero polling and 0% CPU when idle.
    fn wait_for_event(&self, ui_cmd_rx: &Receiver<UiCommand>, ui_alive: bool) -> bool {
        let mut sel = Select::new();
        if ui_alive {
            sel.recv(ui_cmd_rx);
        }
        if self.ipc_alive {
            sel.recv(&self.ipc_rx);
        }
        if let Some(ref hk) = self.hotkeys {
            sel.recv(hk.receiver());
        }
        if let Some(ref tr) = self.tray {
            sel.recv(tr.receiver());
        }
        if let Some(ref ovl) = self.overlay {
            sel.recv(ovl.action_receiver());
        }
        if self.asr_alive {
            sel.recv(self.asr.receiver());
        }
        sel.recv(&self.ai_rx);
        sel.recv(&self.dl_rx);
        sel.recv(&self.manifest_rx);
        sel.recv(&self.update_rx);
        if let Some(ref cap) = self.capture {
            sel.recv(cap.receiver());
        }
        if let Some(ref mic) = self.mic_test_capture {
            sel.recv(mic.receiver());
        }

        let next_deadline = match (self.tail_deadline, self.undo_deadline) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        if let Some(deadline) = next_deadline {
            let timeout = deadline.saturating_duration_since(Instant::now());
            let _ = sel.ready_timeout(timeout);
        } else {
            let _ = sel.ready();
        }
        true
    }

    fn process_pending(&mut self, ui_cmd_rx: &Receiver<UiCommand>, ui_alive: &mut bool) -> bool {
        let mut changed = false;

        // UI commands
        if *ui_alive {
            loop {
                match ui_cmd_rx.try_recv() {
                    Ok(cmd) => {
                        changed = true;
                        self.handle_ui_command(cmd);
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        *ui_alive = false;
                        break;
                    }
                }
            }
        }

        // Manifest updates
        while let Ok(entries) = self.manifest_rx.try_recv() {
            self.manifest = entries;
            changed = true;
        }

        // Mic test live meter drain
        if let Some(ref cap) = self.mic_test_capture {
            let mut disconnected = false;
            loop {
                match cap.receiver().try_recv() {
                    Ok(Ok(chunk)) => {
                        self.levels.push_back(chunk.rms);
                        if self.levels.len() > LEVEL_HISTORY {
                            self.levels.pop_front();
                        }
                        changed = true;
                    }
                    Ok(Err(_)) => {}
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
            if disconnected {
                self.mic_test_capture = None;
                self.levels.clear();
                changed = true;
            }
        }

        // Model downloads
        while let Ok(ev) = self.dl_rx.try_recv() {
            changed = true;
            match ev {
                DownloadUiEvent::Progress(p) => {
                    self.download_progress = Some(p);
                }
                DownloadUiEvent::LanguageReady => {
                    self.download_progress = None;
                    self.downloading_lang = None;
                    self.status_banner.clear();
                }
                DownloadUiEvent::Failed { lang, error } => {
                    self.download_progress = None;
                    self.downloading_lang = None;
                    self.last_error = Some(self.tr(
                        "error-download",
                        &[("lang", &self.language_in_text(&lang)), ("error", &error)],
                    ));
                }
            }
        }

        // Global hotkeys
        let mut hk_disconnected = false;
        let hk_events: Vec<HotkeyEvent> = if let Some(ref h) = self.hotkeys {
            let mut v = Vec::new();
            loop {
                match h.receiver().try_recv() {
                    Ok(ev) => v.push(ev),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        hk_disconnected = true;
                        break;
                    }
                }
            }
            v
        } else {
            Vec::new()
        };
        if hk_disconnected {
            self.hotkeys = None;
        }
        for ev in hk_events {
            if self.hotkeys_suspended {
                if !matches!(
                    ev,
                    HotkeyEvent::PushToTalkUp | HotkeyEvent::CommandModeUp | HotkeyEvent::Cancel
                ) {
                    self.suspended_hit = Some(ev);
                    changed = true;
                }
                continue;
            }
            changed = true;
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
        let mut tray_disconnected = false;
        let tray_cmds: Vec<govor_platform::TrayCommand> = if let Some(ref t) = self.tray {
            let mut v = Vec::new();
            loop {
                match t.receiver().try_recv() {
                    Ok(c) => v.push(c),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        tray_disconnected = true;
                        break;
                    }
                }
            }
            v
        } else {
            Vec::new()
        };
        if tray_disconnected {
            self.tray = None;
            changed = true;
        }
        for cmd in tray_cmds {
            changed = true;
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
        let mut ovl_disconnected = false;
        let ovl_actions: Vec<OverlayAction> = if let Some(ref o) = self.overlay {
            let mut v = Vec::new();
            loop {
                match o.action_receiver().try_recv() {
                    Ok(a) => v.push(a),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        ovl_disconnected = true;
                        break;
                    }
                }
            }
            v
        } else {
            Vec::new()
        };
        if ovl_disconnected {
            self.overlay = None;
        }
        for act in ovl_actions {
            changed = true;
            match act {
                OverlayAction::Stop => self.trigger_input(InputEvent::ToggleHandsFree),
                OverlayAction::Cancel => self.trigger_input(InputEvent::Cancel),
                OverlayAction::ToggleLanguage => self.cycle_language(),
                OverlayAction::CopyLast => {
                    let _ = govor_platform::set_clipboard_text(&self.last_dictation);
                }
                OverlayAction::Dismiss => {
                    self.undo_deadline = None;
                    self.discard_cancelled_recording();
                    self.trigger_input(InputEvent::DismissError);
                }
                OverlayAction::Undo => {
                    self.trigger_undo_cancel();
                }
                _ => {}
            }
        }

        // IPC commands from `govor-cli`
        if self.ipc_alive {
            let mut ipc_items = Vec::new();
            loop {
                match self.ipc_rx.try_recv() {
                    Ok(item) => ipc_items.push(item),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.ipc_alive = false;
                        break;
                    }
                }
            }
            for (cmd, reply_tx) in ipc_items {
                changed = true;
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
        }

        // Audio chunks
        let mut cap_disconnected = false;
        let audio_items: Vec<Result<govor_audio::AudioChunk, String>> =
            if let Some(ref c) = self.capture {
                let mut v = Vec::new();
                loop {
                    match c.receiver().try_recv() {
                        Ok(item) => v.push(item),
                        Err(TryRecvError::Empty) => break,
                        Err(TryRecvError::Disconnected) => {
                            cap_disconnected = true;
                            break;
                        }
                    }
                }
                v
            } else {
                Vec::new()
            };
        if cap_disconnected {
            self.capture = None;
        }
        for item in audio_items {
            changed = true;
            match item {
                Ok(chunk) => {
                    if let Some(ref mut w) = self.wav_writer {
                        let _ = w.append(&chunk.samples);
                    }
                    self.levels.push_back(chunk.rms);
                    if self.levels.len() > LEVEL_HISTORY {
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
            changed = true;
            self.trigger_input(InputEvent::TailComplete);
        }

        // Expire undo banner and delete cancelled WAV
        if let Some(deadline) = self.undo_deadline
            && Instant::now() >= deadline
        {
            self.undo_deadline = None;
            self.discard_cancelled_recording();
            changed = true;
            self.sync_overlay();
        }

        // ASR events
        let mut asr_events = Vec::new();
        if self.asr_alive {
            loop {
                match self.asr.receiver().try_recv() {
                    Ok(ev) => asr_events.push(ev),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        self.asr_alive = false;
                        break;
                    }
                }
            }
        }
        for ev in asr_events {
            changed = true;
            self.handle_asr_event(ev);
        }

        // Drain update check results
        while let Ok((msg, url)) = self.update_rx.try_recv() {
            self.update_status = msg;
            self.update_url = url;
            changed = true;
        }

        // Drain async AI results
        let ai_events: Vec<AiUiEvent> = self.ai_rx.try_iter().collect();
        for ev in ai_events {
            changed = true;
            self.handle_ai_event(ev);
        }

        changed
    }

    fn handle_ui_command(&mut self, cmd: UiCommand) {
        match cmd {
            UiCommand::TriggerInput(ev) => self.trigger_input(ev),
            UiCommand::UpdateConfig(cfg) => {
                let was_auto = self.config.auto_detect_language;
                self.config = *cfg;
                if self.config.auto_detect_language && !was_auto {
                    self.try_load_lid_from_cache();
                }
                self.save_config();
                self.sync_tray();
                self.sync_overlay();
            }
            UiCommand::RefreshManifest { force } => self.refresh_manifest_async(force),
            UiCommand::DownloadLanguage(lang) => self.download_language(lang),
            UiCommand::DownloadLid => self.download_lid_model(),
            UiCommand::StartMicTest => self.start_mic_test(),
            UiCommand::StopMicTest => self.stop_mic_test(),
            UiCommand::PasteText(text) => self.paste_text(&text),
            UiCommand::RetryHistory {
                id,
                audio_path,
                lang,
            } => self.retry_history_entry(&id, &audio_path, &lang),
            UiCommand::CheckUpdates => self.check_updates_now(),
            UiCommand::RefreshAiModels => self.refresh_ai_models(),
            UiCommand::RunTransform(instr) => self.run_transform_on_selection(instr, None),
            UiCommand::UndoCancel => self.trigger_undo_cancel(),
            UiCommand::ClearUndo => {
                self.undo_deadline = None;
                self.discard_cancelled_recording();
                self.sync_overlay();
            }
            UiCommand::ClearRecovered => self.recovered_count = 0,
            UiCommand::ClearLastDictation => self.last_dictation.clear(),
            UiCommand::DismissNotice => {
                self.last_error = None;
                self.warning_text = None;
                self.trigger_input(InputEvent::DismissError);
            }
            UiCommand::SuspendHotkeys(on) => {
                self.hotkeys_suspended = on;
                self.suspended_hit = None;
            }
            UiCommand::Shutdown => self.shutdown_requested = true,
        }
    }

    fn handle_asr_event(&mut self, ev: AsrEvent) {
        match ev {
            AsrEvent::PartialPreview { text, .. } => {
                self.live_preview_text = text;
            }
            AsrEvent::PreviewDisabledSlow { reason } => {
                info!(%reason, "live preview turned off");
                self.config.live_preview_enabled = false;
                self.save_config();
                self.warning_text = Some(self.tr("warning-preview-slow", &[]));
            }
            AsrEvent::LanguageSwitched { language, .. } => {
                info!(lang = %language, "tinylid switched active language");
                self.config.active_language = language;
                self.config_rev = self.config_rev.wrapping_add(1);
                self.sync_overlay();
            }
            AsrEvent::Completed(res) => {
                let (core_dict, snippets) = self.with_store(|s| {
                    let dict: Vec<CoreDictEntry> = s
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
                    let snips: Vec<SnippetDef> = s
                        .list_snippets()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|sn| SnippetDef {
                            trigger: sn.trigger,
                            body: sn.body,
                        })
                        .collect();
                    (dict, snips)
                });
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
                    self.with_store(|s| {
                        let _ = s.update_history_retry(
                            &res.id,
                            &pipeline.raw_text,
                            &pipeline.final_text,
                            "ok",
                        );
                    });
                    if !pipeline.final_text.trim().is_empty() {
                        self.last_dictation = pipeline.final_text;
                    }
                    self.status_banner.clear();
                    self.live_preview_text.clear();
                    return;
                }

                // Undo recovery path: process the cancelled recording normally (History + paste).
                let undo_meta = self.pending_undo_jobs.remove(&res.id);
                let (duration_ms, audio_path, app_id, window_id) = if let Some(rec) = undo_meta {
                    (
                        rec.duration_ms,
                        Some(rec.audio_path),
                        rec.app_id,
                        rec.window_id,
                    )
                } else {
                    (
                        self.active_started_at
                            .take()
                            .map(|t| t.elapsed().as_millis() as u64)
                            .unwrap_or(0),
                        self.active_audio_path.take(),
                        self.active_app_id.take(),
                        self.active_window_id.take(),
                    )
                };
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
                if in_command_mode {
                    if let Some(ref p) = audio_path
                        && !self.config.keep_audio_on_success
                    {
                        let _ = std::fs::remove_file(p);
                    }
                    self.live_preview_text.clear();
                    if !self.config.ai_enabled || self.config.ai_model.trim().is_empty() {
                        self.trigger_input(InputEvent::ErrorOccurred {
                            message: self.tr("error-command-needs-ai", &[]),
                        });
                        return;
                    }
                    if pre.raw_text.trim().is_empty() {
                        self.trigger_input(InputEvent::AsrCompleted { has_text: false });
                        return;
                    }
                    let meta = CommandJobMeta {
                        id: res.id,
                        instruction: pre.raw_text.clone(),
                        app_id,
                        window_id,
                        language: res.language,
                        duration_ms,
                    };
                    self.run_transform_on_selection(pre.raw_text, Some(meta));
                    return;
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
                    let style = self.config.style_for_app(app_id.as_deref());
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
                    let id = res.id;
                    let tx = self.ai_tx.clone();
                    self.status_banner = self.tr("status-ai-cleaning", &[]);
                    self.live_preview_text.clear();
                    let _ = thread::Builder::new()
                        .name("govor-ai-clean".to_string())
                        .spawn(move || {
                            let (text, fallback_note) = match govor_ai::LocalOpenAiEngine::new(cfg)
                            {
                                Ok(engine) => match tokio::runtime::Builder::new_current_thread()
                                    .enable_all()
                                    .build()
                                {
                                    Ok(rt) => match rt.block_on(govor_ai::TextEngine::cleanup(
                                        &engine,
                                        &fallback_text,
                                        &lang_clone,
                                        mode,
                                        style,
                                        &placeholders,
                                        &dict_terms,
                                    )) {
                                        Ok(cleaned) => (cleaned, None),
                                        Err(e) => (fallback_text, Some(e.to_string())),
                                    },
                                    Err(e) => (fallback_text, Some(e.to_string())),
                                },
                                Err(e) => (fallback_text, Some(e.to_string())),
                            };
                            let _ = tx.send(AiUiEvent::CleanupDone {
                                id,
                                pre: Box::new(pre),
                                text,
                                app_id,
                                window_id,
                                language: lang_clone,
                                duration_ms,
                                audio_path,
                                fallback_note,
                            });
                        });
                    return;
                }

                let cursor = self.resolve_cursor_context_for(window_id);
                let pipeline = finish_post_ai_pipeline(&pre, &pre.protected_text, cursor.as_ref());
                self.last_press_enter = pipeline.press_enter_after;
                self.last_target_window_id = window_id;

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
                    self.with_store(|s| {
                        let _ = s.insert_history(&HistoryEntry {
                            id: res.id,
                            created_at: Utc::now(),
                            app_id,
                            language: res.language,
                            duration_ms,
                            raw_text: pipeline.raw_text,
                            final_text: pipeline.final_text.clone(),
                            audio_path: saved_audio,
                            status: "ok".to_string(),
                        });
                    });
                    self.last_dictation = pipeline.final_text;
                    if matches!(self.state_machine.state(), AppState::Idle) {
                        // Undo completion arrives while Idle; inject directly.
                        let text = self.last_dictation.clone();
                        let win = self.last_target_window_id.take();
                        let _ = self.inject_and_record(&text, self.last_press_enter, win);
                        self.last_press_enter = false;
                        self.status_banner.clear();
                    } else {
                        self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                    }
                } else {
                    if let Some(ref p) = audio_path {
                        let _ = std::fs::remove_file(p);
                    }
                    self.trigger_input(InputEvent::AsrCompleted { has_text: false });
                }
                self.live_preview_text.clear();
            }
            AsrEvent::Error {
                id,
                message,
                corrupt_path,
            } => {
                if let Some(p) = corrupt_path {
                    self.model_manager.delete_model_file(&p);
                }
                // Fix #11: Persist a "failed" History entry immediately when audio exists.
                if let Some(audio_path) = self.active_audio_path.take() {
                    let size = std::fs::metadata(&audio_path).map(|m| m.len()).unwrap_or(0);
                    if size > 44 {
                        let entry_id = id
                            .or_else(|| self.active_job_id.take())
                            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                        let duration_ms = self
                            .active_started_at
                            .take()
                            .map(|t| t.elapsed().as_millis() as u64)
                            .unwrap_or(0);
                        let app_id = self.active_app_id.take();
                        let _ = self.active_window_id.take();
                        let lang = self.config.active_language.clone();
                        self.with_store(|s| {
                            let _ = s.insert_history(&HistoryEntry {
                                id: entry_id,
                                created_at: Utc::now(),
                                app_id,
                                language: lang,
                                duration_ms,
                                raw_text: String::new(),
                                final_text: String::new(),
                                audio_path: Some(audio_path.to_string_lossy().to_string()),
                                status: "failed".to_string(),
                            });
                        });
                    } else {
                        let _ = std::fs::remove_file(&audio_path);
                    }
                }
                warn!(%message, "speech recognition failed");
                let message = self.tr("error-recognition", &[("error", &message)]);
                self.trigger_input(InputEvent::ErrorOccurred { message });
            }
            AsrEvent::ModelsUnloadedIdle => {
                self.status_banner.clear();
            }
        }
    }

    fn handle_ai_event(&mut self, ev: AiUiEvent) {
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
                window_id,
                language,
                duration_ms,
                audio_path,
                fallback_note,
            } => {
                if let Some(note) = fallback_note {
                    warn!(%note, "AI cleanup fell back to Light result");
                    self.status_banner.clear();
                    self.warning_text = Some(self.tr("warning-ai-fallback", &[]));
                }
                let cursor = self.resolve_cursor_context_for(window_id);
                let pipeline = finish_post_ai_pipeline(&pre, &text, cursor.as_ref());
                self.last_press_enter = pipeline.press_enter_after;
                self.last_target_window_id = window_id;
                if !pipeline.final_text.trim().is_empty() {
                    let saved_audio = if self.config.keep_audio_on_success {
                        audio_path.as_ref().map(|p| p.to_string_lossy().to_string())
                    } else {
                        if let Some(ref p) = audio_path {
                            let _ = std::fs::remove_file(p);
                        }
                        None
                    };
                    self.with_store(|s| {
                        let _ = s.insert_history(&HistoryEntry {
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
                    });
                    self.last_dictation = pipeline.final_text;
                    self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                } else {
                    self.trigger_input(InputEvent::AsrCompleted { has_text: false });
                }
            }
            AiUiEvent::CommandDone { meta, text } => {
                self.status_banner.clear();
                match text {
                    Ok(output) => {
                        if let Some(m) = meta {
                            self.last_target_window_id = m.window_id;
                            self.with_store(|s| {
                                let _ = s.insert_history(&HistoryEntry {
                                    id: m.id,
                                    created_at: Utc::now(),
                                    app_id: m.app_id,
                                    language: m.language,
                                    duration_ms: m.duration_ms,
                                    raw_text: m.instruction,
                                    final_text: output.clone(),
                                    audio_path: None,
                                    status: "ok".to_string(),
                                });
                            });
                        }
                        self.last_dictation = output;
                        self.trigger_input(InputEvent::AsrCompleted { has_text: true });
                    }
                    Err(err) => {
                        self.trigger_input(InputEvent::ErrorOccurred {
                            message: self.tr("error-command", &[("error", &err)]),
                        });
                    }
                }
            }
        }
    }

    pub fn build_snapshot(&self) -> UiSnapshot {
        let resolved = self.model_manager.resolve_entries(&self.manifest);
        let vad_ready = resolved.get("silero-vad").is_some_and(|v| {
            matches!(
                self.model_manager.status_for(v),
                ModelStatus::Ready(_) | ModelStatus::UpdateAvailable { .. }
            )
        });
        let mut model_statuses = HashMap::new();
        let mut ready_languages = HashSet::new();
        for (code, entry) in &resolved {
            let st = match self.model_manager.status_for(entry) {
                ModelStatus::Ready(_) => UiModelStatus::Ready,
                ModelStatus::UpdateAvailable { .. } => UiModelStatus::UpdateAvailable,
                ModelStatus::Missing => UiModelStatus::Missing,
            };
            model_statuses.insert(code.clone(), st);
            if vad_ready && matches!(st, UiModelStatus::Ready | UiModelStatus::UpdateAvailable) {
                ready_languages.insert(code.clone());
            }
        }
        UiSnapshot {
            config: self.config.clone(),
            config_rev: self.config_rev,
            manifest: self.manifest.clone(),
            model_statuses,
            ready_languages,
            last_dictation: self.last_dictation.clone(),
            last_error: self.last_error.clone(),
            status_banner: self.status_banner.clone(),
            download_progress: self.download_progress.clone(),
            downloading_lang: self.downloading_lang.clone(),
            live_preview_text: self.live_preview_text.clone(),
            phase: match self.state_machine.state() {
                AppState::Idle | AppState::Error { .. } => UiPhase::Ready,
                AppState::Recording { .. } => UiPhase::Recording,
                _ => UiPhase::Processing,
            },
            elapsed_secs: match self.state_machine.state() {
                AppState::Recording { elapsed_ms, .. } => elapsed_ms / 1000,
                _ => 0,
            },
            levels: self.levels.iter().copied().collect(),
            suspended_hit: self.suspended_hit.clone(),
            undo_visible: self.undo_deadline.is_some(),
            warning_text: self.warning_text.clone(),
            recovered_count: self.recovered_count,
            is_testing_mic: self.mic_test_capture.is_some(),
            ai_models: self.ai_models.clone(),
            ai_status: self.ai_status.clone(),
            update_status: self.update_status.clone(),
            update_url: self.update_url.clone(),
        }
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
        match AudioCapture::start(self.config.microphone_id.clone()) {
            Ok(cap) => self.mic_test_capture = Some(cap),
            Err(e) => {
                self.last_error = Some(self.tr("error-microphone", &[("error", &e.to_string())]));
            }
        }
    }

    pub fn stop_mic_test(&mut self) {
        if let Some(cap) = self.mic_test_capture.take() {
            cap.stop();
            self.levels.clear();
        }
    }

    pub fn check_updates_now(&mut self) {
        self.update_url = None;
        if !self.config.check_updates {
            self.update_status = self.tr("update-disabled", &[]);
            return;
        }
        let tx = self.update_tx.clone();
        let ui_language = self.config.ui_language.clone();
        self.update_status = self.tr("update-checking", &[]);
        let spawned = thread::Builder::new()
            .name("govor-updater".to_string())
            .spawn(move || {
                let result = crate::updater::check_for_update_blocking(&crate::updater::endpoint());
                let tr = |key, args: &[(&str, &str)]| crate::i18n::tr(&ui_language, key, args);
                let _ = tx.send(match result {
                    Ok(Some(new)) => (
                        tr("update-available", &[("version", &new.version)]),
                        Some(new.url),
                    ),
                    Ok(None) => (tr("update-none", &[]), None),
                    Err(e) => {
                        tracing::warn!(%e, "update check failed");
                        (tr("update-failed", &[]), None)
                    }
                });
            });
        if let Err(e) = spawned {
            tracing::warn!(%e, "could not start the update check");
            self.update_status = self.tr("update-failed", &[]);
        }
    }

    pub fn refresh_ai_models(&mut self) {
        let cfg = govor_ai::AiConfig {
            endpoint: self.config.ai_endpoint.clone(),
            model: self.config.ai_model.clone(),
            allow_remote: self.config.allow_remote_ai,
        };
        let tx = self.ai_tx.clone();
        self.ai_status = "ai-checking".to_string();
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
                        let status = "ai-connected".to_string();
                        let _ = tx.send(AiUiEvent::Models { models, status });
                    }
                    Err(_) => {
                        let _ = tx.send(AiUiEvent::Models {
                            models: Vec::new(),
                            status: "ai-offline".to_string(),
                        });
                    }
                }
            });
    }

    pub fn run_transform_on_selection(
        &mut self,
        instruction: String,
        meta: Option<CommandJobMeta>,
    ) {
        let selected = govor_platform::read_selection_text();
        let cfg = govor_ai::AiConfig {
            endpoint: self.config.ai_endpoint.clone(),
            model: self.config.ai_model.clone(),
            allow_remote: self.config.allow_remote_ai,
        };
        let tx = self.ai_tx.clone();
        self.status_banner = self.tr("status-transform", &[]);
        let _ = thread::Builder::new()
            .name("govor-ai-cmd".to_string())
            .spawn(move || {
                let engine = match govor_ai::LocalOpenAiEngine::new(cfg) {
                    Ok(e) => e,
                    Err(e) => {
                        let _ = tx.send(AiUiEvent::CommandDone {
                            meta,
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
                let _ = tx.send(AiUiEvent::CommandDone { meta, text: res });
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
                        let _ = tx.send(DownloadUiEvent::LanguageReady);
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
        self.status_banner.clear();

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
                        let _ = tx.send(DownloadUiEvent::LanguageReady);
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

    pub fn save_config(&mut self) {
        self.config_rev = self.config_rev.wrapping_add(1);
        self.with_store(|s| {
            let _ = s.save_config(&self.config);
        });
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
        self.status_banner.clear();
        self.sync_tray();
        self.sync_overlay();
    }

    pub fn paste_last(&mut self) {
        if self.last_dictation.is_empty() {
            return;
        }
        let text = self.last_dictation.clone();
        self.paste_text(&text);
    }

    fn paste_text(&mut self, text: &str) {
        let app_id = govor_platform::active_app();
        let target_win = (app_id.available && app_id.window_id != 0).then_some(app_id.window_id);
        match self.inject_and_record(text, false, target_win) {
            Ok(report) if !report.clipboard_requested && !report.fallback_typed => {
                self.last_error = Some(self.tr("error-paste", &[]));
            }
            Ok(_) => {}
            Err(e) => {
                warn!(%e, "pasting the last dictation failed");
                self.last_error = Some(self.tr("error-paste", &[]));
            }
        }
    }

    /// Re-runs offline transcription on a saved/recovered WAV file for a History entry.
    pub fn retry_history_entry(&mut self, entry_id: &str, audio_path: &str, lang: &str) {
        let Ok((asr_path, vad_path, para_path)) =
            self.model_manager.resolve_local_paths(&self.manifest, lang)
        else {
            self.last_error = Some(self.missing_model_message(lang));
            return;
        };
        let samples = match govor_audio::read_wav_16k_mono(std::path::Path::new(audio_path)) {
            Ok(s) => s,
            Err(e) => {
                self.last_error =
                    Some(self.tr("error-read-recording", &[("error", &e.to_string())]));
                return;
            }
        };
        let context_phrases: Vec<String> = self.with_store(|s| {
            s.list_dictionary()
                .unwrap_or_default()
                .into_iter()
                .take(64)
                .map(|d| d.write_as)
                .collect()
        });
        self.pending_retry_ids.insert(entry_id.to_string());
        self.status_banner = self.tr("status-transcribing", &[]);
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
                    let msg = self.missing_model_message(&lang);
                    let _ = self.state_machine.handle(InputEvent::ErrorOccurred {
                        message: msg.clone(),
                    });
                    self.last_error = Some(msg);
                    self.status_banner.clear();
                    return;
                };

                let job_id = uuid::Uuid::new_v4().to_string();
                let wav_path =
                    self.with_store(|s| s.recordings_dir().join(format!("{job_id}.wav")));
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
                self.active_window_id = (active_app.available && active_app.window_id != 0)
                    .then_some(active_app.window_id);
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

                let core_dict: Vec<CoreDictEntry> = self.with_store(|s| {
                    s.list_dictionary()
                        .unwrap_or_default()
                        .into_iter()
                        .map(|d| CoreDictEntry {
                            write_as: d.write_as,
                            heard_as: d.heard_as,
                            language: d.language,
                            uses: d.uses,
                        })
                        .collect()
                });
                let dict_phrases = top_context_phrases(&core_dict, 64);

                let mut lang_paths = HashMap::new();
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
                self.status_banner.clear();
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
                self.status_banner = self.tr("status-transcribing", &[]);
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
                self.status_banner = self.tr("status-transcribing", &[]);
            }
            Effect::AbortActiveWork { offer_undo } => {
                self.asr.send(AsrCommand::Cancel);
                let job_id = self
                    .active_job_id
                    .take()
                    .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
                let audio_path = self.active_audio_path.take();
                let app_id = self.active_app_id.take();
                let window_id = self.active_window_id.take();
                let duration_ms = self
                    .active_started_at
                    .take()
                    .map(|t| t.elapsed().as_millis() as u64)
                    .unwrap_or(0);
                self.live_preview_text.clear();

                let has_audio = audio_path
                    .as_ref()
                    .is_some_and(|p| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) > 44);
                if offer_undo
                    && has_audio
                    && let Some(path) = audio_path
                {
                    self.discard_cancelled_recording();
                    self.cancelled_recording = Some(CancelledRecording {
                        id: job_id,
                        audio_path: path,
                        lang: self.config.active_language.clone(),
                        app_id,
                        window_id,
                        duration_ms,
                    });
                    self.undo_deadline = Some(Instant::now() + Duration::from_secs(4));
                    self.status_banner.clear();
                } else {
                    if let Some(p) = audio_path {
                        let _ = std::fs::remove_file(&p);
                    }
                    self.undo_deadline = None;
                    self.status_banner.clear();
                }
            }
            Effect::BeginInject => {
                let text = self.last_dictation.clone();
                let target_win = self.last_target_window_id.take();
                match self.inject_and_record(&text, self.last_press_enter, target_win) {
                    Ok(report) if report.clipboard_requested || report.fallback_typed => {
                        self.status_banner.clear();
                        self.last_press_enter = false;
                        let _ = self.state_machine.handle(InputEvent::InjectCompleted);
                    }
                    Ok(_) => {
                        let msg = self.tr("error-paste", &[]);
                        self.last_error = Some(msg.clone());
                        self.last_press_enter = false;
                        let _ = self
                            .state_machine
                            .handle(InputEvent::ErrorOccurred { message: msg });
                    }
                    Err(e) => {
                        warn!(%e, "text injection failed; saved in history with copy fallback");
                        let msg = self.tr("error-paste", &[]);
                        self.last_error = Some(msg.clone());
                        let _ = govor_platform::set_clipboard_text(&text);
                        self.last_press_enter = false;
                        let _ = self
                            .state_machine
                            .handle(InputEvent::ErrorOccurred { message: msg });
                    }
                }
            }
            Effect::WarnApproachingLimit => {
                self.warning_text = Some(self.tr("warning-limit", &[]));
            }
            Effect::ShowError { message } => {
                self.last_error = Some(message.clone());
                self.status_banner.clear();
            }
            Effect::ReturnIdle => {
                if self.undo_deadline.is_none() {
                    self.status_banner.clear();
                }
            }
        }
    }

    pub fn shutdown(&mut self) {
        self.stop_mic_test();
        self.discard_cancelled_recording();
        if let Some(cap) = self.capture.take() {
            cap.stop();
        }
        if let Some(w) = self.wav_writer.take() {
            let _ = w.finish();
        }
        if let Some(ovl) = self.overlay.take() {
            ovl.shutdown();
        }
        self.asr.send(AsrCommand::Shutdown);
    }

    fn sync_tray(&self) {
        #[cfg(any(target_os = "linux", target_os = "windows"))]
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
        let dark = match self.config.theme {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => govor_platform::system_prefers_dark(),
        };
        let theme = if dark {
            OverlayTheme::Dark
        } else {
            OverlayTheme::Light
        };
        let view = match self.state_machine.state() {
            AppState::Idle => {
                if self.undo_deadline.is_some() {
                    OverlayView::UndoNotice {
                        message: self.tr("pill-cancelled", &[]),
                        undo_label: self.tr("action-undo", &[]),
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
                mode,
                elapsed_ms,
                warned_limit,
                ..
            } => OverlayView::Recording {
                language: self.config.active_language.clone(),
                levels: self.levels.iter().copied().collect(),
                hands_free: *mode == RecordingMode::HandsFree,
                elapsed_secs: elapsed_ms / 1000,
                time_left: warned_limit.then(|| {
                    let left = (govor_core::MAX_RECORDING_MS.saturating_sub(*elapsed_ms)) / 1000;
                    let time = format!("{}:{:02}", left / 60, left % 60);
                    self.tr("pill-time-left", &[("time", &time)])
                }),
                preview: (!self.live_preview_text.is_empty())
                    .then(|| self.live_preview_text.clone()),
            },
            AppState::Finalizing { .. }
            | AppState::Processing { .. }
            | AppState::Injecting { .. } => OverlayView::Processing {
                label: self.tr("pill-processing", &[]),
            },
            AppState::Error { message } => OverlayView::Error {
                // The pill has room for the first sentence only; the window shows the rest.
                message: message
                    .split_once(". ")
                    .map_or(message.as_str(), |(first, _)| first)
                    .trim_end_matches('.')
                    .to_string(),
                copy_label: (!self.last_dictation.is_empty()).then(|| self.tr("action-copy", &[])),
            },
        };
        overlay.update(view, theme);
    }
}

impl Drop for Orchestrator {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipc_responds_immediately_without_eframe_ui_loop() {
        let tmp = std::env::temp_dir().join(format!("govor-orch-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(Mutex::new(Store::open_in_dir(tmp.clone()).unwrap()));
        let config = AppConfig::default();
        let (ipc_tx, ipc_rx) = unbounded();

        let mut handle = spawn_orchestrator(store, config, ipc_rx, 0).unwrap();

        let (rep_tx, rep_rx) = unbounded();
        let start = Instant::now();
        ipc_tx.send((IpcCommand::Status, rep_tx)).unwrap();
        let resp = rep_rx.recv_timeout(Duration::from_millis(500)).unwrap();
        assert!(resp.ok);
        assert_eq!(resp.message, "ok");
        assert!(start.elapsed() < Duration::from_millis(200));

        // Toggle with no model downloaded transitions cleanly to Error/reply without hanging UI.
        let (rep_tx2, rep_rx2) = unbounded();
        ipc_tx.send((IpcCommand::Toggle, rep_tx2)).unwrap();
        let resp2 = rep_rx2.recv_timeout(Duration::from_millis(500)).unwrap();
        assert!(resp2.ok);
        assert_eq!(resp2.message, "toggled");

        handle.shutdown();
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn round2_cancel_undo_command_mode_and_failed_history_work() {
        let tmp = std::env::temp_dir().join(format!("govor-orch-r2-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&tmp).unwrap();
        let store = Arc::new(Mutex::new(Store::open_in_dir(tmp.clone()).unwrap()));
        let config = AppConfig {
            auto_detect_language: true,
            ai_enabled: false,
            ui_language: "en".into(),
            ..Default::default()
        };
        let (_ipc_tx, ipc_rx) = unbounded();

        let mut orch = Orchestrator::new(Arc::clone(&store), config, ipc_rx).unwrap();
        // #8: auto-detect enabled without cached manifest entry sets warning text.
        if orch
            .model_manager
            .resolve_lid_local_paths(&orch.manifest)
            .is_err()
        {
            assert!(
                orch.warning_text
                    .as_deref()
                    .is_some_and(|w| w.contains("Language detection"))
            );
        }

        // #7: discarding a cancelled recording deletes its WAV; empty WAV is deleted immediately.
        let rec_path = store.lock().unwrap().recordings_dir().join("cancel.wav");
        std::fs::write(&rec_path, vec![1u8; 2048]).unwrap();
        orch.active_audio_path = Some(rec_path.clone());
        orch.apply_effect(Effect::AbortActiveWork { offer_undo: true });
        assert!(rec_path.exists());
        orch.discard_cancelled_recording();
        assert!(!rec_path.exists());

        // #10: Command Mode with AI disabled reports error and injects nothing.
        let _ = orch.state_machine.handle(InputEvent::HotkeyPressed {
            mode: RecordingMode::Command,
        });
        let _ = orch.state_machine.handle(InputEvent::AudioChunkReceived {
            duration_ms: 500,
            is_speech: true,
        });
        let _ = orch.state_machine.handle(InputEvent::HotkeyReleased {
            mode: RecordingMode::Command,
        });
        let _ = orch.state_machine.handle(InputEvent::TailComplete);
        orch.handle_asr_event(AsrEvent::Completed(govor_asr::AsrResult {
            id: "cmd-1".into(),
            language: "en".into(),
            language_confident: true,
            words: vec![govor_core::pipeline::Word {
                text: "summarize".into(),
                start: 0.0,
                end: 0.4,
                join: false,
                pause_before_secs: None,
                pause_after_secs: None,
            }],
            release_to_asr_ms: 10,
        }));
        assert_eq!(
            orch.last_error.as_deref(),
            Some("Voice commands need local AI. Turn it on in Settings.")
        );

        // #11: Failed ASR immediately persists a "failed" History entry with audio_path.
        let fail_wav = store.lock().unwrap().recordings_dir().join("fail.wav");
        std::fs::write(&fail_wav, vec![2u8; 2048]).unwrap();
        orch.active_audio_path = Some(fail_wav);
        orch.active_job_id = Some("fail-1".into());
        orch.handle_asr_event(AsrEvent::Error {
            id: Some("fail-1".into()),
            message: "simulated decode error".into(),
            corrupt_path: None,
        });
        let hist = store.lock().unwrap().list_history("", 10).unwrap();
        assert!(
            hist.iter()
                .any(|h| h.id == "fail-1" && h.status == "failed")
        );

        orch.shutdown();
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
