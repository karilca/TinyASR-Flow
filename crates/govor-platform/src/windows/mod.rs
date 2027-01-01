pub mod autostart;
pub mod hooks;
pub mod inject;
pub mod overlay;
pub mod tray;

use windows::Win32::Foundation::MAX_PATH;
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
};
use windows::core::PWSTR;

use crate::{ActiveAppInfo, PlatformDiagnostics, is_terminal_class};

pub fn detect_diagnostics() -> PlatformDiagnostics {
    PlatformDiagnostics {
        os: "Windows".to_string(),
        arch: std::env::consts::ARCH.to_string(),
        desktop: "Windows Shell".to_string(),
        display_server: "Win32".to_string(),
        portals: Vec::new(),
        hotkey_method: "WH_KEYBOARD_LL / WH_MOUSE_LL dedicated thread".to_string(),
        paste_method: "Clipboard + SendInput Ctrl+V (Unicode fallback)".to_string(),
        clipboard_method: "Win32 Clipboard (ExcludeClipboardContentFromMonitorProcessing)"
            .to_string(),
        overlay_method: "Win32 WS_EX_NOACTIVATE | WS_EX_LAYERED (tiny-skia)".to_string(),
        active_app_supported: true,
        notes: vec![
            "Elevated (Administrator) target windows block non-elevated SendInput (UIPI); Copy fallback shown."
                .to_string(),
        ],
    }
}

pub fn active_app_info() -> ActiveAppInfo {
    // SAFETY: Win32 foreground window queries are read-only and handle null HWND cleanly.
    unsafe {
        let hwnd = GetForegroundWindow();
        if hwnd.0.is_null() {
            return ActiveAppInfo::default();
        }
        let mut title_buf = [0u16; 256];
        let len = GetWindowTextW(hwnd, &mut title_buf);
        let window_title = String::from_utf16_lossy(&title_buf[..len.max(0) as usize]);

        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let mut app_id = String::new();
        if pid != 0
            && let Ok(proc_handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid)
        {
            let mut path_buf = [0u16; MAX_PATH as usize];
            let mut path_len = path_buf.len() as u32;
            if QueryFullProcessImageNameW(
                proc_handle,
                PROCESS_NAME_WIN32,
                PWSTR(path_buf.as_mut_ptr()),
                &mut path_len,
            )
            .is_ok()
            {
                let full = String::from_utf16_lossy(&path_buf[..path_len as usize]);
                app_id = full.rsplit('\\').next().unwrap_or(&full).to_string();
            }
        }
        let available = !app_id.is_empty();
        ActiveAppInfo {
            is_terminal: is_terminal_class(&app_id),
            window_id: hwnd.0 as u64,
            app_id,
            window_title,
            available,
        }
    }
}
