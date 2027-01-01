use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, unbounded};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetMonitorInfoW,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWLP_USERDATA,
    GetForegroundWindow, GetWindowLongPtrW, MA_NOACTIVATE, PM_REMOVE, PeekMessageW, RegisterClassW,
    SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW,
    SetWindowPos, ShowWindow, TranslateMessage, ULW_ALPHA, UpdateLayeredWindow, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::w;

use crate::overlay_renderer::{OverlayAction, OverlayTheme, OverlayView, PillRenderer};

enum OverlayCmd {
    Update {
        view: OverlayView,
        theme: OverlayTheme,
    },
    Shutdown,
}

struct WndState {
    view: OverlayView,
    scale: f32,
    pos: (i32, i32),
    dragging: Option<(i32, i32)>,
    user_positioned: bool,
    action_tx: Sender<OverlayAction>,
}

/// Non-focus-stealing Win32 layered floating pill overlay
/// (`WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED`).
/// Compiles in CI on Windows; not tested by hand on this Linux machine.
#[derive(Clone)]
pub struct WindowsOverlayHandle {
    cmd_tx: Sender<OverlayCmd>,
    action_rx: Receiver<OverlayAction>,
    _state: Arc<Mutex<()>>,
}

impl WindowsOverlayHandle {
    pub fn spawn(initial_pos: Option<(i32, i32)>) -> Self {
        let (cmd_tx, cmd_rx) = unbounded();
        let (action_tx, action_rx) = unbounded();
        let state = Arc::new(Mutex::new(()));
        let _ = thread::Builder::new()
            .name("govor-win-overlay".to_string())
            .spawn(move || overlay_loop(cmd_rx, action_tx, initial_pos));
        Self {
            cmd_tx,
            action_rx,
            _state: state,
        }
    }

    pub fn update(&self, view: OverlayView, theme: OverlayTheme) {
        let _ = self.cmd_tx.send(OverlayCmd::Update { view, theme });
    }

    pub fn action_receiver(&self) -> &Receiver<OverlayAction> {
        &self.action_rx
    }

    pub fn shutdown(&self) {
        let _ = self.cmd_tx.send(OverlayCmd::Shutdown);
    }
}

fn rgba_to_premul_bgra(src: &[u8], dst: &mut Vec<u8>) {
    dst.resize(src.len(), 0);
    for (s, d) in src
        .as_chunks::<4>()
        .0
        .iter()
        .zip(dst.as_chunks_mut::<4>().0.iter_mut())
    {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

fn center_on_active_monitor(pill_w: i32, pill_h: i32) -> (i32, i32) {
    // SAFETY: Read-only monitor work-area query using the foreground window handle.
    unsafe {
        let fg = GetForegroundWindow();
        let hmon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(hmon, &mut info).as_bool() {
            let r = info.rcWork;
            let mw = r.right - r.left;
            let mh = r.bottom - r.top;
            (r.left + (mw - pill_w) / 2, r.top + mh - pill_h - 48)
        } else {
            (640 - pill_w / 2, 920)
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: Pointer stored in GWLP_USERDATA lives on the overlay thread stack for the
    // full lifetime of `hwnd` and is cleared before `DestroyWindow`.
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut WndState;
        if msg == WM_MOUSEACTIVATE {
            return LRESULT(MA_NOACTIVATE as isize);
        }
        if !ptr.is_null() {
            let st = &mut *ptr;
            match msg {
                WM_LBUTTONDOWN => {
                    let x = (lparam.0 & 0xffff) as i16 as f32 / st.scale.max(0.5);
                    let y = ((lparam.0 >> 16) & 0xffff) as i16 as f32 / st.scale.max(0.5);
                    let action = PillRenderer::hit_test(&st.view, x, y);
                    if action == OverlayAction::Drag {
                        st.dragging = Some((
                            (lparam.0 & 0xffff) as i16 as i32,
                            ((lparam.0 >> 16) & 0xffff) as i16 as i32,
                        ));
                        let _ = SetCapture(hwnd);
                    } else if action != OverlayAction::None {
                        let _ = st.action_tx.send(action);
                    }
                    return LRESULT(0);
                }
                WM_MOUSEMOVE => {
                    if let Some((ox, oy)) = st.dragging {
                        let cx = (lparam.0 & 0xffff) as i16 as i32;
                        let cy = ((lparam.0 >> 16) & 0xffff) as i16 as i32;
                        st.pos.0 += cx - ox;
                        st.pos.1 += cy - oy;
                        st.user_positioned = true;
                        let _ = SetWindowPos(
                            hwnd,
                            None,
                            st.pos.0,
                            st.pos.1,
                            0,
                            0,
                            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
                        );
                        return LRESULT(0);
                    }
                }
                WM_LBUTTONUP if st.dragging.take().is_some() => {
                    let _ = ReleaseCapture();
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        DefWindowProcW(hwnd, msg, wparam, lparam)
    }
}

fn present_layered(hwnd: HWND, w: u32, h: u32, bgra: &[u8], pos: (i32, i32), scale: f32) {
    // SAFETY: Creates a temporary memory DC + 32-bit DIB section, copies premultiplied BGRA pixels,
    // updates the layered window with alpha blending, and frees all GDI handles before returning.
    unsafe {
        let hdc_mem = CreateCompatibleDC(None);
        if hdc_mem.is_invalid() {
            return;
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w as i32,
                biHeight: -(h as i32), // top-down DIB
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        if let Ok(hbmp) = CreateDIBSection(Some(hdc_mem), &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            && !bits.is_null()
        {
            std::ptr::copy_nonoverlapping(bgra.as_ptr(), bits as *mut u8, bgra.len());
            let old = SelectObject(hdc_mem, hbmp.into());
            let dst_pt = POINT { x: pos.0, y: pos.1 };
            let src_pt = POINT { x: 0, y: 0 };
            let sz = SIZE {
                cx: (w as f32 * scale) as i32,
                cy: (h as f32 * scale) as i32,
            };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let _ = UpdateLayeredWindow(
                hwnd,
                None,
                Some(&dst_pt),
                Some(&sz),
                Some(hdc_mem),
                Some(&src_pt),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            SelectObject(hdc_mem, old);
            let _ = DeleteObject(hbmp.into());
        }
        let _ = DeleteDC(hdc_mem);
    }
}

fn overlay_loop(
    cmd_rx: Receiver<OverlayCmd>,
    action_tx: Sender<OverlayAction>,
    initial_pos: Option<(i32, i32)>,
) {
    let class_name = w!("GovorOverlayPill");
    // SAFETY: Registers a lightweight window class and creates a WS_EX_NOACTIVATE popup window
    // on this dedicated thread; always clears GWLP_USERDATA and destroys the HWND on shutdown.
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wnd_proc),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let init_pos = initial_pos.unwrap_or_else(|| center_on_active_monitor(96, 16));
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class_name,
            w!("Govor"),
            WS_POPUP,
            init_pos.0,
            init_pos.1,
            96,
            16,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };

        let mut wnd_state = Box::new(WndState {
            view: OverlayView::Hidden,
            scale: 1.0,
            pos: init_pos,
            dragging: None,
            user_positioned: initial_pos.is_some(),
            action_tx,
        });
        SetWindowLongPtrW(
            hwnd,
            GWLP_USERDATA,
            (&mut *wnd_state as *mut WndState) as isize,
        );

        let renderer = PillRenderer::new();
        let mut cur_theme = OverlayTheme::Dark;
        let mut bgra = Vec::new();
        let mut visible = false;
        let mut pending_cmd: Option<OverlayCmd> = None;
        let mut dirty = false;
        let start = Instant::now();

        loop {
            let mut msg = Default::default();
            while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            while let Some(cmd) = pending_cmd.take().or_else(|| cmd_rx.try_recv().ok()) {
                match cmd {
                    OverlayCmd::Shutdown => {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(hwnd);
                        return;
                    }
                    OverlayCmd::Update { view, theme } => {
                        wnd_state.view = view;
                        cur_theme = theme;
                        dirty = true;
                    }
                }
            }

            if matches!(wnd_state.view, OverlayView::Hidden) {
                if visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    visible = false;
                }
                match cmd_rx.recv() {
                    Ok(cmd) => {
                        pending_cmd = Some(cmd);
                        continue;
                    }
                    Err(_) => {
                        SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                        let _ = DestroyWindow(hwnd);
                        return;
                    }
                }
            }

            let animated = matches!(
                wnd_state.view,
                OverlayView::Recording { .. } | OverlayView::Processing { .. }
            );
            if dirty || animated {
                let dpi = GetDpiForWindow(hwnd).max(96);
                wnd_state.scale = dpi as f32 / 96.0;
                let (w, h, rgba) =
                    renderer.render(&wnd_state.view, cur_theme, start.elapsed().as_secs_f32());
                if !visible && !wnd_state.user_positioned {
                    let sw = (w as f32 * wnd_state.scale) as i32;
                    let sh = (h as f32 * wnd_state.scale) as i32;
                    wnd_state.pos = center_on_active_monitor(sw, sh);
                }
                rgba_to_premul_bgra(&rgba, &mut bgra);
                present_layered(hwnd, w, h, &bgra, wnd_state.pos, wnd_state.scale);
                if !visible {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    visible = true;
                }
                dirty = false;
            }
            match cmd_rx.recv_timeout(Duration::from_millis(if animated { 33 } else { 100 })) {
                Ok(cmd) => pending_cmd = Some(cmd),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    let _ = DestroyWindow(hwnd);
                    return;
                }
            }
        }
    }
}
