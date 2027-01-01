//! Unified design tokens for Govor (calm teal accent, light & dark palettes,
//! generous spacing, rounded corners, and bundled Inter fonts with full Croatian glyphs).

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Stroke, Visuals};
use govor_core::config::ThemeMode;

#[derive(Debug, Clone, Copy)]
pub struct ThemeTokens {
    pub accent: Color32,
    pub accent_hover: Color32,
    pub danger: Color32,
    pub warning: Color32,
    pub bg_window: Color32,
    pub bg_card: Color32,
    pub bg_input: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
}

impl ThemeTokens {
    pub fn dark() -> Self {
        Self {
            accent: Color32::from_rgb(45, 190, 152),
            accent_hover: Color32::from_rgb(66, 208, 170),
            danger: Color32::from_rgb(235, 92, 92),
            warning: Color32::from_rgb(245, 158, 11),
            bg_window: Color32::from_rgb(18, 22, 28),
            bg_card: Color32::from_rgb(26, 31, 40),
            bg_input: Color32::from_rgb(15, 18, 24),
            border: Color32::from_rgb(48, 57, 72),
            text_primary: Color32::from_rgb(238, 242, 247),
            text_muted: Color32::from_rgb(148, 163, 184),
        }
    }

    pub fn light() -> Self {
        Self {
            accent: Color32::from_rgb(15, 148, 116),
            accent_hover: Color32::from_rgb(12, 128, 100),
            danger: Color32::from_rgb(205, 52, 52),
            warning: Color32::from_rgb(196, 120, 8),
            bg_window: Color32::from_rgb(246, 248, 250),
            bg_card: Color32::from_rgb(255, 255, 255),
            bg_input: Color32::from_rgb(241, 245, 249),
            border: Color32::from_rgb(214, 222, 232),
            text_primary: Color32::from_rgb(17, 24, 39),
            text_muted: Color32::from_rgb(100, 116, 139),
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

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        "inter-regular".to_owned(),
        FontData::from_static(include_bytes!("../../../../assets/fonts/Inter-Regular.ttf")).into(),
    );
    fonts.font_data.insert(
        "inter-semibold".to_owned(),
        FontData::from_static(include_bytes!(
            "../../../../assets/fonts/Inter-SemiBold.ttf"
        ))
        .into(),
    );
    if let Some(fam) = fonts.families.get_mut(&FontFamily::Proportional) {
        fam.insert(0, "inter-regular".to_owned());
    }
    ctx.set_fonts(fonts);
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) -> ThemeTokens {
    let (tok, is_dark) = ThemeTokens::for_mode(mode);
    let mut visuals = if is_dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = tok.bg_window;
    visuals.window_fill = tok.bg_card;
    visuals.extreme_bg_color = tok.bg_input;
    visuals.selection.bg_fill = tok.accent.linear_multiply(0.32);
    visuals.selection.stroke = Stroke::new(1.0, tok.accent);
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.widgets.noninteractive.bg_fill = tok.bg_card;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, tok.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tok.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(8);

    visuals.widgets.inactive.bg_fill = tok.bg_card;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, tok.border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, tok.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = tok.bg_input;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2, tok.accent_hover);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, tok.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = tok.accent;
    visuals.widgets.active.bg_stroke = Stroke::new(1.2, tok.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    let egui_theme = if is_dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_visuals_of(egui_theme, visuals);
    ctx.set_theme(egui_theme);
    ctx.style_mut_of(egui_theme, |style| {
        style.spacing.item_spacing = egui::vec2(10.0, 9.0);
        style.spacing.button_padding = egui::vec2(12.0, 6.0);
        style.animation_time = 0.14;
    });

    tok
}
