//! Names and words that must always be written the same way.

use std::path::PathBuf;

use crossbeam_channel::{Receiver, unbounded};
use egui::{Align, Id, Layout, Ui, pos2, vec2};
use govor_core::pipeline::{
    DictEntry as CoreDictEntry, export_dictionary_csv, import_dictionary_csv,
};
use govor_store::DictionaryEntry;

use crate::ui::widgets::{self as w, Btn, Field, Tone, ph};
use crate::ui::{Cx, format};

const LANG_W: f32 = 100.0;
const ACTIONS_W: f32 = 68.0;
const GAP: f32 = 16.0;

/// Result of a file dialog running on its own thread.
enum FileResult {
    Saved(Result<(), String>),
    Opened(Result<String, String>),
}

#[derive(Default)]
struct Draft {
    /// Empty for a new entry.
    id: String,
    write_as: String,
    heard_as: String,
    language: String,
    uses: i64,
}

#[derive(Default)]
pub struct DictionaryUiState {
    draft: Draft,
    search: String,
    focus_form: bool,
    dialog: Option<Receiver<FileResult>>,
    message: Option<(Tone, String)>,
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut DictionaryUiState) {
    poll_dialog(ui, cx, st);
    if st.draft.language.is_empty() {
        st.draft.language = cx.config.active_language.clone();
    }
    let mut entries = cx.db().list_dictionary().unwrap_or_default();
    entries.sort_by_key(|e| format::sort_key(&e.write_as));
    w::page_header(ui, cx.t("tab-dictionary"), |ui| {
        if !entries.is_empty() {
            let room = (ui.available_width() - 350.0).clamp(120.0, 210.0);
            Field::new(&mut st.search, cx.t("label-search"))
                .icon(ph::MAGNIFYING_GLASS)
                .width(room)
                .show(ui, "dict-search");
            ui.add_enabled_ui(st.dialog.is_none(), |ui| {
                if Btn::new(cx.t("action-export"))
                    .icon(ph::UPLOAD_SIMPLE)
                    .quiet()
                    .clicked(ui)
                {
                    export(ui, cx, st, &entries);
                }
            });
        }
        ui.add_enabled_ui(st.dialog.is_none(), |ui| {
            if Btn::new(cx.t("action-import"))
                .icon(ph::DOWNLOAD_SIMPLE)
                .quiet()
                .clicked(ui)
            {
                import(ui, cx, st);
            }
        });
    });
    w::scroll_column(ui, "dictionary", |ui| {
        w::muted(ui, cx.t("dict-intro"));
        ui.add_space(10.0);
        if let Some((tone, text)) = st.message.clone() {
            let glyph = if tone == Tone::Danger {
                ph::WARNING_CIRCLE
            } else {
                ph::CHECK_CIRCLE
            };
            w::notice(ui, "dict-file", tone, glyph, "", &text, |ui| {
                if w::icon_btn(ui, ph::X, cx.t("action-dismiss")).clicked() {
                    st.message = None;
                }
            });
            ui.add_space(6.0);
        }
        form(ui, cx, st);
        ui.add_space(18.0);
        if entries.is_empty() {
            if w::empty_state(
                ui,
                ph::BOOK_OPEN_TEXT,
                &cx.t("dict-empty-title"),
                &cx.t("dict-empty-text"),
                &cx.t("action-add-word"),
            ) {
                st.focus_form = true;
            }
            return;
        }
        table(ui, cx, st, &entries);
        ui.add_space(18.0);
        w::small(ui, cx.i18n.t_count("dict-count", entries.len() as u64));
    });
}

fn form(ui: &mut Ui, cx: &Cx<'_>, st: &mut DictionaryUiState) {
    let focus = std::mem::take(&mut st.focus_form);
    let editing = !st.draft.id.is_empty();
    w::card(ui, vec2(16.0, 16.0), |ui| {
        let write_w = write_width(ui);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing = vec2(12.0, 6.0);
            let submit_label = if editing {
                cx.t("action-save")
            } else {
                cx.t("action-add")
            };
            let mut languages: Vec<(String, String)> = cx
                .config
                .selected_languages
                .iter()
                .map(|c| (c.clone(), c.to_uppercase()))
                .collect();
            if !languages.iter().any(|(c, _)| *c == st.draft.language) {
                languages.push((st.draft.language.clone(), st.draft.language.to_uppercase()));
            }
            let mut enter = false;
            ui.vertical(|ui| {
                ui.set_width(write_w);
                w::field_label(ui, cx.t("dict-write-as"), "");
                let r = Field::new(&mut st.draft.write_as, cx.t("dict-write-hint"))
                    .show(ui, "dict-write");
                if focus {
                    r.request_focus();
                }
                enter |= submitted(ui, &r);
            });
            // Room for the language list and the buttons; measured after the first layout.
            let id = ui.scope_id().with("dict-form-right");
            let right_w: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(170.0);
            ui.vertical(|ui| {
                ui.set_width((ui.available_width() - right_w - 12.0).max(120.0));
                w::field_label(ui, cx.t("dict-heard-as"), cx.t("dict-heard-note"));
                let r = Field::new(&mut st.draft.heard_as, cx.t("dict-heard-hint"))
                    .show(ui, "dict-heard");
                enter |= submitted(ui, &r);
            });
            let start = ui.cursor().left();
            ui.vertical(|ui| {
                w::field_label(ui, cx.t("label-language"), "");
                ui.horizontal(|ui| {
                    ui.set_height(36.0);
                    let name = cx.t("label-language");
                    w::select(ui, &languages, &mut st.draft.language, &name);
                    ui.add_space(4.0);
                    if Btn::new(submit_label).primary().clicked(ui) {
                        enter = true;
                    }
                    if editing && Btn::new(cx.t("action-cancel")).quiet().clicked(ui) {
                        st.draft = Draft::default();
                    }
                    let used = ui.min_rect().right() - start;
                    if (used - right_w).abs() > 0.5 {
                        ui.data_mut(|d| d.insert_temp(id, used));
                        ui.ctx().request_discard("dictionary form resized");
                    }
                });
            });
            if enter && !st.draft.write_as.trim().is_empty() {
                let d = std::mem::take(&mut st.draft);
                let _ = cx.db().upsert_dictionary(&DictionaryEntry {
                    id: if d.id.is_empty() {
                        uuid::Uuid::new_v4().to_string()
                    } else {
                        d.id
                    },
                    write_as: d.write_as.trim().to_string(),
                    heard_as: d
                        .heard_as
                        .split(',')
                        .map(|s| s.trim().to_string())
                        .filter(|s| !s.is_empty())
                        .collect(),
                    language: d.language.clone(),
                    uses: d.uses,
                });
                // Several words in a row usually share the language.
                st.draft.language = d.language;
                st.focus_form = true;
            }
        });
    });
}

/// First column: 190 px as designed, narrower when the window is small.
fn write_width(ui: &Ui) -> f32 {
    (ui.available_width() * 0.27).min(190.0)
}

fn submitted(ui: &Ui, r: &egui::Response) -> bool {
    r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn table(ui: &mut Ui, cx: &Cx<'_>, st: &mut DictionaryUiState, entries: &[DictionaryEntry]) {
    ui.spacing_mut().item_spacing.y = 0.0;
    columns(ui, 26.0, |ui, i| match i {
        0 => drop(w::overline(ui, cx.t("dict-col-write"))),
        1 => drop(w::overline(ui, cx.t("dict-heard-as"))),
        2 => drop(w::overline(ui, cx.t("label-language"))),
        _ => {}
    });
    let needle = st.search.trim().to_lowercase();
    let mut first = true;
    let mut after_active = false;
    let mut shown = 0;
    for e in entries {
        let heard = e.heard_as.join(", ");
        if !needle.is_empty()
            && !e.write_as.to_lowercase().contains(&needle)
            && !heard.to_lowercase().contains(&needle)
        {
            continue;
        }
        shown += 1;
        let id = Id::unique(("dict-row", &e.id));
        after_active = w::list_row(ui, id, first, after_active, |ui, active| {
            columns(ui, 48.0, |ui, i| match i {
                0 => drop(w::row_strong(ui, &e.write_as)),
                1 => drop(w::row_muted(ui, &heard)),
                2 => drop(w::small(ui, format::language_name(&e.language, cx.i18n))),
                _ if active => {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if w::icon_btn(ui, ph::PENCIL_SIMPLE, cx.t("action-edit")).clicked() {
                        st.draft = Draft {
                            id: e.id.clone(),
                            write_as: e.write_as.clone(),
                            heard_as: heard.clone(),
                            language: e.language.clone(),
                            uses: e.uses,
                        };
                        st.focus_form = true;
                    }
                    if w::icon_btn(ui, ph::TRASH, cx.t("action-delete")).clicked() {
                        let _ = cx.db().delete_dictionary(&e.id);
                        if st.draft.id == e.id {
                            st.draft = Draft::default();
                        }
                    }
                }
                _ => {}
            });
            false
        });
        first = false;
    }
    if shown == 0 {
        ui.add_space(8.0);
        w::muted(ui, cx.t("label-nothing-found"));
    }
}

/// Lays out one table line; the second column takes the free width.
fn columns(ui: &mut Ui, height: f32, mut cell: impl FnMut(&mut Ui, usize)) {
    let (rect, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
    let write_w = write_width(ui);
    let actions = rect.right() - ACTIONS_W;
    let lang = actions - GAP - LANG_W;
    let heard = rect.left() + write_w + GAP;
    for (i, (x0, x1)) in [
        (rect.left(), rect.left() + write_w),
        (heard, lang - GAP),
        (lang, lang + LANG_W),
        (actions, rect.right()),
    ]
    .into_iter()
    .enumerate()
    {
        let area = egui::Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom()));
        let mut c = w::child(ui, area, Layout::left_to_right(Align::Center), ("cell", i));
        cell(&mut c, i);
    }
}

fn dialog(cx: &Cx<'_>) -> rfd::FileDialog {
    rfd::FileDialog::new()
        .add_filter(cx.t("dict-file-kind"), &["csv"])
        .set_file_name(cx.t("dict-file-name"))
}

/// File dialogs block, so they run on their own thread and answer through a channel.
fn run_dialog(
    ui: &Ui,
    cx: &Cx<'_>,
    st: &mut DictionaryUiState,
    work: impl FnOnce() -> Option<FileResult> + Send + 'static,
) {
    let (tx, rx) = unbounded();
    let ctx = ui.ctx().clone();
    let spawned = std::thread::Builder::new()
        .name("govor-file-dialog".to_string())
        .spawn(move || {
            if let Some(r) = work() {
                let _ = tx.send(r);
            }
            drop(tx);
            ctx.request_repaint();
        });
    match spawned {
        Ok(_) => {
            st.message = None;
            st.dialog = Some(rx);
        }
        Err(e) => {
            let text = cx
                .i18n
                .t_args("dict-file-error", &[("error", &e.to_string())]);
            st.message = Some((Tone::Danger, text));
        }
    }
}

fn export(ui: &Ui, cx: &Cx<'_>, st: &mut DictionaryUiState, entries: &[DictionaryEntry]) {
    let list: Vec<CoreDictEntry> = entries
        .iter()
        .map(|e| CoreDictEntry {
            write_as: e.write_as.clone(),
            heard_as: e.heard_as.clone(),
            language: e.language.clone(),
            uses: e.uses,
        })
        .collect();
    let dialog = dialog(cx);
    run_dialog(ui, cx, st, move || {
        let path: PathBuf = dialog.save_file()?;
        Some(FileResult::Saved(
            export_dictionary_csv(&list)
                .map_err(|e| e.to_string())
                .and_then(|csv| std::fs::write(path, csv).map_err(|e| e.to_string())),
        ))
    });
}

fn import(ui: &Ui, cx: &Cx<'_>, st: &mut DictionaryUiState) {
    let dialog = dialog(cx);
    run_dialog(ui, cx, st, move || {
        let path: PathBuf = dialog.pick_file()?;
        Some(FileResult::Opened(
            std::fs::read_to_string(path).map_err(|e| e.to_string()),
        ))
    });
}

/// Adds entries from CSV text, skipping ones that already exist word for word.
fn add_from_csv(store: &govor_store::Store, csv: &str) -> Result<u64, String> {
    let list = import_dictionary_csv(csv).map_err(|e| e.to_string())?;
    let mut known = store.list_dictionary().map_err(|e| e.to_string())?;
    let mut added = 0;
    for e in list {
        if e.write_as.trim().is_empty()
            || known
                .iter()
                .any(|k| k.write_as == e.write_as && k.language.eq_ignore_ascii_case(&e.language))
        {
            continue;
        }
        let entry = DictionaryEntry {
            id: uuid::Uuid::new_v4().to_string(),
            write_as: e.write_as,
            heard_as: e.heard_as,
            language: e.language,
            uses: e.uses,
        };
        store.upsert_dictionary(&entry).map_err(|e| e.to_string())?;
        known.push(entry);
        added += 1;
    }
    Ok(added)
}

fn poll_dialog(ui: &Ui, cx: &Cx<'_>, st: &mut DictionaryUiState) {
    use crossbeam_channel::TryRecvError;
    let Some(rx) = &st.dialog else {
        return;
    };
    let result = match rx.try_recv() {
        Ok(r) => r,
        Err(TryRecvError::Empty) => {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
            return;
        }
        // The dialog was closed without choosing a file.
        Err(TryRecvError::Disconnected) => {
            st.dialog = None;
            return;
        }
    };
    st.dialog = None;
    let outcome = match result {
        FileResult::Saved(r) => r.map(|()| cx.t("dict-exported")),
        FileResult::Opened(r) => r
            .and_then(|csv| add_from_csv(&cx.db(), &csv))
            .map(|n| cx.i18n.t_count("dict-imported", n)),
    };
    st.message = Some(match outcome {
        Ok(text) => (Tone::Accent, text),
        Err(e) => (
            Tone::Danger,
            cx.i18n.t_args("dict-file-error", &[("error", &e)]),
        ),
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_import_adds_only_new_words() {
        let dir = std::env::temp_dir().join(format!("govor-dict-{}", uuid::Uuid::new_v4()));
        let store = govor_store::Store::open_in_dir(dir.clone()).unwrap();
        let word = |w: &str| CoreDictEntry {
            write_as: w.into(),
            heard_as: vec!["zagrib".into()],
            language: "hr".into(),
            uses: 0,
        };
        let csv = export_dictionary_csv(&[word("Zagreb"), word("Čakovec")]).unwrap();
        assert_eq!(add_from_csv(&store, &csv), Ok(2));
        assert_eq!(add_from_csv(&store, &csv), Ok(0));
        assert_eq!(store.list_dictionary().unwrap().len(), 2);
        drop(store);
        let _ = std::fs::remove_dir_all(dir);
    }
}
