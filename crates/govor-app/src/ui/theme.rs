//! Unified design tokens for Govor: one green accent, quiet neutral greys, light and dark
//! palettes, a fixed type scale, and bundled Inter + Phosphor fonts.

use egui::{
    Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Id, Stroke, Visuals,
};
use govor_core::config::ThemeMode;

/// Corner radius of controls (buttons, fields, list rows).
pub const RADIUS: u8 = 8;
/// Corner radius of surfaces (cards, menus, dialogs).
pub const RADIUS_CARD: u8 = 10;

/// Every colour used by the interface. Text pairs are kept at 4.5:1 contrast or better.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemeTokens {
    pub bg: Color32,
    pub sidebar: Color32,
    pub surface: Color32,
    pub line: Color32,
    /// Outline of interactive controls (3:1 against surfaces).
    pub control: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub accent_soft: Color32,
    pub danger: Color32,
    pub danger_soft: Color32,
    pub warning: Color32,
    pub warning_soft: Color32,
    pub shadow: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl ThemeTokens {
    pub const fn dark() -> Self {
        Self {
            bg: rgb(0x161A18),
            sidebar: rgb(0x111412),
            surface: rgb(0x1E2321),
            line: rgb(0x323936),
            control: rgb(0x6F7C76),
            text: rgb(0xEAEFEC),
            muted: rgb(0x9DA9A3),
            accent: rgb(0x46C9A0),
            on_accent: rgb(0x08211A),
            accent_soft: rgb(0x1D3A30),
            danger: rgb(0xF08A7E),
            danger_soft: rgb(0x3A2320),
            warning: rgb(0xE0AE55),
            warning_soft: rgb(0x362B16),
            shadow: Color32::from_black_alpha(128),
        }
    }

    pub const fn light() -> Self {
        Self {
            bg: rgb(0xF4F6F5),
            sidebar: rgb(0xEAEEEC),
            surface: rgb(0xFFFFFF),
            line: rgb(0xD9DFDC),
            control: rgb(0x84918B),
            text: rgb(0x17211D),
            muted: rgb(0x56635D),
            accent: rgb(0x0A7558),
            on_accent: rgb(0xFFFFFF),
            accent_soft: rgb(0xDCEEE7),
            danger: rgb(0xB3372F),
            danger_soft: rgb(0xF8E6E3),
            warning: rgb(0x8A5A00),
            warning_soft: rgb(0xF8EDD5),
            shadow: Color32::from_black_alpha(36),
        }
    }

    pub fn for_mode(mode: ThemeMode) -> (Self, bool) {
        let dark = match mode {
            ThemeMode::Dark => true,
            ThemeMode::Light => false,
            ThemeMode::System => govor_platform::system_prefers_dark(),
        };
        if dark {
            (Self::dark(), true)
        } else {
            (Self::light(), false)
        }
    }
}

/// Font weights bundled with the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    SemiBold,
}

pub fn font(weight: Weight, size: f32) -> FontId {
    let family = match weight {
        Weight::Regular => FontFamily::Proportional,
        Weight::Medium => FontFamily::Name("medium".into()),
        Weight::SemiBold => FontFamily::Name("semibold".into()),
    };
    FontId::new(size, family)
}

pub fn icon_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("icons".into()))
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let bundled: [(&str, &'static [u8]); 3] = [
        (
            "inter-regular",
            include_bytes!("../../../../assets/fonts/Inter-Regular.ttf"),
        ),
        (
            "inter-medium",
            include_bytes!("../../../../assets/fonts/Inter-Medium.ttf"),
        ),
        (
            "inter-semibold",
            include_bytes!("../../../../assets/fonts/Inter-SemiBold.ttf"),
        ),
    ];
    for (name, bytes) in bundled {
        fonts
            .font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
    }
    fonts.font_data.insert(
        "phosphor".to_owned(),
        FontData::from_static(egui_phosphor::Variant::Regular.font_bytes()).into(),
    );

    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    for (family, name) in [
        (FontFamily::Proportional, "inter-regular"),
        (FontFamily::Name("medium".into()), "inter-medium"),
        (FontFamily::Name("semibold".into()), "inter-semibold"),
        (FontFamily::Name("icons".into()), "phosphor"),
    ] {
        let mut list = vec![name.to_owned()];
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
}

fn tokens_id() -> Id {
    Id::unique("govor-theme-tokens")
}

/// Tokens of the theme applied last by [`apply_theme`].
pub fn tok(ui: &egui::Ui) -> ThemeTokens {
    ui.ctx()
        .data(|d| d.get_temp(tokens_id()))
        .unwrap_or(ThemeTokens::light())
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> ThemeTokens {
    let (tok, is_dark) = ThemeTokens::for_mode(mode);
    ctx.data_mut(|d| d.insert_temp(tokens_id(), tok));
    let mut visuals = if is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = tok.bg;
    visuals.window_fill = tok.surface;
    visuals.window_stroke = Stroke::new(1.0, tok.line);
    visuals.extreme_bg_color = tok.surface;
    visuals.override_text_color = Some(tok.text);
    visuals.weak_text_color = Some(tok.muted);
    visuals.selection.bg_fill = tok.accent.gamma_multiply(0.30);
    visuals.selection.stroke = Stroke::new(1.0, tok.accent);
    visuals.text_cursor.stroke = Stroke::new(1.5, tok.accent);
    visuals.window_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.menu_corner_radius = CornerRadius::same(RADIUS_CARD);
    visuals.popup_shadow = egui::Shadow {
        offset: [0, 6],
        blur: 20,
        spread: 0,
        color: tok.shadow,
    };
    visuals.window_shadow = visuals.popup_shadow;
    for (w, fill, stroke) in [
        (&mut visuals.widgets.noninteractive, tok.surface, tok.line),
        (&mut visuals.widgets.inactive, tok.control, tok.control),
        (&mut visuals.widgets.hovered, tok.muted, tok.control),
        (&mut visuals.widgets.active, tok.muted, tok.accent),
    ] {
        w.bg_fill = fill;
        w.bg_stroke = Stroke::new(1.0, stroke);
        w.fg_stroke = Stroke::new(1.0, tok.text);
        w.corner_radius = CornerRadius::same(RADIUS);
    }

    let egui_theme = if is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_visuals_of(egui_theme, visuals);
    ctx.set_theme(egui_theme);
    ctx.style_mut_of(egui_theme, |style| {
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.menu_margin = egui::Margin::same(6);
        style.interaction.selectable_labels = false;
        style.animation_time = 0.14;
    });

    tok
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        let lin = |v: u8| {
            let v = f32::from(v) / 255.0;
            if v <= 0.04045 {
                v / 12.92
            } else {
                ((v + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * lin(c.r()) + 0.7152 * lin(c.g()) + 0.0722 * lin(c.b())
    }

    fn contrast(a: Color32, b: Color32) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_contrast_meets_wcag_aa_in_both_themes() {
        for t in [ThemeTokens::light(), ThemeTokens::dark()] {
            for (fg, bg) in [
                (t.text, t.bg),
                (t.text, t.surface),
                (t.text, t.accent_soft),
                (t.muted, t.bg),
                (t.muted, t.surface),
                (t.muted, t.sidebar),
                (t.muted, t.accent_soft),
                (t.accent, t.bg),
                (t.accent, t.surface),
                (t.accent, t.accent_soft),
                (t.on_accent, t.accent),
                (t.danger, t.surface),
                (t.danger, t.danger_soft),
                (t.warning, t.warning_soft),
            ] {
                assert!(
                    contrast(fg, bg) >= 4.5,
                    "{fg:?} on {bg:?}: {}",
                    contrast(fg, bg)
                );
            }
            for bg in [t.bg, t.surface] {
                assert!(contrast(t.control, bg) >= 3.0);
            }
        }
    }
}
