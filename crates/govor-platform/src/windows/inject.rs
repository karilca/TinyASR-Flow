use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, GetClipboardSequenceNumber, OpenClipboard,
    RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_UNICODE, SendInput,
    VK_CONTROL, VK_RETURN, VK_V,
};
use windows::core::w;

use crate::{InjectReport, PlatformError};

const CF_UNICODETEXT_ID: u32 = 13;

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

pub fn read_selection_text() -> Option<String> {
    // Never read password fields; full UI Automation integration runs in elevated-safe mode on Windows.
    None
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
    let saved = read_clipboard_unicode();
    let clip_ok = set_clipboard_text(text).is_ok();
    // SAFETY: GetClipboardSequenceNumber has no preconditions.
    let seq_after_set = unsafe { GetClipboardSequenceNumber() };
    thread::sleep(Duration::from_millis(35));

    if clip_ok {
        let mut chord = vec![
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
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
                        wVk: VK_V,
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
                        wVk: VK_V,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_CONTROL,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            },
        ];
        if press_enter {
            chord.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_RETURN,
                        wScan: 0,
                        dwFlags: Default::default(),
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
            chord.push(INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: VK_RETURN,
                        wScan: 0,
                        dwFlags: KEYEVENTF_KEYUP,
                        time: 0,
                        dwExtraInfo: 0,
                    },
                },
            });
        }
        // SAFETY: Valid slice of keyboard INPUT structs; returns 0 if blocked by UIPI.
        let sent = unsafe { SendInput(&chord, std::mem::size_of::<INPUT>() as i32) };
        thread::sleep(Duration::from_millis(120));
        // Restore old clipboard only if nothing else modified it meanwhile.
        // SAFETY: GetClipboardSequenceNumber has no preconditions.
        let seq_now = unsafe { GetClipboardSequenceNumber() };
        if seq_now == seq_after_set
            && let Some(prev) = saved
        {
            let _ = set_clipboard_text(&prev);
        }
        if sent == 0 {
            send_unicode_fallback(text);
            return Err(PlatformError::ElevatedTarget(
                "Target window may be running as Administrator".to_string(),
            ));
        }
    } else {
        send_unicode_fallback(text);
        return Ok(InjectReport {
            clipboard_requested: false,
            target_window: 0,
            fallback_typed: true,
        });
    }
    Ok(InjectReport {
        clipboard_requested: true,
        target_window: 0,
        fallback_typed: false,
    })
}
