use std::sync::{Arc, Mutex};

use egui::{RichText, TextEdit, Ui};
use govor_store::{SnippetEntry, Store};

use crate::i18n::I18n;

#[derive(Default)]
pub struct SnippetsUiState {
    pub trigger: String,
    pub body: String,
}

pub fn render(ui: &mut Ui, store: &Arc<Mutex<Store>>, st: &mut SnippetsUiState, i18n: &I18n) {
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("label-snippet-add")).strong());
        ui.horizontal(|ui| {
            ui.label(i18n.t("label-snippet-trigger"));
            ui.add(TextEdit::singleline(&mut st.trigger).desired_width(220.0));
            let char_count = st.body.chars().count();
            ui.label(RichText::new(format!("{char_count}/4000")).small().weak());
        });
        ui.add(
            TextEdit::multiline(&mut st.body)
                .hint_text(i18n.t("label-snippet-hint"))
                .desired_rows(4)
                .desired_width(f32::INFINITY),
        );
        if st.body.chars().count() > 4000 {
            st.body = st.body.chars().take(4000).collect();
        }
        if ui.button(i18n.t("action-save")).clicked()
            && !st.trigger.trim().is_empty()
            && !st.body.is_empty()
        {
            let _ = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .upsert_snippet(&SnippetEntry {
                    id: uuid::Uuid::new_v4().to_string(),
                    trigger: st.trigger.trim().to_string(),
                    body: st.body.clone(),
                });
            st.trigger.clear();
            st.body.clear();
        }
    });

    ui.add_space(6.0);
    let snippets = store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .list_snippets()
        .unwrap_or_default();
    if snippets.is_empty() {
        ui.label(RichText::new(i18n.t("label-snippet-empty")).weak());
        return;
    }
    for s in snippets {
        ui.group(|ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("\"{}\"", s.trigger)).strong());
                ui.label(
                    RichText::new(format!("({} chars)", s.body.chars().count()))
                        .small()
                        .weak(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(i18n.t("action-delete")).clicked() {
                        let _ = store
                            .lock()
                            .unwrap_or_else(|e| e.into_inner())
                            .delete_snippet(&s.id);
                    }
                });
            });
            ui.label(RichText::new(&s.body).weak());
        });
    }
}
