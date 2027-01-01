use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use chrono::{Local, Utc};
use egui::{Color32, RichText, TextEdit, Ui};
use govor_core::config::AppConfig;
use govor_store::Store;

use crate::i18n::I18n;
use crate::orchestrator::{OrchestratorHandle, UiCommand};

#[derive(Default)]
pub struct HistoryUiState {
    pub search: String,
    pub show_raw: HashSet<String>,
    pub editing_id: Option<String>,
    pub editing_text: String,
    pub retry_lang: String,
    pub suggested_dict_pair: Option<(String, String, String)>,
}

fn day_label(dt: chrono::DateTime<Utc>, i18n: &I18n) -> String {
    let local_date = dt.with_timezone(&Local).date_naive();
    let today = Local::now().date_naive();
    if local_date == today {
        i18n.t("label-today")
    } else if local_date == today - chrono::Duration::days(1) {
        i18n.t("label-yesterday")
    } else {
        local_date.format("%Y-%m-%d").to_string()
    }
}

pub fn render(
    ui: &mut Ui,
    store: &Arc<Mutex<Store>>,
    config: &AppConfig,
    handle: &OrchestratorHandle,
    st: &mut HistoryUiState,
    i18n: &I18n,
) {
    if st.retry_lang.is_empty() {
        st.retry_lang = config.active_language.clone();
    }

    ui.horizontal(|ui| {
        ui.label(i18n.t("label-search"));
        ui.add(
            TextEdit::singleline(&mut st.search)
                .hint_text(i18n.t("label-search-hint"))
                .desired_width(280.0),
        );
        if !st.search.is_empty() && ui.button(i18n.t("action-clear")).clicked() {
            st.search.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(i18n.t("label-retry-lang"));
            for lang in config.selected_languages.clone() {
                ui.selectable_value(&mut st.retry_lang, lang.clone(), lang.to_ascii_uppercase());
            }
        });
    });

    ui.add_space(6.0);
    if let Some((heard, write_as, lang)) = st.suggested_dict_pair.clone() {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(format!("{heard} → {write_as}?"));
                if ui.button(i18n.t("action-add")).clicked() {
                    let s = store.lock().unwrap_or_else(|e| e.into_inner());
                    let _ = s.upsert_dictionary(&govor_store::DictionaryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        write_as,
                        heard_as: vec![heard],
                        language: lang,
                        uses: 1,
                    });
                    st.suggested_dict_pair = None;
                }
                if ui.button(i18n.t("action-dismiss")).clicked() {
                    st.suggested_dict_pair = None;
                }
            });
        });
    }

    let items = store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list_history(&st.search, 200)
        .unwrap_or_default();
    if items.is_empty() {
        ui.label(RichText::new(i18n.t("label-empty-history")).weak());
        return;
    }

    let mut current_day = String::new();
    for item in items {
        let day = day_label(item.created_at, i18n);
        if day != current_day {
            current_day = day.clone();
            ui.add_space(8.0);
            ui.label(RichText::new(day).strong().size(15.0));
            ui.separator();
        }

        ui.group(|ui| {
            ui.horizontal(|ui| {
                let time_str = item
                    .created_at
                    .with_timezone(&Local)
                    .format("%H:%M")
                    .to_string();
                ui.label(RichText::new(time_str).small().weak());
                ui.label(
                    RichText::new(item.language.to_ascii_uppercase())
                        .small()
                        .color(Color32::from_rgb(45, 190, 152)),
                );
                if let Some(ref app) = item.app_id {
                    ui.label(RichText::new(app).small().weak());
                }
                if item.duration_ms > 0 {
                    ui.label(
                        RichText::new(format!("{:.1}s", item.duration_ms as f64 / 1000.0))
                            .small()
                            .weak(),
                    );
                }
                if item.status == "recovered" {
                    ui.label(
                        RichText::new(i18n.t("status-recovered-badge"))
                            .small()
                            .color(Color32::from_rgb(245, 158, 11)),
                    );
                } else if item.status == "failed" {
                    ui.label(
                        RichText::new(i18n.t("status-failed-badge"))
                            .small()
                            .color(Color32::from_rgb(235, 92, 92)),
                    );
                }
            });

            let showing_raw = st.show_raw.contains(&item.id);
            let is_editing = st.editing_id.as_deref() == Some(item.id.as_str());
            if is_editing {
                ui.add(
                    TextEdit::multiline(&mut st.editing_text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY),
                );
                ui.horizontal(|ui| {
                    if ui.button(i18n.t("action-save")).clicked() {
                        if let Some((old_w, new_w)) = govor_core::pipeline::detect_edited_word_pair(
                            &item.final_text,
                            &st.editing_text,
                        ) {
                            st.suggested_dict_pair = Some((old_w, new_w, item.language.clone()));
                        }
                        let _ = store
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .update_history_text(&item.id, &st.editing_text);
                        st.editing_id = None;
                    }
                    if ui.button(i18n.t("action-cancel")).clicked() {
                        st.editing_id = None;
                    }
                });
            } else {
                let display = if showing_raw {
                    &item.raw_text
                } else {
                    &item.final_text
                };
                if display.is_empty() && item.audio_path.is_some() {
                    ui.label(
                        RichText::new(i18n.t("status-audio-saved-retry"))
                            .italics()
                            .weak(),
                    );
                } else {
                    ui.label(display);
                }
            }

            ui.horizontal(|ui| {
                let text_to_use = if showing_raw {
                    item.raw_text.clone()
                } else {
                    item.final_text.clone()
                };
                if !text_to_use.is_empty() {
                    if ui.button(i18n.t("action-copy")).clicked() {
                        let _ = govor_platform::set_clipboard_text(&text_to_use);
                    }
                    if ui.button(i18n.t("action-paste-again")).clicked() {
                        let _ = govor_platform::inject_text(&text_to_use, false);
                    }
                    if !is_editing && ui.button(i18n.t("action-edit")).clicked() {
                        st.editing_id = Some(item.id.clone());
                        st.editing_text = item.final_text.clone();
                    }
                }
                if !item.raw_text.is_empty() && item.raw_text != item.final_text {
                    let toggle_lbl = if showing_raw {
                        i18n.t("action-show-final")
                    } else {
                        i18n.t("action-show-original")
                    };
                    if ui.button(toggle_lbl).clicked() {
                        if showing_raw {
                            st.show_raw.remove(&item.id);
                        } else {
                            st.show_raw.insert(item.id.clone());
                        }
                    }
                    if showing_raw && ui.button(i18n.t("action-use-original")).clicked() {
                        let _ = store
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .update_history_text(&item.id, &item.raw_text);
                        st.show_raw.remove(&item.id);
                    }
                }
                if let Some(ref audio_path) = item.audio_path
                    && std::path::Path::new(audio_path).exists()
                    && ui
                        .button(format!(
                            "{} ({})",
                            i18n.t("action-retry"),
                            st.retry_lang.to_ascii_uppercase()
                        ))
                        .clicked()
                {
                    handle.send(UiCommand::RetryHistory {
                        id: item.id.clone(),
                        audio_path: audio_path.clone(),
                        lang: st.retry_lang.clone(),
                    });
                }
                if ui.button(i18n.t("action-delete")).clicked() {
                    let _ = store
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .delete_history(&item.id);
                }
            });
        });
    }
}
