//! Shared pure-Rust floating pill renderer (`tiny-skia` + `fontdue`).
//! Works identically across X11 `override_redirect`, Wayland `layer-shell`,
//! and Windows `WS_EX_NOACTIVATE` layered windows.

use fontdue::{Font, FontSettings};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

const FONT_BYTES: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayTheme {
    Dark,
    Light,
}

/// Visual state rendered inside the floating pill bar.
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
        warning: Option<String>,
        preview: Option<String>,
    },
    Processing {
        language: String,
        phase: f32,
    },
    Error {
        message: String,
        can_copy: bool,
    },
    UndoNotice {
        message: String,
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

pub struct PillRenderer {
    font: Font,
}

impl Default for PillRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl PillRenderer {
    pub fn new() -> Self {
        let font = Font::from_bytes(FONT_BYTES, FontSettings::default())
            .unwrap_or_else(|e| panic!("bundled Inter-Regular.ttf failed to load: {e}"));
        Self { font }
    }

    pub fn dimensions(view: &OverlayView) -> (u32, u32) {
        match view {
            OverlayView::Hidden => (1, 1),
            OverlayView::Idle { .. } => (96, 16),
            OverlayView::Recording {
                warning: Some(_), ..
            } => (320, 48),
            OverlayView::Recording { .. } => (264, 44),
            OverlayView::Processing { .. } => (200, 40),
            OverlayView::Error { .. } => (340, 46),
            OverlayView::UndoNotice { .. } => (260, 40),
        }
    }

    pub fn hit_test(view: &OverlayView, x: f32, y: f32) -> OverlayAction {
        let (w, h) = Self::dimensions(view);
        if x < 0.0 || y < 0.0 || x > w as f32 || y > h as f32 {
            return OverlayAction::None;
        }
        match view {
            OverlayView::Hidden => OverlayAction::None,
            OverlayView::Idle { .. } => OverlayAction::Drag,
            OverlayView::Recording { .. } => {
                if x >= (w as f32 - 38.0) {
                    OverlayAction::Cancel
                } else if x >= (w as f32 - 74.0) {
                    OverlayAction::Stop
                } else if x >= (w as f32 - 116.0) {
                    OverlayAction::ToggleLanguage
                } else {
                    OverlayAction::Drag
                }
            }
            OverlayView::Processing { .. } => {
                if x >= (w as f32 - 38.0) {
                    OverlayAction::Cancel
                } else {
                    OverlayAction::Drag
                }
            }
            OverlayView::Error { can_copy, .. } => {
                if x >= (w as f32 - 38.0) {
                    OverlayAction::Dismiss
                } else if *can_copy && x >= (w as f32 - 96.0) {
                    OverlayAction::CopyLast
                } else {
                    OverlayAction::Drag
                }
            }
            OverlayView::UndoNotice { .. } => {
                if x >= (w as f32 - 76.0) {
                    OverlayAction::Undo
                } else {
                    OverlayAction::Dismiss
                }
            }
        }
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

        let (bg, border, fg, muted, accent, danger) = match theme {
            OverlayTheme::Dark => (
                (22, 26, 33, 240),
                (58, 67, 82, 220),
                (240, 244, 248, 255),
                (156, 168, 184, 255),
                (45, 190, 152, 255),
                (235, 92, 92, 255),
            ),
            OverlayTheme::Light => (
                (250, 251, 253, 244),
                (203, 213, 225, 255),
                (17, 24, 39, 255),
                (100, 116, 139, 255),
                (15, 148, 116, 255),
                (210, 56, 56, 255),
            ),
        };

        if matches!(view, OverlayView::Hidden) {
            return (w, h, pixmap.take());
        }

        // Pill background
        let wf = w as f32;
        let hf = h as f32;
        let r = hf / 2.0;
        if let Some(path) = pill_path(0.5, 0.5, wf - 1.0, hf - 1.0, r) {
            let mut p = Paint::default();
            p.set_color_rgba8(bg.0, bg.1, bg.2, bg.3);
            p.anti_alias = true;
            pixmap.fill_path(&path, &p, FillRule::Winding, Transform::identity(), None);

            let mut stroke = Paint::default();
            stroke.set_color_rgba8(border.0, border.1, border.2, border.3);
            stroke.anti_alias = true;
            pixmap.stroke_path(
                &path,
                &stroke,
                &tiny_skia::Stroke {
                    width: 1.0,
                    ..Default::default()
                },
                Transform::identity(),
                None,
            );
        }

        match view {
            OverlayView::Hidden => {}
            OverlayView::Idle { .. } => {
                // Calm thin indicator bar with tiny accent dot
                draw_round_rect(&mut pixmap, 30.0, 6.0, 36.0, 4.0, 2.0, muted);
                draw_round_rect(&mut pixmap, 14.0, 5.0, 6.0, 6.0, 3.0, accent);
            }
            OverlayView::Recording {
                language,
                levels,
                elapsed_secs,
                warning,
                ..
            } => {
                // Live waveform bars
                let bar_count = 12usize;
                for i in 0..bar_count {
                    let level = levels
                        .get(levels.len().saturating_sub(bar_count) + i)
                        .copied()
                        .unwrap_or(0.08);
                    let pulse = (anim_phase * 4.5 + i as f32 * 0.55).sin().abs() * 0.25;
                    let norm = (level * 6.0 + pulse).clamp(0.14, 1.0);
                    let bh = 5.0 + norm * (hf - 18.0);
                    let x = 18.0 + i as f32 * 7.0;
                    let y = (hf - bh) / 2.0;
                    let color = if warning.is_some() { danger } else { accent };
                    draw_round_rect(&mut pixmap, x, y, 4.0, bh, 2.0, color);
                }

                let time_label = if warning.is_some() {
                    "19m!".to_string()
                } else {
                    format!("{}:{:02}", elapsed_secs / 60, elapsed_secs % 60)
                };
                self.draw_text(&mut pixmap, &time_label, 108.0, hf * 0.5 + 4.5, 11.5, muted);

                // Language badge (clickable)
                let lang_upper = language.to_ascii_uppercase();
                draw_round_rect(
                    &mut pixmap,
                    wf - 114.0,
                    (hf - 22.0) / 2.0,
                    34.0,
                    22.0,
                    11.0,
                    border,
                );
                self.draw_text(
                    &mut pixmap,
                    &lang_upper,
                    wf - 106.0,
                    hf * 0.5 + 4.5,
                    11.0,
                    fg,
                );

                // Stop button (square)
                draw_round_rect(
                    &mut pixmap,
                    wf - 70.0,
                    (hf - 24.0) / 2.0,
                    26.0,
                    24.0,
                    12.0,
                    accent,
                );
                draw_round_rect(
                    &mut pixmap,
                    wf - 62.0,
                    (hf - 10.0) / 2.0,
                    10.0,
                    10.0,
                    2.0,
                    (255, 255, 255, 255),
                );

                // Cancel button (X)
                draw_round_rect(
                    &mut pixmap,
                    wf - 36.0,
                    (hf - 24.0) / 2.0,
                    24.0,
                    24.0,
                    12.0,
                    border,
                );
                self.draw_text(&mut pixmap, "×", wf - 29.0, hf * 0.5 + 5.5, 15.0, fg);
            }
            OverlayView::Processing { language, phase } => {
                for i in 0..3 {
                    let bounce = ((phase * 5.0 + i as f32 * 1.1).sin() + 1.0) * 0.5;
                    let size = 5.0 + bounce * 4.0;
                    draw_round_rect(
                        &mut pixmap,
                        20.0 + i as f32 * 12.0,
                        (hf - size) / 2.0,
                        size,
                        size,
                        size / 2.0,
                        accent,
                    );
                }
                let label = format!("Transkripcija ({})", language.to_ascii_uppercase());
                self.draw_text(&mut pixmap, &label, 62.0, hf * 0.5 + 4.5, 12.0, fg);
                draw_round_rect(
                    &mut pixmap,
                    wf - 34.0,
                    (hf - 22.0) / 2.0,
                    22.0,
                    22.0,
                    11.0,
                    border,
                );
                self.draw_text(&mut pixmap, "×", wf - 27.5, hf * 0.5 + 5.0, 14.0, fg);
            }
            OverlayView::Error { message, can_copy } => {
                draw_round_rect(
                    &mut pixmap,
                    14.0,
                    (hf - 10.0) / 2.0,
                    10.0,
                    10.0,
                    5.0,
                    danger,
                );
                let max_chars = if *can_copy { 30 } else { 38 };
                let truncated = truncate_chars(message, max_chars);
                self.draw_text(&mut pixmap, &truncated, 32.0, hf * 0.5 + 4.5, 12.0, fg);
                if *can_copy {
                    draw_round_rect(
                        &mut pixmap,
                        wf - 92.0,
                        (hf - 24.0) / 2.0,
                        48.0,
                        24.0,
                        12.0,
                        accent,
                    );
                    self.draw_text(
                        &mut pixmap,
                        "Copy",
                        wf - 81.0,
                        hf * 0.5 + 4.0,
                        11.0,
                        (255, 255, 255, 255),
                    );
                }
                draw_round_rect(
                    &mut pixmap,
                    wf - 34.0,
                    (hf - 22.0) / 2.0,
                    22.0,
                    22.0,
                    11.0,
                    border,
                );
                self.draw_text(&mut pixmap, "×", wf - 27.5, hf * 0.5 + 5.0, 14.0, fg);
            }
            OverlayView::UndoNotice { message } => {
                let truncated = truncate_chars(message, 26);
                self.draw_text(&mut pixmap, &truncated, 18.0, hf * 0.5 + 4.5, 12.0, fg);
                draw_round_rect(
                    &mut pixmap,
                    wf - 68.0,
                    (hf - 24.0) / 2.0,
                    54.0,
                    24.0,
                    12.0,
                    accent,
                );
                self.draw_text(
                    &mut pixmap,
                    "Undo",
                    wf - 55.0,
                    hf * 0.5 + 4.0,
                    11.5,
                    (255, 255, 255, 255),
                );
            }
        }

        (w, h, pixmap.take())
    }

    fn draw_text(
        &self,
        pixmap: &mut Pixmap,
        text: &str,
        start_x: f32,
        baseline_y: f32,
        px_size: f32,
        color: (u8, u8, u8, u8),
    ) {
        let pw = pixmap.width() as usize;
        let ph = pixmap.height() as usize;
        let data = pixmap.data_mut();
        let mut cursor_x = start_x;
        let base_alpha = color.3 as f32 / 255.0;

        for ch in text.chars() {
            let (metrics, bitmap) = self.font.rasterize(ch, px_size);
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
}

fn truncate_chars(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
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

fn draw_round_rect(
    pixmap: &mut Pixmap,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    color: (u8, u8, u8, u8),
) {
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

    #[test]
    fn hit_testing_and_croatian_rendering_work() {
        let renderer = PillRenderer::new();
        let view = OverlayView::Recording {
            language: "hr".into(),
            levels: vec![0.1, 0.4, 0.8],
            hands_free: false,
            elapsed_secs: 12,
            warning: None,
            preview: None,
        };
        let (w, h, rgba) = renderer.render(&view, OverlayTheme::Dark, 0.5);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert_eq!(
            PillRenderer::hit_test(&view, w as f32 - 18.0, h as f32 / 2.0),
            OverlayAction::Cancel
        );
        assert_eq!(
            PillRenderer::hit_test(&view, w as f32 - 58.0, h as f32 / 2.0),
            OverlayAction::Stop
        );
        assert_eq!(
            PillRenderer::hit_test(&view, 24.0, h as f32 / 2.0),
            OverlayAction::Drag
        );
    }
}
