use std::sync::{Arc, Mutex};
use std::thread;

use crossbeam_channel::{Receiver, Sender, unbounded};
use govor_core::config::ShortcutBinding;
use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL, VK_ESCAPE,
    VK_LMENU, VK_LWIN, VK_RMENU, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, HHOOK, KBDLLHOOKSTRUCT, LLKHF_INJECTED, MSG,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP,
    WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use crate::{HotkeyEvent, HotkeyListener, PlatformError};

#[derive(Clone)]
struct HookState {
    tx: Sender<HotkeyEvent>,
    ptt: ShortcutBinding,
    ctrl: bool,
    alt_l: bool,
    alt_gr: bool,
    shift: bool,
    meta: bool,
    ptt_down: bool,
}

static HOOK_STATE: Mutex<Option<HookState>> = Mutex::new(None);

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

unsafe extern "system" fn keyboard_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Hook callback follows Win32 WH_KEYBOARD_LL contract; forwards fast and never blocks.
    unsafe {
        if code >= 0 && lparam.0 != 0 {
            let kb = &*(lparam.0 as *const KBDLLHOOKSTRUCT);
            // Ignore events we synthesized ourselves.
            if (kb.flags.0 & LLKHF_INJECTED.0) == 0
                && let Ok(mut guard) = HOOK_STATE.try_lock()
                && let Some(ref mut st) = *guard
            {
                let is_down = wparam.0 as u32 == WM_KEYDOWN || wparam.0 as u32 == WM_SYSKEYDOWN;
                let is_up = wparam.0 as u32 == WM_KEYUP || wparam.0 as u32 == WM_SYSKEYUP;
                let vk = kb.vkCode as u16;
                if vk == VK_CONTROL.0 {
                    st.ctrl = is_down;
                } else if vk == VK_LMENU.0 {
                    st.alt_l = is_down;
                } else if vk == VK_RMENU.0 {
                    // Croatian AltGr arrives as Ctrl+RMenu; never trigger shortcuts on AltGr.
                    st.alt_gr = is_down;
                } else if vk == VK_SHIFT.0 {
                    st.shift = is_down;
                } else if vk == VK_LWIN.0 || vk == VK_RWIN.0 {
                    st.meta = is_down;
                } else if vk == VK_ESCAPE.0 && is_down {
                    let _ = st.tx.send(HotkeyEvent::Cancel);
                }

                let want_ptt = !st.alt_gr
                    && st.ctrl == st.ptt.ctrl
                    && st.alt_l == st.ptt.alt
                    && st.shift == st.ptt.shift
                    && st.meta == st.ptt.meta;
                if st.ptt.key.is_empty() {
                    if want_ptt && !st.ptt_down && is_down {
                        st.ptt_down = true;
                        suppress_start_menu_mask();
                        let _ = st.tx.send(HotkeyEvent::PushToTalkDown);
                    } else if st.ptt_down && is_up && !want_ptt {
                        st.ptt_down = false;
                        let _ = st.tx.send(HotkeyEvent::PushToTalkUp);
                    }
                }
            }
        }
        CallNextHookEx(Some(HHOOK::default()), code, wparam, lparam)
    }
}

pub struct WindowsHotkeyListener {
    rx: Receiver<HotkeyEvent>,
    shared: Arc<Mutex<ShortcutBinding>>,
}

impl WindowsHotkeyListener {
    pub fn start(ptt: ShortcutBinding) -> Result<Self, PlatformError> {
        let (tx, rx) = unbounded();
        let shared = Arc::new(Mutex::new(ptt.clone()));
        if let Ok(mut g) = HOOK_STATE.lock() {
            *g = Some(HookState {
                tx,
                ptt,
                ctrl: false,
                alt_l: false,
                alt_gr: false,
                shift: false,
                meta: false,
                ptt_down: false,
            });
        }
        thread::Builder::new()
            .name("govor-win-hooks".to_string())
            .spawn(move || {
                // SAFETY: Installs a WH_KEYBOARD_LL hook on a dedicated thread running a message loop.
                unsafe {
                    let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard_proc), None, 0);
                    let Ok(hook) = hook else {
                        return;
                    };
                    let mut msg = MSG::default();
                    while GetMessageW(&mut msg, None, 0, 0).as_bool() {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(hook);
                }
            })
            .map_err(|e| PlatformError::Other(e.to_string()))?;

        Ok(Self { rx, shared })
    }
}

impl HotkeyListener for WindowsHotkeyListener {
    fn receiver(&self) -> &Receiver<HotkeyEvent> {
        &self.rx
    }

    fn update_bindings(
        &self,
        ptt: ShortcutBinding,
        _hands_free: Option<ShortcutBinding>,
        _double_tap_hands_free: bool,
        _command_mode: ShortcutBinding,
        _paste_last: ShortcutBinding,
        _switch_language: Option<ShortcutBinding>,
    ) {
        if let Ok(mut s) = self.shared.lock() {
            *s = ptt.clone();
        }
        if let Ok(mut g) = HOOK_STATE.lock()
            && let Some(ref mut st) = *g
        {
            st.ptt = ptt;
        }
    }
}
