//! Private notes that can be typed or dictated.

use chrono::Utc;
use egui::{Align, Frame, Id, Layout, Margin, ScrollArea, Stroke, Ui, vec2};
use govor_core::state::InputEvent;
use govor_store::NoteTab;

use crate::orchestrator::UiPhase;
use crate::ui::widgets::{self as w, Btn, ph};
use crate::ui::{Cx, format, theme};

#[derive(Default)]
pub struct ScratchpadUiState {
    active_id: Option<String>,
    notes: Vec<NoteTab>,
    loaded: bool,
    focus_body: bool,
    save_failed: bool,
    confirm_delete: bool,
}

impl ScratchpadUiState {
    fn load(&mut self, cx: &Cx<'_>) {
        self.notes = cx.db().list_notes().unwrap_or_default();
        for n in &mut self.notes {
            // The note created with the database carries an English placeholder title.
            if n.id == "default-note" && n.title == "Notes" {
                n.title = cx.t("notes-first-title");
            }
        }
        self.notes.sort_by_key(|n| std::cmp::Reverse(n.updated_at));
        if self.notes.is_empty() {
            self.add(cx);
        }
        self.active_id = self.notes.first().map(|n| n.id.clone());
        self.loaded = true;
    }

    fn add(&mut self, cx: &Cx<'_>) {
        let note = NoteTab {
            id: uuid::Uuid::new_v4().to_string(),
            title: cx.t("notes-new-title"),
            body: String::new(),
            updated_at: Utc::now(),
        };
        self.save_failed = cx.db().upsert_note(&note).is_err();
        self.active_id = Some(note.id.clone());
        self.notes.insert(0, note);
        self.focus_body = true;
    }
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut ScratchpadUiState) {
    if !st.loaded {
        st.load(cx);
    }
    let list_w = if ui.available_width() > 620.0 {
        220.0
    } else {
        180.0
    };
    let line = theme::tok(ui).line;
    let area = ui.available_rect_before_wrap();
    ui.painter().vline(
        area.left() + list_w - 0.5,
        area.y_range(),
        Stroke::new(1.0, line),
    );
    let mut add = false;
    let mut chosen = None;
    let notes = &st.notes;
    let active = st.active_id.clone();
    let mut editor_state = EditorActions::default();
    let save_failed = st.save_failed;
    let focus_body = std::mem::take(&mut st.focus_body);
    let mut edited = active
        .as_ref()
        .and_then(|id| notes.iter().find(|n| n.id == *id))
        .cloned();
    w::panes(
        ui,
        list_w,
        0.0,
        |ui| {
            Frame::new()
                .inner_margin(Margin {
                    left: 12,
                    right: 12,
                    top: 28,
                    bottom: 0,
                })
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add_space(4.0);
                        w::title(ui, cx.t("tab-scratchpad"));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            add = w::icon_btn(ui, ph::PLUS, cx.t("action-new-note")).clicked();
                        });
                    });
                    ui.add_space(8.0);
                    ScrollArea::vertical()
                        .id_salt("note-list")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for n in notes {
                                let on = active.as_deref() == Some(&n.id);
                                let title = if n.title.trim().is_empty() {
                                    cx.t("notes-untitled")
                                } else {
                                    n.title.clone()
                                };
                                let when = format::day_and_clock(n.updated_at, cx.i18n);
                                if w::list_item(ui, &title, &when, on) && !on {
                                    chosen = Some(n.id.clone());
                                }
                            }
                        });
                });
        },
        |ui| {
            if let Some(note) = edited.as_mut() {
                editor_state = editor(ui, cx, note, focus_body, save_failed);
            }
        },
    );
    if editor_state.changed
        && let Some(mut note) = edited
    {
        note.updated_at = Utc::now();
        st.save_failed = cx.db().upsert_note(&note).is_err();
        if let Some(slot) = st.notes.iter_mut().find(|n| n.id == note.id) {
            *slot = note;
        }
    }
    st.confirm_delete |= editor_state.delete;
    st.focus_body |= editor_state.focus_body;
    if let Some(id) = chosen {
        st.active_id = Some(id);
        st.focus_body = true;
    }
    if add {
        st.add(cx);
    }
    if st.confirm_delete {
        confirm_delete(ui, cx, st);
    }
}

fn confirm_delete(ui: &Ui, cx: &Cx<'_>, st: &mut ScratchpadUiState) {
    let Some(id) = st.active_id.clone() else {
        st.confirm_delete = false;
        return;
    };
    let name = st
        .notes
        .iter()
        .find(|n| n.id == id)
        .map(|n| n.title.clone())
        .unwrap_or_default();
    let answer = w::confirm(
        ui.ctx(),
        &cx.i18n.t_args("notes-delete-title", &[("name", &name)]),
        &cx.t("confirm-no-undo"),
        &cx.t("action-delete"),
        &cx.t("action-cancel"),
    );
    if let Some(yes) = answer {
        st.confirm_delete = false;
        if yes {
            let _ = cx.db().delete_note(&id);
            st.notes.retain(|n| n.id != id);
            if st.notes.is_empty() {
                st.add(cx);
            }
            st.active_id = st.notes.first().map(|n| n.id.clone());
        }
    }
}

#[derive(Default)]
struct EditorActions {
    changed: bool,
    delete: bool,
    focus_body: bool,
}

fn editor(
    ui: &mut Ui,
    cx: &Cx<'_>,
    note: &mut NoteTab,
    focus_body: bool,
    save_failed: bool,
) -> EditorActions {
    let mut out = EditorActions::default();
    let body_id = Id::unique(("note-body", &note.id));
    let mut margin = Margin::symmetric(36, 28);
    margin.bottom = 20;
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.allocate_ui_with_layout(
            vec2(ui.available_width(), 32.0),
            Layout::right_to_left(Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                out.delete = w::icon_btn(ui, ph::TRASH, cx.t("action-delete")).clicked();
                if w::icon_btn(ui, ph::COPY, cx.t("action-copy")).clicked() {
                    cx.copy(&note.body);
                }
                ui.add_space(12.0);
                let size = vec2(ui.available_width(), 32.0);
                let id = Id::unique(("note-title", &note.id));
                let hint = cx.t("notes-untitled");
                out.changed |= w::bare_edit(ui, id, &mut note.title, hint, false, size).changed();
            },
        );
        ui.add_space(10.0);
        let body_h = (ui.available_height() - 62.0).max(80.0);
        ui.allocate_ui(vec2(ui.available_width(), body_h), |ui| {
            ScrollArea::vertical()
                .id_salt("note-body-scroll")
                .auto_shrink(false)
                .max_height(body_h)
                .show(ui, |ui| {
                    let size = vec2(ui.available_width(), body_h - 4.0);
                    let hint = cx.t("notes-hint");
                    let r = w::bare_edit(ui, body_id, &mut note.body, hint, true, size);
                    if focus_body {
                        r.request_focus();
                    }
                    out.changed |= r.changed();
                });
        });
        let line = theme::tok(ui).line;
        ui.painter().hline(
            ui.max_rect().x_range(),
            ui.cursor().top(),
            Stroke::new(1.0, line),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            match cx.snap.phase {
                UiPhase::Ready => {
                    if Btn::new(cx.t("action-dictate-note"))
                        .icon(ph::MICROPHONE)
                        .primary()
                        .clicked(ui)
                    {
                        // The text is pasted where the cursor is, so it has to be in the note.
                        out.focus_body = true;
                        cx.handle.trigger_input(InputEvent::ToggleHandsFree);
                    }
                }
                UiPhase::Recording => {
                    if Btn::new(cx.t("action-finish-dictation"))
                        .icon(ph::STOP)
                        .primary()
                        .clicked(ui)
                    {
                        out.focus_body = true;
                        cx.handle.trigger_input(InputEvent::ToggleHandsFree);
                    }
                }
                UiPhase::Processing => drop(w::muted(ui, cx.t("status-writing"))),
            }
            let last = &cx.snap.last_dictation;
            if !last.is_empty() && Btn::new(cx.t("action-insert-last")).clicked(ui) {
                if !note.body.is_empty() && !note.body.ends_with(char::is_whitespace) {
                    note.body.push(' ');
                }
                note.body.push_str(last);
                out.changed = true;
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let key = if save_failed {
                    "notes-not-saved"
                } else {
                    "notes-saved"
                };
                w::small(ui, cx.t(key));
            });
        });
    });
    out
}
