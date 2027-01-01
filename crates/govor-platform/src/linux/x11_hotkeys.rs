use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, unbounded};
use govor_core::config::ShortcutBinding;
use tracing::{debug, warn};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xinput::{self, ConnectionExt as _, EventMask, XIEventMask};
use x11rb::protocol::xproto::ConnectionExt as _;

use crate::{HotkeyEvent, HotkeyListener, PlatformError};

#[derive(Clone)]
struct Bindings {
    ptt: ShortcutBinding,
    hands_free: Option<ShortcutBinding>,
    double_tap_hands_free: bool,
    command_mode: ShortcutBinding,
    paste_last: ShortcutBinding,
    switch_language: Option<ShortcutBinding>,
}

/// Pure-Rust XInput2 global hotkey & mouse-button listener.
/// Filters X11 auto-repeat events and strictly separates `Alt_L` from `AltGr` (`ISO_Level3_Shift`).
pub struct X11HotkeyListener {
    rx: Receiver<HotkeyEvent>,
    bindings: Arc<Mutex<Bindings>>,
    user_activity_seq: Arc<AtomicU64>,
    suppress_activity: Arc<AtomicBool>,
}

impl X11HotkeyListener {
    pub fn start(
        ptt: ShortcutBinding,
        hands_free: Option<ShortcutBinding>,
        double_tap_hands_free: bool,
        command_mode: ShortcutBinding,
        paste_last: ShortcutBinding,
        switch_language: Option<ShortcutBinding>,
    ) -> Result<Self, PlatformError> {
        let bindings = Arc::new(Mutex::new(Bindings {
            ptt,
            hands_free,
            double_tap_hands_free,
            command_mode,
            paste_last,
            switch_language,
        }));
        let user_activity_seq = Arc::new(AtomicU64::new(0));
        let suppress_activity = Arc::new(AtomicBool::new(false));
        let bindings_bg = Arc::clone(&bindings);
        let activity_bg = Arc::clone(&user_activity_seq);
        let suppress_bg = Arc::clone(&suppress_activity);
        let (tx, rx) = unbounded();

        thread::Builder::new()
            .name("govor-x11-hotkeys".to_string())
            .spawn(move || {
                if let Err(e) = run_loop(bindings_bg, activity_bg, suppress_bg, tx) {
                    warn!(%e, "X11 hotkey listener stopped");
                }
            })
            .map_err(|e| PlatformError::Other(e.to_string()))?;

        Ok(Self {
            rx,
            bindings,
            user_activity_seq,
            suppress_activity,
        })
    }

    pub fn activity_seq(&self) -> u64 {
        self.user_activity_seq.load(Ordering::Relaxed)
    }

    pub fn set_suppress_activity(&self, suppress: bool) {
        self.suppress_activity.store(suppress, Ordering::Relaxed);
    }
}

impl HotkeyListener for X11HotkeyListener {
    fn receiver(&self) -> &Receiver<HotkeyEvent> {
        &self.rx
    }

    fn update_bindings(
        &self,
        ptt: ShortcutBinding,
        hands_free: Option<ShortcutBinding>,
        double_tap_hands_free: bool,
        command_mode: ShortcutBinding,
        paste_last: ShortcutBinding,
        switch_language: Option<ShortcutBinding>,
    ) {
        let mut g = self.bindings.lock().unwrap_or_else(|e| e.into_inner());
        *g = Bindings {
            ptt,
            hands_free,
            double_tap_hands_free,
            command_mode,
            paste_last,
            switch_language,
        };
    }
}

#[derive(Default)]
struct ModState {
    ctrl: bool,
    alt_l: bool,
    alt_gr: bool,
    shift: bool,
    meta: bool,
}

impl ModState {
    fn matches(&self, b: &ShortcutBinding, key_name: &str) -> bool {
        // Never trigger Alt-based shortcuts when AltGr (Croatian @ { [ €) is held.
        if self.alt_gr && b.alt {
            return false;
        }
        self.ctrl == b.ctrl
            && self.alt_l == b.alt
            && self.shift == b.shift
            && self.meta == b.meta
            && b.key.eq_ignore_ascii_case(key_name)
    }
}

fn build_keycode_map(conn: &impl Connection) -> HashMap<u8, String> {
    let setup = conn.setup();
    let min = setup.min_keycode;
    let max = setup.max_keycode;
    let mut map = HashMap::new();
    let Ok(cookie) = conn.get_keyboard_mapping(min, max - min + 1) else {
        return map;
    };
    let Ok(reply) = cookie.reply() else {
        return map;
    };
    let per = reply.keysyms_per_keycode as usize;
    if per == 0 {
        return map;
    }
    for (idx, chunk) in reply.keysyms.chunks(per).enumerate() {
        let keycode = min + idx as u8;
        let sym = chunk[0];
        let name = keysym_to_name(sym);
        if let Some(n) = name {
            map.insert(keycode, n.to_string());
        }
    }
    map
}

fn keysym_to_name(sym: u32) -> Option<&'static str> {
    match sym {
        0x0020 => Some("Space"),
        0xff1b => Some("Escape"),
        0xffe3 | 0xffe4 => Some("Ctrl"),
        0xffe9 => Some("AltL"),
        0xffea | 0xfe03 => Some("AltGr"),
        0xffe1 | 0xffe2 => Some("Shift"),
        0xffeb | 0xffec => Some("Meta"),
        0x0061 | 0x0041 => Some("A"),
        0x0062 | 0x0042 => Some("B"),
        0x0063 | 0x0043 => Some("C"),
        0x0064 | 0x0044 => Some("D"),
        0x0065 | 0x0045 => Some("E"),
        0x0066 | 0x0046 => Some("F"),
        0x0067 | 0x0047 => Some("G"),
        0x0068 | 0x0048 => Some("H"),
        0x0069 | 0x0049 => Some("I"),
        0x006a | 0x004a => Some("J"),
        0x006b | 0x004b => Some("K"),
        0x006c | 0x004c => Some("L"),
        0x006d | 0x004d => Some("M"),
        0x006e | 0x004e => Some("N"),
        0x006f | 0x004f => Some("O"),
        0x0070 | 0x0050 => Some("P"),
        0x0071 | 0x0051 => Some("Q"),
        0x0072 | 0x0052 => Some("R"),
        0x0073 | 0x0053 => Some("S"),
        0x0074 | 0x0054 => Some("T"),
        0x0075 | 0x0055 => Some("U"),
        0x0076 | 0x0056 => Some("V"),
        0x0077 | 0x0057 => Some("W"),
        0x0078 | 0x0058 => Some("X"),
        0x0079 | 0x0059 => Some("Y"),
        0x007a | 0x005a => Some("Z"),
        0xffbe => Some("F1"),
        0xffbf => Some("F2"),
        0xffc0 => Some("F3"),
        0xffc1 => Some("F4"),
        0xffc2 => Some("F5"),
        0xffc3 => Some("F6"),
        0xffc4 => Some("F7"),
        0xffc5 => Some("F8"),
        0xffc6 => Some("F9"),
        0xffc7 => Some("F10"),
        0xffc8 => Some("F11"),
        0xffc9 => Some("F12"),
        _ => None,
    }
}

fn button_to_name(detail: u32) -> Option<&'static str> {
    match detail {
        8 => Some("Mouse4"),
        9 => Some("Mouse5"),
        2 => Some("MouseMiddle"),
        _ => None,
    }
}

/// Returns whether a raw key press counts as user typing/navigation activity
/// that should reset consecutive-dictation spacing.
/// Skips modifiers, our own matched shortcuts, and suppressed synthetic keys.
/// Counts every other key, including unmapped keys (Enter, Backspace, Delete,
/// arrows, digits, punctuation, Croatian diacritics `č ć ž š đ`) and Escape.
pub(crate) fn should_count_key_activity(
    mapped_name: Option<&str>,
    matched_shortcut: bool,
    suppressed: bool,
) -> bool {
    if suppressed || matched_shortcut {
        return false;
    }
    !matches!(
        mapped_name,
        Some("Ctrl" | "AltL" | "AltGr" | "Shift" | "Meta")
    )
}

fn run_loop(
    bindings: Arc<Mutex<Bindings>>,
    user_activity_seq: Arc<AtomicU64>,
    suppress_activity: Arc<AtomicBool>,
    tx: crossbeam_channel::Sender<HotkeyEvent>,
) -> Result<(), PlatformError> {
    let (conn, screen_num) =
        x11rb::connect(None).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    let root = conn.setup().roots[screen_num].root;
    conn.xinput_xi_query_version(2, 2)
        .map_err(|e| PlatformError::Unavailable(e.to_string()))?
        .reply()
        .map_err(|e| PlatformError::Unavailable(e.to_string()))?;

    let mask = XIEventMask::RAW_KEY_PRESS
        | XIEventMask::RAW_KEY_RELEASE
        | XIEventMask::RAW_BUTTON_PRESS
        | XIEventMask::RAW_BUTTON_RELEASE;
    conn.xinput_xi_select_events(
        root,
        &[EventMask {
            deviceid: xinput::Device::ALL_MASTER.into(),
            mask: vec![mask],
        }],
    )
    .map_err(|e| PlatformError::Unavailable(e.to_string()))?;
    conn.flush()
        .map_err(|e| PlatformError::Unavailable(e.to_string()))?;

    let keymap = build_keycode_map(&conn);
    let mut mods = ModState::default();
    let mut last_release: HashMap<u32, Instant> = HashMap::new();
    let mut ptt_active = false;
    let mut ptt_key: Option<String> = None;
    let mut cmd_active = false;
    let mut cmd_key: Option<String> = None;
    let mut last_ptt_tap: Option<Instant> = None;

    debug!("XInput2 global hotkey listener started");

    loop {
        match conn.wait_for_event() {
            Ok(ev) => {
                let now = Instant::now();
                let b = bindings.lock().unwrap_or_else(|e| e.into_inner()).clone();
                match ev {
                    Event::XinputRawKeyPress(e) => {
                        // Filter X11 auto-repeat (< 8 ms between release and press of same key).
                        if let Some(prev) = last_release.get(&e.detail)
                            && now.duration_since(*prev) < Duration::from_millis(8)
                        {
                            continue;
                        }
                        let suppressed = suppress_activity.load(Ordering::Relaxed);
                        let Some(name) = keymap.get(&((e.detail & 0xff) as u8)) else {
                            if should_count_key_activity(None, false, suppressed) {
                                user_activity_seq.fetch_add(1, Ordering::Relaxed);
                            }
                            continue;
                        };
                        match name.as_str() {
                            "Ctrl" => mods.ctrl = true,
                            "AltL" => mods.alt_l = true,
                            "AltGr" => mods.alt_gr = true,
                            "Shift" => mods.shift = true,
                            "Meta" => mods.meta = true,
                            "Escape" => {
                                if should_count_key_activity(Some("Escape"), false, suppressed) {
                                    user_activity_seq.fetch_add(1, Ordering::Relaxed);
                                }
                                let _ = tx.send(HotkeyEvent::Cancel);
                            }
                            other => {
                                let matched = if !ptt_active && mods.matches(&b.ptt, other) {
                                    if b.double_tap_hands_free
                                        && last_ptt_tap.is_some_and(|t| {
                                            now.duration_since(t) <= Duration::from_millis(350)
                                        })
                                    {
                                        last_ptt_tap = None;
                                        let _ = tx.send(HotkeyEvent::HandsFreeToggle);
                                    } else {
                                        ptt_active = true;
                                        ptt_key = Some(other.to_string());
                                        last_ptt_tap = Some(now);
                                        let _ = tx.send(HotkeyEvent::PushToTalkDown);
                                    }
                                    true
                                } else if !cmd_active && mods.matches(&b.command_mode, other) {
                                    cmd_active = true;
                                    cmd_key = Some(other.to_string());
                                    let _ = tx.send(HotkeyEvent::CommandModeDown);
                                    true
                                } else if b
                                    .hands_free
                                    .as_ref()
                                    .is_some_and(|hf| mods.matches(hf, other))
                                {
                                    let _ = tx.send(HotkeyEvent::HandsFreeToggle);
                                    true
                                } else if mods.matches(&b.paste_last, other) {
                                    let _ = tx.send(HotkeyEvent::PasteLast);
                                    true
                                } else if b
                                    .switch_language
                                    .as_ref()
                                    .is_some_and(|sl| mods.matches(sl, other))
                                {
                                    let _ = tx.send(HotkeyEvent::SwitchLanguage);
                                    true
                                } else {
                                    false
                                };
                                if should_count_key_activity(Some(other), matched, suppressed) {
                                    user_activity_seq.fetch_add(1, Ordering::Relaxed);
                                }
                            }
                        }
                    }
                    Event::XinputRawKeyRelease(e) => {
                        last_release.insert(e.detail, now);
                        let Some(name) = keymap.get(&((e.detail & 0xff) as u8)) else {
                            continue;
                        };
                        match name.as_str() {
                            "Ctrl" => mods.ctrl = false,
                            "AltL" => mods.alt_l = false,
                            "AltGr" => mods.alt_gr = false,
                            "Shift" => mods.shift = false,
                            "Meta" => mods.meta = false,
                            other => {
                                if ptt_active && ptt_key.as_deref() == Some(other) {
                                    ptt_active = false;
                                    ptt_key = None;
                                    let _ = tx.send(HotkeyEvent::PushToTalkUp);
                                }
                                if cmd_active && cmd_key.as_deref() == Some(other) {
                                    cmd_active = false;
                                    cmd_key = None;
                                    let _ = tx.send(HotkeyEvent::CommandModeUp);
                                }
                            }
                        }
                    }
                    Event::XinputRawButtonPress(e) => {
                        let Some(btn_name) = button_to_name(e.detail) else {
                            if !suppress_activity.load(Ordering::Relaxed) {
                                user_activity_seq.fetch_add(1, Ordering::Relaxed);
                            }
                            continue;
                        };
                        if !ptt_active && mods.matches(&b.ptt, btn_name) {
                            ptt_active = true;
                            ptt_key = Some(btn_name.to_string());
                            let _ = tx.send(HotkeyEvent::PushToTalkDown);
                        } else if b
                            .hands_free
                            .as_ref()
                            .is_some_and(|hf| mods.matches(hf, btn_name))
                        {
                            let _ = tx.send(HotkeyEvent::HandsFreeToggle);
                        } else if !suppress_activity.load(Ordering::Relaxed) {
                            user_activity_seq.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Event::XinputRawButtonRelease(e) => {
                        let Some(btn_name) = button_to_name(e.detail) else {
                            continue;
                        };
                        if ptt_active && ptt_key.as_deref() == Some(btn_name) {
                            ptt_active = false;
                            ptt_key = None;
                            let _ = tx.send(HotkeyEvent::PushToTalkUp);
                        }
                    }
                    _ => {}
                }
            }
            Err(e) => return Err(PlatformError::Other(e.to_string())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activity_counts_unmapped_and_escape_keys_but_skips_mods_and_shortcuts() {
        assert!(should_count_key_activity(None, false, false));
        assert!(should_count_key_activity(Some("A"), false, false));
        assert!(should_count_key_activity(Some("Escape"), false, false));
        for m in ["Ctrl", "AltL", "AltGr", "Shift", "Meta"] {
            assert!(!should_count_key_activity(Some(m), false, false));
        }
        assert!(!should_count_key_activity(Some("Space"), true, false));
        assert!(!should_count_key_activity(None, false, true));
        assert!(!should_count_key_activity(Some("V"), false, true));
    }
}
