use std::thread;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData,
    GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    KEYEVENTF_UNICODE, SendInput, VK_C, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT, VK_LWIN,
    VK_RCONTROL, VK_RETURN, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT, VK_V,
};
use windows::core::w;

use crate::{InjectReport, PlatformError};

const CF_UNICODETEXT_ID: u32 = 13;
const MAX_SNAPSHOT_BYTES: usize = 32 * 1024 * 1024;
const MODIFIER_VKS: &[i32] = &[
    VK_LCONTROL.0 as i32,
    VK_RCONTROL.0 as i32,
    VK_LMENU.0 as i32,
    VK_RMENU.0 as i32,
    VK_LSHIFT.0 as i32,
    VK_RSHIFT.0 as i32,
    VK_LWIN.0 as i32,
    VK_RWIN.0 as i32,
];

fn is_gdi_handle_format(fmt: u32) -> bool {
    // Non-HGLOBAL clipboard formats that cannot be copied via GlobalLock/memcpy.
    matches!(fmt, 2 | 3 | 9 | 14 | 0x0080 | 0x0082 | 0x0083 | 0x008E)
}

fn wait_for_modifiers_released(timeout: Duration) {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        // SAFETY: GetAsyncKeyState is a read-only Win32 key state query.
        let any_down = unsafe {
            MODIFIER_VKS
                .iter()
                .any(|&vk| (GetAsyncKeyState(vk) & -32768) != 0)
        };
        if !any_down {
            return;
        }
        thread::sleep(Duration::from_millis(5));
    }
}

type ClipboardFormats = Vec<(u32, Vec<u8>)>;

fn snapshot_clipboard_formats() -> Result<Option<ClipboardFormats>, ()> {
    // SAFETY: Enumerates and copies memory-backed clipboard formats while clipboard is open.
    unsafe {
        if OpenClipboard(None).is_err() {
            return Err(());
        }
        let mut formats = Vec::new();
        let mut total = 0usize;
        let mut fmt = EnumClipboardFormats(0);
        while fmt != 0 {
            if is_gdi_handle_format(fmt) {
                let _ = CloseClipboard();
                return Err(());
            }
            if let Ok(h) = GetClipboardData(fmt) {
                let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
                let sz = GlobalSize(hmem);
                if sz > 0 && sz <= MAX_SNAPSHOT_BYTES {
                    if total + sz > MAX_SNAPSHOT_BYTES {
                        let _ = CloseClipboard();
                        return Err(());
                    }
                    let ptr = GlobalLock(hmem) as *const u8;
                    if !ptr.is_null() {
                        let slice = std::slice::from_raw_parts(ptr, sz);
                        formats.push((fmt, slice.to_vec()));
                        total += sz;
                        let _ = GlobalUnlock(hmem);
                    }
                }
            }
            fmt = EnumClipboardFormats(fmt);
        }
        let _ = CloseClipboard();
        if formats.is_empty() {
            Ok(None)
        } else {
            Ok(Some(formats))
        }
    }
}

fn restore_clipboard_formats(formats: &[(u32, Vec<u8>)]) {
    // SAFETY: Copies each saved format into its own GMEM_MOVEABLE allocation while clipboard is open.
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        for (fmt, bytes) in formats {
            if let Ok(hmem) = GlobalAlloc(GMEM_MOVEABLE, bytes.len()) {
                let ptr = GlobalLock(hmem) as *mut u8;
                if !ptr.is_null() {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
                    let _ = GlobalUnlock(hmem);
                    let _ = SetClipboardData(*fmt, Some(HANDLE(hmem.0)));
                }
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn set_clipboard_text(text: &str) -> Result<(), PlatformError> {
    let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = utf16.len() * std::mem::size_of::<u16>();

    // SAFETY: Standard Win32 clipboard sequence with properly sized GlobalAlloc buffer.
    unsafe {
        OpenClipboard(None).map_err(|e| PlatformError::Other(e.to_string()))?;
        let _ = EmptyClipboard();
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| {
            let _ = CloseClipboard();
            PlatformError::Other(e.to_string())
        })?;
        let ptr = GlobalLock(hmem) as *mut u16;
        if !ptr.is_null() {
            std::ptr::copy_nonoverlapping(utf16.as_ptr(), ptr, utf16.len());
            let _ = GlobalUnlock(hmem);
            let _ = SetClipboardData(CF_UNICODETEXT_ID, Some(HANDLE(hmem.0)));
        }
        // Mark clipboard entry so Windows clipboard history skips it.
        let excl_fmt = RegisterClipboardFormatW(w!("ExcludeClipboardContentFromMonitorProcessing"));
        if excl_fmt != 0
            && let Ok(flag_mem) = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of::<u32>())
        {
            let flag_ptr = GlobalLock(flag_mem) as *mut u32;
            if !flag_ptr.is_null() {
                *flag_ptr = 0;
                let _ = GlobalUnlock(flag_mem);
                let _ = SetClipboardData(excl_fmt, Some(HANDLE(flag_mem.0)));
            }
        }
        let _ = CloseClipboard();
    }
    Ok(())
}

fn read_clipboard_unicode() -> Option<String> {
    // SAFETY: Reads CF_UNICODETEXT if available and always closes clipboard before returning.
    unsafe {
        OpenClipboard(None).ok()?;
        let out = GetClipboardData(CF_UNICODETEXT_ID).ok().and_then(|h| {
            let hmem = windows::Win32::Foundation::HGLOBAL(h.0);
            let ptr = GlobalLock(hmem) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let mut len = 0usize;
            while *ptr.add(len) != 0 && len < 1_048_576 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            let text = String::from_utf16_lossy(slice);
            let _ = GlobalUnlock(hmem);
            Some(text)
        });
        let _ = CloseClipboard();
        out
    }
}

fn send_key_chord(
    keys: &[(
        windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY,
        bool,
    )],
) -> u32 {
    let inputs: Vec<INPUT> = keys
        .iter()
        .map(|&(vk, up)| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up {
                        KEYEVENTF_KEYUP
                    } else {
                        Default::default()
                    },
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        })
        .collect();
    // SAFETY: Valid slice of keyboard INPUT structs passed to SendInput.
    unsafe { SendInput(&inputs, std::mem::size_of::<INPUT>() as i32) }
}

pub fn read_selection_text() -> Option<String> {
    let info = crate::windows::active_app_info();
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

    wait_for_modifiers_released(Duration::from_millis(300));
    let saved = snapshot_clipboard_formats().ok()?;
    // SAFETY: GetClipboardSequenceNumber has no preconditions.
    let seq_before = unsafe { GetClipboardSequenceNumber() };
    let sent = send_key_chord(&[
        (VK_CONTROL, false),
        (VK_C, false),
        (VK_C, true),
        (VK_CONTROL, true),
    ]);
    if sent == 0 {
        return None;
    }

    let deadline = Instant::now() + Duration::from_millis(150);
    let mut changed = false;
    while Instant::now() < deadline {
        // SAFETY: GetClipboardSequenceNumber has no preconditions.
        if unsafe { GetClipboardSequenceNumber() } != seq_before {
            changed = true;
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    let copied = if changed {
        read_clipboard_unicode()
    } else {
        None
    };
    if let Some(ref fmts) = saved {
        restore_clipboard_formats(fmts);
    }
    copied.filter(|s| !s.is_empty())
}

fn send_unicode_fallback(text: &str) {
    let mut inputs = Vec::new();
    for unit in text.encode_utf16() {
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: Default::default(),
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
        inputs.push(INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: Default::default(),
                    wScan: unit,
                    dwFlags: KEYEVENTF_UNICODE | KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        });
    }
    if !inputs.is_empty() {
        // SAFETY: Valid slice of KEYEVENTF_UNICODE INPUT structs.
        unsafe {
            let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
        }
    }
}

pub fn inject_text(text: &str, press_enter: bool) -> Result<InjectReport, PlatformError> {
    if text.is_empty() && !press_enter {
        return Ok(InjectReport::default());
    }
    let info = crate::windows::active_app_info();
    wait_for_modifiers_released(Duration::from_millis(600));

    let saved = match snapshot_clipboard_formats() {
        Ok(s) => s,
        Err(()) => {
            tracing::warn!(
                target_win = format_args!("0x{:x}", info.window_id),
                target_class = %info.app_id,
                "clipboard contains non-copyable format; falling back to SendInput Unicode typing"
            );
            send_unicode_fallback(text);
            if press_enter {
                let _ = send_key_chord(&[(VK_RETURN, false), (VK_RETURN, true)]);
            }
            return Ok(InjectReport {
                clipboard_requested: true,
                target_window: info.window_id,
                fallback_typed: true,
            });
        }
    };

    let clip_ok = set_clipboard_text(text).is_ok();
    // SAFETY: GetClipboardSequenceNumber has no preconditions.
    let seq_after_set = unsafe { GetClipboardSequenceNumber() };
    thread::sleep(Duration::from_millis(20));

    if clip_ok {
        let mut chord = vec![(VK_CONTROL, false)];
        if info.is_terminal {
            chord.push((VK_SHIFT, false));
        }
        chord.push((VK_V, false));
        chord.push((VK_V, true));
        if info.is_terminal {
            chord.push((VK_SHIFT, true));
        }
        chord.push((VK_CONTROL, true));
        if press_enter {
            chord.push((VK_RETURN, false));
            chord.push((VK_RETURN, true));
        }
        let sent = send_key_chord(&chord);
        thread::sleep(Duration::from_millis(120));
        // SAFETY: GetClipboardSequenceNumber has no preconditions.
        let seq_now = unsafe { GetClipboardSequenceNumber() };
        if seq_now == seq_after_set
            && let Some(ref fmts) = saved
        {
            restore_clipboard_formats(fmts);
        }
        if sent == 0 {
            send_unicode_fallback(text);
            return Err(PlatformError::ElevatedTarget(
                "Target window may be running as Administrator".to_string(),
            ));
        }
        tracing::info!(
            target_win = format_args!("0x{:x}", info.window_id),
            target_class = %info.app_id,
            is_terminal = info.is_terminal,
            saved_formats = saved.as_ref().map_or(0, Vec::len),
            "Windows paste completed"
        );
        Ok(InjectReport {
            clipboard_requested: true,
            target_window: info.window_id,
            fallback_typed: false,
        })
    } else {
        send_unicode_fallback(text);
        if press_enter {
            let _ = send_key_chord(&[(VK_RETURN, false), (VK_RETURN, true)]);
        }
        Ok(InjectReport {
            clipboard_requested: false,
            target_window: info.window_id,
            fallback_typed: true,
        })
    }
}
