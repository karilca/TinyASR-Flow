use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use windows::Win32::Foundation::{COLORREF, HWND, POINT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, SelectObject,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, PM_REMOVE, PeekMessageW,
    RegisterClassW, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow, TranslateMessage, ULW_ALPHA,
    UpdateLayeredWindow, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_POPUP,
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
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

fn present_layered(hwnd: HWND, w: u32, h: u32, bgra: &[u8], pos: (i32, i32)) {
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
            let dpi = GetDpiForWindow(hwnd).max(96);
            let scale = dpi as f32 / 96.0;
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
    _action_tx: Sender<OverlayAction>,
    initial_pos: Option<(i32, i32)>,
) {
    let class_name = w!("GovorOverlayPill");
    // SAFETY: Registers a lightweight window class and creates a WS_EX_NOACTIVATE popup window
    // on this dedicated thread; always destroys the HWND on shutdown.
    unsafe {
        let hinst = GetModuleHandleW(None).unwrap_or_default();
        let wc = WNDCLASSW {
            lpfnWndProc: Some(DefWindowProcW),
            hInstance: hinst.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        let _ = RegisterClassW(&wc);
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED,
            class_name,
            w!("Govor"),
            WS_POPUP,
            initial_pos.map_or(640, |p| p.0),
            initial_pos.map_or(920, |p| p.1),
            264,
            44,
            None,
            None,
            Some(hinst.into()),
            None,
        ) else {
            return;
        };

        let renderer = PillRenderer::new();
        let mut cur_view = OverlayView::Hidden;
        let mut cur_theme = OverlayTheme::Dark;
        let mut bgra = Vec::new();
        let mut visible = false;
        let pos = initial_pos.unwrap_or((640, 920));
        let start = Instant::now();

        loop {
            let mut msg = Default::default();
            while PeekMessageW(&mut msg, Some(hwnd), 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }

            let mut dirty = false;
            while let Ok(cmd) = cmd_rx.try_recv() {
                match cmd {
                    OverlayCmd::Shutdown => {
                        let _ = DestroyWindow(hwnd);
                        return;
                    }
                    OverlayCmd::Update { view, theme } => {
                        cur_view = view;
                        cur_theme = theme;
                        dirty = true;
                    }
                }
            }

            if matches!(cur_view, OverlayView::Hidden) {
                if visible {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    visible = false;
                }
                thread::sleep(Duration::from_millis(40));
                continue;
            }

            let animated = matches!(
                cur_view,
                OverlayView::Recording { .. } | OverlayView::Processing { .. }
            );
            if dirty || animated {
                let (w, h, rgba) =
                    renderer.render(&cur_view, cur_theme, start.elapsed().as_secs_f32());
                rgba_to_premul_bgra(&rgba, &mut bgra);
                present_layered(hwnd, w, h, &bgra, pos);
                if !visible {
                    let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    visible = true;
                }
            }
            thread::sleep(Duration::from_millis(if animated { 33 } else { 50 }));
        }
    }
}
