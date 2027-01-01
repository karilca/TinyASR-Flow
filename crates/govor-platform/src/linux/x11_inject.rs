use std::sync::OnceLock;
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, KEY_PRESS_EVENT, KEY_RELEASE_EVENT,
    PropMode, SelectionNotifyEvent, Window, WindowClass,
};
use x11rb::protocol::xtest::ConnectionExt as _;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use crate::{ActiveAppInfo, InjectReport, PlatformError, is_terminal_class};

const MAX_CLIPBOARD_BYTES: usize = 32 * 1024 * 1024;
const MODIFIER_KEYSYMS: &[u32] = &[
    0xffe3, // Control_L
    0xffe4, // Control_R
    0xffe9, // Alt_L
    0xffea, // Alt_R
    0xfe03, // ISO_Level3_Shift (AltGr)
    0xffe1, // Shift_L
    0xffe2, // Shift_R
    0xffeb, // Super_L
    0xffec, // Super_R
];

/// Saved clipboard contents across all advertised MIME/atom formats (text, HTML, PNG, BMP, etc.).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ClipboardSnapshot {
    pub formats: Vec<(u32, Vec<u8>)>,
}

/// Persistent X11 clipboard owner that serves ALL saved formats indefinitely
/// until another application takes ownership (`Event::SelectionClear`).
enum ClipCmd {
    Claim {
        formats: Vec<(u32, Vec<u8>)>,
        ack: Sender<Result<(), String>>,
    },
}

fn clipboard_owner_tx() -> Result<&'static Sender<ClipCmd>, PlatformError> {
    static OWNER: OnceLock<Sender<ClipCmd>> = OnceLock::new();
    if let Some(tx) = OWNER.get() {
        return Ok(tx);
    }
    let (tx, rx) = unbounded::<ClipCmd>();
    thread::Builder::new()
        .name("govor-x11-clip".to_string())
        .spawn(move || clipboard_owner_loop(rx))
        .map_err(|e| PlatformError::Other(e.to_string()))?;
    let _ = OWNER.set(tx);
    OWNER
        .get()
        .ok_or_else(|| PlatformError::Other("clipboard owner init failed".into()))
}

fn clipboard_owner_loop(rx: Receiver<ClipCmd>) {
    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        while let Ok(ClipCmd::Claim { ack, .. }) = rx.recv() {
            let _ = ack.send(Err("X11 connect failed".to_string()));
        }
        return;
    };
    let root = conn.setup().roots[screen_num].root;
    let Ok(win) = conn.generate_id() else {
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
        return;
    };
    let Ok(targets_atom) = intern(&conn, "TARGETS") else {
        return;
    };

    let mut current: Vec<(u32, Vec<u8>)> = Vec::new();
    let mut owns = false;

    loop {
        // Drain new claim commands without blocking if we currently own the selection.
        let pending = if owns {
            rx.try_recv().ok()
        } else {
            match rx.recv() {
                Ok(cmd) => Some(cmd),
                Err(_) => break,
            }
        };

        if let Some(ClipCmd::Claim { formats, ack }) = pending {
            current = formats;
            let res = conn
                .set_selection_owner(win, clipboard, x11rb::CURRENT_TIME)
                .map_err(|e| e.to_string())
                .and_then(|_| conn.flush().map_err(|e| e.to_string()));
            owns = res.is_ok();
            let _ = ack.send(res);
        }

        if !owns {
            continue;
        }

        // Serve requests indefinitely until another client sends SelectionClear.
        match conn.poll_for_event() {
            Ok(Some(Event::SelectionRequest(req))) => {
                let prop = if req.property == 0 {
                    req.target
                } else {
                    req.property
                };
                let served = if req.target == targets_atom {
                    let mut advertised: Vec<u32> = Vec::with_capacity(current.len() + 1);
                    advertised.push(targets_atom);
                    for (atom, _) in &current {
                        if !advertised.contains(atom) {
                            advertised.push(*atom);
                        }
                    }
                    conn.change_property32(
                        PropMode::REPLACE,
                        req.requestor,
                        prop,
                        AtomEnum::ATOM,
                        &advertised,
                    )
                    .is_ok()
                } else if let Some((_, data)) = current.iter().find(|(a, _)| *a == req.target) {
                    conn.change_property8(PropMode::REPLACE, req.requestor, prop, req.target, data)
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
            Ok(Some(Event::SelectionClear(_))) => {
                owns = false;
                current.clear();
            }
            Ok(None) => thread::sleep(Duration::from_millis(8)),
            Err(_) => break,
            _ => {}
        }
    }

    let _ = conn.destroy_window(win);
    let _ = conn.flush();
}

fn intern(conn: &RustConnection, name: &str) -> Result<u32, PlatformError> {
    Ok(conn
        .intern_atom(false, name.as_bytes())
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .reply()
        .map_err(|e| PlatformError::Other(e.to_string()))?
        .atom)
}

fn atom_name(conn: &RustConnection, atom: u32) -> Option<String> {
    let reply = conn.get_atom_name(atom).ok()?.reply().ok()?;
    String::from_utf8(reply.name).ok()
}

pub(crate) fn is_meta_target_name(name: &str) -> bool {
    matches!(
        name,
        "TARGETS"
            | "TIMESTAMP"
            | "MULTIPLE"
            | "SAVE_TARGETS"
            | "DELETE"
            | "INSERT_SELECTION"
            | "INSERT_PROPERTY"
    )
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
        window_id: u64::from(win),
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

fn collect_modifier_keycodes(conn: &RustConnection) -> Vec<u8> {
    let mut codes = Vec::new();
    for &ks in MODIFIER_KEYSYMS {
        if let Some(kc) = find_keycode(conn, ks)
            && !codes.contains(&kc)
        {
            codes.push(kc);
        }
    }
    codes
}

pub(crate) fn keymap_has_any_pressed(keymap: &[u8; 32], keycodes: &[u8]) -> bool {
    keycodes.iter().any(|&kc| {
        let byte_idx = (kc / 8) as usize;
        let bit_idx = kc % 8;
        (keymap[byte_idx] & (1u8 << bit_idx)) != 0
    })
}

/// Polls X11 `query_keymap` until all modifier keys (`Ctrl`, `Alt`, `AltGr`, `Shift`, `Super`)
/// are physically released, avoiding unintended OS chords when sending `Ctrl+V`.
pub fn wait_for_modifiers_released(conn: &RustConnection, timeout: Duration) {
    let mod_kcs = collect_modifier_keycodes(conn);
    if mod_kcs.is_empty() {
        return;
    }
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        match conn.query_keymap().map(|c| c.reply()) {
            Ok(Ok(reply)) => {
                if !keymap_has_any_pressed(&reply.keys, &mod_kcs) {
                    return;
                }
            }
            _ => return,
        }
        thread::sleep(Duration::from_millis(5));
    }
}

/// Reads raw selection bytes for a single target atom, including `INCR` chunked transfers
/// up to `MAX_CLIPBOARD_BYTES`. Returns `None` if unavailable, failed, or oversized.
fn read_selection_target_bytes(
    conn: &RustConnection,
    root: Window,
    selection_atom: u32,
    target_atom: u32,
) -> Option<Vec<u8>> {
    let prop = intern(conn, "GOVOR_SEL_BUF").ok()?;
    let incr_atom = intern(conn, "INCR").ok()?;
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
    conn.convert_selection(win, selection_atom, target_atom, prop, x11rb::CURRENT_TIME)
        .ok()?;
    conn.flush().ok()?;

    let deadline = Instant::now() + Duration::from_millis(400);
    let mut data: Option<Vec<u8>> = None;
    let mut in_incr = false;
    let mut incr_buf = Vec::new();

    while Instant::now() < deadline {
        match conn.poll_for_event() {
            Ok(Some(Event::SelectionNotify(sn))) => {
                if sn.property == 0 {
                    break;
                }
                let Ok(cookie) = conn.get_property(
                    true,
                    win,
                    prop,
                    AtomEnum::ANY,
                    0,
                    MAX_CLIPBOARD_BYTES as u32,
                ) else {
                    break;
                };
                let Ok(reply) = cookie.reply() else {
                    break;
                };
                if reply.type_ == incr_atom {
                    in_incr = true;
                    continue;
                }
                if reply.bytes_after > 0 || reply.value.len() > MAX_CLIPBOARD_BYTES {
                    break;
                }
                data = Some(reply.value);
                break;
            }
            Ok(Some(Event::PropertyNotify(pn)))
                if in_incr
                    && pn.atom == prop
                    && pn.state == x11rb::protocol::xproto::Property::NEW_VALUE =>
            {
                let Ok(cookie) = conn.get_property(
                    true,
                    win,
                    prop,
                    AtomEnum::ANY,
                    0,
                    MAX_CLIPBOARD_BYTES as u32,
                ) else {
                    break;
                };
                let Ok(reply) = cookie.reply() else {
                    break;
                };
                if reply.value.is_empty() {
                    data = Some(incr_buf);
                    break;
                }
                if incr_buf.len() + reply.value.len() > MAX_CLIPBOARD_BYTES {
                    data = None;
                    break;
                }
                incr_buf.extend_from_slice(&reply.value);
            }
            Ok(None) => thread::sleep(Duration::from_millis(4)),
            _ => {}
        }
    }

    let _ = conn.destroy_window(win);
    let _ = conn.flush();
    data
}

/// Captures ALL advertised formats from the current `CLIPBOARD` owner.
/// Returns `Ok(None)` when the clipboard is empty, `Ok(Some(snapshot))` when saved safely,
/// or `Err(())` when an owner exists but its data could not be preserved completely.
fn snapshot_all_clipboard_formats(
    conn: &RustConnection,
    root: Window,
    clipboard_atom: u32,
) -> Result<Option<ClipboardSnapshot>, ()> {
    let owner = conn
        .get_selection_owner(clipboard_atom)
        .map_err(|_| ())?
        .reply()
        .map_err(|_| ())?
        .owner;
    if owner == 0 {
        return Ok(None);
    }

    let targets_atom = intern(conn, "TARGETS").map_err(|_| ())?;
    let Some(targets_bytes) = read_selection_target_bytes(conn, root, clipboard_atom, targets_atom)
    else {
        return Err(());
    };
    let target_atoms: Vec<u32> = targets_bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&c| u32::from_ne_bytes(c))
        .collect();
    if target_atoms.is_empty() {
        return Err(());
    }

    let mut formats = Vec::new();
    let mut total_bytes = 0usize;
    for atom in target_atoms {
        let Some(name) = atom_name(conn, atom) else {
            continue;
        };
        if is_meta_target_name(&name) {
            continue;
        }
        // Only save standard reusable formats (images, text, HTML, URIs, custom app mime types).
        if let Some(bytes) = read_selection_target_bytes(conn, root, clipboard_atom, atom) {
            if total_bytes + bytes.len() > MAX_CLIPBOARD_BYTES {
                return Err(());
            }
            total_bytes += bytes.len();
            formats.push((atom, bytes));
        } else if name.starts_with("image/") {
            // Never silently drop an image that failed to copy!
            return Err(());
        }
    }

    if formats.is_empty() {
        return Err(());
    }
    Ok(Some(ClipboardSnapshot { formats }))
}

fn window_pid(conn: &RustConnection, win: Window) -> Option<u32> {
    if win == 0 {
        return None;
    }
    let pid_atom = intern(conn, "_NET_WM_PID").ok()?;
    conn.get_property(false, win, pid_atom, AtomEnum::CARDINAL, 0, 1)
        .ok()?
        .reply()
        .ok()?
        .value32()
        .and_then(|mut it| it.next())
}

pub fn read_primary_selection() -> Option<String> {
    // Never read selection text from password managers / pinentry dialogs.
    let info = active_app_info().ok()?;
    if !info.available || info.window_id == 0 {
        return None;
    }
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

    let (conn, screen_num) = x11rb::connect(None).ok()?;
    let root = conn.setup().roots[screen_num].root;
    let primary = intern(&conn, "PRIMARY").ok()?;
    let clipboard = intern(&conn, "CLIPBOARD").ok()?;
    let utf8 = intern(&conn, "UTF8_STRING").ok()?;

    // Only accept PRIMARY if its owner matches the active window (or same _NET_WM_PID).
    let active_win = info.window_id as Window;
    let owner = conn
        .get_selection_owner(primary)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|r| r.owner)
        .unwrap_or(0);
    let active_pid = window_pid(&conn, active_win);
    let owner_pid = window_pid(&conn, owner);
    let same_owner =
        owner != 0 && (owner == active_win || (active_pid.is_some() && active_pid == owner_pid));
    if same_owner {
        let bytes = read_selection_target_bytes(&conn, root, primary, utf8)?;
        let s = String::from_utf8(bytes).ok()?;
        return (!s.is_empty()).then_some(s);
    }

    // Fallback: snapshot CLIPBOARD, send Ctrl+C into the active window, check if UTF-8 changed,
    // and restore the previous clipboard contents.
    let saved = snapshot_all_clipboard_formats(&conn, root, clipboard).ok()?;
    let before = read_selection_target_bytes(&conn, root, clipboard, utf8);
    wait_for_modifiers_released(&conn, Duration::from_millis(300));
    let ctrl = find_keycode(&conn, 0xffe3)?;
    let key_c = find_keycode(&conn, 0x0063)?;
    let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, ctrl, 0, root, 0, 0, 0);
    let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, key_c, 0, root, 0, 0, 0);
    let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, key_c, 0, root, 0, 0, 0);
    let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, ctrl, 0, root, 0, 0, 0);
    let _ = conn.flush();
    thread::sleep(Duration::from_millis(120));
    let after = read_selection_target_bytes(&conn, root, clipboard, utf8);
    if let Some(snap) = saved {
        let _ = set_clipboard_formats(snap.formats);
    }
    let copied = after?;
    if before.as_deref() == Some(copied.as_slice()) {
        return None;
    }
    let s = String::from_utf8(copied).ok()?;
    (!s.is_empty()).then_some(s)
}

/// Sets multiple clipboard format atoms atomically on the persistent owner thread.
/// Serves indefinitely until another application claims `CLIPBOARD`.
pub fn set_clipboard_formats(formats: Vec<(u32, Vec<u8>)>) -> Result<(), PlatformError> {
    let tx = clipboard_owner_tx()?;
    let (ack_tx, ack_rx) = unbounded();
    tx.send(ClipCmd::Claim {
        formats,
        ack: ack_tx,
    })
    .map_err(|e| PlatformError::Other(e.to_string()))?;
    match ack_rx.recv_timeout(Duration::from_secs(2)) {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(PlatformError::Other(e)),
        Err(_) => Err(PlatformError::Other("clipboard setup timed out".into())),
    }
}

/// Sets UTF-8 text on `CLIPBOARD`, served indefinitely until replaced by another app.
pub fn set_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let (conn, _) = x11rb::connect(None).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    let utf8 = intern(&conn, "UTF8_STRING")?;
    let plain = intern(&conn, "text/plain;charset=utf-8")?;
    let bytes = text.as_bytes().to_vec();
    set_clipboard_formats(vec![
        (utf8, bytes.clone()),
        (plain, bytes.clone()),
        (AtomEnum::STRING.into(), bytes),
    ])
}

/// Direct `XTEST` typing fallback used when the existing clipboard holds formats
/// that cannot safely be backed up (so copied images are never destroyed).
fn type_text_xtest(conn: &RustConnection, root: Window, text: &str, press_enter: bool) {
    let shift = find_keycode(conn, 0xffe1);
    for ch in text.chars() {
        let keysym = match ch {
            '\n' => 0xff0d,
            '\t' => 0xff09,
            c if c.is_ascii() => c as u32,
            c => 0x0100_0000 | (c as u32),
        };
        if let Some((kc, needs_shift)) = find_keycode_with_shift(conn, keysym) {
            if needs_shift && let Some(sk) = shift {
                let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, sk, 0, root, 0, 0, 0);
            }
            let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, kc, 0, root, 0, 0, 0);
            let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, kc, 0, root, 0, 0, 0);
            if needs_shift && let Some(sk) = shift {
                let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, sk, 0, root, 0, 0, 0);
            }
            let _ = conn.flush();
            thread::sleep(Duration::from_millis(2));
        }
    }
    if press_enter && let Some(enter_kc) = find_keycode(conn, 0xff0d) {
        let _ = conn.xtest_fake_input(KEY_PRESS_EVENT, enter_kc, 0, root, 0, 0, 0);
        let _ = conn.xtest_fake_input(KEY_RELEASE_EVENT, enter_kc, 0, root, 0, 0, 0);
        let _ = conn.flush();
    }
}

fn find_keycode_with_shift(conn: &RustConnection, target_keysym: u32) -> Option<(u8, bool)> {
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
        if chunk[0] == target_keysym {
            return Some((min + idx as u8, false));
        }
        if chunk.len() > 1 && chunk[1] == target_keysym {
            return Some((min + idx as u8, true));
        }
    }
    None
}

/// Pastes `text` into the currently focused X11 window:
/// 1. Waits until physical modifier keys are released.
/// 2. Saves ALL clipboard formats (including images). If saving fails, leaves the
///    clipboard untouched and types via `XTEST` fallback.
/// 3. Temporarily serves the dictated text, sends `Ctrl+V` (`Ctrl+Shift+V` for terminals),
///    waits for delivery, then restores ALL saved formats indefinitely (until `SelectionClear`).
pub fn inject_text(text: &str, press_enter: bool) -> Result<InjectReport, PlatformError> {
    if text.is_empty() && !press_enter {
        return Ok(InjectReport::default());
    }
    let t_start = Instant::now();
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    let root = conn.setup().roots[screen_num].root;
    let info = active_app_info().unwrap_or_default();
    let clipboard = intern(&conn, "CLIPBOARD")?;
    let targets = intern(&conn, "TARGETS")?;
    let utf8 = intern(&conn, "UTF8_STRING")?;

    // Wait until hotkey modifiers are physically released.
    wait_for_modifiers_released(&conn, Duration::from_millis(600));

    // Preserve ALL clipboard formats; if clipboard cannot be safely saved, do NOT clobber it!
    let saved = match snapshot_all_clipboard_formats(&conn, root, clipboard) {
        Ok(snap) => snap,
        Err(()) => {
            tracing::warn!(
                target_win = format_args!("0x{:x}", info.window_id),
                target_class = %info.app_id,
                is_terminal = info.is_terminal,
                "clipboard snapshot failed; falling back to XTEST typing"
            );
            type_text_xtest(&conn, root, text, press_enter);
            return Ok(InjectReport {
                clipboard_requested: true,
                target_window: info.window_id,
                fallback_typed: true,
            });
        }
    };
    let saved_formats = saved.as_ref().map_or(0, |s| s.formats.len());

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
    // Allow X server / window manager to settle selection ownership before sending Ctrl+V.
    thread::sleep(Duration::from_millis(15));

    // Synthesize Ctrl+V (or Ctrl+Shift+V for terminals).
    let shortcut_label = if info.is_terminal {
        "Ctrl+Shift+V"
    } else {
        "Ctrl+V"
    };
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
    let hard_deadline = Instant::now() + Duration::from_millis(600);
    let mut serve_until = Instant::now() + Duration::from_millis(320);
    let mut lost_owner = false;
    let mut targets_served = 0u32;
    let mut data_served = 0u32;
    while Instant::now() < serve_until && Instant::now() < hard_deadline {
        if let Ok(Some(ev)) = conn.poll_for_event() {
            match ev {
                Event::SelectionRequest(req) => {
                    let prop = if req.property == 0 {
                        req.target
                    } else {
                        req.property
                    };
                    let ok = if req.target == targets {
                        let res = conn
                            .change_property32(
                                PropMode::REPLACE,
                                req.requestor,
                                prop,
                                AtomEnum::ATOM,
                                &[targets, utf8, AtomEnum::STRING.into()],
                            )
                            .is_ok();
                        if res {
                            targets_served += 1;
                            // Give slower clients extra time to request UTF8_STRING after TARGETS.
                            serve_until =
                                (Instant::now() + Duration::from_millis(200)).min(hard_deadline);
                        }
                        res
                    } else if req.target == utf8 || req.target == AtomEnum::STRING.into() {
                        let res = conn
                            .change_property8(
                                PropMode::REPLACE,
                                req.requestor,
                                prop,
                                req.target,
                                text.as_bytes(),
                            )
                            .is_ok();
                        if res {
                            data_served += 1;
                        }
                        res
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

    // Restore ALL saved clipboard formats indefinitely until another app claims CLIPBOARD.
    if !lost_owner && let Some(snap) = saved {
        let _ = set_clipboard_formats(snap.formats);
    }

    let clipboard_requested = data_served > 0 || lost_owner;
    let elapsed_ms = t_start.elapsed().as_millis() as u64;
    if clipboard_requested {
        tracing::info!(
            target_win = format_args!("0x{:x}", info.window_id),
            target_class = %info.app_id,
            is_terminal = info.is_terminal,
            saved_formats,
            shortcut = shortcut_label,
            targets_served,
            data_served,
            lost_owner,
            elapsed_ms,
            "paste completed"
        );
    } else {
        tracing::warn!(
            target_win = format_args!("0x{:x}", info.window_id),
            target_class = %info.app_id,
            is_terminal = info.is_terminal,
            saved_formats,
            shortcut = shortcut_label,
            targets_served,
            data_served,
            lost_owner,
            elapsed_ms,
            "target app did not request clipboard payload"
        );
    }

    Ok(InjectReport {
        clipboard_requested,
        target_window: info.window_id,
        fallback_typed: false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn meta_targets_are_filtered_and_images_kept() {
        assert!(is_meta_target_name("TARGETS"));
        assert!(is_meta_target_name("SAVE_TARGETS"));
        assert!(is_meta_target_name("TIMESTAMP"));
        assert!(!is_meta_target_name("image/png"));
        assert!(!is_meta_target_name("UTF8_STRING"));
        assert!(!is_meta_target_name("text/html"));
    }

    #[test]
    fn keymap_modifier_detection_checks_exact_bits() {
        let mut map = [0u8; 32];
        assert!(!keymap_has_any_pressed(&map, &[37, 64]));
        // Set keycode 37 (Control_L on standard X11).
        map[37 / 8] |= 1u8 << (37 % 8);
        assert!(keymap_has_any_pressed(&map, &[37, 64]));
        assert!(!keymap_has_any_pressed(&map, &[64]));
    }

    #[test]
    fn multi_format_clipboard_roundtrip_preserves_png_and_text_on_x11() {
        if std::env::var_os("DISPLAY").is_none() {
            return;
        }
        let Ok((conn, screen_num)) = x11rb::connect(None) else {
            return;
        };
        let root = conn.setup().roots[screen_num].root;
        let clipboard = intern(&conn, "CLIPBOARD").unwrap();
        let png_atom = intern(&conn, "image/png").unwrap();
        let utf8_atom = intern(&conn, "UTF8_STRING").unwrap();

        let png_bytes = vec![0x89u8, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 1, 2, 3, 4];
        let text_bytes = "Govor PNG test čćžšđ".as_bytes().to_vec();

        // Save real clipboard so we don't disturb the user's desktop clipboard.
        let prev = snapshot_all_clipboard_formats(&conn, root, clipboard)
            .ok()
            .flatten();

        set_clipboard_formats(vec![
            (png_atom, png_bytes.clone()),
            (utf8_atom, text_bytes.clone()),
        ])
        .unwrap();

        let snap = snapshot_all_clipboard_formats(&conn, root, clipboard)
            .unwrap()
            .expect("clipboard snapshot should exist");
        let got_png = snap
            .formats
            .iter()
            .find(|(a, _)| *a == png_atom)
            .map(|(_, b)| b.clone());
        let got_txt = snap
            .formats
            .iter()
            .find(|(a, _)| *a == utf8_atom)
            .map(|(_, b)| b.clone());

        // Restore user's original clipboard right away.
        if let Some(p) = prev {
            let _ = set_clipboard_formats(p.formats);
        }

        assert_eq!(got_png, Some(png_bytes));
        assert_eq!(got_txt, Some(text_bytes));
    }
}
