use std::thread;
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ColormapAlloc, ConfigureWindowAux, ConnectionExt as _, CreateGCAux, CreateWindowAux,
    EventMask, ImageFormat, PropMode, VisualClass, Visualtype, WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

use crate::overlay_renderer::{OverlayAction, OverlayTheme, OverlayView, PillRenderer};

enum OverlayCmd {
    Update {
        view: OverlayView,
        theme: OverlayTheme,
    },
    Shutdown,
}

/// Non-focus-stealing X11 `override_redirect` floating pill bar.
#[derive(Clone)]
pub struct X11OverlayHandle {
    cmd_tx: Sender<OverlayCmd>,
    action_rx: Receiver<OverlayAction>,
}

impl X11OverlayHandle {
    pub fn spawn(initial_pos: Option<(i32, i32)>) -> Self {
        let (cmd_tx, cmd_rx) = unbounded();
        let (action_tx, action_rx) = unbounded();
        let _ = thread::Builder::new()
            .name("govor-overlay".to_string())
            .spawn(move || {
                overlay_loop(cmd_rx, action_tx, initial_pos);
            });
        Self { cmd_tx, action_rx }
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

fn find_argb_visual(screen: &x11rb::protocol::xproto::Screen) -> (u8, Visualtype) {
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for v in &depth.visuals {
                if v.class == VisualClass::TRUE_COLOR {
                    return (32, *v);
                }
            }
        }
    }
    (
        screen.root_depth,
        Visualtype {
            visual_id: screen.root_visual,
            class: VisualClass::TRUE_COLOR,
            bits_per_rgb_value: 8,
            colormap_entries: 256,
            red_mask: 0xff0000,
            green_mask: 0x00ff00,
            blue_mask: 0x0000ff,
        },
    )
}

fn rgba_to_bgra(src: &[u8], dst: &mut Vec<u8>) {
    dst.resize(src.len(), 0);
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

fn overlay_loop(
    cmd_rx: Receiver<OverlayCmd>,
    action_tx: Sender<OverlayAction>,
    initial_pos: Option<(i32, i32)>,
) {
    let Ok((conn, screen_num)) = x11rb::connect(None) else {
        return;
    };
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;
    let (depth, visual) = find_argb_visual(screen);
    let Ok(cmap) = conn.generate_id() else {
        return;
    };
    let _ = conn.create_colormap(ColormapAlloc::NONE, cmap, root, visual.visual_id);

    let (mx, my, mw, mh) = match conn.randr_get_monitors(root, true).map(|c| c.reply()) {
        Ok(Ok(m)) if !m.monitors.is_empty() => {
            let mon = &m.monitors[0];
            (
                mon.x as i32,
                mon.y as i32,
                mon.width as i32,
                mon.height as i32,
            )
        }
        _ => (
            0,
            0,
            screen.width_in_pixels as i32,
            screen.height_in_pixels as i32,
        ),
    };

    let win = conn.generate_id();
    let Ok(win) = win else {
        return;
    };
    let mut cur_view = OverlayView::Hidden;
    let mut cur_theme = OverlayTheme::Dark;
    let (mut cur_w, mut cur_h) = PillRenderer::dimensions(&cur_view);
    let (mut win_x, mut win_y) = initial_pos.unwrap_or((mx + (mw - 264) / 2, my + mh - 96));

    let win_aux = CreateWindowAux::new()
        .background_pixel(0)
        .border_pixel(0)
        .colormap(cmap)
        .override_redirect(1)
        .event_mask(
            EventMask::EXPOSURE
                | EventMask::BUTTON_PRESS
                | EventMask::BUTTON_RELEASE
                | EventMask::POINTER_MOTION,
        );
    let _ = conn.create_window(
        depth,
        win,
        root,
        win_x as i16,
        win_y as i16,
        cur_w as u16,
        cur_h as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &win_aux,
    );
    if let (Ok(wm_type_c), Ok(notif_c)) = (
        conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE"),
        conn.intern_atom(false, b"_NET_WM_WINDOW_TYPE_NOTIFICATION"),
    ) && let (Ok(wm_type), Ok(notif)) = (wm_type_c.reply(), notif_c.reply())
    {
        let _ = conn.change_property32(
            PropMode::REPLACE,
            win,
            wm_type.atom,
            AtomEnum::ATOM,
            &[notif.atom],
        );
    }

    let Ok(gc) = conn.generate_id() else {
        return;
    };
    let _ = conn.create_gc(gc, win, &CreateGCAux::new());

    let renderer = PillRenderer::new();
    let mut bgra = Vec::new();
    let mut mapped = false;
    let mut dragging: Option<(i16, i16)> = None;
    let start = Instant::now();

    loop {
        let mut dirty = false;
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                OverlayCmd::Shutdown => {
                    let _ = conn.unmap_window(win);
                    let _ = conn.destroy_window(win);
                    let _ = conn.free_gc(gc);
                    let _ = conn.free_colormap(cmap);
                    let _ = conn.flush();
                    return;
                }
                OverlayCmd::Update { view, theme } => {
                    cur_view = view;
                    cur_theme = theme;
                    dirty = true;
                }
            }
        }

        while let Ok(Some(ev)) = conn.poll_for_event() {
            match ev {
                Event::Expose(_) => dirty = true,
                Event::ButtonPress(e) if e.detail == 1 => {
                    let action =
                        PillRenderer::hit_test(&cur_view, e.event_x as f32, e.event_y as f32);
                    if action == OverlayAction::Drag {
                        dragging = Some((e.root_x - win_x as i16, e.root_y - win_y as i16));
                    } else if action != OverlayAction::None {
                        let _ = action_tx.send(action);
                    }
                }
                Event::MotionNotify(e) => {
                    if let Some((ox, oy)) = dragging {
                        win_x = (e.root_x - ox) as i32;
                        win_y = (e.root_y - oy) as i32;
                        let _ = conn
                            .configure_window(win, &ConfigureWindowAux::new().x(win_x).y(win_y));
                        let _ = conn.flush();
                    }
                }
                Event::ButtonRelease(e) if e.detail == 1 => {
                    dragging = None;
                }
                _ => {}
            }
        }

        if matches!(cur_view, OverlayView::Hidden) {
            if mapped {
                let _ = conn.unmap_window(win);
                let _ = conn.flush();
                mapped = false;
            }
            thread::sleep(Duration::from_millis(40));
            continue;
        }

        let animated = matches!(
            cur_view,
            OverlayView::Recording { .. } | OverlayView::Processing { .. }
        );
        if dirty || animated {
            let phase = start.elapsed().as_secs_f32();
            let (w, h, rgba) = renderer.render(&cur_view, cur_theme, phase);
            if w != cur_w || h != cur_h {
                // Keep bottom-center anchor stable when pill width changes.
                win_x += (cur_w as i32 - w as i32) / 2;
                win_y += cur_h as i32 - h as i32;
                cur_w = w;
                cur_h = h;
                let _ = conn.configure_window(
                    win,
                    &ConfigureWindowAux::new()
                        .x(win_x)
                        .y(win_y)
                        .width(cur_w)
                        .height(cur_h),
                );
            }
            if !mapped {
                let _ = conn.map_window(win);
                mapped = true;
            }
            rgba_to_bgra(&rgba, &mut bgra);
            let _ = conn.put_image(
                ImageFormat::Z_PIXMAP,
                win,
                gc,
                cur_w as u16,
                cur_h as u16,
                0,
                0,
                0,
                depth,
                &bgra,
            );
            let _ = conn.flush();
        }
        thread::sleep(Duration::from_millis(if animated { 33 } else { 50 }));
    }
}
