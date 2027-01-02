//! Short spoken phrases that expand into saved text.

use egui::{Align, Frame, Layout, Margin, ScrollArea, Ui, vec2};
use govor_store::SnippetEntry;

use crate::ui::Cx;
use crate::ui::widgets::{self as w, Btn, Field, ph};

const MAX_CHARS: usize = 4000;

#[derive(Default)]
pub struct SnippetsUiState {
    /// Snippet in the editor; an empty id is a new one.
    draft: Option<SnippetEntry>,
    focus_trigger: bool,
    confirm_delete: bool,
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SnippetsUiState) {
    let snippets = cx.db().list_snippets().unwrap_or_default();
    if st.draft.is_none() {
        st.draft = snippets.first().cloned();
    }
    let mut add = false;
    w::page_header(ui, cx.t("tab-snippets"), |ui| {
        if !snippets.is_empty() {
            add = Btn::new(cx.t("action-new-snippet"))
                .icon(ph::PLUS)
                .clicked(ui);
        }
    });
    if st.draft.is_none() {
        w::column(ui, |ui| {
            add |= w::empty_state(
                ui,
                ph::TEXT_AA,
                &cx.t("snippet-empty-title"),
                &cx.t("snippet-empty-text"),
                &cx.t("action-new-snippet"),
            );
        });
    } else {
        w::column(ui, |ui| {
            let left_w = if ui.available_width() > 560.0 {
                242.0
            } else {
                180.0
            };
            let current = st.draft.as_ref().map(|d| d.id.clone());
            let mut chosen = None;
            w::panes(
                ui,
                left_w,
                28.0,
                |ui| {
                    // List text lines up with the page title above it.
                    let area = ui.available_rect_before_wrap().translate(vec2(-12.0, 0.0));
                    let ui = &mut w::child(ui, area, Layout::top_down(Align::Min), "list");
                    ui.set_width(left_w - 12.0);
                    ScrollArea::vertical()
                        .id_salt("snippet-list")
                        .auto_shrink(false)
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if current.as_deref() == Some("") {
                                let label = cx.t("action-new-snippet");
                                w::list_item(ui, &label, &cx.t("label-not-saved"), true);
                            }
                            for s in &snippets {
                                let on = current.as_deref() == Some(&s.id);
                                let detail = s.body.replace('\n', " ");
                                if w::list_item(ui, &s.trigger, &detail, on) {
                                    chosen = Some(s.clone());
                                }
                            }
                        });
                },
                |ui| editor(ui, cx, st, &snippets),
            );
            if chosen.is_some() {
                st.draft = chosen;
            }
        });
    }
    if add {
        st.draft = Some(SnippetEntry {
            id: String::new(),
            trigger: String::new(),
            body: String::new(),
        });
        st.focus_trigger = true;
    }
    if st.confirm_delete {
        let name = st
            .draft
            .as_ref()
            .map(|d| d.trigger.clone())
            .unwrap_or_default();
        let answer = w::confirm(
            ui.ctx(),
            &cx.i18n.t_args("snippet-delete-title", &[("name", &name)]),
            &cx.t("confirm-no-undo"),
            &cx.t("action-delete"),
            &cx.t("action-cancel"),
        );
        if let Some(yes) = answer {
            st.confirm_delete = false;
            if yes && let Some(d) = st.draft.take() {
                let _ = cx.db().delete_snippet(&d.id);
            }
        }
    }
}

fn editor(ui: &mut Ui, cx: &Cx<'_>, st: &mut SnippetsUiState, saved: &[SnippetEntry]) {
    let focus = std::mem::take(&mut st.focus_trigger);
    let Some(draft) = st.draft.as_mut() else {
        return;
    };
    let original = saved.iter().find(|s| s.id == draft.id);
    let is_new = draft.id.is_empty();
    let t = crate::ui::theme::tok(ui);
    let mut drop_draft = false;
    let inner = ui.available_size() - vec2(44.0, 44.0);
    Frame::new()
        .fill(t.surface)
        .stroke(egui::Stroke::new(1.0, t.line))
        .corner_radius(crate::ui::theme::RADIUS_CARD)
        .inner_margin(Margin::same(22))
        .show(ui, |ui| {
            ui.set_min_size(inner);
            ui.set_max_size(inner);
            ui.spacing_mut().item_spacing.y = 6.0;
            let key = ("snippet", draft.id.clone());
            w::field_label(ui, cx.t("snippet-trigger"), "");
            let r = Field::new(&mut draft.trigger, cx.t("snippet-trigger-hint"))
                .show(ui, (&key, "trigger"));
            if focus {
                r.request_focus();
            }
            ui.add_space(10.0);
            w::field_label(ui, cx.t("snippet-body"), "");
            let h = (ui.available_height() - 78.0).clamp(90.0, 320.0);
            Field::new(&mut draft.body, "")
                .multiline(h)
                .limit(MAX_CHARS)
                .show(ui, (&key, "body"));
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = cx.i18n.number(draft.body.chars().count() as u64);
                    w::small(ui, format!("{n} / {}", cx.i18n.number(MAX_CHARS as u64)));
                    ui.with_layout(Layout::top_down(Align::Min), |ui| {
                        w::small(ui, cx.t("snippet-note"));
                    });
                });
            });
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
                ui.horizontal(|ui| {
                    let changed = original.is_none_or(|o| *o != *draft);
                    let valid = !draft.trigger.trim().is_empty() && !draft.body.is_empty();
                    ui.add_enabled_ui(changed && valid, |ui| {
                        if Btn::new(cx.t("action-save")).primary().clicked(ui) {
                            draft.trigger = draft.trigger.trim().to_owned();
                            if is_new {
                                draft.id = uuid::Uuid::new_v4().to_string();
                            }
                            let _ = cx.db().upsert_snippet(draft);
                        }
                    });
                    if changed && Btn::new(cx.t("action-cancel")).clicked(ui) {
                        match original {
                            Some(o) => *draft = o.clone(),
                            None => drop_draft = true,
                        }
                    }
                    if original.is_some() {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if Btn::new(cx.t("action-delete"))
                                .icon(ph::TRASH)
                                .quiet()
                                .danger()
                                .clicked(ui)
                            {
                                st.confirm_delete = true;
                            }
                        });
                    }
                });
            });
        });
    if drop_draft {
        st.draft = None;
    }
}
