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

/// Picks the monitor containing `target_pt` (falling back to monitor 0) and returns
/// bottom-centered `(x, y)` coordinates for a pill of size `(pill_w, pill_h)`.
pub(crate) fn center_on_monitor(
    monitors: &[(i32, i32, i32, i32)],
    target_pt: Option<(i32, i32)>,
    pill_w: i32,
    pill_h: i32,
) -> (i32, i32) {
    let chosen = target_pt
        .and_then(|(px, py)| {
            monitors
                .iter()
                .find(|&&(mx, my, mw, mh)| px >= mx && px < mx + mw && py >= my && py < my + mh)
                .copied()
        })
        .or_else(|| monitors.first().copied())
        .unwrap_or((0, 0, 1280, 720));
    let (mx, my, mw, mh) = chosen;
    (mx + (mw - pill_w) / 2, my + mh - pill_h - 48)
}

fn query_monitors(
    conn: &x11rb::rust_connection::RustConnection,
    screen: &x11rb::protocol::xproto::Screen,
) -> Vec<(i32, i32, i32, i32)> {
    match conn
        .randr_get_monitors(screen.root, true)
        .map(|c| c.reply())
    {
        Ok(Ok(m)) if !m.monitors.is_empty() => m
            .monitors
            .into_iter()
            .map(|mon| {
                (
                    mon.x as i32,
                    mon.y as i32,
                    mon.width as i32,
                    mon.height as i32,
                )
            })
            .collect(),
        _ => vec![(
            0,
            0,
            screen.width_in_pixels as i32,
            screen.height_in_pixels as i32,
        )],
    }
}

fn query_active_point(
    conn: &x11rb::rust_connection::RustConnection,
    root: x11rb::protocol::xproto::Window,
) -> Option<(i32, i32)> {
    if let Ok(atom_c) = conn.intern_atom(false, b"_NET_ACTIVE_WINDOW")
        && let Ok(atom_r) = atom_c.reply()
        && let Ok(prop_c) = conn.get_property(false, root, atom_r.atom, AtomEnum::WINDOW, 0, 1)
        && let Ok(prop_r) = prop_c.reply()
        && let Some(win) = prop_r.value32().and_then(|mut it| it.next())
        && win != 0
        && let Ok(geom_c) = conn.get_geometry(win)
        && let Ok(geom) = geom_c.reply()
        && let Ok(tr_c) = conn.translate_coordinates(win, root, 0, 0)
        && let Ok(tr) = tr_c.reply()
    {
        return Some((
            tr.dst_x as i32 + geom.width as i32 / 2,
            tr.dst_y as i32 + geom.height as i32 / 2,
        ));
    }
    conn.query_pointer(root)
        .ok()
        .and_then(|c| c.reply().ok())
        .map(|p| (p.root_x as i32, p.root_y as i32))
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

    let monitors = query_monitors(&conn, screen);
    let win = conn.generate_id();
    let Ok(win) = win else {
        return;
    };
    let mut cur_view = OverlayView::Hidden;
    let mut cur_theme = OverlayTheme::Dark;
    let (mut cur_w, mut cur_h) = PillRenderer::dimensions(&cur_view);
    let mut user_positioned = initial_pos.is_some();
    let (mut win_x, mut win_y) = initial_pos.unwrap_or_else(|| {
        let pt = query_active_point(&conn, root);
        center_on_monitor(&monitors, pt, cur_w as i32, cur_h as i32)
    });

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

    let mut pending_cmd: Option<OverlayCmd> = None;
    let mut dirty = false;

    loop {
        while let Some(cmd) = pending_cmd.take().or_else(|| cmd_rx.try_recv().ok()) {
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
                        user_positioned = true;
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
            match cmd_rx.recv() {
                Ok(cmd) => {
                    pending_cmd = Some(cmd);
                    continue;
                }
                Err(_) => {
                    let _ = conn.unmap_window(win);
                    let _ = conn.destroy_window(win);
                    let _ = conn.free_gc(gc);
                    let _ = conn.free_colormap(cmap);
                    let _ = conn.flush();
                    return;
                }
            }
        }

        let animated = matches!(
            cur_view,
            OverlayView::Recording { .. } | OverlayView::Processing { .. }
        );
        if dirty || animated {
            let phase = start.elapsed().as_secs_f32();
            let (w, h, rgba) = renderer.render(&cur_view, cur_theme, phase);
            if !mapped && !user_positioned {
                let mons = query_monitors(&conn, screen);
                let pt = query_active_point(&conn, root);
                let (cx, cy) = center_on_monitor(&mons, pt, w as i32, h as i32);
                win_x = cx;
                win_y = cy;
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
            } else if w != cur_w || h != cur_h {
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
            dirty = false;
        }
        match cmd_rx.recv_timeout(Duration::from_millis(if animated { 33 } else { 100 })) {
            Ok(cmd) => pending_cmd = Some(cmd),
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                let _ = conn.unmap_window(win);
                let _ = conn.destroy_window(win);
                let _ = conn.free_gc(gc);
                let _ = conn.free_colormap(cmap);
                let _ = conn.flush();
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn center_on_monitor_centers_exactly_and_tracks_active_monitor() {
        let single = [(0, 0, 1280, 720)];
        let (x, y) = center_on_monitor(&single, Some((200, 200)), 180, 44);
        assert_eq!(x + 90, 640);
        assert_eq!(y, 720 - 44 - 48);

        let dual = [(0, 0, 1920, 1080), (1920, 0, 1280, 720)];
        let (x2, y2) = center_on_monitor(&dual, Some((2200, 300)), 180, 44);
        assert_eq!(x2 + 90, 1920 + 640);
        assert_eq!(y2, 720 - 44 - 48);
    }
}
