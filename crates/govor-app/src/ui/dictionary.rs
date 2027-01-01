use std::sync::{Arc, Mutex};

use egui::{Color32, RichText, TextEdit, Ui};
use govor_core::config::AppConfig;
use govor_core::pipeline::{
    DictEntry as CoreDictEntry, export_dictionary_csv, import_dictionary_csv,
};
use govor_store::{DictionaryEntry, Store};

use crate::i18n::I18n;

#[derive(Default)]
pub struct DictionaryUiState {
    pub new_write_as: String,
    pub new_heard_as: String,
    pub new_lang: String,
    pub csv_buffer: String,
    pub csv_status: String,
}

pub fn render(
    ui: &mut Ui,
    store: &Arc<Mutex<Store>>,
    config: &AppConfig,
    st: &mut DictionaryUiState,
    i18n: &I18n,
) {
    if st.new_lang.is_empty() {
        st.new_lang = config.active_language.clone();
    }

    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("label-dict-add")).strong());
        ui.horizontal(|ui| {
            ui.label(i18n.t("label-dict-write-as"));
            ui.add(
                TextEdit::singleline(&mut st.new_write_as)
                    .hint_text("Zagreb")
                    .desired_width(150.0),
            );
            ui.label(i18n.t("label-dict-heard-as"));
            ui.add(
                TextEdit::singleline(&mut st.new_heard_as)
                    .hint_text("zagrib, zagreba")
                    .desired_width(220.0),
            );
            if ui.button(i18n.t("action-save")).clicked() && !st.new_write_as.trim().is_empty() {
                let heard_as: Vec<String> = st
                    .new_heard_as
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect();
                let _ = store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .upsert_dictionary(&DictionaryEntry {
                        id: uuid::Uuid::new_v4().to_string(),
                        write_as: st.new_write_as.trim().to_string(),
                        heard_as,
                        language: st.new_lang.clone(),
                        uses: 0,
                    });
                st.new_write_as.clear();
                st.new_heard_as.clear();
            }
        });
        ui.label(
            RichText::new(i18n.t("label-dict-context-note"))
                .small()
                .weak(),
        );
    });

    ui.add_space(6.0);
    let entries = store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list_dictionary()
        .unwrap_or_default();
    if entries.is_empty() {
        ui.label(RichText::new(i18n.t("label-dict-empty")).weak());
    } else {
        for e in &entries {
            ui.group(|ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&e.write_as).strong());
                    ui.label(
                        RichText::new(e.language.to_ascii_uppercase())
                            .small()
                            .color(Color32::from_rgb(45, 190, 152)),
                    );
                    if !e.heard_as.is_empty() {
                        ui.label(RichText::new(format!("← {}", e.heard_as.join(", "))).weak());
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button(i18n.t("action-delete")).clicked() {
                            let _ = store
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .delete_dictionary(&e.id);
                        }
                    });
                });
            });
        }
    }

    ui.add_space(8.0);
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("label-dict-csv")).strong());
        ui.horizontal(|ui| {
            if ui.button(i18n.t("action-export-csv")).clicked() {
                let core_list: Vec<CoreDictEntry> = entries
                    .iter()
                    .map(|e| CoreDictEntry {
                        write_as: e.write_as.clone(),
                        heard_as: e.heard_as.clone(),
                        language: e.language.clone(),
                        uses: e.uses,
                    })
                    .collect();
                match export_dictionary_csv(&core_list) {
                    Ok(csv) => {
                        st.csv_buffer = csv;
                        st.csv_status = format!("Exported {} entries.", core_list.len());
                    }
                    Err(e) => st.csv_status = format!("Export failed: {e}"),
                }
            }
            if ui.button(i18n.t("action-import-csv")).clicked() {
                match import_dictionary_csv(&st.csv_buffer) {
                    Ok(list) => {
                        let count = list.len();
                        let s = store.lock().unwrap_or_else(|e| e.into_inner());
                        for e in list {
                            let _ = s.upsert_dictionary(&DictionaryEntry {
                                id: uuid::Uuid::new_v4().to_string(),
                                write_as: e.write_as,
                                heard_as: e.heard_as,
                                language: e.language,
                                uses: e.uses,
                            });
                        }
                        st.csv_status = format!("Imported {count} entries.");
                    }
                    Err(e) => st.csv_status = format!("Import failed: {e}"),
                }
            }
            if !st.csv_status.is_empty() {
                ui.label(RichText::new(&st.csv_status).small().weak());
            }
        });
        ui.add(
            TextEdit::multiline(&mut st.csv_buffer)
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
    });
}
