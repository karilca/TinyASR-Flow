//! Platform abstractions for hotkeys, injection, active app detection,
//! non-focus floating overlay, tray icon, autostart, and diagnostics.
//!
//! `unsafe` code is permitted ONLY inside this crate, with every block
//! preceded by a `// SAFETY:` comment.

pub mod overlay_renderer;

#[cfg(target_os = "linux")]
pub mod linux;
#[cfg(target_os = "windows")]
pub mod windows;

use crossbeam_channel::Receiver;
use govor_core::config::ShortcutBinding;
use serde::{Deserialize, Serialize};
use thiserror::Error;

pub use overlay_renderer::{OverlayAction, OverlayTheme, OverlayView, PillRenderer};

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("platform feature unavailable: {0}")]
    Unavailable(String),
    #[error("injection blocked (target window may be elevated): {0}")]
    ElevatedTarget(String),
    #[error("platform error: {0}")]
    Other(String),
}

/// Active foreground application metadata.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveAppInfo {
    pub app_id: String,
    pub window_title: String,
    pub window_id: u64,
    pub is_terminal: bool,
    pub available: bool,
}

/// Metadata returned after attempting to inject dictated text into the active window.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InjectReport {
    pub clipboard_requested: bool,
    pub target_window: u64,
    pub fallback_typed: bool,
}

/// Events emitted by the global hotkey listener.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HotkeyEvent {
    PushToTalkDown,
    PushToTalkUp,
    HandsFreeToggle,
    CommandModeDown,
    CommandModeUp,
    PasteLast,
    SwitchLanguage,
    Cancel,
}

/// Commands emitted from the system tray icon menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    ToggleDictation,
    SwitchLanguage(String),
    Quit,
}

/// Structured platform diagnostics report powering `govor-cli doctor`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlatformDiagnostics {
    pub os: String,
    pub arch: String,
    pub desktop: String,
    pub display_server: String,
    pub portals: Vec<String>,
    pub hotkey_method: String,
    pub paste_method: String,
    pub clipboard_method: String,
    pub overlay_method: String,
    pub active_app_supported: bool,
    pub notes: Vec<String>,
}

/// Known terminal emulator window class substrings requiring `Ctrl+Shift+V`.
pub const TERMINAL_CLASSES: &[&str] = &[
    "konsole",
    "kitty",
    "alacritty",
    "gnome-terminal",
    "gnome-terminal-server",
    "xterm",
    "urxvt",
    "wezterm",
    "foot",
    "terminator",
    "tilix",
    "powershell",
    "windowsterminal",
    "cmd.exe",
];

pub fn is_terminal_class(wm_class: &str) -> bool {
    let lower = wm_class.to_ascii_lowercase();
    TERMINAL_CLASSES.iter().any(|t| lower.contains(t))
}

/// Trait implemented by OS hotkey backends.
pub trait HotkeyListener: Send {
    fn receiver(&self) -> &Receiver<HotkeyEvent>;
    fn update_bindings(
        &self,
        ptt: ShortcutBinding,
        hands_free: Option<ShortcutBinding>,
        double_tap_hands_free: bool,
        command_mode: ShortcutBinding,
        paste_last: ShortcutBinding,
        switch_language: Option<ShortcutBinding>,
    );
}

/// Detects OS, display server, portals, and active backend methods.
pub fn detect_diagnostics() -> PlatformDiagnostics {
    #[cfg(target_os = "linux")]
    {
        linux::detect_diagnostics()
    }
    #[cfg(target_os = "windows")]
    {
        windows::detect_diagnostics()
    }
}

/// Copies text to the OS clipboard (used by Copy fallback buttons and History).
pub fn set_clipboard_text(text: &str) -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        linux::x11_inject::set_clipboard_text(text)
    }
    #[cfg(target_os = "windows")]
    {
        windows::inject::set_clipboard_text(text)
    }
}

/// Reads currently selected text (best-effort; never reads password fields).
pub fn read_selection_text() -> Option<String> {
    #[cfg(target_os = "linux")]
    {
        linux::x11_inject::read_primary_selection()
    }
    #[cfg(target_os = "windows")]
    {
        windows::inject::read_selection_text()
    }
}

/// Reads text immediately around the cursor (AT-SPI on Linux, UI Automation on Windows).
/// Never reads password fields.
pub fn read_cursor_context() -> Option<govor_core::pipeline::CursorContext> {
    #[cfg(target_os = "linux")]
    {
        linux::cursor::read_cursor_context()
    }
    #[cfg(target_os = "windows")]
    {
        None
    }
}

/// Queries the currently focused application metadata.
pub fn active_app() -> ActiveAppInfo {
    #[cfg(target_os = "linux")]
    {
        linux::active_app_info()
    }
    #[cfg(target_os = "windows")]
    {
        windows::active_app_info()
    }
}

/// Injects text at the cursor in the active application, optionally pressing Enter afterward.
pub fn inject_text(text: &str, press_enter: bool) -> Result<InjectReport, PlatformError> {
    #[cfg(target_os = "linux")]
    {
        linux::inject_text(text, press_enter)
    }
    #[cfg(target_os = "windows")]
    {
        windows::inject::inject_text(text, press_enter)
    }
}

/// Enables or disables starting Govor automatically at user login.
pub fn set_autostart(enabled: bool) -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        linux::autostart::set_autostart(enabled)
    }
    #[cfg(target_os = "windows")]
    {
        windows::autostart::set_autostart(enabled)
    }
}

/// Returns whether autostart is currently enabled.
pub fn is_autostart_enabled() -> bool {
    #[cfg(target_os = "linux")]
    {
        linux::autostart::is_autostart_enabled()
    }
    #[cfg(target_os = "windows")]
    {
        windows::autostart::is_autostart_enabled()
    }
}

/// Detects whether the OS prefers dark mode (best-effort).
pub fn system_prefers_dark() -> bool {
    #[cfg(target_os = "linux")]
    {
        if let Ok(theme) = std::env::var("GTK_THEME") {
            return theme.to_ascii_lowercase().contains("dark");
        }
        true
    }
    #[cfg(target_os = "windows")]
    {
        true
    }
}
