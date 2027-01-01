use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use fontdue::{Font, FontSettings};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};
use x11rb::connection::Connection;
use x11rb::protocol::randr::ConnectionExt as _;
use x11rb::protocol::xproto::{
    AtomEnum, ChangeWindowAttributesAux, ColormapAlloc, ConnectionExt as _, CreateGCAux,
    CreateWindowAux, EventMask, ImageFormat, PropMode, VisualClass, Visualtype, Window,
    WindowClass,
};
use x11rb::wrapper::ConnectionExt as _;

const PILL_W: u32 = 240;
const PILL_H: u32 = 44;
const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

fn find_argb_visual(screen: &x11rb::protocol::xproto::Screen) -> Option<(u8, Visualtype)> {
    for depth in &screen.allowed_depths {
        if depth.depth == 32 {
            for v in &depth.visuals {
                if v.class == VisualClass::TRUE_COLOR {
                    return Some((32, *v));
                }
            }
        }
    }
    None
}

fn active_window(conn: &impl Connection, root: Window) -> Result<Window> {
    let atom = conn
        .intern_atom(false, b"_NET_ACTIVE_WINDOW")?
        .reply()?
        .atom;
    let reply = conn
        .get_property(false, root, atom, AtomEnum::WINDOW, 0, 1)?
        .reply()?;
    Ok(reply.value32().and_then(|mut it| it.next()).unwrap_or(0))
}

fn draw_pill(pixmap: &mut Pixmap, font: &Font, phase: f32) -> Result<()> {
    pixmap.fill(Color::TRANSPARENT);
    let w = PILL_W as f32;
    let h = PILL_H as f32;
    let r = h / 2.0;

    let mut pb = PathBuilder::new();
    pb.move_to(r, 0.0);
    pb.line_to(w - r, 0.0);
    pb.cubic_to(w - r * 0.45, 0.0, w, r * 0.45, w, r);
    pb.cubic_to(w, h - r * 0.45, w - r * 0.45, h, w - r, h);
    pb.line_to(r, h);
    pb.cubic_to(r * 0.45, h, 0.0, h - r * 0.45, 0.0, r);
    pb.cubic_to(0.0, r * 0.45, r * 0.45, 0.0, r, 0.0);
    pb.close();
    let path = pb.finish().context("pill path build failed")?;

    let mut bg = Paint::default();
    bg.set_color_rgba8(24, 28, 36, 238);
    bg.anti_alias = true;
    pixmap.fill_path(&path, &bg, FillRule::Winding, Transform::identity(), None);

    // Accent dot + simulated waveform bars
    for i in 0..5 {
        let amp = (phase + i as f32 * 0.8).sin().abs();
        let bh = 6.0 + amp * 16.0;
        let x = 20.0 + i as f32 * 7.0;
        let y = (h - bh) / 2.0;
        if let Some(bar_path) =
            PathBuilder::from_rect(tiny_skia::Rect::from_xywh(x, y, 4.0, bh).context("bar rect")?)
                .into()
        {
            let mut bar_paint = Paint::default();
            bar_paint.set_color_rgba8(56, 189, 148, 255);
            bar_paint.anti_alias = true;
            pixmap.fill_path(
                &bar_path,
                &bar_paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    // Render Croatian text via fontdue
    let text = "Govor • HR • čćžšđ";
    let size = 14.0;
    let mut cursor_x = 64.0f32;
    let baseline_y = 27.0f32;
    let pw = PILL_W as usize;
    let ph = PILL_H as usize;
    let data = pixmap.data_mut();

    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, size);
        let gx = cursor_x.round() as i32 + metrics.xmin;
        let gy = baseline_y.round() as i32 - metrics.height as i32 - metrics.ymin;
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let a = bitmap[row * metrics.width + col] as f32 / 255.0;
                if a <= 0.0 {
                    continue;
                }
                let px = gx + col as i32;
                let py = gy + row as i32;
                if px >= 0 && py >= 0 && (px as usize) < pw && (py as usize) < ph {
                    let idx = (py as usize * pw + px as usize) * 4;
                    let inv = 1.0 - a;
                    data[idx] = (241.0 * a + data[idx] as f32 * inv) as u8;
                    data[idx + 1] = (245.0 * a + data[idx + 1] as f32 * inv) as u8;
                    data[idx + 2] = (249.0 * a + data[idx + 2] as f32 * inv) as u8;
                    data[idx + 3] = (255.0 * a + data[idx + 3] as f32 * inv) as u8;
                }
            }
        }
        cursor_x += metrics.advance_width;
    }

    Ok(())
}

fn rgba_to_bgra(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

fn main() -> Result<()> {
    let font = Font::from_bytes(FONT_BYTES, FontSettings::default())
        .map_err(|e| anyhow::anyhow!("font load failed: {e}"))?;
    let (conn, screen_num) = x11rb::connect(None).context("failed to connect to X11 display")?;
    let screen = &conn.setup().roots[screen_num];
    let root = screen.root;

    let before = active_window(&conn, root)?;
    let (depth, visual) = find_argb_visual(screen).unwrap_or((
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
    ));

    let cmap = conn.generate_id()?;
    conn.create_colormap(ColormapAlloc::NONE, cmap, root, visual.visual_id)?;

    // Position bottom-center of screen (or first active RandR monitor)
    let (mx, my, mw, mh) = match conn.randr_get_monitors(root, true).map(|c| c.reply()) {
        Ok(Ok(m)) if !m.monitors.is_empty() => {
            let mon = &m.monitors[0];
            (mon.x, mon.y, mon.width as i32, mon.height as i32)
        }
        _ => (
            0,
            0,
            screen.width_in_pixels as i32,
            screen.height_in_pixels as i32,
        ),
    };
    let x = mx + ((mw - PILL_W as i32) / 2) as i16;
    let y = my + (mh - PILL_H as i32 - 48) as i16;

    let win = conn.generate_id()?;
    let win_aux = CreateWindowAux::new()
        .background_pixel(0)
        .border_pixel(0)
        .colormap(cmap)
        .override_redirect(1)
        .event_mask(EventMask::EXPOSURE | EventMask::BUTTON_PRESS);
    conn.create_window(
        depth,
        win,
        root,
        x,
        y,
        PILL_W as u16,
        PILL_H as u16,
        0,
        WindowClass::INPUT_OUTPUT,
        visual.visual_id,
        &win_aux,
    )?;

    let wm_type = conn
        .intern_atom(false, b"_NET_WM_WINDOW_TYPE")?
        .reply()?
        .atom;
    let notif = conn
        .intern_atom(false, b"_NET_WM_WINDOW_TYPE_NOTIFICATION")?
        .reply()?
        .atom;
    conn.change_property32(PropMode::REPLACE, win, wm_type, AtomEnum::ATOM, &[notif])?;
    conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().override_redirect(1))?;

    let gc = conn.generate_id()?;
    conn.create_gc(gc, win, &CreateGCAux::new())?;
    conn.map_window(win)?;
    conn.flush()?;

    let mut pixmap = Pixmap::new(PILL_W, PILL_H).context("pixmap alloc failed")?;
    let mut bgra = vec![0u8; (PILL_W * PILL_H * 4) as usize];

    let start = Instant::now();
    let mut during = 0u32;
    let mut frames = 0u32;
    while start.elapsed() < Duration::from_millis(1200) {
        let phase = start.elapsed().as_secs_f32() * 6.0;
        draw_pill(&mut pixmap, &font, phase)?;
        rgba_to_bgra(pixmap.data(), &mut bgra);
        conn.put_image(
            ImageFormat::Z_PIXMAP,
            win,
            gc,
            PILL_W as u16,
            PILL_H as u16,
            0,
            0,
            0,
            depth,
            &bgra,
        )?;
        conn.flush()?;
        if frames == 5 {
            during = active_window(&conn, root)?;
        }
        frames += 1;
        std::thread::sleep(Duration::from_millis(33));
    }

    conn.unmap_window(win)?;
    conn.destroy_window(win)?;
    conn.free_gc(gc)?;
    conn.free_colormap(cmap)?;
    conn.flush()?;

    let after = active_window(&conn, root)?;
    println!("overlay spike: frames={frames}, depth={depth}, pos=({x},{y})");
    println!("_NET_ACTIVE_WINDOW: before=0x{before:x}, during=0x{during:x}, after=0x{after:x}");
    if before != during || before != after {
        bail!("focus changed during overlay display!");
    }
    println!("zero focus steal check: PASS");
    Ok(())
}
