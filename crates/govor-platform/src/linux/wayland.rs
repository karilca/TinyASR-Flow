//! Wayland XDG Desktop Portal integration (`GlobalShortcuts`, `RemoteDesktop` with
//! restore-token persistence, and `Clipboard` portal) plus `wl-copy`/`wl-paste`/XWayland fallbacks.
//!
//! Note: On this KDE Plasma 5.27 X11 development machine, Wayland paths are
//! compiled cleanly and unit-tested, not exercised interactively on a Wayland compositor.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::Duration;

use ashpd::desktop::PersistMode;
use ashpd::desktop::clipboard::{Clipboard, RequestClipboardOptions, SetSelectionOptions};
use ashpd::desktop::global_shortcuts::{GlobalShortcuts, NewShortcut};
use ashpd::desktop::remote_desktop::{
    DeviceType, KeyState, NotifyKeyboardKeysymOptions, RemoteDesktop, SelectDevicesOptions,
    StartOptions,
};
use crossbeam_channel::{Receiver, Sender, unbounded};
use directories::ProjectDirs;
use futures_util::StreamExt;
use govor_core::APP_NAME;
use govor_core::config::ShortcutBinding;
use tracing::{info, warn};

use crate::{HotkeyEvent, HotkeyListener, InjectReport, PlatformError};

const SHORTCUT_PTT: &str = "push-to-talk";
const SHORTCUT_HANDS_FREE: &str = "hands-free";
const SHORTCUT_COMMAND: &str = "command-mode";
const SHORTCUT_PASTE_LAST: &str = "paste-last";
const SHORTCUT_SWITCH_LANG: &str = "switch-language";

// Standard XKB keysyms used by RemoteDesktop::notify_keyboard_keysym.
const KEYSYM_CONTROL_L: i32 = 0xffe3;
const KEYSYM_SHIFT_L: i32 = 0xffe1;
const KEYSYM_V: i32 = 0x0076;
const KEYSYM_RETURN: i32 = 0xff0d;

/// Maps a portal shortcut ID + press/release state into a [`HotkeyEvent`].
pub(crate) fn shortcut_id_to_event(id: &str, pressed: bool) -> Option<HotkeyEvent> {
    match (id, pressed) {
        (SHORTCUT_PTT, true) => Some(HotkeyEvent::PushToTalkDown),
        (SHORTCUT_PTT, false) => Some(HotkeyEvent::PushToTalkUp),
        (SHORTCUT_HANDS_FREE, true) => Some(HotkeyEvent::HandsFreeToggle),
        (SHORTCUT_COMMAND, true) => Some(HotkeyEvent::CommandModeDown),
        (SHORTCUT_COMMAND, false) => Some(HotkeyEvent::CommandModeUp),
        (SHORTCUT_PASTE_LAST, true) => Some(HotkeyEvent::PasteLast),
        (SHORTCUT_SWITCH_LANG, true) => Some(HotkeyEvent::SwitchLanguage),
        _ => None,
    }
}

/// Builds the ordered `(keysym, pressed)` sequence for `Ctrl+V` / `Ctrl+Shift+V` (+ optional `Return`).
pub(crate) fn paste_keysym_sequence(is_terminal: bool, press_enter: bool) -> Vec<(i32, bool)> {
    let mut seq = Vec::with_capacity(8);
    seq.push((KEYSYM_CONTROL_L, true));
    if is_terminal {
        seq.push((KEYSYM_SHIFT_L, true));
    }
    seq.push((KEYSYM_V, true));
    seq.push((KEYSYM_V, false));
    if is_terminal {
        seq.push((KEYSYM_SHIFT_L, false));
    }
    seq.push((KEYSYM_CONTROL_L, false));
    if press_enter {
        seq.push((KEYSYM_RETURN, true));
        seq.push((KEYSYM_RETURN, false));
    }
    seq
}

fn token_file_path() -> Option<PathBuf> {
    let dirs = ProjectDirs::from("dev", "govor", "Govor")?;
    Some(dirs.data_local_dir().join("wayland-rd-token.txt"))
}

pub(crate) fn load_restore_token(path: &Path) -> Option<String> {
    let raw = fs::read_to_string(path).ok()?;
    let tok = raw.trim();
    (!tok.is_empty()).then(|| tok.to_string())
}

pub(crate) fn save_restore_token(path: &Path, token: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, token.trim())
}

/// Portal-backed Wayland hotkey listener (`org.freedesktop.portal.GlobalShortcuts`).
/// Keyboard-only: mouse buttons are not supported by the portal specification.
pub struct WaylandHotkeyListener {
    rx: Receiver<HotkeyEvent>,
    activity_seq: AtomicU64,
    suppress_activity: AtomicBool,
}

impl WaylandHotkeyListener {
    pub fn start() -> Result<Self, PlatformError> {
        let portals = crate::linux::probe_portals();
        if !portals.iter().any(|p| p == "GlobalShortcuts") {
            return Err(PlatformError::Unavailable(
                "GlobalShortcuts portal not available".to_string(),
            ));
        }

        let (tx, rx) = unbounded();
        let (ready_tx, ready_rx) = unbounded();

        thread::Builder::new()
            .name("govor-wayland-gs".to_string())
            .spawn(move || {
                let Ok(rt) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    let _ = ready_tx.send(Err("failed to create tokio runtime".to_string()));
                    return;
                };
                rt.block_on(async move {
                    let proxy = match GlobalShortcuts::new().await {
                        Ok(p) => p,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    let session = match proxy.create_session(Default::default()).await {
                        Ok(s) => s,
                        Err(e) => {
                            let _ = ready_tx.send(Err(e.to_string()));
                            return;
                        }
                    };
                    let shortcuts = [
                        NewShortcut::new(SHORTCUT_PTT, format!("{APP_NAME}: Push-to-talk")),
                        NewShortcut::new(
                            SHORTCUT_HANDS_FREE,
                            format!("{APP_NAME}: Toggle hands-free dictation"),
                        ),
                        NewShortcut::new(SHORTCUT_COMMAND, format!("{APP_NAME}: Command Mode")),
                        NewShortcut::new(
                            SHORTCUT_PASTE_LAST,
                            format!("{APP_NAME}: Paste last dictation"),
                        ),
                        NewShortcut::new(
                            SHORTCUT_SWITCH_LANG,
                            format!("{APP_NAME}: Switch language"),
                        ),
                    ];
                    if let Err(e) = proxy
                        .bind_shortcuts(&session, &shortcuts, None, Default::default())
                        .await
                    {
                        let _ = ready_tx.send(Err(e.to_string()));
                        return;
                    }
                    let _ = ready_tx.send(Ok(()));
                    info!("GlobalShortcuts portal session bound for {APP_NAME}");

                    let Ok(mut activated) = proxy.receive_activated().await else {
                        warn!("could not subscribe to GlobalShortcuts Activated");
                        return;
                    };
                    let Ok(mut deactivated) = proxy.receive_deactivated().await else {
                        warn!("could not subscribe to GlobalShortcuts Deactivated");
                        return;
                    };

                    loop {
                        tokio::select! {
                            Some(ev) = activated.next() => {
                                if let Some(he) = shortcut_id_to_event(ev.shortcut_id(), true) {
                                    let _ = tx.send(he);
                                }
                            }
                            Some(ev) = deactivated.next() => {
                                if let Some(he) = shortcut_id_to_event(ev.shortcut_id(), false) {
                                    let _ = tx.send(he);
                                }
                            }
                            else => break,
                        }
                    }
                });
            })
            .map_err(|e| PlatformError::Other(e.to_string()))?;

        match ready_rx.recv_timeout(Duration::from_secs(5)) {
            Ok(Ok(())) => Ok(Self {
                rx,
                activity_seq: AtomicU64::new(0),
                suppress_activity: AtomicBool::new(false),
            }),
            Ok(Err(e)) => Err(PlatformError::Unavailable(e)),
            Err(_) => Err(PlatformError::Unavailable(
                "GlobalShortcuts portal bind timed out".to_string(),
            )),
        }
    }

    pub fn activity_seq(&self) -> u64 {
        self.activity_seq.load(Ordering::Relaxed)
    }

    pub fn set_suppress_activity(&self, suppress: bool) {
        self.suppress_activity.store(suppress, Ordering::Relaxed);
    }
}

impl HotkeyListener for WaylandHotkeyListener {
    fn receiver(&self) -> &Receiver<HotkeyEvent> {
        &self.rx
    }

    fn update_bindings(
        &self,
        _ptt: ShortcutBinding,
        _hands_free: Option<ShortcutBinding>,
        _double_tap_hands_free: bool,
        _command_mode: ShortcutBinding,
        _paste_last: ShortcutBinding,
        _switch_language: Option<ShortcutBinding>,
    ) {
        // Portal shortcuts are owned by the compositor Settings UI once bound.
    }
}

enum RdCmd {
    Inject {
        text: String,
        is_terminal: bool,
        press_enter: bool,
        reply: Sender<Result<InjectReport, PlatformError>>,
    },
}

fn portal_injector_tx() -> Option<&'static Sender<RdCmd>> {
    static INJ: OnceLock<Sender<RdCmd>> = OnceLock::new();
    if let Some(tx) = INJ.get() {
        return Some(tx);
    }
    let (tx, rx) = unbounded::<RdCmd>();
    thread::Builder::new()
        .name("govor-wayland-rd".to_string())
        .spawn(move || portal_injector_loop(rx))
        .ok()?;
    let _ = INJ.set(tx);
    INJ.get()
}

fn portal_injector_loop(rx: Receiver<RdCmd>) {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        while let Ok(RdCmd::Inject { reply, .. }) = rx.recv() {
            let _ = reply.send(Err(PlatformError::Unavailable("tokio init failed".into())));
        }
        return;
    };

    rt.block_on(async move {
        let mut rd_state: Option<(
            RemoteDesktop,
            ashpd::desktop::Session<RemoteDesktop>,
            Option<Clipboard>,
        )> = None;

        while let Ok(RdCmd::Inject {
            text,
            is_terminal,
            press_enter,
            reply,
        }) = rx.recv()
        {
            if !remote_desktop_available() {
                let _ = wayland_set_clipboard_text(&text);
                let _ = reply.send(Ok(InjectReport {
                    clipboard_requested: false,
                    target_window: 0,
                    fallback_typed: false,
                }));
                continue;
            }

            if rd_state.is_none() {
                match open_remote_desktop_session().await {
                    Ok(s) => rd_state = Some(s),
                    Err(e) => {
                        warn!(%e, "RemoteDesktop portal session unavailable; copied to clipboard");
                        let _ = wayland_set_clipboard_text(&text);
                        let _ = reply.send(Ok(InjectReport {
                            clipboard_requested: false,
                            target_window: 0,
                            fallback_typed: false,
                        }));
                        continue;
                    }
                }
            }

            let Some((ref rd, ref session, ref cb_opt)) = rd_state else {
                continue;
            };

            let mut used_portal_cb = false;
            if let Some(cb) = cb_opt
                && cb
                    .set_selection(
                        session,
                        SetSelectionOptions::default()
                            .set_mime_types(&["text/plain;charset=utf-8", "text/plain"]),
                    )
                    .await
                    .is_ok()
            {
                used_portal_cb = true;
            }
            if !used_portal_cb {
                let _ = wayland_set_clipboard_text(&text);
            }

            let seq = paste_keysym_sequence(is_terminal, press_enter);
            let mut failed = false;
            for (keysym, pressed) in seq {
                let state = if pressed {
                    KeyState::Pressed
                } else {
                    KeyState::Released
                };
                if let Err(e) = rd
                    .notify_keyboard_keysym(
                        session,
                        keysym,
                        state,
                        NotifyKeyboardKeysymOptions::default(),
                    )
                    .await
                {
                    warn!(%e, "RemoteDesktop notify_keyboard_keysym failed; resetting session");
                    failed = true;
                    break;
                }
            }

            if used_portal_cb
                && let Some(cb) = cb_opt
                && !failed
                && let Ok(transfers) = cb.receive_selection_transfer::<RemoteDesktop>().await
            {
                tokio::pin!(transfers);
                let payload = text.into_bytes();
                let timeout = tokio::time::sleep(Duration::from_millis(400));
                tokio::pin!(timeout);
                tokio::select! {
                    Some((sess, _mime, serial)) = transfers.next() => {
                        if let Ok(fd) = cb.selection_write(&sess, serial).await {
                            let mut file = fs::File::from(std::os::fd::OwnedFd::from(fd));
                            let ok = file.write_all(&payload).is_ok();
                            drop(file);
                            let _ = cb.selection_write_done(&sess, serial, ok).await;
                            let _ = reply.send(Ok(InjectReport {
                                clipboard_requested: ok,
                                target_window: 0,
                                fallback_typed: false,
                            }));
                            continue;
                        }
                    }
                    () = &mut timeout => {}
                }
            }

            if failed {
                rd_state = None;
                let _ = reply.send(Ok(InjectReport {
                    clipboard_requested: false,
                    target_window: 0,
                    fallback_typed: false,
                }));
            } else {
                info!(
                    is_terminal,
                    used_portal_cb, "Wayland portal paste keysyms dispatched"
                );
                let _ = reply.send(Ok(InjectReport {
                    clipboard_requested: !used_portal_cb,
                    target_window: 0,
                    fallback_typed: false,
                }));
            }
        }
    });
}

async fn open_remote_desktop_session() -> Result<
    (
        RemoteDesktop,
        ashpd::desktop::Session<RemoteDesktop>,
        Option<Clipboard>,
    ),
    String,
> {
    let rd = RemoteDesktop::new().await.map_err(|e| e.to_string())?;
    let session = rd
        .create_session(Default::default())
        .await
        .map_err(|e| e.to_string())?;

    let token_path = token_file_path();
    let saved_token = token_path.as_deref().and_then(load_restore_token);
    let opts = SelectDevicesOptions::default()
        .set_devices(DeviceType::KEYBOARD)
        .set_persist_mode(PersistMode::ExplicitlyRevoked)
        .set_restore_token(saved_token.as_deref());
    rd.select_devices(&session, opts)
        .await
        .map_err(|e| e.to_string())?;

    let has_cb_portal = crate::linux::probe_portals()
        .iter()
        .any(|p| p == "Clipboard");
    let cb = if has_cb_portal {
        match Clipboard::new().await {
            Ok(c)
                if c.request(&session, RequestClipboardOptions::default())
                    .await
                    .is_ok() =>
            {
                Some(c)
            }
            _ => None,
        }
    } else {
        None
    };

    let req = rd
        .start(&session, None, StartOptions::default())
        .await
        .map_err(|e| e.to_string())?;
    let resp = req.response().map_err(|e| e.to_string())?;
    if let (Some(tok), Some(path)) = (resp.restore_token(), token_path.as_deref()) {
        let _ = save_restore_token(path, tok);
    }
    Ok((rd, session, cb))
}

/// Injects text on Wayland via `RemoteDesktop` (+ `Clipboard` portal when exposed).
pub fn inject_text(text: &str, press_enter: bool) -> Result<InjectReport, PlatformError> {
    if text.is_empty() && !press_enter {
        return Ok(InjectReport::default());
    }
    let info = crate::linux::active_app_info();
    let Some(tx) = portal_injector_tx() else {
        let _ = wayland_set_clipboard_text(text);
        return Ok(InjectReport {
            clipboard_requested: false,
            target_window: 0,
            fallback_typed: false,
        });
    };
    let (reply_tx, reply_rx) = unbounded();
    tx.send(RdCmd::Inject {
        text: text.to_string(),
        is_terminal: info.is_terminal,
        press_enter,
        reply: reply_tx,
    })
    .map_err(|e| PlatformError::Other(e.to_string()))?;
    reply_rx
        .recv_timeout(Duration::from_secs(10))
        .map_err(|_| PlatformError::Other("Wayland paste portal timed out".into()))?
}

/// Sets clipboard text on Wayland via `wl-copy` if installed, else XWayland clipboard.
pub fn wayland_set_clipboard_text(text: &str) -> Result<(), PlatformError> {
    if let Ok(mut child) = Command::new("wl-copy")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(text.as_bytes());
        }
        let _ = child.wait();
        return Ok(());
    }
    if std::env::var_os("DISPLAY").is_some() {
        return crate::linux::x11_inject::set_clipboard_text(text);
    }
    Err(PlatformError::Unavailable(
        "neither wl-copy nor DISPLAY available for Wayland clipboard".to_string(),
    ))
}

/// Reads selected text on Wayland via `wl-paste --primary --no-newline` if installed,
/// else XWayland PRIMARY fallback when `DISPLAY` is set.
pub fn wayland_read_selection_text() -> Option<String> {
    if let Ok(out) = Command::new("wl-paste")
        .args(["--primary", "--no-newline"])
        .output()
        && out.status.success()
    {
        let s = String::from_utf8_lossy(&out.stdout).to_string();
        if !s.is_empty() {
            return Some(s);
        }
    }
    if std::env::var_os("DISPLAY").is_some() {
        return crate::linux::x11_inject::read_primary_selection();
    }
    None
}

/// Checks whether the Wayland session actually exposes `RemoteDesktop` (`version >= 1`).
pub fn remote_desktop_available() -> bool {
    crate::linux::probe_portals()
        .iter()
        .any(|p| p == "RemoteDesktop")
}

/// Guidance message for Wayland compositors without `GlobalShortcuts`.
pub fn wayland_fallback_guidance() -> &'static str {
    "Your Wayland session does not expose a global press/release hotkey portal. Bind `govor-cli toggle` in your desktop keyboard shortcut settings, or enable the opt-in evdev fallback."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcut_id_mapping_handles_press_and_release() {
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_PTT, true),
            Some(HotkeyEvent::PushToTalkDown)
        );
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_PTT, false),
            Some(HotkeyEvent::PushToTalkUp)
        );
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_HANDS_FREE, true),
            Some(HotkeyEvent::HandsFreeToggle)
        );
        assert_eq!(shortcut_id_to_event(SHORTCUT_HANDS_FREE, false), None);
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_COMMAND, true),
            Some(HotkeyEvent::CommandModeDown)
        );
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_PASTE_LAST, true),
            Some(HotkeyEvent::PasteLast)
        );
        assert_eq!(
            shortcut_id_to_event(SHORTCUT_SWITCH_LANG, true),
            Some(HotkeyEvent::SwitchLanguage)
        );
    }

    #[test]
    fn paste_keysym_sequence_handles_terminal_and_enter() {
        assert_eq!(
            paste_keysym_sequence(false, false),
            vec![
                (KEYSYM_CONTROL_L, true),
                (KEYSYM_V, true),
                (KEYSYM_V, false),
                (KEYSYM_CONTROL_L, false),
            ]
        );
        assert_eq!(
            paste_keysym_sequence(true, true),
            vec![
                (KEYSYM_CONTROL_L, true),
                (KEYSYM_SHIFT_L, true),
                (KEYSYM_V, true),
                (KEYSYM_V, false),
                (KEYSYM_SHIFT_L, false),
                (KEYSYM_CONTROL_L, false),
                (KEYSYM_RETURN, true),
                (KEYSYM_RETURN, false),
            ]
        );
    }

    #[test]
    fn restore_token_roundtrips_cleanly() {
        let dir = std::env::temp_dir().join(format!("govor-wl-tok-{}", std::process::id()));
        let path = dir.join("wayland-rd-token.txt");
        save_restore_token(&path, "abc-restore-token\n").unwrap();
        assert_eq!(
            load_restore_token(&path).as_deref(),
            Some("abc-restore-token")
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
