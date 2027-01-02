//! Shared pure-Rust floating pill renderer (`tiny-skia` + `fontdue`).
//! Works identically across X11 `override_redirect`, Wayland `layer-shell`,
//! and Windows `WS_EX_NOACTIVATE` layered windows.
//!
//! One layout function places every element, and drawing, window size and hit testing all read
//! it, so a button can never be drawn in one place and react in another.

use std::sync::OnceLock;

use fontdue::{Font, FontSettings};
use tiny_skia::{Color, FillRule, LineCap, Paint, PathBuilder, Pixmap, Rect, Stroke, Transform};
use tracing::error;

const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Medium.ttf");

const HEIGHT: f32 = 44.0;
const PAD_LEFT: f32 = 16.0;
const PAD_RIGHT: f32 = 8.0;
const GAP: f32 = 12.0;
const ROUND: f32 = 28.0;
const TEXT: f32 = 13.0;
const BARS: usize = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTheme {
    Dark,
    Light,
}

/// Visual state rendered inside the floating pill bar. Labels arrive already translated.
#[derive(Debug, Clone, PartialEq)]
pub enum OverlayView {
    Hidden,
    Idle {
        language: String,
    },
    Recording {
        language: String,
        levels: Vec<f32>,
        hands_free: bool,
        elapsed_secs: u64,
        /// Countdown shown instead of the elapsed time close to the recording limit.
        time_left: Option<String>,
        preview: Option<String>,
    },
    Processing {
        label: String,
    },
    Error {
        message: String,
        /// Label of the copy button; `None` when there is nothing to copy.
        copy_label: Option<String>,
    },
    UndoNotice {
        message: String,
        undo_label: String,
    },
}

/// Interactive button hitboxes inside the floating pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayAction {
    None,
    Drag,
    Stop,
    Cancel,
    ToggleLanguage,
    CopyLast,
    Dismiss,
    Undo,
}

type Rgba = (u8, u8, u8, u8);

struct Palette {
    surface: Rgba,
    side: Rgba,
    line: Rgba,
    control: Rgba,
    text: Rgba,
    muted: Rgba,
    accent: Rgba,
    on_accent: Rgba,
    warning: Rgba,
    danger: Rgba,
}

impl Palette {
    fn of(theme: OverlayTheme) -> Self {
        match theme {
            OverlayTheme::Light => Self {
                surface: (255, 255, 255, 255),
                side: (234, 238, 236, 255),
                line: (217, 223, 220, 255),
                control: (132, 145, 139, 255),
                text: (23, 33, 29, 255),
                muted: (86, 99, 93, 255),
                accent: (10, 117, 88, 255),
                on_accent: (255, 255, 255, 255),
                warning: (138, 90, 0, 255),
                danger: (179, 55, 47, 255),
            },
            OverlayTheme::Dark => Self {
                surface: (30, 35, 33, 255),
                side: (17, 20, 18, 255),
                line: (50, 57, 54, 255),
                control: (111, 124, 118, 255),
                text: (234, 239, 236, 255),
                muted: (157, 169, 163, 255),
                accent: (70, 201, 160, 255),
                on_accent: (8, 33, 26, 255),
                warning: (224, 174, 85, 255),
                danger: (240, 138, 126, 255),
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ink {
    Text,
    Warning,
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    /// Microphone levels as bars.
    Levels {
        warning: bool,
    },
    /// Three-beat activity bars while text is being written.
    Busy,
    Text {
        label: String,
        ink: Ink,
    },
    Badge(String),
    Button(String),
    Stop,
    Close,
    Alert,
}

struct Placed {
    x: f32,
    w: f32,
    part: Part,
    action: OverlayAction,
}

fn font() -> Option<&'static Font> {
    static FONT: OnceLock<Option<Font>> = OnceLock::new();
    FONT.get_or_init(|| {
        Font::from_bytes(FONT_BYTES, FontSettings::default())
            .map_err(|e| error!(%e, "bundled Inter-Medium.ttf failed to load"))
            .ok()
    })
    .as_ref()
}

fn text_width(text: &str, size: f32) -> f32 {
    font().map_or(0.0, |f| {
        text.chars()
            .map(|c| f.metrics(c, size).advance_width)
            .sum::<f32>()
            .ceil()
    })
}

/// Places the elements of `view` left to right and returns them with the total width.
fn layout(view: &OverlayView) -> (f32, Vec<Placed>) {
    use OverlayAction as A;
    let text = |label: String, ink| (Part::Text { label, ink }, A::Drag);
    let parts: Vec<(Part, OverlayAction)> = match view {
        OverlayView::Hidden | OverlayView::Idle { .. } => Vec::new(),
        OverlayView::Recording {
            language,
            elapsed_secs,
            time_left,
            ..
        } => {
            let warning = time_left.is_some();
            let mut v = vec![(Part::Levels { warning }, A::Drag)];
            if let Some(left) = time_left {
                v.push(text(left.clone(), Ink::Warning));
            } else {
                v.push(text(
                    format!("{}:{:02}", elapsed_secs / 60, elapsed_secs % 60),
                    Ink::Text,
                ));
                v.push((
                    Part::Badge(language.to_ascii_uppercase()),
                    A::ToggleLanguage,
                ));
            }
            v.push((Part::Stop, A::Stop));
            v.push((Part::Close, A::Cancel));
            v
        }
        OverlayView::Processing { label } => vec![
            (Part::Busy, A::Drag),
            text(label.clone(), Ink::Text),
            (Part::Close, A::Cancel),
        ],
        OverlayView::Error {
            message,
            copy_label,
        } => {
            let mut v = vec![
                (Part::Alert, A::Drag),
                text(truncate_chars(message, 42), Ink::Text),
            ];
            if let Some(label) = copy_label {
                v.push((Part::Button(label.clone()), A::CopyLast));
            }
            v.push((Part::Close, A::Dismiss));
            v
        }
        OverlayView::UndoNotice {
            message,
            undo_label,
        } => vec![
            text(truncate_chars(message, 42), Ink::Text),
            (Part::Button(undo_label.clone()), A::Undo),
            (Part::Close, A::Dismiss),
        ],
    };
    let mut x = PAD_LEFT;
    let mut placed = Vec::with_capacity(parts.len());
    for (part, action) in parts {
        let w = match &part {
            Part::Levels { .. } => BARS as f32 * 6.0 - 3.0,
            Part::Busy => 5.0 * 6.0 - 3.0,
            // Digits are measured as the widest one so the pill does not twitch every second.
            Part::Text { label, .. } => {
                text_width(&label.replace(|c: char| c.is_ascii_digit(), "0"), TEXT)
            }
            Part::Badge(label) => text_width(label, 12.0) + 16.0,
            Part::Button(label) => text_width(label, TEXT) + 20.0,
            Part::Stop | Part::Close => ROUND,
            Part::Alert => 18.0,
        };
        placed.push(Placed { x, w, part, action });
        x += w + GAP;
    }
    (x - GAP + PAD_RIGHT, placed)
}

#[derive(Default)]
pub struct PillRenderer;

impl PillRenderer {
    pub fn new() -> Self {
        Self
    }

    pub fn dimensions(view: &OverlayView) -> (u32, u32) {
        match view {
            OverlayView::Hidden => (1, 1),
            OverlayView::Idle { .. } => (96, 16),
            _ => (layout(view).0.ceil() as u32, HEIGHT as u32),
        }
    }

    pub fn hit_test(view: &OverlayView, x: f32, y: f32) -> OverlayAction {
        let (w, h) = Self::dimensions(view);
        if x < 0.0 || y < 0.0 || x > w as f32 || y > h as f32 {
            return OverlayAction::None;
        }
        if matches!(view, OverlayView::Hidden) {
            return OverlayAction::None;
        }
        // The full height and half of each gap belong to the nearest element.
        layout(view)
            .1
            .iter()
            .find(|p| x >= p.x - GAP / 2.0 && x < p.x + p.w + GAP / 2.0)
            .map_or(OverlayAction::Drag, |p| p.action)
    }

    /// Renders `view` into an RGBA8 premultiplied pixel buffer `(width, height, rgba)`.
    pub fn render(
        &self,
        view: &OverlayView,
        theme: OverlayTheme,
        anim_phase: f32,
    ) -> (u32, u32, Vec<u8>) {
        let (w, h) = Self::dimensions(view);
        let Some(mut pixmap) = Pixmap::new(w, h) else {
            return (1, 1, vec![0, 0, 0, 0]);
        };
        pixmap.fill(Color::TRANSPARENT);
        if matches!(view, OverlayView::Hidden) {
            return (w, h, pixmap.take());
        }
        let c = Palette::of(theme);
        let (wf, hf) = (w as f32, h as f32);
        draw_round_rect(
            &mut pixmap,
            0.5,
            0.5,
            wf - 1.0,
            hf - 1.0,
            hf / 2.0,
            c.surface,
        );
        outline(&mut pixmap, 0.5, 0.5, wf - 1.0, hf - 1.0, hf / 2.0, c.line);

        if matches!(view, OverlayView::Idle { .. }) {
            // Calm thin indicator bar with a tiny accent dot.
            draw_round_rect(&mut pixmap, 24.0, 5.0, 6.0, 6.0, 3.0, c.accent);
            draw_round_rect(&mut pixmap, 36.0, 6.0, 36.0, 4.0, 2.0, c.control);
            return (w, h, pixmap.take());
        }

        let mid = hf / 2.0;
        let baseline = mid + 4.7;
        for p in layout(view).1 {
            match &p.part {
                Part::Levels { warning } => {
                    let levels: &[f32] = match view {
                        OverlayView::Recording { levels, .. } => levels,
                        _ => &[],
                    };
                    let color = if *warning { c.warning } else { c.accent };
                    for i in 0..BARS {
                        let level = (levels.len() + i)
                            .checked_sub(BARS)
                            .and_then(|k| levels.get(k))
                            .copied()
                            .unwrap_or(0.0);
                        let bh = ((level * 7.0).clamp(0.0, 1.0) * 26.0).max(3.0);
                        let x = p.x + i as f32 * 6.0;
                        draw_round_rect(&mut pixmap, x, mid - bh / 2.0, 3.0, bh, 1.5, color);
                    }
                }
                Part::Busy => {
                    for i in 0..5 {
                        let k = ((anim_phase * 5.0 - i as f32 * 0.9).sin() + 1.0) / 2.0;
                        let bh = 4.0 + k * 10.0;
                        let x = p.x + i as f32 * 6.0;
                        draw_round_rect(&mut pixmap, x, mid - bh / 2.0, 3.0, bh, 1.5, c.accent);
                    }
                }
                Part::Text { label, ink } => {
                    let color = match ink {
                        Ink::Text => c.text,
                        Ink::Warning => c.warning,
                    };
                    draw_text(&mut pixmap, label, p.x, baseline, TEXT, color);
                }
                Part::Badge(label) => {
                    draw_round_rect(&mut pixmap, p.x, mid - 10.0, p.w, 20.0, 10.0, c.side);
                    draw_text(&mut pixmap, label, p.x + 8.0, mid + 4.3, 12.0, c.muted);
                }
                Part::Button(label) => {
                    outline(
                        &mut pixmap,
                        p.x + 0.5,
                        mid - 14.5,
                        p.w - 1.0,
                        29.0,
                        8.0,
                        c.control,
                    );
                    draw_text(&mut pixmap, label, p.x + 10.0, baseline, TEXT, c.text);
                }
                Part::Stop => {
                    draw_round_rect(&mut pixmap, p.x, mid - 14.0, ROUND, ROUND, 14.0, c.accent);
                    draw_round_rect(
                        &mut pixmap,
                        p.x + 9.0,
                        mid - 5.0,
                        10.0,
                        10.0,
                        2.0,
                        c.on_accent,
                    );
                }
                Part::Close => {
                    draw_round_rect(&mut pixmap, p.x, mid - 14.0, ROUND, ROUND, 14.0, c.side);
                    let cx = p.x + ROUND / 2.0;
                    let lines = [
                        [(cx - 4.0, mid - 4.0), (cx + 4.0, mid + 4.0)],
                        [(cx + 4.0, mid - 4.0), (cx - 4.0, mid + 4.0)],
                    ];
                    draw_lines(&mut pixmap, &lines, 1.4, c.text);
                }
                Part::Alert => {
                    let cx = p.x + 9.0;
                    draw_round_rect(&mut pixmap, cx - 8.0, mid - 8.0, 16.0, 16.0, 8.0, c.danger);
                    let lines = [
                        [(cx, mid - 4.0), (cx, mid + 0.8)],
                        [(cx, mid + 3.8), (cx, mid + 3.9)],
                    ];
                    draw_lines(&mut pixmap, &lines, 1.8, c.surface);
                }
            }
        }
        (w, h, pixmap.take())
    }
}

fn draw_text(
    pixmap: &mut Pixmap,
    text: &str,
    start_x: f32,
    baseline_y: f32,
    px_size: f32,
    color: Rgba,
) {
    let Some(font) = font() else {
        return;
    };
    let pw = pixmap.width() as usize;
    let ph = pixmap.height() as usize;
    let data = pixmap.data_mut();
    let mut cursor_x = start_x;
    let base_alpha = color.3 as f32 / 255.0;

    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, px_size);
        let gx = cursor_x.round() as i32 + metrics.xmin;
        let gy = baseline_y.round() as i32 - metrics.height as i32 - metrics.ymin;
        for row in 0..metrics.height {
            for col in 0..metrics.width {
                let a = (bitmap[row * metrics.width + col] as f32 / 255.0) * base_alpha;
                if a <= 0.001 {
                    continue;
                }
                let px = gx + col as i32;
                let py = gy + row as i32;
                if px >= 0 && py >= 0 && (px as usize) < pw && (py as usize) < ph {
                    let idx = (py as usize * pw + px as usize) * 4;
                    let inv = 1.0 - a;
                    data[idx] = (color.0 as f32 * a + data[idx] as f32 * inv) as u8;
                    data[idx + 1] = (color.1 as f32 * a + data[idx + 1] as f32 * inv) as u8;
                    data[idx + 2] = (color.2 as f32 * a + data[idx + 2] as f32 * inv) as u8;
                    data[idx + 3] = (255.0 * a + data[idx + 3] as f32 * inv).min(255.0) as u8;
                }
            }
        }
        cursor_x += metrics.advance_width;
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

fn stroke_path(pixmap: &mut Pixmap, path: &tiny_skia::Path, width: f32, color: Rgba) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color.0, color.1, color.2, color.3);
    paint.anti_alias = true;
    let stroke = Stroke {
        width,
        line_cap: LineCap::Round,
        ..Default::default()
    };
    pixmap.stroke_path(path, &paint, &stroke, Transform::identity(), None);
}

fn outline(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
    if let Some(path) = pill_path(x, y, w, h, r) {
        stroke_path(pixmap, &path, 1.0, color);
    }
}

fn draw_lines(pixmap: &mut Pixmap, lines: &[[(f32, f32); 2]], width: f32, color: Rgba) {
    let mut pb = PathBuilder::new();
    for [a, b] in lines {
        pb.move_to(a.0, a.1);
        pb.line_to(b.0, b.1);
    }
    if let Some(path) = pb.finish() {
        stroke_path(pixmap, &path, width, color);
    }
}

fn pill_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.552_284_8 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn draw_round_rect(pixmap: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, r: f32, color: Rgba) {
    let path = if r <= 0.1 {
        Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect)
    } else {
        pill_path(x, y, w, h, r)
    };
    if let Some(path) = path {
        let mut paint = Paint::default();
        paint.set_color_rgba8(color.0, color.1, color.2, color.3);
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recording(time_left: Option<String>) -> OverlayView {
        OverlayView::Recording {
            language: "hr".into(),
            levels: vec![0.1, 0.4, 0.8],
            hands_free: false,
            elapsed_secs: 12,
            time_left,
            preview: None,
        }
    }

    #[test]
    fn hit_testing_and_croatian_rendering_work() {
        let view = recording(None);
        let (w, h, rgba) = PillRenderer::new().render(&view, OverlayTheme::Dark, 0.5);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        let at = |x: f32| PillRenderer::hit_test(&view, x, h as f32 / 2.0);
        assert_eq!(at(w as f32 - 18.0), OverlayAction::Cancel);
        assert_eq!(at(w as f32 - 58.0), OverlayAction::Stop);
        assert_eq!(at(w as f32 - 96.0), OverlayAction::ToggleLanguage);
        assert_eq!(at(24.0), OverlayAction::Drag);
    }

    #[test]
    fn labels_size_the_pill_and_keep_buttons_reachable() {
        let undo = |message: &str, undo_label: &str| OverlayView::UndoNotice {
            message: message.into(),
            undo_label: undo_label.into(),
        };
        let hr = undo("Diktat otkazan", "Vrati");
        let (w, h) = PillRenderer::dimensions(&hr);
        assert_eq!(h, 44);
        assert!(w > PillRenderer::dimensions(&undo("Da", "Vrati")).0);
        let at = |x: f32| PillRenderer::hit_test(&hr, x, 22.0);
        assert_eq!(at(w as f32 - 68.0), OverlayAction::Undo);
        assert_eq!(at(w as f32 - 18.0), OverlayAction::Dismiss);
        assert_eq!(at(20.0), OverlayAction::Drag);

        // The pill keeps its width while the seconds count.
        let left = |s: &str| PillRenderer::dimensions(&recording(Some(s.into()))).0;
        assert_eq!(left("još 0:58"), left("još 0:11"));
    }

    #[test]
    fn every_glyph_used_in_croatian_labels_is_in_the_font() {
        let font = font().unwrap();
        for c in "ČĆŽŠĐčćžšđ…0:".chars() {
            assert_ne!(font.lookup_glyph_index(c), 0, "missing glyph {c}");
        }
    }
}
