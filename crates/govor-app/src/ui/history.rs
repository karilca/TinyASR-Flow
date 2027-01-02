//! Everything dictated so far, grouped by day.

use std::collections::HashSet;

use chrono::Local;
use egui::{Id, Ui, vec2};
use govor_core::state::InputEvent;
use govor_store::{DictionaryEntry, HistoryEntry};

use crate::orchestrator::UiCommand;
use crate::ui::widgets::{self as w, Btn, Field, RowAlign, Tone, ph};
use crate::ui::{Cx, dictate, format};

#[derive(Default)]
pub struct HistoryUiState {
    search: String,
    show_raw: HashSet<String>,
    editing: Option<(String, String)>,
    focus_editor: bool,
    /// `(heard, write as, language)` offered after a one-word correction.
    suggestion: Option<(String, String, String)>,
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut HistoryUiState) {
    let items = cx.db().list_history(&st.search, 200).unwrap_or_default();
    let searching = !st.search.trim().is_empty();
    w::page_header(ui, cx.t("tab-history"), |ui| {
        if !items.is_empty() || searching {
            Field::new(&mut st.search, cx.t("history-search-hint"))
                .icon(ph::MAGNIFYING_GLASS)
                .width(290.0)
                .show(ui, "history-search");
        }
    });
    w::scroll_column(ui, "history", |ui| {
        if items.is_empty() {
            if searching {
                w::muted(ui, cx.t("label-nothing-found"));
            } else {
                let keys = cx.config.push_to_talk.display().replace('+', " ");
                let text = cx.i18n.t_args("history-empty-text", &[("keys", &keys)]);
                if w::empty_state(
                    ui,
                    ph::CLOCK_COUNTER_CLOCKWISE,
                    &cx.t("history-empty-title"),
                    &text,
                    &cx.t("action-start"),
                ) {
                    *cx.tab = crate::ui::ActiveTab::Dictate;
                    cx.handle.trigger_input(InputEvent::ToggleHandsFree);
                }
            }
            return;
        }
        suggestion(ui, cx, st);
        ui.spacing_mut().item_spacing.y = 0.0;
        let mut day = None;
        let mut after_active = false;
        for item in &items {
            let date = item.created_at.with_timezone(&Local).date_naive();
            let first = day != Some(date);
            if first {
                if day.is_some() {
                    ui.add_space(16.0);
                }
                w::overline(ui, format::day(date, cx.i18n));
                ui.add_space(8.0);
                day = Some(date);
            }
            if st.editing.as_ref().is_some_and(|(id, _)| *id == item.id) {
                editor(ui, cx, st, item);
                after_active = true;
            } else {
                let id = Id::unique(("history-row", &item.id));
                after_active = w::list_row(ui, id, first, after_active, |ui, active| {
                    row(ui, cx, st, item, id, active)
                });
            }
        }
    });
}

fn suggestion(ui: &mut Ui, cx: &Cx<'_>, st: &mut HistoryUiState) {
    let Some((heard, write_as, language)) = st.suggestion.clone() else {
        return;
    };
    let text = cx.i18n.t_args(
        "history-suggest",
        &[("write", &write_as), ("heard", &heard)],
    );
    w::notice(
        ui,
        "suggest",
        Tone::Accent,
        ph::BOOK_OPEN_TEXT,
        "",
        &text,
        |ui| {
            if Btn::new(cx.t("action-no")).small().quiet().clicked(ui) {
                st.suggestion = None;
            }
            if Btn::new(cx.t("action-add-to-dictionary"))
                .small()
                .clicked(ui)
            {
                let _ = cx.db().upsert_dictionary(&DictionaryEntry {
                    id: uuid::Uuid::new_v4().to_string(),
                    write_as,
                    heard_as: vec![heard],
                    language,
                    uses: 1,
                });
                st.suggestion = None;
            }
        },
    );
    ui.add_space(14.0);
}

fn meta(cx: &Cx<'_>, item: &HistoryEntry) -> String {
    let mut parts: Vec<String> = item
        .app_id
        .as_deref()
        .map(format::app_name)
        .into_iter()
        .collect();
    parts.push(format::language_in_text(&item.language, cx.i18n));
    if item.duration_ms > 0 {
        parts.push(format::duration(item.duration_ms));
    }
    parts.join(" · ")
}

/// Draws one entry; returns whether one of its menus is open.
fn row(
    ui: &mut Ui,
    cx: &Cx<'_>,
    st: &mut HistoryUiState,
    item: &HistoryEntry,
    id: Id,
    active: bool,
) -> bool {
    let audio = item
        .audio_path
        .as_deref()
        .filter(|p| std::path::Path::new(p).exists());
    let raw = st.show_raw.contains(&item.id);
    let text = if raw {
        &item.raw_text
    } else {
        &item.final_text
    };
    let empty = text.trim().is_empty();
    let mut open = false;
    let retry = |lang: &str| {
        if let Some(path) = audio {
            cx.send(UiCommand::RetryHistory {
                id: item.id.clone(),
                audio_path: path.to_owned(),
                lang: lang.to_owned(),
            });
        }
    };
    let right = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if empty && audio.is_some() {
            if cx.config.selected_languages.len() > 1 {
                let caret = w::icon_btn(ui, ph::CARET_DOWN, cx.t("label-other-language"));
                open |= w::menu(&caret, |ui| {
                    for lang in &cx.config.selected_languages {
                        if w::menu_item(ui, "", &format::language_name(lang, cx.i18n), false) {
                            retry(lang);
                        }
                    }
                });
            }
            let lang = cx.config.active_language.to_uppercase();
            if Btn::new(cx.i18n.t_args("action-retry-in", &[("lang", &lang)]))
                .icon(ph::ARROW_CLOCKWISE)
                .small()
                .clicked(ui)
            {
                retry(&cx.config.active_language);
            }
        }
        if !active {
            return;
        }
        let more = w::icon_btn(ui, ph::DOTS_THREE, cx.t("action-more"));
        open |= w::menu(&more, |ui| {
            ui.set_min_width(220.0);
            if !item.final_text.is_empty()
                && w::menu_item(ui, ph::PENCIL_SIMPLE, &cx.t("action-edit"), false)
            {
                st.editing = Some((item.id.clone(), item.final_text.clone()));
                st.focus_editor = true;
            }
            if !item.raw_text.is_empty() && item.raw_text != item.final_text {
                let label = if raw {
                    cx.t("action-show-final")
                } else {
                    cx.t("action-show-original")
                };
                if w::menu_item(ui, ph::ARTICLE, &label, false) {
                    if raw {
                        st.show_raw.remove(&item.id);
                    } else {
                        st.show_raw.insert(item.id.clone());
                    }
                }
                let label = cx.t("action-use-original");
                if w::menu_item(ui, ph::ARROW_U_UP_LEFT, &label, false) {
                    let _ = cx.db().update_history_text(&item.id, &item.raw_text);
                    st.show_raw.remove(&item.id);
                }
            }
            if audio.is_some() {
                w::submenu(
                    ui,
                    ph::ARROW_CLOCKWISE,
                    &cx.t("action-recognize-again"),
                    |ui| {
                        for lang in &cx.config.selected_languages {
                            if w::menu_item(ui, "", &format::language_name(lang, cx.i18n), false) {
                                retry(lang);
                            }
                        }
                    },
                );
            }
            if ui.min_size().y > 1.0 {
                w::menu_separator(ui);
            }
            if w::menu_item(ui, ph::TRASH, &cx.t("action-delete"), true) {
                let _ = cx.db().delete_history(&item.id);
            }
        });
        if !empty {
            if Btn::new(cx.t("action-paste"))
                .icon(ph::CLIPBOARD_TEXT)
                .small()
                .clicked(ui)
            {
                dictate::paste(cx, text);
            }
            if Btn::new(cx.t("action-copy"))
                .icon(ph::COPY)
                .small()
                .clicked(ui)
            {
                cx.copy(text);
            }
        }
    };
    w::split(
        ui,
        id.with("split"),
        0.0,
        vec2(0.0, 13.0),
        RowAlign::Top,
        right,
        |ui| {
            ui.horizontal_top(|ui| {
                w::time_label(ui, &format::clock(item.created_at));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 3.0;
                    let recovered = item.status == "recovered";
                    if empty {
                        let (key, tone) = if recovered {
                            ("badge-recovered", Tone::Warning)
                        } else {
                            ("badge-failed", Tone::Danger)
                        };
                        w::badge(ui, &cx.t(key), tone);
                        let note = if audio.is_some() {
                            cx.t("history-audio-kept")
                        } else {
                            cx.t("history-audio-gone")
                        };
                        w::small(ui, format!("{note} {}", meta(cx, item)));
                    } else {
                        if recovered {
                            w::badge(ui, &cx.t("badge-recovered"), Tone::Warning);
                        }
                        w::dictation(ui, text, 15.0);
                        let mut line = meta(cx, item);
                        if raw {
                            line = format!("{} · {line}", cx.t("label-original-text"));
                        } else if recovered {
                            line = format!("{} · {line}", cx.t("history-interrupted"));
                        }
                        w::small(ui, line);
                    }
                });
            });
        },
    );
    open
}

fn editor(ui: &mut Ui, cx: &Cx<'_>, st: &mut HistoryUiState, item: &HistoryEntry) {
    let focus = std::mem::take(&mut st.focus_editor);
    let Some((_, text)) = st.editing.as_mut() else {
        return;
    };
    let mut done = false;
    w::bleed(ui, |ui| {
        w::card(ui, vec2(14.0, 14.0), |ui| {
            ui.horizontal_top(|ui| {
                w::time_label(ui, &format::clock(item.created_at));
                ui.vertical(|ui| {
                    let lines = text.chars().count() / 60 + text.lines().count();
                    let h = (lines as f32 * 22.0 + 22.0).clamp(84.0, 260.0);
                    let r = Field::new(text, "")
                        .multiline(h)
                        .show(ui, ("edit", &item.id));
                    if focus {
                        r.request_focus();
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if Btn::new(cx.t("action-save")).primary().small().clicked(ui) {
                            st.suggestion = govor_core::pipeline::detect_edited_word_pair(
                                &item.final_text,
                                text,
                            )
                            .map(|(old, new)| (old, new, item.language.clone()));
                            let _ = cx.db().update_history_text(&item.id, text);
                            done = true;
                        }
                        if Btn::new(cx.t("action-cancel")).small().clicked(ui)
                            || ui.input(|i| i.key_pressed(egui::Key::Escape))
                        {
                            done = true;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            w::small(ui, meta(cx, item))
                        });
                    });
                });
            });
        });
    });
    ui.add_space(8.0);
    if done {
        st.editing = None;
    }
}
