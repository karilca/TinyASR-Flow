//! Start page: how to dictate, the running dictation, and the latest results.

use chrono::Local;
use egui::{Align, Key, Layout, Ui, vec2};
use govor_core::state::InputEvent;
use govor_store::HistoryEntry;

use crate::orchestrator::{UiCommand, UiPhase, UiSnapshot};
use crate::ui::widgets::{self as w, Btn, ph};
use crate::ui::{ActiveTab, Cx, format, theme};

#[derive(Default)]
pub struct DictateUiState {
    recent: Vec<HistoryEntry>,
    loaded: Option<std::time::Instant>,
}

impl DictateUiState {
    /// Reloads after a dictation and otherwise twice a second, which also catches edits.
    fn refresh(&mut self, cx: &Cx<'_>) {
        if self.loaded.is_none_or(|at| at.elapsed().as_millis() > 500) {
            self.recent = cx.db().list_history("", 12).unwrap_or_default();
            self.recent.retain(|h| !h.final_text.trim().is_empty());
            self.loaded = Some(std::time::Instant::now());
        }
    }
}

pub fn elapsed(secs: u64) -> String {
    format!("{}:{:02}", secs / 60, secs % 60)
}

pub fn download_fraction(snap: &UiSnapshot) -> f32 {
    snap.download_progress
        .as_ref()
        .and_then(|p| {
            p.total_bytes
                .filter(|t| *t > 0)
                .map(|t| p.downloaded_bytes as f32 / t as f32)
        })
        .unwrap_or(0.0)
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut DictateUiState) {
    st.refresh(cx);
    let title = cx.t("tab-dictate");
    let languages: Vec<(String, String)> = cx
        .config
        .selected_languages
        .iter()
        .map(|c| (c.clone(), format::language_switch_name(c, cx.i18n)))
        .collect();
    let mut active = languages
        .iter()
        .find(|(c, _)| c.eq_ignore_ascii_case(&cx.config.active_language))
        .map_or_else(|| cx.config.active_language.clone(), |(c, _)| c.clone());
    let name = cx.t("label-dictation-language");
    let before = active.clone();
    w::page(
        ui,
        "dictate",
        |ui| {
            w::header(ui, title, |ui| {
                // A row of names stays readable up to three languages.
                if languages.len() > 3 {
                    w::select(ui, &languages, &mut active, &name);
                } else if languages.len() > 1 {
                    w::segmented(ui, &languages, &mut active);
                }
            });
        },
        |ui| {
            match cx.snap.phase {
                UiPhase::Ready => ready_card(ui, cx),
                UiPhase::Recording => recording_card(ui, cx),
                UiPhase::Processing => processing_card(ui, cx),
            }
            if cx.snap.phase == UiPhase::Ready {
                recent(ui, cx, &st.recent);
            } else if !cx.snap.live_preview_text.is_empty() {
                ui.add_space(20.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    w::overline(ui, cx.t("settings-live-preview"));
                    w::small(ui, cx.t("label-preview-note"));
                });
                ui.add_space(4.0);
                ui.scope(|ui| {
                    ui.set_max_width(690.0);
                    w::dictation(ui, &cx.snap.live_preview_text, 20.0);
                });
            }
        },
    );
    if active != before {
        cx.config.active_language = active;
        cx.dirty = true;
    }
    if cx.snap.phase != UiPhase::Ready && ui.input(|i| i.key_pressed(Key::Escape)) {
        cx.handle.trigger_input(InputEvent::Cancel);
    }
}

/// "Hold [keys] and speak" with the keys drawn as key caps.
pub fn hold_line(ui: &mut Ui, cx: &Cx<'_>, large: bool) {
    const MARK: &str = "\u{1}";
    let sentence = cx.i18n.t_args("dictate-hold", &[("keys", MARK)]);
    let (before, after) = sentence.split_once(MARK).unwrap_or((&sentence, ""));
    ui.scope(|ui| {
        // Row as tall as its tallest part, so words and key caps share one centre line.
        ui.spacing_mut().interact_size.y = if large { 30.0 } else { 26.0 };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
            let text = |ui: &mut Ui, s: &str| {
                if s.trim().is_empty() {
                } else if large {
                    w::headline(ui, s.trim());
                } else {
                    w::muted(ui, s.trim());
                }
            };
            text(ui, before);
            w::keys(ui, &cx.config.push_to_talk.display());
            text(ui, after);
        });
    });
}

fn ready_card(ui: &mut Ui, cx: &Cx<'_>) {
    w::card(ui, vec2(28.0, 25.0), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        hold_line(ui, cx, true);
        ui.add_space(6.0);
        w::muted(ui, cx.t("dictate-release"));
        ui.add_space(24.0);
        w::waveform(ui, &[], 16.0);
        ui.add_space(22.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            if Btn::new(cx.t("action-start"))
                .icon(ph::MICROPHONE)
                .primary()
                .clicked(ui)
            {
                cx.handle.trigger_input(InputEvent::ToggleHandsFree);
            }
            if let Some(hf) = &cx.config.hands_free {
                let keys = hf.display().replace('+', " ");
                w::small(
                    ui,
                    cx.i18n.t_args("dictate-or-hands-free", &[("keys", &keys)]),
                );
            } else if cx.config.double_tap_hands_free {
                w::small(ui, cx.t("dictate-or-double-tap"));
            }
        });
    });
}

fn recording_card(ui: &mut Ui, cx: &Cx<'_>) {
    w::card(ui, vec2(28.0, 25.0), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.horizontal(|ui| {
            w::headline(ui, cx.t("dictate-listening"));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                w::headline(ui, elapsed(cx.snap.elapsed_secs));
            });
        });
        ui.add_space(18.0);
        w::waveform(ui, &cx.snap.levels, 84.0);
        ui.add_space(20.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
            if Btn::new(cx.t("action-finish-paste"))
                .icon(ph::STOP)
                .primary()
                .clicked(ui)
            {
                cx.handle.trigger_input(InputEvent::ToggleHandsFree);
            }
            if Btn::new(cx.t("action-cancel")).clicked(ui) {
                cx.handle.trigger_input(InputEvent::Cancel);
            }
            w::kbd(ui, &cx.t("key-esc"));
        });
    });
}

fn processing_card(ui: &mut Ui, cx: &Cx<'_>) {
    w::card(ui, vec2(28.0, 25.0), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        w::headline(ui, cx.t("status-writing"));
        ui.add_space(18.0);
        w::waveform(ui, &cx.snap.levels, 84.0);
        ui.add_space(20.0);
        if Btn::new(cx.t("action-cancel")).clicked(ui) {
            cx.handle.trigger_input(InputEvent::Cancel);
        }
    });
}

fn recent(ui: &mut Ui, cx: &mut Cx<'_>, items: &[HistoryEntry]) {
    let newest = items.first();
    // With history turned off the last text still lives in memory until the app closes.
    let text = if cx.snap.last_dictation.is_empty() {
        newest.map(|h| h.final_text.clone()).unwrap_or_default()
    } else {
        cx.snap.last_dictation.clone()
    };
    if text.is_empty() {
        return;
    }
    let meta = newest.filter(|h| h.final_text == text).map(|h| {
        let mut parts = vec![format::clock(h.created_at)];
        parts.extend(h.app_id.as_deref().map(format::app_name));
        if h.duration_ms > 0 {
            parts.push(format::duration(h.duration_ms));
        }
        parts.join(" · ")
    });
    ui.add_space(22.0);
    w::overline(ui, cx.t("label-last-dictation"));
    ui.scope(|ui| {
        ui.set_max_width(640.0);
        w::dictation(ui, &text, 17.0);
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if Btn::new(cx.t("action-copy"))
            .icon(ph::COPY)
            .small()
            .clicked(ui)
        {
            cx.copy(&text);
        }
        if Btn::new(cx.t("action-paste"))
            .icon(ph::CLIPBOARD_TEXT)
            .small()
            .clicked(ui)
        {
            paste(cx, &text);
        }
        if let Some(meta) = meta {
            ui.add_space(6.0);
            w::small(ui, meta);
        }
    });

    let today = Local::now().date_naive();
    let earlier: Vec<&HistoryEntry> = items
        .iter()
        .skip(1)
        .filter(|h| h.created_at.with_timezone(&Local).date_naive() == today)
        .take(4)
        .collect();
    ui.add_space(14.0);
    w::bar(ui, 24.0, |ui| {
        if !earlier.is_empty() {
            w::overline(ui, cx.t("label-earlier-today"));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::link(ui, cx.t("action-all-history")).clicked() {
                *cx.tab = ActiveTab::History;
            }
        });
    });
    ui.spacing_mut().item_spacing.y = 0.0;
    let line = theme::tok(ui).line;
    for h in earlier {
        let top = ui.cursor();
        ui.painter()
            .hline(top.x_range(), top.top(), egui::Stroke::new(1.0, line));
        ui.add_space(12.0);
        ui.horizontal_top(|ui| {
            w::time_label(ui, &format::clock(h.created_at));
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let one_line = h
                    .final_text
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                w::dictation_line(ui, &one_line, 15.0);
                let mut parts: Vec<String> = h
                    .app_id
                    .as_deref()
                    .map(format::app_name)
                    .into_iter()
                    .collect();
                if !h.language.eq_ignore_ascii_case(&cx.config.active_language) {
                    parts.push(format::language_in_text(&h.language, cx.i18n));
                }
                if !parts.is_empty() {
                    w::small(ui, parts.join(" · "));
                }
            });
        });
        ui.add_space(12.0);
    }
}

/// Pastes into the active application and reports a failure like a dictation would.
pub fn paste(cx: &Cx<'_>, text: &str) {
    cx.send(UiCommand::PasteText(text.to_owned()));
}
