use std::thread;
use std::time::{Duration, Instant};

use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
    PropMode, SelectionNotifyEvent, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::{ActiveAppInfo, PlatformError, is_terminal_class};

fn intern(conn: &RustConnection, name: &str) -> Result<u32, PlatformError> {
    Ok(conn
        .intern_atom(false, name.as_bytes())
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .reply()
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .atom)
}

pub fn active_app_info() -> Result<ActiveAppInfo, PlatformError> {
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    let root = conn.setup().roots[screen_num].root;
    let active_atom = intern(&conn, "_NET_ACTIVE_WINDOW")?;
    let reply = conn
        .get_property(false, root, active_atom, AtomEnum::WINDOW, 0, 1)
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .reply()
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    let win = reply.value32().and_then(|mut it| it.next()).unwrap_or(0);
    if win == 0 {
        return Ok(ActiveAppInfo {
            available: false,
            ..Default::default()
        });
    }
    let class_reply = conn
        .get_property(false, win, AtomEnum::WM_CLASS, AtomEnum::STRING, 0, 1024)
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .reply()
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    let app_id = String::from_utf8_lossy(&class_reply.value)
        .split('\0')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join(" / ");

    let title_atom = intern(&conn, "_NET_WM_NAME")?;
    let utf8_atom = intern(&conn, "UTF8_STRING")?;
    let title = conn
        .get_property(false, win, title_atom, utf8_atom, 0, 1024)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| String::from_utf8_lossy(&r.value).to_string())
        .unwrap_or_default();

    Ok(ActiveAppInfo {
        is_terminal: is_terminal_class(&app_id),
        app_id,
        window_title: title,
        available: true,
    })
}

fn find_keycode(conn: &RustConnection, target_keysym: u32) -> Option<u8> {
    let min = conn.setup().min_keycode;
    let max = conn.setup().max_keycode;
    let reply = conn
        .get_keyboard_mapping(min, max - min + 1)
        .ok()?
        .reply()
        .ok()?;
    let per = reply.keysyms_per_keycode as usize;
    if per == 0 {
        return None;
    }
    for (idx, chunk) in reply.keysyms.chunks(per).enumerate() {
        if chunk.contains(&target_keysym) {
            return Some(min + idx as u8);
        }
    }
    None
}

fn read_selection_bytes(
    conn: &RustConnection,
    root: Window,
    selection_atom: u32,
) -> Option<Vec<u8>> {
    let utf8 = intern(conn, "UTF8_STRING").ok()?;
    let prop = intern(conn, "GOVOR_SEL_BUF").ok()?;
    let win = conn.generate_id().ok()?;
    conn.create_window(
        0,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .ok()?;
    conn.convert_selection(win, selection_atom, utf8, prop, x11rb::CURRENT_TIME)
        .ok()?;
    conn.flush().ok()?;

    let deadline = Instant::now() + Duration::from_millis(250);
    let mut data = None;
    while Instant::now() < deadline {
        if let Ok(Some(Event::SelectionNotify(sn))) = conn.poll_for_event() {
            if sn.property != 0
                && let Ok(c) = conn.get_property(true, win, prop, AtomEnum::ANY, 0, 1024 * 64)
                && let Ok(r) = c.reply()
            {
                data = Some(r.value);
            }
            break;
        }
        thread::sleep(Duration::from_millis(5));
    }
    let _ = conn.destroy_window(win);
    let _ = conn.flush();
    data
}

pub fn read_primary_selection() -> Option<String> {
    // Never read selection text from password managers / pinentry dialogs.
    if let Ok(info) = active_app_info() {
        let hay = format!("{} {}", info.app_id, info.window_title).to_ascii_lowercase();
        if [
            "password",
            "passphrase",
            "pinentry",
            "keepass",
            "bitwarden",
            "1password",
        ]
        .iter()
        .any(|k| hay.contains(k))
        {
            return None;
        }
    }
    let (conn, screen_num) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen_num].root;
    let primary = intern(&conn, "PRIMARY").ok()?;
    let bytes = read_selection_bytes(&conn, root, primary)?;
    let s = String::from_utf8(bytes).ok()?;
    (!s.is_empty()).then_some(s)
}

/// Spawns a lightweight background selection owner serving `text` on `CLIPBOARD`
/// until replaced by another app or `timeout` elapses.
pub fn set_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let text = text.to_owned();
    let (ready_tx, ready_rx) = crossbeam_channel::unbounded();
    thread::Builder::new()
        .name("govor-x11-clip".to_string())
        .spawn(move || {
            let Ok((conn, screen_num)) = x11rb::connect(None) else {
                let _ = ready_tx.send(Err("X11 connect failed".to_string()));
                return;
            };
            let root = conn.setup().roots[screen_num].root;
            let Ok(win) = conn.generate_id() else {
                let _ = ready_tx.send(Err("window id failed".to_string()));
                return;
            };
            let _ = conn.create_window(
                0,
                win,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_ONLY,
                0,
                &CreateWindowAux::new(),
            );
            let Ok(clipboard) = intern(&conn, "CLIPBOARD") else {
                let _ = ready_tx.send(Err("CLIPBOARD atom failed".to_string()));
                return;
            };
            let Ok(targets) = intern(&conn, "TARGETS") else {
                let _ = ready_tx.send(Err("TARGETS atom failed".to_string()));
                return;
            };
            let Ok(utf8) = intern(&conn, "UTF8_STRING") else {
                let _ = ready_tx.send(Err("UTF8_STRING atom failed".to_string()));
                return;
            };
            let _ = conn.set_selection_owner(win, clipboard, x11rb::CURRENT_TIME);
            let _ = conn.flush();
            let _ = ready_tx.send(Ok(()));

            let deadline = Instant::now() + Duration::from_secs(120);
            while Instant::now() < deadline {
                match conn.poll_for_event() {
                    Ok(Some(Event::SelectionRequest(req))) => {
                        let prop = if req.property == 0 {
                            req.target
                        } else {
                            req.property
                        };
                        let served = if req.target == targets {
                            conn.change_property32(
                                PropMode::REPLACE,
                                req.requestor,
                                prop,
                                AtomEnum::ATOM,
                                &[targets, utf8, AtomEnum::STRING.into()],
                            )
                            .is_ok()
                        } else if req.target == utf8 || req.target == AtomEnum::STRING.into() {
                            conn.change_property8(
                                PropMode::REPLACE,
                                req.requestor,
                                prop,
                                req.target,
                                text.as_bytes(),
                            )
                            .is_ok()
                        } else {
                            false
                        };
                        let notify = SelectionNotifyEvent {
                            response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                            sequence: 0,
                            time: req.time,
                            requestor: req.requestor,
                            selection: req.selection,
                            target: req.target,
                            property: if served { prop } else { 0 },
                        };
                        let _ = conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify);
                        let _ = conn.flush();
                    }
                    Ok(Some(Event::SelectionClear(_))) => break,
                    Ok(None) => thread::sleep(Duration::from_millis(10)),
                    _ => break,
                }
            }
            let _ = conn.destroy_window(win);
            let _ = conn.flush();
        })
        .map_err(|e| PlatformError::Other(e.to_string()))?;

    match ready_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(PlatformError::Other(e)),
        Err(_) => Err(PlatformError::Other(
            "clipboard setup timed out".to_string(),
        )),
    }
}

/// Pastes `text` into the currently focused X11 window via temporary clipboard ownership
/// and `XTEST` `Ctrl+V` (or `Ctrl+Shift+V` for terminals), then restores the previous clipboard
/// if nothing else claimed ownership.
pub fn inject_text(text: &str, press_enter: bool) -> Result<(), PlatformError> {
    if text.is_empty() && !press_enter {
        return Ok(());
    }
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    let root = conn.setup().roots[screen_num].root;
    let info = active_app_info().unwrap_or_default();
    let clipboard = intern(&conn, "CLIPBOARD")?;
    let targets = intern(&conn, "TARGETS")?;
    let utf8 = intern(&conn, "UTF8_STRING")?;

    // Save prior clipboard content so we can restore it safely.
    let saved_clipboard = read_selection_bytes(&conn, root, clipboard);

    // Wait briefly for user hotkey modifiers to release.
    thread::sleep(Duration::from_millis(35));

    let win = conn
        .generate_id()
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    conn.create_window(
        0,
        win,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        0,
        &CreateWindowAux::new(),
    )
    .map_err(|e| PlatformError::Other(e.to_string()))?;
    conn.set_selection_owner(win, clipboard, x11rb::CURRENT_TIME)
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    conn.flush()
        .map_err(|e| PlatformError::Other(e.to_string()))?;

    // Synthesize Ctrl+V (or Ctrl+Shift+V for terminals).
    let ctrl = find_keycode(&conn, 0xffe3)
        .ok_or_else(|| PlatformError::Other("Control_L keycode missing".into()))?;
    let shift = find_keycode(&conn, 0xffe1)
        .ok_or_else(|| PlatformError::Other("Shift_L keycode missing".into()))?;
    let key_v = find_keycode(&conn, 0x0076)
        .ok_or_else(|| PlatformError::Other("v keycode missing".into()))?;

    let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, ctrl, 0, root, 0, 0, 0);
    if info.is_terminal {
        let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, shift, 0, root, 0, 0, 0);
    }
    let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, key_v, 0, root, 0, 0, 0);
    let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, key_v, 0, root, 0, 0, 0);
    if info.is_terminal {
        let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, shift, 0, root, 0, 0, 0);
    }
    let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, ctrl, 0, root, 0, 0, 0);
    let _ = conn.flush();

    // Serve our UTF-8 clipboard payload while the target app reads it.
    let serve_until = Instant::now() + Duration::from_millis(320);
    let mut lost_owner = false;
    while Instant::now() < serve_until {
        if let Ok(Some(ev)) = conn.poll_for_event() {
            match ev {
                Event::SelectionRequest(req) => {
                    let prop = if req.property == 0 {
                        req.target
                    } else {
                        req.property
                    };
                    let ok = if req.target == targets {
                        conn.change_property32(
                            PropMode::REPLACE,
                            req.requestor,
                            prop,
                            AtomEnum::ATOM,
                            &[targets, utf8, AtomEnum::STRING.into()],
                        )
                        .is_ok()
                    } else if req.target == utf8 || req.target == AtomEnum::STRING.into() {
                        conn.change_property8(
                            PropMode::REPLACE,
                            req.requestor,
                            prop,
                            req.target,
                            text.as_bytes(),
                        )
                        .is_ok()
                    } else {
                        false
                    };
                    let notify = SelectionNotifyEvent {
                        response_type: x11rb::protocol::xproto::SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: req.time,
                        requestor: req.requestor,
                        selection: req.selection,
                        target: req.target,
                        property: if ok { prop } else { 0 },
                    };
                    let _ = conn.send_event(false, req.requestor, EventMask::NO_EVENT, notify);
                    let _ = conn.flush();
                }
                Event::SelectionClear(_) => {
                    lost_owner = true;
                    break;
                }
                _ => {}
            }
        } else {
            thread::sleep(Duration::from_millis(5));
        }
    }

    if press_enter && let Some(enter_kc) = find_keycode(&conn, 0xff0d) {
        let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, enter_kc, 0, root, 0, 0, 0);
        let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, enter_kc, 0, root, 0, 0, 0);
        let _ = conn.flush();
    }

    let _ = conn.destroy_window(win);
    let _ = conn.flush();

    if !lost_owner
        && let Some(prev) = saved_clipboard
        && let Ok(s) = String::from_utf8(prev)
    {
        let _ = set_clipboard_text(&s);
    }

    Ok(())
}
