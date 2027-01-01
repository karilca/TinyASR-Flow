use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_core::config::ShortcutBinding;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_ESCAPE,
    VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED,
    LLMHF_INJECTED, MSG, MSLLHOOKSTRUCT, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_XBUTTONDOWN, WM_XBUTTONUP,
};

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

struct HookState {
    tx: Sender<HotkeyEvent>,
    bindings: Bindings,
    ctrl_l: bool,
    ctrl_r: bool,
    alt_l: bool,
    alt_gr: bool,
    shift_l: bool,
    shift_r: bool,
    meta_l: bool,
    meta_r: bool,
    ptt_down: bool,
    ptt_trigger: Option<String>,
    cmd_down: bool,
    cmd_trigger: Option<String>,
    last_ptt_tap: Option<Instant>,
    activity_seq: Arc<AtomicU64>,
    suppress_activity: Arc<AtomicBool>,
}

impl HookState {
    fn ctrl(&self) -> bool {
        self.ctrl_l || self.ctrl_r
    }

    fn shift(&self) -> bool {
        self.shift_l || self.shift_r
    }

    fn meta(&self) -> bool {
        self.meta_l || self.meta_r
    }

    fn mods_match(&self, b: &ShortcutBinding) -> bool {
        !self.alt_gr
            && self.ctrl() == b.ctrl
            && self.alt_l == b.alt
            && self.shift() == b.shift
            && self.meta() == b.meta
    }

    fn key_matches(&self, b: &ShortcutBinding, token: &str) -> bool {
        if !self.mods_match(b) {
            return false;
        }
        if b.key.trim().is_empty() {
            token.is_empty()
        } else {
            b.key.trim().eq_ignore_ascii_case(token)
        }
    }

    fn bump_activity(&self) {
        if !self.suppress_activity.load(Ordering::Relaxed) {
            self.activity_seq.fetch_add(1, Ordering::Relaxed);
        }
    }
}

static HOOK_STATE: Mutex<Option<HookState>> = Mutex::new(None);

fn vk_to_token(vk: u16) -> Option<String> {
    match vk {
        0x20 => Some("Space".to_string()),
        0x0D => Some("Return".to_string()),
        0x09 => Some("Tab".to_string()),
        0x1B => Some("Escape".to_string()),
        0x41..=0x5A => Some(((vk as u8) as char).to_string()),
        0x30..=0x39 => Some(((vk as u8) as char).to_string()),
        0x70..=0x87 => Some(format!("F{}", vk - 0x6F)),
        _ => None,
    }
}

/// Sends a harmless unassigned virtual key while Win is down so releasing Ctrl+Win
/// does not pop open the Windows Start menu.
pub fn suppress_start_menu_mask() {
    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0xE8),
                    wScan: 0,
                    dwFlags: Default::default(),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(0xE8),
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];
    // SAFETY: `inputs` is a valid stack-allocated array of `INPUT` structs passed to `SendInput`.
    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

fn handle_trigger_down(st: &mut HookState, token: &str, is_modifier_event: bool) -> bool {
    let now = Instant::now();
    let b = st.bindings.clone();

    if !st.ptt_down {
        let ptt_hit = if b.ptt.key.trim().is_empty() {
            is_modifier_event && st.mods_match(&b.ptt)
        } else {
            !is_modifier_event && st.key_matches(&b.ptt, token)
        };
        if ptt_hit {
            if b.double_tap_hands_free
                && st
                    .last_ptt_tap
                    .is_some_and(|t| now.duration_since(t) <= Duration::from_millis(350))
            {
                st.last_ptt_tap = None;
                let _ = st.tx.send(HotkeyEvent::HandsFreeToggle);
            } else {
                st.ptt_down = true;
                st.ptt_trigger = Some(if is_modifier_event {
                    String::new()
                } else {
                    token.to_string()
                });
                st.last_ptt_tap = Some(now);
                if st.meta() {
                    suppress_start_menu_mask();
                }
                let _ = st.tx.send(HotkeyEvent::PushToTalkDown);
            }
            return true;
        }
    }

    if !st.cmd_down {
        let cmd_hit = if b.command_mode.key.trim().is_empty() {
            is_modifier_event && st.mods_match(&b.command_mode)
        } else {
            !is_modifier_event && st.key_matches(&b.command_mode, token)
        };
        if cmd_hit {
            st.cmd_down = true;
            st.cmd_trigger = Some(if is_modifier_event {
                String::new()
            } else {
                token.to_string()
            });
            if st.meta() {
                suppress_start_menu_mask();
            }
            let _ = st.tx.send(HotkeyEvent::CommandModeDown);
            return true;
        }
    }

    if !is_modifier_event {
        if b.hands_free
            .as_ref()
            .is_some_and(|hf| st.key_matches(hf, token))
        {
            let _ = st.tx.send(HotkeyEvent::HandsFreeToggle);
            return true;
        }
        if st.key_matches(&b.paste_last, token) {
            let _ = st.tx.send(HotkeyEvent::PasteLast);
            return true;
        }
        if b.switch_language
            .as_ref()
            .is_some_and(|sl| st.key_matches(sl, token))
        {
            let _ = st.tx.send(HotkeyEvent::SwitchLanguage);
            return true;
        }
    }
    false
}

fn handle_trigger_up(st: &mut HookState, token: &str, is_modifier_event: bool) {
    let b = st.bindings.clone();
    if st.ptt_down {
        let release = if st.ptt_trigger.as_deref().is_some_and(str::is_empty) {
            is_modifier_event && !st.mods_match(&b.ptt)
        } else {
            !is_modifier_event
                && st
                    .ptt_trigger
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(token))
        };
        if release {
            st.ptt_down = false;
            st.ptt_trigger = None;
            let _ = st.tx.send(HotkeyEvent::PushToTalkUp);
        }
    }
    if st.cmd_down {
        let release = if st.cmd_trigger.as_deref().is_some_and(str::is_empty) {
            is_modifier_event && !st.mods_match(&b.command_mode)
        } else {
            !is_modifier_event
                && st
                    .cmd_trigger
                    .as_deref()
                    .is_some_and(|t| t.eq_ignore_ascii_case(token))
        };
        if release {
            st.cmd_down = false;
            st.cmd_trigger = None;
            let _ = st.tx.send(HotkeyEvent::CommandModeUp);
        }
    }
}

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Hook callback follows Win32 WH_KEYBOARD_LL contract; forwards fast and never blocks.
    unsafe {
        if code >= 0 && lparam.0 != 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            if (kb.flags.0 & LLKHF_INJECTED.0) == 0
                && let Ok(mut guard) = HOOK_STATE.try_lock()
                && let Some(ref mut st) = *guard
            {
                let is_down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
                let is_up = wparam.0 as u32 == WM_KEYUP || wparam.0 as u32 == WM_SYSKEYUP;
                let vk = kb.vkCode as u16;
                let mut is_mod = false;

                if vk == VK_LCONTROL.0 || vk == VK_CONTROL.0 {
                    st.ctrl_l = is_down;
                    is_mod = true;
                } else if vk == VK_RCONTROL.0 {
                    st.ctrl_r = is_down;
                    is_mod = true;
                } else if vk == VK_LSHIFT.0 || vk == VK_SHIFT.0 {
                    st.shift_l = is_down;
                    is_mod = true;
                } else if vk == VK_RSHIFT.0 {
                    st.shift_r = is_down;
                    is_mod = true;
                } else if vk == VK_LMENU.0 {
                    st.alt_l = is_down;
                    is_mod = true;
                } else if vk == VK_RMENU.0 {
                    // Croatian AltGr arrives as Ctrl+RMenu; never trigger shortcuts on AltGr.
                    st.alt_gr = is_down;
                    is_mod = true;
                } else if vk == VK_LWIN.0 {
                    st.meta_l = is_down;
                    is_mod = true;
                } else if vk == VK_RWIN.0 {
                    st.meta_r = is_down;
                    is_mod = true;
                } else if vk == VK_ESCAPE.0 && is_down {
                    st.bump_activity();
                    let _ = st.tx.send(HotkeyEvent::Cancel);
                    return CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam);
                }

                let token = vk_to_token(vk).unwrap_or_default();
                if is_down {
                    let matched = handle_trigger_down(st, &token, is_mod);
                    if !is_mod && !matched {
                        // Count every non-modifier, non-shortcut key (including unmapped keys).
                        st.bump_activity();
                    }
                } else if is_up {
                    handle_trigger_up(st, &token, is_mod);
                }
            }
        }
        CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam)
    }
}

unsafe extern "system" fn mouse_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Hook callback follows Win32 WH_MOUSE_LL contract; forwards fast and never blocks.
    unsafe {
        if code >= 0 && lparam.0 != 0 {
            let ms = &*(lparam.0 as *const MSLLHOOKSTRUCT);
            if (ms.flags & LLMHF_INJECTED) == 0
                && let Ok(mut guard) = HOOK_STATE.try_lock()
                && let Some(ref mut st) = *guard
            {
                let msg = wparam.0 as u32;
                let xbtn = ((ms.mouseData >> 16) & 0xffff) as u16;
                match msg {
                    WM_LBUTTONDOWN | WM_RBUTTONDOWN => st.bump_activity(),
                    WM_MBUTTONDOWN => {
                        if !handle_trigger_down(st, "Mouse3", false) {
                            st.bump_activity();
                        }
                    }
                    WM_MBUTTONUP => handle_trigger_up(st, "Mouse3", false),
                    WM_XBUTTONDOWN => {
                        let name = if xbtn == 1 { "Mouse4" } else { "Mouse5" };
                        if !handle_trigger_down(st, name, false) {
                            st.bump_activity();
                        }
                    }
                    WM_XBUTTONUP => {
                        let name = if xbtn == 1 { "Mouse4" } else { "Mouse5" };
                        handle_trigger_up(st, name, false);
                    }
                    _ => {}
                }
            }
        }
        CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam)
    }
}

pub struct WindowsHotkeyListener {
    rx: Receiver<HotkeyEvent>,
    shared: Arc<Mutex<Bindings>>,
    activity_seq: Arc<AtomicU64>,
    suppress_activity: Arc<AtomicBool>,
}

impl WindowsHotkeyListener {
    pub fn start(
        ptt: ShortcutBinding,
        hands_free: Option<ShortcutBinding>,
        double_tap_hands_free: bool,
        command_mode: ShortcutBinding,
        paste_last: ShortcutBinding,
        switch_language: Option<ShortcutBinding>,
    ) -> Result<Self, PlatformError> {
        let (tx, rx) = unbounded();
        let bindings = Bindings {
            ptt,
            hands_free,
            double_tap_hands_free,
            command_mode,
            paste_last,
            switch_language,
        };
        let shared = Arc::new(Mutex::new(bindings.clone()));
        let activity_seq = Arc::new(AtomicU64::new(0));
        let suppress_activity = Arc::new(AtomicBool::new(false));
        if let Ok(mut g) = HOOK_STATE.lock() {
            *g = Some(HookState {
                tx,
                bindings,
                ctrl_l: false,
                ctrl_r: false,
                alt_l: false,
                alt_gr: false,
                shift_l: false,
                shift_r: false,
                meta_l: false,
                meta_r: false,
                ptt_down: false,
                ptt_trigger: None,
                cmd_down: false,
                cmd_trigger: None,
                last_ptt_tap: None,
                activity_seq: Arc::clone(&activity_seq),
                suppress_activity: Arc::clone(&suppress_activity),
            });
        }
        thread::Builder::new()
            .name("govor-win-hooks".to_string())
            .spawn(move || {
                // SAFETY: Installs WH_KEYBOARD_LL and WH_MOUSE_LL hooks on a dedicated message-loop thread.
                unsafe {
                    let Ok(kb_hook) =
                        SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0)
                    else {
                        return;
                    };
                    let ms_hook = SetWindowsHookExW(WH_MOUSE_LL, Some(mouse_proc), None, 0).ok();
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(kb_hook);
                    if let Some(mh) = ms_hook {
                        let _ = UnhookWindowsHookEx(mh);
                    }
                }
            })
            .map_err(|e| PlatformError::Other(e.to_string()))?;

        Ok(Self {
            rx,
            shared,
            activity_seq,
            suppress_activity,
        })
    }

    pub fn activity_seq(&self) -> u64 {
        self.activity_seq.load(Ordering::Relaxed)
    }

    pub fn set_suppress_activity(&self, suppress: bool) {
        self.suppress_activity.store(suppress, Ordering::Relaxed);
    }
}

impl HotkeyListener for WindowsHotkeyListener {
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
        let bindings = Bindings {
            ptt,
            hands_free,
            double_tap_hands_free,
            command_mode,
            paste_last,
            switch_language,
        };
        if let Ok(mut s) = self.shared.lock() {
            *s = bindings.clone();
        }
        if let Ok(mut g) = HOOK_STATE.lock()
            && let Some(ref mut st) = *g
        {
            st.bindings = bindings;
        }
    }
}
