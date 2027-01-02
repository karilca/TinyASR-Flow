//! First start: three steps, one question each.

use egui::{Align, CornerRadius, Layout, Sense, Ui, UiBuilder, vec2};
use govor_core::state::InputEvent;

use crate::orchestrator::{UiCommand, UiPhase};
use crate::ui::settings::{MicState, language_row};
use crate::ui::widgets::{self as w, Btn, Field, Rows, ph};
use crate::ui::{Cx, dictate, theme};

const STEPS: u8 = 3;

#[derive(Default)]
pub struct FirstRunState {
    step: u8,
    mic: MicState,
    text: String,
    last_seen: String,
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut FirstRunState) {
    let t = theme::tok(ui);
    let full = ui.max_rect();
    let size = vec2(
        460.0f32.min(full.width() - 32.0),
        480.0f32.min(full.height() - 32.0),
    );
    let card = egui::Rect::from_center_size(full.center(), size);
    ui.painter().rect(
        card,
        CornerRadius::same(theme::RADIUS_CARD),
        t.bg,
        egui::Stroke::new(1.0, t.line),
        egui::StrokeKind::Inside,
    );
    let inner = card.shrink2(vec2(28.0, 26.0));
    let mut c = ui.new_child(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min))
            .id_salt(("first-run", st.step)),
    );
    let ui = &mut c;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for i in 0..STEPS {
            let (r, _) = ui.allocate_exact_size(vec2(28.0, 4.0), Sense::hover());
            let color = if i <= st.step { t.accent } else { t.line };
            ui.painter().rect_filled(r, CornerRadius::same(2), color);
        }
    });
    ui.add_space(14.0);
    match st.step {
        0 => microphone(ui, cx, st),
        1 => languages(ui, cx),
        _ => first_sentence(ui, cx, st),
    }
    ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
        ui.horizontal(|ui| {
            if st.step == 0 {
                if Btn::new(cx.t("action-skip")).quiet().clicked(ui) {
                    finish(cx, st);
                }
            } else if Btn::new(cx.t("action-back")).quiet().clicked(ui) {
                go(cx, st, -1);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if st.step + 1 < STEPS {
                    if Btn::new(cx.t("action-next")).primary().clicked(ui) {
                        go(cx, st, 1);
                    }
                } else if Btn::new(cx.t("action-finish")).primary().clicked(ui) {
                    finish(cx, st);
                }
            });
        });
    });
}

fn stop_test(cx: &Cx<'_>, st: &mut FirstRunState) {
    if st.mic.started {
        cx.send(UiCommand::StopMicTest);
        st.mic.started = false;
    }
}

fn go(cx: &Cx<'_>, st: &mut FirstRunState, by: i8) {
    stop_test(cx, st);
    st.step = st.step.saturating_add_signed(by).min(STEPS - 1);
}

fn finish(cx: &mut Cx<'_>, st: &mut FirstRunState) {
    stop_test(cx, st);
    cx.config.first_run_completed = true;
    cx.dirty = true;
}

fn microphone(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut FirstRunState) {
    // The step is about hearing the user, so listening starts on its own, once.
    if !st.mic.started {
        st.mic.start(cx);
    }
    w::headline(ui, cx.t("first-mic-title"));
    w::muted(ui, cx.t("first-mic-text"));
    ui.add_space(8.0);
    st.mic.picker(ui, cx);
    ui.add_space(14.0);
    w::waveform(ui, &cx.snap.levels, 70.0);
    ui.add_space(12.0);
    if st.mic.heard(cx) {
        w::confirmed(ui, cx.t("mic-heard"));
    } else if let Some(err) = &cx.snap.last_error {
        w::small_danger(ui, err);
    }
}

fn languages(ui: &mut Ui, cx: &mut Cx<'_>) {
    w::headline(ui, cx.t("first-lang-title"));
    w::muted(ui, cx.t("first-lang-text"));
    ui.add_space(10.0);
    let mut codes = vec!["hr".to_owned(), "en".to_owned()];
    for c in &cx.config.selected_languages {
        if !codes.iter().any(|k| k.eq_ignore_ascii_case(c)) {
            codes.push(c.clone());
        }
    }
    Rows::card(ui, "first-languages", |ui, rows| {
        for code in &codes {
            language_row(ui, cx, rows, code, true);
        }
    });
    ui.add_space(4.0);
    if let Some(err) = &cx.snap.last_error {
        w::small_danger(ui, err);
    } else {
        w::small(ui, cx.t("first-lang-more"));
    }
}

fn first_sentence(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut FirstRunState) {
    w::headline(ui, cx.t("first-try-title"));
    dictate::hold_line(ui, cx, false);
    ui.add_space(10.0);
    // Shown from the result itself, so it appears even if pasting into this window fails.
    if cx.snap.last_dictation != st.last_seen {
        st.last_seen = cx.snap.last_dictation.clone();
        st.text = st.last_seen.clone();
    }
    Field::new(&mut st.text, cx.t("first-try-hint"))
        .multiline(120.0)
        .show(ui, "first-try");
    ui.add_space(8.0);
    match cx.snap.phase {
        UiPhase::Recording => {
            w::waveform(ui, &cx.snap.levels, 30.0);
            if Btn::new(cx.t("action-finish-dictation"))
                .icon(ph::STOP)
                .small()
                .clicked(ui)
            {
                cx.handle.trigger_input(InputEvent::ToggleHandsFree);
            }
        }
        UiPhase::Processing => drop(w::muted(ui, cx.t("status-writing"))),
        UiPhase::Ready => {
            if !st.last_seen.is_empty() {
                w::confirmed(ui, cx.t("first-try-done"));
            } else {
                if let Some(err) = &cx.snap.last_error {
                    w::small_danger(ui, err);
                }
                if Btn::new(cx.t("action-start"))
                    .icon(ph::MICROPHONE)
                    .small()
                    .clicked(ui)
                {
                    cx.handle.trigger_input(InputEvent::ToggleHandsFree);
                }
            }
        }
    }
}
