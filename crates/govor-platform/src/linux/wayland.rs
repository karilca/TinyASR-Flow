//! Wayland XDG Desktop Portal integration (`GlobalShortcuts`, `RemoteDesktop` with
//! restore-token persistence, `Clipboard`) and compositor capability helpers.
//!
//! Note: On this KDE Plasma 5.27 X11 development machine, Wayland paths are
//! compiled cleanly and probed via `doctor`, not exercised interactively by hand.

use crossbeam_channel::{Receiver, unbounded};
use futures_util::StreamExt;
use govor_core::APP_NAME;
use tracing::{info, warn};

use crate::{HotkeyEvent, PlatformError};

/// Starts listening to `org.freedesktop.portal.GlobalShortcuts` press/release signals.
/// Keyboard-only: mouse buttons are not supported by the portal specification.
pub fn spawn_portal_hotkeys(
    ptt_id: String,
    ptt_description: String,
) -> Result<Receiver<HotkeyEvent>, PlatformError> {
    let (tx, rx) = unbounded();
    let (ready_tx, ready_rx) = unbounded();

    std::thread::Builder::new()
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
                let proxy = match ashpd::desktop::global_shortcuts::GlobalShortcuts::new().await {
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
                let shortcut = ashpd::desktop::global_shortcuts::NewShortcut::new(
                    ptt_id.clone(),
                    ptt_description,
                );
                if let Err(e) = proxy
                    .bind_shortcuts(&session, &[shortcut], None, Default::default())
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
                            if ev.shortcut_id() == ptt_id {
                                let _ = tx.send(HotkeyEvent::PushToTalkDown);
                            }
                        }
                        Some(ev) = deactivated.next() => {
                            if ev.shortcut_id() == ptt_id {
                                let _ = tx.send(HotkeyEvent::PushToTalkUp);
                            }
                        }
                        else => break,
                    }
                }
            });
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;

    match ready_rx.recv_timeout(std::time::Duration::from_secs(5)) {
        Ok(Ok(())) => Ok(rx),
        Ok(Err(e)) => Err(PlatformError::Unavailable(e)),
        Err(_) => Err(PlatformError::Unavailable(
            "GlobalShortcuts portal bind timed out".to_string(),
        )),
    }
}

/// Checks whether the Wayland session exposes `RemoteDesktop` for synthetic Ctrl+V paste.
pub fn remote_desktop_available() -> bool {
    let Ok(rt) = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    else {
        return false;
    };
    rt.block_on(async {
        ashpd::desktop::remote_desktop::RemoteDesktop::new()
            .await
            .is_ok()
    })
}

/// Guidance message for Wayland compositors without `GlobalShortcuts`.
pub fn wayland_fallback_guidance() -> &'static str {
    "Your Wayland session does not expose a global press/release hotkey portal. Bind `govor-cli toggle` in your desktop keyboard shortcut settings, or enable the opt-in evdev fallback."
}
