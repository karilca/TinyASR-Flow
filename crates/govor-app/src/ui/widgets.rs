//! Shared controls drawn from [`ThemeTokens`]: every page is built only from these, so sizes,
//! colours, focus rings and alignment stay identical across the app.

use egui::text::{LayoutJob, TextFormat};
use egui::{
    Align, Align2, Color32, CornerRadius, Frame, Id, Key, Label, Layout, Margin, Popup, Pos2, Rect,
    Response, RichText, Role, ScrollArea, Sense, Shape, Stroke, StrokeKind, TextEdit, Ui,
    UiBuilder, Vec2, Widget, WidgetInfo, pos2, vec2,
};

use crate::ui::theme::{RADIUS, RADIUS_CARD, ThemeTokens, Weight, font, icon_font, tok};

pub use egui_phosphor::regular as ph;

/// Widest readable content column.
const MAX_COLUMN: f32 = 860.0;
const PAGE_MARGIN: f32 = 36.0;
/// How far list rows reach outside the text column, so their text lines up with headings.
pub const ROW_BLEED: f32 = 14.0;

// ---------------------------------------------------------------- text

fn text(s: impl Into<String>, weight: Weight, size: f32, line: f32, color: Color32) -> RichText {
    RichText::new(s)
        .font(font(weight, size))
        .line_height(Some(line))
        .color(color)
}

/// Page title, 22/28.
pub fn title(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::SemiBold, 22.0, 28.0, c))
}

/// Large statement inside a page, 20/30.
pub fn headline(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::SemiBold, 20.0, 30.0, c))
}

/// Opening statement with one emphasised value, 26/36.
pub fn hero(ui: &mut Ui, before: &str, value: &str, after: &str) {
    let t = tok(ui);
    let mut job = LayoutJob::default();
    for (s, color) in [(before, t.text), (value, t.accent), (after, t.text)] {
        job.append(
            s,
            0.0,
            TextFormat {
                font_id: font(Weight::SemiBold, 26.0),
                line_height: Some(36.0),
                color,
                ..Default::default()
            },
        );
    }
    ui.add(Label::new(job).wrap());
}

/// Settings section title, 17/24.
pub fn section_title(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::SemiBold, 17.0, 24.0, c))
}

/// Heading above a group, 14/20.
pub fn subheading(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::SemiBold, 14.0, 20.0, c))
}

/// Quiet heading such as a day name, 13/18.
pub fn overline(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).muted;
    ui.label(text(s, Weight::SemiBold, 13.0, 18.0, c))
}

pub fn strong(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::Medium, 14.0, 20.0, c))
}

pub fn muted(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).muted;
    ui.label(text(s, Weight::Regular, 14.0, 20.0, c))
}

/// Single-line table cells, 15 px like dictated text.
pub fn row_strong(ui: &mut Ui, s: &str) -> Response {
    let c = tok(ui).text;
    ui.add(Label::new(text(s, Weight::SemiBold, 15.0, 22.0, c)).truncate())
}

pub fn row_muted(ui: &mut Ui, s: &str) -> Response {
    let c = tok(ui).muted;
    ui.add(Label::new(text(s, Weight::Regular, 14.0, 20.0, c)).truncate())
}

/// Label above a field with an optional quieter note beside it.
pub fn field_label(ui: &mut Ui, label: impl Into<String>, note: impl Into<String>) {
    let t = tok(ui);
    let note = note.into();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(text(label, Weight::SemiBold, 13.0, 18.0, t.text));
        if !note.is_empty() {
            ui.add(Label::new(text(note, Weight::Regular, 13.0, 18.0, t.muted)).truncate());
        }
    });
}

/// Helper text, 13/18.
pub fn small(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).muted;
    ui.label(text(s, Weight::Regular, 13.0, 18.0, c))
}

pub fn small_accent(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).accent;
    ui.label(text(s, Weight::Regular, 13.0, 18.0, c))
}

pub fn small_danger(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).danger;
    ui.label(text(s, Weight::Regular, 13.0, 18.0, c))
}

pub fn small_strong(ui: &mut Ui, s: impl Into<String>) -> Response {
    let c = tok(ui).text;
    ui.label(text(s, Weight::Medium, 13.0, 18.0, c))
}

/// Dictated text. Always selectable and larger than the interface text around it.
pub fn dictation(ui: &mut Ui, s: impl Into<String>, size: f32) -> Response {
    let c = tok(ui).text;
    ui.add(
        Label::new(text(s, Weight::Regular, size, (size * 1.5).round(), c))
            .wrap()
            .selectable(true),
    )
}

/// Dictated text on one line, shortened to fit.
pub fn dictation_line(ui: &mut Ui, s: impl Into<String>, size: f32) -> Response {
    let c = tok(ui).text;
    ui.add(Label::new(text(s, Weight::Regular, size, (size * 1.5).round(), c)).truncate())
}

/// Time of day in the narrow first column of a list.
pub fn time_label(ui: &mut Ui, s: &str) {
    let c = tok(ui).muted;
    let (rect, _) = ui.allocate_exact_size(vec2(44.0, 23.0), Sense::hover());
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        s,
        font(Weight::Regular, 13.0),
        c,
    );
    ui.add_space(8.0);
}

pub fn icon(ui: &mut Ui, glyph: &str, size: f32, color: Color32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_icon(ui, glyph, rect.center(), size, color);
    resp
}

fn paint_icon(ui: &Ui, glyph: &str, center: Pos2, size: f32, color: Color32) {
    let galley = ui
        .painter()
        .layout_no_wrap(glyph.to_owned(), icon_font(size), color);
    // Centre by the painted outline: icon fonts carry uneven vertical metrics.
    let offset = galley.mesh_bounds.center();
    ui.painter()
        .galley(center - offset.to_vec2(), galley, color);
}

/// Accent-coloured confirmation line with a check mark.
pub fn confirmed(ui: &mut Ui, s: impl Into<String>) {
    let c = tok(ui).accent;
    ui.horizontal(|ui| {
        icon(ui, ph::CHECK_CIRCLE, 18.0, c);
        ui.label(text(s, Weight::Medium, 14.0, 20.0, c));
    });
}

// ---------------------------------------------------------------- pages

/// Fixed top part of a page: title row and everything that must not scroll away.
pub fn page_header(ui: &mut Ui, label: impl Into<String>, right: impl FnOnce(&mut Ui)) {
    column(ui, |ui| {
        ui.add_space(28.0);
        header(ui, label, right);
    });
}

/// Full-height page with a centred column. `header` stays in place while `content` scrolls.
pub fn page<R>(
    ui: &mut Ui,
    id: &str,
    header: impl FnOnce(&mut Ui),
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    column(ui, |ui| {
        ui.add_space(28.0);
        header(ui);
    });
    scroll_column(ui, id, content)
}

fn column_margin(width: f32) -> f32 {
    ((width - MAX_COLUMN) / 2.0).max(PAGE_MARGIN)
}

/// Centres `content` in the page column without scrolling.
pub fn column<R>(ui: &mut Ui, content: impl FnOnce(&mut Ui) -> R) -> R {
    let m = column_margin(ui.available_width());
    Frame::NONE
        .inner_margin(Margin::symmetric(m as i8, 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

pub fn scroll_column<R>(ui: &mut Ui, id: &str, content: impl FnOnce(&mut Ui) -> R) -> R {
    ScrollArea::vertical()
        .id_salt(id)
        .auto_shrink(false)
        .show(ui, |ui| {
            column(ui, |ui| {
                let r = content(ui);
                ui.add_space(28.0);
                r
            })
        })
        .inner
}

/// Title row with controls on the right.
pub fn header(ui: &mut Ui, label: impl Into<String>, right: impl FnOnce(&mut Ui)) {
    let label = label.into();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
    let mut r = child(
        ui,
        rect,
        Layout::right_to_left(Align::Center),
        "header-right",
    );
    right(&mut r);
    let mut l = child(
        ui,
        rect,
        Layout::left_to_right(Align::Center),
        "header-left",
    );
    title(&mut l, label);
    ui.add_space(12.0);
}

/// One line of fixed height whose items are centred on each other.
pub fn bar(ui: &mut Ui, height: f32, content: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let layout = Layout::left_to_right(Align::Center);
    content(&mut child(ui, rect, layout, "bar"));
}

/// Two full-height panes side by side with `bottom` left free below; each closure gets its own clipped area.
pub fn panes(
    ui: &mut Ui,
    left_width: f32,
    bottom: f32,
    left: impl FnOnce(&mut Ui),
    right: impl FnOnce(&mut Ui),
) {
    let mut rect = ui.available_rect_before_wrap();
    rect.max.y -= bottom;
    let (a, b) = rect.split_left_right_at_x(rect.left() + left_width);
    left(&mut child(ui, a, Layout::top_down(Align::Min), "pane-left"));
    right(&mut child(
        ui,
        b,
        Layout::top_down(Align::Min),
        "pane-right",
    ));
    ui.allocate_rect(rect, Sense::hover());
}

pub fn child(ui: &mut Ui, rect: Rect, layout: Layout, salt: impl egui::AsIdSalt) -> Ui {
    ui.new_child(UiBuilder::new().max_rect(rect).layout(layout).id_salt(salt))
}

// ---------------------------------------------------------------- buttons

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Primary,
    Normal,
    Quiet,
}

/// Push button. Exactly one primary button belongs on a page.
pub struct Btn<'a> {
    label: String,
    icon: Option<&'a str>,
    kind: Kind,
    danger: bool,
    small: bool,
    caret: bool,
}

impl<'a> Btn<'a> {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon: None,
            kind: Kind::Normal,
            danger: false,
            small: false,
            caret: false,
        }
    }
    pub fn icon(mut self, glyph: &'a str) -> Self {
        self.icon = Some(glyph);
        self
    }
    pub fn primary(mut self) -> Self {
        self.kind = Kind::Primary;
        self
    }
    pub fn quiet(mut self) -> Self {
        self.kind = Kind::Quiet;
        self
    }
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }
    /// Marks a control that opens a list.
    fn select(mut self) -> Self {
        self.caret = true;
        self
    }
    pub fn clicked(self, ui: &mut Ui) -> bool {
        ui.add(self).clicked()
    }
}

fn focus_ring(ui: &Ui, resp: &Response, rect: Rect, radius: u8, t: &ThemeTokens) {
    if resp.has_focus() {
        ui.painter().rect_stroke(
            rect.expand(2.0),
            CornerRadius::same(radius + 2),
            Stroke::new(2.0, t.accent),
            StrokeKind::Inside,
        );
    }
}

/// Text colour laid over `base`, used for hover and press feedback.
fn tint(base: Color32, over: Color32, amount: f32) -> Color32 {
    base.lerp_to_gamma(over, amount)
}

impl Widget for Btn<'_> {
    fn ui(self, ui: &mut Ui) -> Response {
        let t = tok(ui);
        let (h, pad, size, gap) = if self.caret {
            (34.0, 12.0, 14.0, 8.0)
        } else if self.small {
            (30.0, 10.0, 13.0, 6.0)
        } else {
            (36.0, 14.0, 14.0, 8.0)
        };
        let weight = if self.caret {
            Weight::Regular
        } else {
            Weight::Medium
        };
        let galley = ui.painter().layout_no_wrap(
            self.label.clone(),
            font(weight, size),
            Color32::PLACEHOLDER,
        );
        let icon_w = if self.icon.is_some() { 16.0 + gap } else { 0.0 };
        let caret_w = if self.caret { 14.0 + gap } else { 0.0 };
        let (rect, resp) = ui.allocate_exact_size(
            vec2(pad * 2.0 + icon_w + galley.size().x + caret_w, h),
            Sense::click(),
        );
        let enabled = ui.is_enabled();
        resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &self.label));
        if !ui.is_rect_visible(rect) {
            return resp;
        }
        let (fill, stroke, mut fg) = match self.kind {
            Kind::Primary => (t.accent, t.accent, t.on_accent),
            Kind::Normal if self.caret => (t.surface, t.control, t.text),
            Kind::Normal => (t.surface, t.line, t.text),
            Kind::Quiet => (Color32::TRANSPARENT, Color32::TRANSPARENT, t.muted),
        };
        if self.danger {
            fg = t.danger;
        }
        let amount = if resp.is_pointer_button_down_on() {
            0.14
        } else {
            0.07 * ui.ctx().animate_bool(resp.id, resp.hovered())
        };
        let fill = if self.kind == Kind::Quiet {
            t.text.gamma_multiply(amount)
        } else {
            tint(
                fill,
                if self.kind == Kind::Primary {
                    t.bg
                } else {
                    t.text
                },
                amount,
            )
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS),
            fill,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
        focus_ring(ui, &resp, rect, RADIUS, &t);
        let mut x = rect.left() + pad;
        if let Some(g) = self.icon {
            paint_icon(ui, g, pos2(x + 8.0, rect.center().y), 16.0, fg);
            x += icon_w;
        }
        let y = rect.center().y - galley.size().y / 2.0;
        ui.painter().galley(pos2(x, y), galley, fg);
        if self.caret {
            paint_icon(
                ui,
                ph::CARET_DOWN,
                pos2(rect.right() - pad - 7.0, rect.center().y),
                14.0,
                fg,
            );
        }
        resp
    }
}

/// Square icon-only button; `label` is its tooltip and accessible name.
pub fn icon_btn(ui: &mut Ui, glyph: &str, label: impl Into<String>) -> Response {
    let t = tok(ui);
    let label = label.into();
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::click());
    let enabled = ui.is_enabled();
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, &label));
    let hover = ui.ctx().animate_bool(resp.id, resp.hovered());
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(RADIUS),
        t.text.gamma_multiply(0.07 * hover),
    );
    focus_ring(ui, &resp, rect, RADIUS, &t);
    paint_icon(
        ui,
        glyph,
        rect.center(),
        18.0,
        if resp.hovered() { t.text } else { t.muted },
    );
    resp.on_hover_text(label)
}

/// Plain accent-coloured text link.
pub fn link(ui: &mut Ui, label: impl Into<String>) -> Response {
    let t = tok(ui);
    let label = label.into();
    let galley = ui
        .painter()
        .layout_no_wrap(label.clone(), font(Weight::SemiBold, 13.0), t.accent);
    let (rect, resp) = ui.allocate_exact_size(vec2(galley.size().x, 24.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::Link, true, &label));
    focus_ring(ui, &resp, rect.expand2(vec2(4.0, 0.0)), 4, &t);
    let pos = pos2(rect.left(), rect.center().y - galley.size().y / 2.0);
    if resp.hovered() {
        ui.painter().hline(
            rect.x_range(),
            pos.y + galley.size().y,
            Stroke::new(1.0, t.accent),
        );
    }
    ui.painter().galley(pos, galley, t.accent);
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Sidebar entry and list entry share one selected look.
pub fn nav_item(ui: &mut Ui, glyph: Option<&str>, label: &str, selected: bool) -> bool {
    let t = tok(ui);
    let h = if glyph.is_some() { 36.0 } else { 34.0 };
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Tab, true, selected, label));
    let fill = if selected {
        t.accent_soft
    } else {
        t.text
            .gamma_multiply(0.05 * ui.ctx().animate_bool(resp.id, resp.hovered()))
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS), fill);
    focus_ring(ui, &resp, rect.shrink(2.0), RADIUS - 2, &t);
    let mut x = rect.left() + 10.0;
    if let Some(g) = glyph {
        let c = if selected { t.accent } else { t.muted };
        paint_icon(ui, g, pos2(x + 9.0, rect.center().y), 18.0, c);
        x += 28.0;
    }
    let fg = if selected { t.text } else { t.muted };
    paint_line(ui, label, font(Weight::Medium, 14.0), fg, x, rect);
    resp.clicked()
}

/// Two-line entry in a side list (snippets, notes).
pub fn list_item(ui: &mut Ui, label: &str, detail: &str, selected: bool) -> bool {
    let t = tok(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::click());
    let rect = rect.with_max_y(rect.bottom() - 2.0);
    resp.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, selected, label));
    let fill = if selected {
        t.accent_soft
    } else {
        t.text
            .gamma_multiply(0.05 * ui.ctx().animate_bool(resp.id, resp.hovered()))
    };
    ui.painter()
        .rect_filled(rect, CornerRadius::same(RADIUS), fill);
    focus_ring(ui, &resp, rect.shrink(2.0), RADIUS - 2, &t);
    let x = rect.left() + 12.0;
    let (top, bottom) = rect.split_top_bottom_at_fraction(0.5);
    paint_line(
        ui,
        label,
        font(Weight::Medium, 14.0),
        t.text,
        x,
        top.translate(vec2(0.0, 5.0)),
    );
    paint_line(
        ui,
        detail,
        font(Weight::Regular, 13.0),
        t.muted,
        x,
        bottom.translate(vec2(0.0, -5.0)),
    );
    resp.clicked()
}

/// One vertically centred line, shortened with an ellipsis when it does not fit.
fn paint_line(ui: &Ui, s: &str, f: egui::FontId, color: Color32, x: f32, rect: Rect) {
    let mut job = LayoutJob::simple_singleline(s.replace('\n', " "), f, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width((rect.right() - 10.0 - x).max(0.0));
    let galley = ui.painter().layout_job(job);
    let y = rect.center().y - galley.size().y / 2.0;
    ui.painter().galley(pos2(x, y), galley, color);
}

// ---------------------------------------------------------------- choices

pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> bool {
    let t = tok(ui);
    let (rect, mut resp) = ui.allocate_exact_size(vec2(38.0, 24.0), Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    resp.widget_info(|| WidgetInfo::selected(Role::Switch, true, *on, label));
    let track = Rect::from_center_size(rect.center(), vec2(38.0, 22.0));
    let k = ui.ctx().animate_bool(resp.id, *on);
    ui.painter().rect(
        track,
        CornerRadius::same(11),
        tint(t.surface, t.accent, k),
        Stroke::new(1.0, tint(t.control, t.accent, k)),
        StrokeKind::Inside,
    );
    focus_ring(ui, &resp, track, 11, &t);
    let x = egui::lerp(track.left() + 11.0..=track.right() - 11.0, k);
    ui.painter().circle_filled(
        pos2(x, track.center().y),
        7.0,
        tint(t.control, t.on_accent, k),
    );
    resp.changed()
}

pub fn checkbox(ui: &mut Ui, on: bool, label: &str) -> bool {
    let t = tok(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, label));
    let b = Rect::from_center_size(rect.center(), Vec2::splat(18.0));
    let (fill, stroke) = if on {
        (t.accent, t.accent)
    } else {
        (t.surface, t.control)
    };
    ui.painter().rect(
        b,
        CornerRadius::same(5),
        fill,
        Stroke::new(1.5, stroke),
        StrokeKind::Inside,
    );
    if on {
        let c = b.center();
        ui.painter().line(
            vec![
                c + vec2(-4.0, 0.3),
                c + vec2(-1.2, 3.0),
                c + vec2(4.2, -3.0),
            ],
            Stroke::new(1.8, t.on_accent),
        );
    }
    focus_ring(ui, &resp, b, 5, &t);
    resp.clicked()
}

pub fn radio(ui: &mut Ui, on: bool, label: &str) -> bool {
    let t = tok(ui);
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
    let c = rect.center();
    if on {
        ui.painter().circle_filled(c, 9.0, t.accent);
        ui.painter().circle_filled(c, 3.5, t.surface);
    } else {
        ui.painter()
            .circle(c, 8.25, t.surface, Stroke::new(1.5, t.control));
    }
    focus_ring(
        ui,
        &resp,
        Rect::from_center_size(c, Vec2::splat(18.0)),
        9,
        &t,
    );
    resp.clicked()
}

/// Segmented switch between a few short options.
pub fn segmented<T: PartialEq + Clone>(
    ui: &mut Ui,
    options: &[(T, String)],
    current: &mut T,
) -> bool {
    let t = tok(ui);
    let galleys: Vec<_> = options
        .iter()
        .map(|(_, l)| {
            ui.painter()
                .layout_no_wrap(l.clone(), font(Weight::Medium, 13.0), Color32::PLACEHOLDER)
        })
        .collect();
    let w: f32 = galleys.iter().map(|g| g.size().x + 26.0).sum::<f32>() + 4.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 36.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS),
        t.sidebar,
        Stroke::new(1.0, t.line),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 3.0;
    let mut changed = false;
    for (i, ((value, label), g)) in options.iter().zip(galleys).enumerate() {
        let cell = Rect::from_min_size(
            pos2(x, rect.top() + 3.0),
            vec2(g.size().x + 24.0, rect.height() - 6.0),
        );
        x += g.size().x + 26.0;
        let r = ui.interact(cell, resp.id.with(i), Sense::click());
        let on = value == current;
        r.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, on, label));
        if r.clicked() && !on {
            *current = value.clone();
            changed = true;
        }
        if on {
            ui.painter().rect(
                cell,
                CornerRadius::same(6),
                t.surface,
                Stroke::new(1.0, t.line),
                StrokeKind::Inside,
            );
        }
        focus_ring(ui, &r, cell.shrink(2.0), 4, &t);
        let fg = if on || r.hovered() { t.text } else { t.muted };
        ui.painter().galley(cell.center() - g.size() / 2.0, g, fg);
    }
    changed
}

/// Dropdown for choosing one value; returns whether it changed.
pub fn select<T: PartialEq + Clone>(
    ui: &mut Ui,
    options: &[(T, String)],
    current: &mut T,
    name: &str,
) -> bool {
    select_opened(ui, options, current, name).0
}

/// Like [`select`], and also reports the click that opens the list.
pub fn select_opened<T: PartialEq + Clone>(
    ui: &mut Ui,
    options: &[(T, String)],
    current: &mut T,
    name: &str,
) -> (bool, bool) {
    let label = options
        .iter()
        .find(|(v, _)| v == current)
        .map_or_else(String::new, |(_, l)| l.clone());
    let short = shorten(&label, 30);
    let resp = ui.add(Btn::new(short).select());
    resp.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, format!("{name}: {label}")));
    let mut changed = false;
    menu(&resp, |ui| {
        ui.set_min_width((resp.rect.width() - 12.0).max(140.0));
        for (v, l) in options {
            if menu_item(ui, if v == current { ph::CHECK } else { "" }, l, false) {
                changed |= v != current;
                *current = v.clone();
            }
        }
    });
    (changed, resp.clicked())
}

/// Shortens `s` to `max` characters with an ellipsis.
pub fn shorten(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_owned();
    }
    let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// Popup menu attached to a button. Returns whether it is open.
pub fn menu(resp: &Response, content: impl FnOnce(&mut Ui)) -> bool {
    let t: ThemeTokens = resp
        .ctx
        .data(|d| d.get_temp(Id::unique("govor-theme-tokens")))
        .unwrap_or(ThemeTokens::light());
    Popup::menu(resp)
        .gap(6.0)
        .align(egui::RectAlign::BOTTOM_END)
        .frame(
            Frame::new()
                .fill(t.surface)
                .stroke(Stroke::new(1.0, t.line))
                .corner_radius(CornerRadius::same(RADIUS_CARD))
                .shadow(egui::Shadow {
                    offset: [0, 6],
                    blur: 20,
                    spread: 0,
                    color: t.shadow,
                })
                .inner_margin(Margin::same(6)),
        )
        .show(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            ScrollArea::vertical()
                .max_height(340.0)
                .show(ui, |ui| content(ui));
        })
        .is_some()
}

pub fn menu_item(ui: &mut Ui, glyph: &str, label: &str, danger: bool) -> bool {
    let clicked = menu_entry(ui, glyph, label, danger, false).clicked();
    if clicked {
        ui.close();
    }
    clicked
}

/// Menu entry that opens a second menu beside it.
pub fn submenu(ui: &mut Ui, glyph: &str, label: &str, content: impl FnOnce(&mut Ui)) {
    let resp = menu_entry(ui, glyph, label, false, true);
    egui::containers::menu::SubMenu::new().show(ui, &resp, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.set_min_width(140.0);
        content(ui);
    });
}

fn menu_entry(ui: &mut Ui, glyph: &str, label: &str, danger: bool, opens: bool) -> Response {
    let t = tok(ui);
    let fg = if danger { t.danger } else { t.text };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(Weight::Regular, 14.0), fg);
    let w = (galley.size().x + if opens { 72.0 } else { 50.0 }).max(ui.min_size().x);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 34.0), Sense::click());
    resp.widget_info(|| WidgetInfo::labeled(Role::MenuItem, true, label));
    if resp.hovered() || resp.has_focus() {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(6),
            if danger { t.danger_soft } else { t.sidebar },
        );
    }
    if !glyph.is_empty() {
        paint_icon(
            ui,
            glyph,
            pos2(rect.left() + 19.0, rect.center().y),
            18.0,
            fg,
        );
    }
    ui.painter().galley(
        pos2(rect.left() + 38.0, rect.center().y - galley.size().y / 2.0),
        galley,
        fg,
    );
    if opens {
        let at = pos2(rect.right() - 16.0, rect.center().y);
        paint_icon(ui, ph::CARET_RIGHT, at, 14.0, t.muted);
    }
    resp
}

pub fn menu_separator(ui: &mut Ui) {
    let t = tok(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.min_size().x, 11.0), Sense::hover());
    ui.painter().hline(
        rect.x_range().shrink(4.0),
        rect.center().y,
        Stroke::new(1.0, t.line),
    );
}

// ---------------------------------------------------------------- fields

/// Bordered text input with the app's focus ring.
pub struct Field<'a> {
    value: &'a mut String,
    hint: String,
    icon: Option<&'a str>,
    width: f32,
    height: f32,
    multiline: bool,
    limit: Option<usize>,
}

impl<'a> Field<'a> {
    pub fn new(value: &'a mut String, hint: impl Into<String>) -> Self {
        Self {
            value,
            hint: hint.into(),
            icon: None,
            width: f32::INFINITY,
            height: 36.0,
            multiline: false,
            limit: None,
        }
    }
    pub fn icon(mut self, glyph: &'a str) -> Self {
        self.icon = Some(glyph);
        self
    }
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    pub fn multiline(mut self, height: f32) -> Self {
        self.multiline = true;
        self.height = height;
        self
    }
    pub fn limit(mut self, chars: usize) -> Self {
        self.limit = Some(chars);
        self
    }

    pub fn show(self, ui: &mut Ui, id_salt: impl egui::AsIdSalt) -> Response {
        let t = tok(ui);
        let id = ui.make_persistent_id(id_salt);
        let w = self.width.min(ui.available_width());
        let (rect, _) = ui.allocate_exact_size(vec2(w, self.height), Sense::hover());
        let focused = ui.memory(|m| m.has_focus(id));
        let stroke = if focused {
            Stroke::new(2.0, t.accent)
        } else {
            Stroke::new(1.0, t.control)
        };
        ui.painter().rect(
            rect,
            CornerRadius::same(RADIUS),
            t.surface,
            stroke,
            StrokeKind::Inside,
        );
        let mut inner = rect.shrink2(vec2(12.0, 2.0));
        if let Some(g) = self.icon {
            paint_icon(
                ui,
                g,
                pos2(inner.left() + 8.0, rect.center().y),
                16.0,
                t.muted,
            );
            inner.min.x += 24.0;
        }
        let size = if self.multiline { 15.0 } else { 14.0 };
        let hint = RichText::new(self.hint)
            .font(font(Weight::Regular, size))
            .color(t.muted);
        let limit = self.limit.unwrap_or(usize::MAX);
        if self.multiline {
            inner = rect.shrink2(vec2(2.0, 3.0));
            let mut layouter = text_layouter(font(Weight::Regular, size), 22.0, t.text);
            let mut c = child(ui, inner, Layout::top_down(Align::Min), (id, "scroll"));
            ScrollArea::vertical()
                .id_salt(id)
                .auto_shrink(false)
                .show(&mut c, |ui| {
                    ui.add(
                        TextEdit::multiline(self.value)
                            .id(id)
                            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 7)))
                            .layouter(&mut layouter)
                            .hint_text(hint)
                            .char_limit(limit)
                            .min_size(vec2(0.0, inner.height()))
                            .desired_width(f32::INFINITY),
                    )
                })
                .inner
        } else {
            let mut c = child(
                ui,
                inner,
                Layout::left_to_right(Align::Center),
                (id, "line"),
            );
            c.add(
                TextEdit::singleline(self.value)
                    .id(id)
                    .frame(Frame::NONE)
                    .font(font(Weight::Regular, size))
                    .hint_text(hint)
                    .char_limit(limit)
                    .margin(Margin::ZERO)
                    .align(egui::Align2::LEFT_CENTER)
                    .min_size(inner.size())
                    .desired_width(inner.width()),
            )
        }
    }
}

/// Lays out edited text with the line height used for reading.
fn text_layouter(
    font_id: egui::FontId,
    line: f32,
    color: Color32,
) -> impl FnMut(&Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley> {
    move |ui, buf, wrap| {
        let mut job = LayoutJob::single_section(
            buf.as_str().to_owned(),
            TextFormat {
                font_id: font_id.clone(),
                color,
                line_height: Some(line),
                ..Default::default()
            },
        );
        job.wrap.max_width = wrap;
        ui.painter().layout_job(job)
    }
}

/// Field-shaped prompt that shows the app is waiting for a key press.
pub fn listening_field(ui: &mut Ui, label: &str, width: f32) {
    let t = tok(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
    ui.painter().rect(
        rect,
        CornerRadius::same(RADIUS),
        t.surface,
        Stroke::new(2.0, t.accent),
        StrokeKind::Inside,
    );
    let f = font(Weight::Regular, 14.0);
    paint_line(ui, label, f, t.text, rect.left() + 12.0, rect);
}

/// Borderless editor used for note titles and bodies.
pub fn bare_edit(
    ui: &mut Ui,
    id: Id,
    value: &mut String,
    hint: impl Into<String>,
    multiline: bool,
    min_size: Vec2,
) -> Response {
    let t = tok(ui);
    let f = if multiline {
        font(Weight::Regular, 16.0)
    } else {
        font(Weight::SemiBold, 22.0)
    };
    let hint = RichText::new(hint).font(f.clone()).color(t.muted);
    let edit = if multiline {
        TextEdit::multiline(value)
    } else {
        TextEdit::singleline(value)
    };
    let mut layouter = text_layouter(f, if multiline { 26.0 } else { 32.0 }, t.text);
    ui.add(
        edit.id(id)
            .frame(Frame::NONE)
            .margin(Margin::ZERO)
            .hint_text(hint)
            .layouter(&mut layouter)
            .min_size(min_size)
            .desired_width(min_size.x),
    )
}

// ---------------------------------------------------------------- small marks

pub fn kbd(ui: &mut Ui, key: &str) {
    let t = tok(ui);
    let galley = ui
        .painter()
        .layout_no_wrap(key.to_owned(), font(Weight::Medium, 13.0), t.text);
    let w = (galley.size().x + 16.0).max(26.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 26.0), Sense::hover());
    let r = CornerRadius::same(6);
    ui.painter().rect_filled(rect, r, t.control);
    let face = Rect::from_min_max(rect.min, rect.max - vec2(0.0, 1.5));
    ui.painter().rect(
        face,
        r,
        t.surface,
        Stroke::new(1.0, t.control),
        StrokeKind::Inside,
    );
    ui.painter()
        .galley(face.center() - galley.size() / 2.0, galley, t.text);
}

/// Shows a shortcut such as `Ctrl+Alt+Space` as separate key caps.
pub fn keys(ui: &mut Ui, combo: &str) {
    for k in combo.split('+').filter(|k| !k.is_empty()) {
        kbd(ui, k);
    }
}

/// Same as [`keys`] for right-to-left rows.
pub fn keys_rtl(ui: &mut Ui, combo: &str) {
    ui.spacing_mut().item_spacing.x = 5.0;
    for k in combo.rsplit('+').filter(|k| !k.is_empty()) {
        kbd(ui, k);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Accent,
    Neutral,
    Warning,
    Danger,
}

impl Tone {
    fn colors(self, t: &ThemeTokens) -> (Color32, Color32) {
        match self {
            Self::Accent => (t.accent, t.accent_soft),
            Self::Neutral => (t.muted, t.sidebar),
            Self::Warning => (t.warning, t.warning_soft),
            Self::Danger => (t.danger, t.danger_soft),
        }
    }
}

pub fn badge(ui: &mut Ui, label: &str, tone: Tone) {
    let t = tok(ui);
    let (fg, bg) = tone.colors(&t);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font(Weight::Medium, 12.0), fg);
    let (rect, _) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, fg);
}

pub fn progress(ui: &mut Ui, fraction: f32, width: f32) {
    let t = tok(ui);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 6.0), Sense::hover());
    resp.widget_info(|| WidgetInfo::new(Role::ProgressIndicator));
    let r = CornerRadius::same(3);
    ui.painter().rect_filled(rect, r, t.line);
    let mut done = rect;
    done.set_width(rect.width() * fraction.clamp(0.0, 1.0));
    ui.painter().rect_filled(done, r, t.accent);
}

/// The app's signature: rounded bars that move only with real sound. `levels` holds recent
/// microphone RMS values, newest last; an empty slice draws the resting dotted line.
pub fn waveform(ui: &mut Ui, levels: &[f32], height: f32) {
    let t = tok(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let n = ((rect.width() + 4.0) / 8.0).floor() as usize;
    let used = n as f32 * 8.0 - 4.0;
    let left = rect.center().x - used / 2.0;
    let color = if levels.is_empty() {
        t.control
    } else {
        t.accent
    };
    for i in 0..n {
        let level = (levels.len() + i)
            .checked_sub(n)
            .and_then(|k| levels.get(k))
            .copied()
            .unwrap_or(0.0);
        let taper = (std::f32::consts::PI * (i as f32 + 0.5) / n as f32)
            .sin()
            .max(0.12);
        let h = ((level * 7.0).clamp(0.0, 1.0) * taper * height).max(4.0);
        let bar = Rect::from_center_size(
            pos2(left + i as f32 * 8.0 + 2.0, rect.center().y),
            vec2(4.0, h),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(2), color);
    }
}

// ---------------------------------------------------------------- rows and surfaces

/// White surface for content that is entered or adjusted.
pub fn card<R>(ui: &mut Ui, pad: Vec2, content: impl FnOnce(&mut Ui) -> R) -> R {
    let t = tok(ui);
    Frame::new()
        .fill(t.surface)
        .stroke(Stroke::new(1.0, t.line))
        .corner_radius(CornerRadius::same(RADIUS_CARD))
        .inner_margin(Margin::symmetric(pad.x as i8, pad.y as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui)
        })
        .inner
}

/// Lets `content` reach as far outside the column as list rows do.
pub fn bleed(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    Frame::NONE
        .outer_margin(Margin::symmetric(-(ROW_BLEED as i8), 0))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

/// How a [`split`] row lines up its two sides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowAlign {
    Center,
    Top,
}

/// A row with wrapping content on the left and controls on the right, aligned to each other.
///
/// The content height is only known after layout, so it is remembered between frames and a
/// changed height triggers one extra layout pass instead of a visible jump.
pub fn split(
    ui: &mut Ui,
    id: Id,
    min_height: f32,
    pad: Vec2,
    align: RowAlign,
    right: impl FnOnce(&mut Ui),
    left: impl FnOnce(&mut Ui),
) -> Rect {
    let (known, known_right): (f32, f32) = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let room = ui.available_width() - pad.x * 2.0;
    // In a small window wide controls move below the text instead of squeezing it.
    let stacked = align == RowAlign::Center && known_right > 0.0 && room - known_right < 150.0;
    let below = if stacked { 44.0 } else { 0.0 };
    let height = (known + below + pad.y * 2.0).max(min_height);
    let origin = ui.cursor().min;
    let outer = Rect::from_min_size(origin, vec2(ui.available_width(), height));
    let inner = outer.shrink2(pad);

    let band = match align {
        RowAlign::Center if stacked => inner.with_min_y(inner.bottom() - 36.0),
        RowAlign::Center => inner,
        RowAlign::Top => inner.with_max_y(inner.top() + 30.0),
    };
    let mut r = child(
        ui,
        band,
        Layout::right_to_left(Align::Center),
        (id, "right"),
    );
    r.spacing_mut().item_spacing.x = 8.0;
    let start = r.cursor();
    right(&mut r);
    let used = r.min_rect().width();
    let right_width = if r.cursor() == start { 0.0 } else { used };
    let taken = if stacked || right_width == 0.0 {
        0.0
    } else {
        right_width + 16.0
    };

    let top = match align {
        RowAlign::Center if stacked => inner.top(),
        RowAlign::Center => inner.center().y - known / 2.0,
        RowAlign::Top => inner.top(),
    };
    let area = Rect::from_min_max(
        pos2(inner.left(), top),
        pos2(
            (inner.right() - taken).max(inner.left() + 40.0),
            f32::INFINITY,
        ),
    );
    let mut l = child(ui, area, Layout::top_down(Align::Min), (id, "left"));
    l.spacing_mut().item_spacing.y = 1.0;
    left(&mut l);
    let content = l.min_rect().height();
    if (content - known).abs() > 0.5 || (right_width - known_right).abs() > 0.5 {
        ui.data_mut(|d| d.insert_temp(id, (content, right_width)));
        ui.ctx().request_discard("row height changed");
    }
    ui.allocate_rect(outer, Sense::hover());
    outer
}

/// Rows of a settings card, separated by thin lines.
pub struct Rows {
    id: Id,
    n: usize,
}

impl Rows {
    /// Draws a card whose rows are added through the closure.
    pub fn card(ui: &mut Ui, salt: &str, content: impl FnOnce(&mut Ui, &mut Self)) {
        let id = ui.scope_id().with(salt);
        card(ui, Vec2::ZERO, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            content(ui, &mut Self { id, n: 0 });
        });
    }

    pub fn separator(&mut self, ui: &mut Ui) {
        if self.n > 0 {
            let c = tok(ui).line;
            ui.painter().hline(
                ui.max_rect().x_range(),
                ui.cursor().top(),
                Stroke::new(1.0, c),
            );
        }
        self.n += 1;
    }

    /// Title, optional explanation, and controls added from the right edge inwards.
    pub fn row(&mut self, ui: &mut Ui, name: &str, desc: &str, right: impl FnOnce(&mut Ui)) {
        self.row_with(ui, right, |ui| {
            strong(ui, name);
            if !desc.is_empty() {
                small(ui, desc);
            }
        });
    }

    pub fn row_with(
        &mut self,
        ui: &mut Ui,
        right: impl FnOnce(&mut Ui),
        left: impl FnOnce(&mut Ui),
    ) {
        self.separator(ui);
        let id = self.id.with(self.n);
        split(
            ui,
            id,
            60.0,
            vec2(16.0, 12.0),
            RowAlign::Center,
            right,
            left,
        );
    }

    /// Column names above the rows.
    pub fn header(&mut self, ui: &mut Ui, right: impl FnOnce(&mut Ui), left: impl FnOnce(&mut Ui)) {
        self.n += 1;
        let id = self.id.with("header");
        split(ui, id, 42.0, vec2(16.0, 9.0), RowAlign::Center, right, left);
    }

    /// On/off setting; returns whether it changed.
    pub fn toggle(&mut self, ui: &mut Ui, name: &str, desc: &str, on: &mut bool) -> bool {
        let mut changed = false;
        self.row(ui, name, desc, |ui| changed = toggle(ui, on, name));
        changed
    }

    /// Row led by a checkbox or radio button.
    pub fn lead(
        &mut self,
        ui: &mut Ui,
        lead: impl FnOnce(&mut Ui),
        right: impl FnOnce(&mut Ui),
        left: impl FnOnce(&mut Ui),
    ) {
        self.separator(ui);
        let id = self.id.with(self.n);
        let mark = Rect::from_min_size(ui.cursor().min + vec2(13.0, 0.0), vec2(24.0, 0.0));
        let outer = split(
            ui,
            id,
            60.0,
            vec2(16.0, 12.0),
            RowAlign::Center,
            right,
            |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(30.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        left(ui);
                    });
                });
            },
        );
        let mark = mark.with_min_y(outer.top()).with_max_y(outer.bottom());
        let mut c = child(ui, mark, Layout::left_to_right(Align::Center), (id, "lead"));
        lead(&mut c);
    }
}

/// A list row reaching slightly outside the column. `content` receives whether the row is
/// active (pointer over it, keyboard focus inside, or its menu open) and returns whether a
/// menu is open.
pub fn list_row(
    ui: &mut Ui,
    id: Id,
    first: bool,
    after_active: bool,
    content: impl FnOnce(&mut Ui, bool) -> bool,
) -> bool {
    let t = tok(ui);
    let last: Rect = ui.data(|d| d.get_temp(id)).unwrap_or(Rect::NOTHING);
    let origin = ui.cursor().min;
    let now = Rect::from_min_size(origin, last.size()).expand2(vec2(ROW_BLEED, 0.0));
    let held: bool = ui.data(|d| d.get_temp(id.with("held"))).unwrap_or(false);
    let focus = ui.interact(now, id.with("focus"), Sense::focusable_noninteractive());
    let active = held || focus.has_focus() || ui.rect_contains_pointer(now);

    let bg = ui.painter().add(Shape::Noop);
    let inner = ui.scope(|ui| {
        ui.set_width(ui.available_width());
        content(ui, active)
    });
    let rect = Rect::from_min_max(
        origin,
        pos2(inner.response.rect.right(), inner.response.rect.bottom()),
    );
    let full = rect.expand2(vec2(ROW_BLEED, 0.0));
    if active {
        ui.painter().set(
            bg,
            egui::epaint::RectShape::new(
                full,
                CornerRadius::same(RADIUS),
                t.surface,
                Stroke::new(1.0, t.line),
                StrokeKind::Inside,
            ),
        );
    } else if !first && !after_active {
        ui.painter()
            .hline(full.x_range(), full.top(), Stroke::new(1.0, t.line));
    }
    focus_ring(ui, &focus, full.shrink(2.0), RADIUS - 2, &t);
    let child_focus = active
        && ui.memory(|m| m.focused()).is_some_and(|f| {
            ui.ctx()
                .read_response(f)
                .is_some_and(|r| full.contains_rect(r.rect))
        });
    ui.data_mut(|d| {
        d.insert_temp(id, rect);
        d.insert_temp(id.with("held"), inner.inner || child_focus);
    });
    active
}

/// Message strip with an optional action on the right. `lead_text` is emphasised.
pub fn notice(
    ui: &mut Ui,
    salt: &str,
    tone: Tone,
    glyph: &str,
    lead_text: &str,
    rest: &str,
    right: impl FnOnce(&mut Ui),
) {
    let t = tok(ui);
    let (fg, bg) = tone.colors(&t);
    let id = ui.scope_id().with(("notice", salt));
    let shape = ui.painter().add(Shape::Noop);
    let rect = split(
        ui,
        id,
        46.0,
        vec2(12.0, 8.0),
        RowAlign::Center,
        right,
        |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                let (r, _) = ui.allocate_exact_size(vec2(18.0, 20.0), Sense::hover());
                paint_icon(ui, glyph, r.center(), 18.0, fg);
                let mut job = LayoutJob::default();
                let fmt = |w| TextFormat {
                    font_id: font(w, 14.0),
                    color: t.text,
                    line_height: Some(20.0),
                    ..Default::default()
                };
                job.append(lead_text, 0.0, fmt(Weight::SemiBold));
                if !rest.is_empty() {
                    let gap = if lead_text.is_empty() { 0.0 } else { 4.0 };
                    job.append(rest, gap, fmt(Weight::Regular));
                }
                ui.add(Label::new(job).wrap());
            });
        },
    );
    ui.painter().set(
        shape,
        egui::epaint::RectShape::filled(rect, CornerRadius::same(RADIUS), bg),
    );
}

/// Explains an empty page and offers the first step. Returns whether the action was clicked.
pub fn empty_state(ui: &mut Ui, glyph: &str, head: &str, text: &str, action: &str) -> bool {
    let c = tok(ui).accent;
    let mut clicked = false;
    ui.scope(|ui| {
        ui.set_max_width(400.0);
        card(ui, vec2(20.0, 22.0), |ui| {
            icon(ui, glyph, 24.0, c);
            ui.add_space(4.0);
            subheading(ui, head);
            small(ui, text);
            ui.add_space(8.0);
            if !action.is_empty() {
                clicked = Btn::new(action).small().clicked(ui);
            }
        });
    });
    clicked
}

/// Small confirmation dialog. Returns `Some(true)` on confirm and `Some(false)` on dismiss.
pub fn confirm(ctx: &egui::Context, head: &str, text: &str, yes: &str, no: &str) -> Option<bool> {
    let mut out = None;
    let frame = Frame::popup(&ctx.global_style()).inner_margin(Margin::same(22));
    let modal = egui::Modal::new(Id::unique("govor-confirm"))
        .frame(frame)
        .show(ctx, |ui| {
            ui.set_width(360.0);
            section_title(ui, head);
            muted(ui, text);
            ui.add_space(10.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if Btn::new(yes).danger().clicked(ui) {
                    out = Some(true);
                }
                if Btn::new(no).clicked(ui) {
                    out = Some(false);
                }
            });
        });
    if out.is_none() && (modal.should_close() || ctx.input(|i| i.key_pressed(Key::Escape))) {
        out = Some(false);
    }
    out
}

/// One column of [`day_bars`].
pub struct Bar {
    pub label: String,
    pub value: String,
    pub tip: String,
    pub amount: u64,
}

/// Column chart with one bar per day; only the highest bar carries its value.
pub fn day_bars(ui: &mut Ui, days: &[Bar]) {
    let t = tok(ui);
    let h = 168.0;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
    if days.is_empty() {
        return;
    }
    let max = days.iter().map(|d| d.amount).max().unwrap_or(0);
    let gap = 8.0;
    let w = (rect.width() - gap * (days.len() as f32 - 1.0)) / days.len() as f32;
    let base = rect.top() + 136.0;
    let mut labelled = false;
    for (
        i,
        Bar {
            label,
            value,
            tip,
            amount: v,
        },
    ) in days.iter().enumerate()
    {
        let x = rect.left() + i as f32 * (w + gap);
        let bh = if max == 0 {
            2.0
        } else {
            (*v as f32 / max as f32 * 118.0).max(2.0)
        };
        let bar = Rect::from_min_max(pos2(x, base - bh), pos2(x + w, base));
        let r = ui.interact(
            Rect::from_min_max(pos2(x, rect.top()), pos2(x + w, rect.bottom())),
            ui.scope_id().with(("bar", i)),
            Sense::hover(),
        );
        let color = if *v == 0 {
            t.line
        } else if r.hovered() {
            tint(t.accent, t.text, 0.25)
        } else {
            t.accent
        };
        ui.painter().rect_filled(bar, CornerRadius::same(3), color);
        ui.painter().text(
            pos2(x + w / 2.0, base + 16.0),
            Align2::CENTER_CENTER,
            label,
            font(Weight::Regular, 12.0),
            t.muted,
        );
        if *v == max && max > 0 && !labelled {
            labelled = true;
            ui.painter().text(
                pos2(x + w / 2.0, bar.top() - 4.0),
                Align2::CENTER_BOTTOM,
                value,
                font(Weight::SemiBold, 12.0),
                t.text,
            );
        }
        r.on_hover_text(tip);
    }
}

/// Horizontal bar with a name on the left and a value on the right.
pub fn value_bar(ui: &mut Ui, name: &str, value: &str, fraction: f32) {
    let t = tok(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    let name_rect = rect.with_max_x(rect.left() + 130.0);
    paint_line(
        ui,
        name,
        font(Weight::Regular, 14.0),
        t.text,
        rect.left(),
        name_rect,
    );
    ui.painter().text(
        rect.right_center(),
        Align2::RIGHT_CENTER,
        value,
        font(Weight::Regular, 14.0),
        t.muted,
    );
    let (x0, x1) = (name_rect.right(), rect.right() - 104.0);
    if x1 > x0 {
        let w = ((x1 - x0) * fraction.clamp(0.0, 1.0)).max(2.0);
        let bar = Rect::from_min_size(pos2(x0, rect.center().y - 5.0), vec2(w, 10.0));
        ui.painter()
            .rect_filled(bar, CornerRadius::same(3), t.accent);
    }
}
