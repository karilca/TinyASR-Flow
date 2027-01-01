pub mod autostart;
pub mod cursor;
pub mod tray;
pub mod wayland;
pub mod x11_hotkeys;
pub mod x11_inject;
pub mod x11_overlay;

use crate::{ActiveAppInfo, InjectReport, PlatformDiagnostics, PlatformError};

pub fn is_wayland() -> bool {
    std::env::var("XDG_SESSION_TYPE")
        .map(|s| s.eq_ignore_ascii_case("wayland"))
        .unwrap_or(false)
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|v| !v.is_empty())
}

pub fn desktop_name() -> String {
    std::env::var("XDG_CURRENT_DESKTOP").unwrap_or_else(|_| "unknown".to_string())
}

pub fn probe_portals() -> Vec<String> {
    let mut found = Vec::new();
    let rt = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(_) => return found,
    };
    rt.block_on(async {
        let Ok(conn) = zbus::Connection::session().await else {
            return;
        };
        let Ok(props) = zbus::Proxy::new(
            &conn,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.DBus.Properties",
        )
        .await
        else {
            return;
        };
        for (iface, label) in [
            ("org.freedesktop.portal.GlobalShortcuts", "GlobalShortcuts"),
            ("org.freedesktop.portal.RemoteDesktop", "RemoteDesktop"),
            ("org.freedesktop.portal.Clipboard", "Clipboard"),
        ] {
            if let Ok(val) = props
                .call::<_, _, zbus::OwnedVariant>("Get", &(iface, "version"))
                .await
                && u32::try_from(&val).ok().is_some_and(|v| v >= 1)
            {
                found.push(label.to_string());
            }
        }
    });
    found
}

pub fn detect_diagnostics() -> PlatformDiagnostics {
    let wayland = is_wayland();
    let desktop = desktop_name();
    let desktop_lower = desktop.to_ascii_lowercase();
    let is_gnome = desktop_lower.contains("gnome");
    let portals = probe_portals();
    let has_gs = portals.iter().any(|p| p == "GlobalShortcuts");
    let has_rd = portals.iter().any(|p| p == "RemoteDesktop");
    let has_cb = portals.iter().any(|p| p == "Clipboard");

    let (
        hotkey_method,
        paste_method,
        clipboard_method,
        overlay_method,
        active_app_supported,
        mut notes,
    ) = if !wayland {
        (
            "XInput2 raw key+mouse (auto-repeat filtered)".to_string(),
            "XTEST (Ctrl+V / Ctrl+Shift+V for terminals)".to_string(),
            "X11 CLIPBOARD selection (UTF8_STRING)".to_string(),
            "X11 override_redirect ARGB pill (tiny-skia)".to_string(),
            true,
            Vec::new(),
        )
    } else {
        let mut n = Vec::new();
        let hk = if has_gs {
            "GlobalShortcuts portal (keyboard only; mouse buttons require opt-in evdev)".to_string()
        } else {
            n.push(
                "No GlobalShortcuts portal detected: bind `govor-cli toggle` in desktop settings."
                    .to_string(),
            );
            "CLI toggle fallback (`govor-cli toggle`)".to_string()
        };
        let paste = if has_rd {
            "RemoteDesktop portal (restore token persisted)".to_string()
        } else {
            n.push(
                "RemoteDesktop portal unavailable: pasting may require manual Copy/Ctrl+V."
                    .to_string(),
            );
            "Clipboard + manual paste fallback".to_string()
        };
        let cb = if has_cb {
            "Clipboard portal".to_string()
        } else {
            "wlr-data-control / XWayland selection fallback".to_string()
        };
        let ovl = if is_gnome {
            n.push(
                    "GNOME Wayland lacks wlr-layer-shell and active-window queries; styles use the default style."
                        .to_string(),
                );
            if std::env::var_os("DISPLAY").is_some() {
                "XWayland override_redirect pill (fallback)".to_string()
            } else {
                "Tray icon + sound (no layer-shell)".to_string()
            }
        } else {
            "Wayland wlr-layer-shell overlay (or XWayland fallback)".to_string()
        };
        (hk, paste, cb, ovl, !is_gnome, n)
    };

    if std::path::Path::new("/dev/uinput").exists() {
        notes.push("evdev/uinput fallback is strictly opt-in and disabled by default.".to_string());
    }

    PlatformDiagnostics {
        os: format!("{} (Linux)", read_os_pretty_name()),
        arch: std::env::consts::ARCH.to_string(),
        desktop,
        display_server: if wayland {
            "Wayland".to_string()
        } else {
            "X11".to_string()
        },
        portals,
        hotkey_method,
        paste_method,
        clipboard_method,
        overlay_method,
        active_app_supported,
        notes,
    }
}

fn read_os_pretty_name() -> String {
    let Ok(txt) = std::fs::read_to_string("/etc/os-release") else {
        return "Linux".to_string();
    };
    for line in txt.lines() {
        if let Some(rest) = line.strip_prefix("PRETTY_NAME=") {
            return rest.trim_matches('"').to_string();
        }
    }
    "Linux".to_string()
}

pub fn active_app_info() -> ActiveAppInfo {
    if is_wayland() && desktop_name().to_ascii_lowercase().contains("gnome") {
        return ActiveAppInfo {
            app_id: String::new(),
            window_title: String::new(),
            window_id: 0,
            is_terminal: false,
            available: false,
        };
    }
    x11_inject::active_app_info().unwrap_or_default()
}

pub fn inject_text(text: &str, press_enter: bool) -> Result<InjectReport, PlatformError> {
    x11_inject::inject_text(text, press_enter)
}
