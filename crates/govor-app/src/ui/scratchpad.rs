use std::sync::{Arc, Mutex};

use chrono::Utc;
use egui::{RichText, TextEdit, Ui};
use govor_core::state::InputEvent;
use govor_store::{NoteTab, Store};

use crate::i18n::I18n;
use crate::orchestrator::{OrchestratorHandle, UiSnapshot};

#[derive(Default)]
pub struct ScratchpadUiState {
    pub active_id: Option<String>,
    pub tabs: Vec<NoteTab>,
    pub loaded: bool,
    pub new_tab_title: String,
    pub dirty: bool,
}

pub fn render(
    ui: &mut Ui,
    store: &Arc<Mutex<Store>>,
    snap: &UiSnapshot,
    handle: &OrchestratorHandle,
    st: &mut ScratchpadUiState,
    i18n: &I18n,
) {
    if !st.loaded {
        let s = store.lock().unwrap_or_else(|e| e.into_inner());
        st.tabs = s.list_notes().unwrap_or_default();
        if st.tabs.is_empty() {
            let first = NoteTab {
                id: uuid::Uuid::new_v4().to_string(),
                title: "Notes".to_string(),
                body: String::new(),
                updated_at: Utc::now(),
            };
            let _ = s.upsert_note(&first);
            st.tabs.push(first);
        }
        st.active_id = Some(st.tabs[0].id.clone());
        st.loaded = true;
    }

    // Tab strip
    ui.horizontal_wrapped(|ui| {
        let mut to_delete: Option<String> = None;
        for tab in &st.tabs {
            let selected = st.active_id.as_deref() == Some(tab.id.as_str());
            if ui.selectable_label(selected, &tab.title).clicked() {
                st.active_id = Some(tab.id.clone());
            }
            if st.tabs.len() > 1 && ui.small_button("×").clicked() {
                to_delete = Some(tab.id.clone());
            }
        }
        if let Some(id) = to_delete {
            let _ = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .delete_note(&id);
            st.tabs.retain(|t| t.id != id);
            if st.active_id.as_deref() == Some(id.as_str()) {
                st.active_id = st.tabs.first().map(|t| t.id.clone());
            }
        }
        ui.separator();
        ui.add(
            TextEdit::singleline(&mut st.new_tab_title)
                .hint_text(i18n.t("label-scratchpad-new-tab"))
                .desired_width(110.0),
        );
        if ui.button("+").clicked() {
            let title = if st.new_tab_title.trim().is_empty() {
                format!("Note {}", st.tabs.len() + 1)
            } else {
                st.new_tab_title.trim().to_string()
            };
            let tab = NoteTab {
                id: uuid::Uuid::new_v4().to_string(),
                title,
                body: String::new(),
                updated_at: Utc::now(),
            };
            let _ = store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .upsert_note(&tab);
            st.active_id = Some(tab.id.clone());
            st.tabs.push(tab);
            st.new_tab_title.clear();
        }
    });

    ui.separator();

    let Some(active_id) = st.active_id.clone() else {
        return;
    };
    let Some(note) = st.tabs.iter_mut().find(|t| t.id == active_id) else {
        return;
    };

    ui.horizontal(|ui| {
        ui.label(i18n.t("label-scratchpad-title"));
        if ui
            .add(TextEdit::singleline(&mut note.title).desired_width(220.0))
            .changed()
        {
            note.updated_at = Utc::now();
            st.dirty = true;
        }
        let dict_lbl = if snap.state_is_active {
            i18n.t("action-stop")
        } else {
            i18n.t("action-start")
        };
        if ui.button(dict_lbl).clicked() {
            handle.trigger_input(InputEvent::ToggleHandsFree);
        }
        if !snap.last_dictation.is_empty() && ui.button(i18n.t("action-insert-last")).clicked() {
            if !note.body.is_empty() && !note.body.ends_with('\n') && !note.body.ends_with(' ') {
                note.body.push(' ');
            }
            note.body.push_str(&snap.last_dictation);
            note.updated_at = Utc::now();
            st.dirty = true;
        }
        if !note.body.is_empty() && ui.button(i18n.t("action-copy")).clicked() {
            let _ = govor_platform::set_clipboard_text(&note.body);
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(i18n.t("status-autosaved-local"))
                    .small()
                    .weak(),
            );
        });
    });

    if ui
        .add(
            TextEdit::multiline(&mut note.body)
                .hint_text(i18n.t("label-scratchpad-hint"))
                .desired_rows(16)
                .desired_width(f32::INFINITY),
        )
        .changed()
    {
        note.updated_at = Utc::now();
        st.dirty = true;
    }

    if st.dirty {
        let _ = store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .upsert_note(note);
        st.dirty = false;
    }
}
