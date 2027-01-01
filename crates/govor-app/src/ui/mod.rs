pub mod history;

use egui::{CentralPanel, Color32, Panel, RichText, ScrollArea, Vec2};
use govor_core::APP_NAME;
use govor_core::state::InputEvent;

use crate::orchestrator::Orchestrator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Dictate,
    History,
}

pub struct GovorApp {
    pub orch: Orchestrator,
    tab: ActiveTab,
    history_state: history::HistoryUiState,
}

impl GovorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, orch: Orchestrator) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "inter".to_owned(),
            egui::FontData::from_static(include_bytes!(
                "../../../../assets/fonts/Inter-Regular.ttf"
            ))
            .into(),
        );
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "inter".to_owned());
        }
        cc.egui_ctx.set_fonts(fonts);
        Self {
            orch,
            tab: ActiveTab::Dictate,
            history_state: history::HistoryUiState::default(),
        }
    }
}

impl eframe::App for GovorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.orch.tick();
        if self.orch.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.orch.show_window_requested {
            self.orch.show_window_requested = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));

        Panel::top("header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading(APP_NAME);
                ui.add_space(12.0);
                ui.selectable_value(&mut self.tab, ActiveTab::Dictate, "Dictate");
                ui.selectable_value(&mut self.tab, ActiveTab::History, "History");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(&self.orch.status_banner)
                            .color(Color32::from_rgb(45, 190, 152)),
                    );
                });
            });
        });

        CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);

            if let Some(ref err) = self.orch.last_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(Color32::from_rgb(235, 92, 92), err);
                    if !self.orch.last_dictation.is_empty() && ui.button("Copy Last").clicked() {
                        let _ = govor_platform::set_clipboard_text(&self.orch.last_dictation);
                    }
                    if ui.button("Dismiss").clicked() {
                        self.orch.trigger_input(InputEvent::DismissError);
                    }
                });
            }

            if self.orch.undo_deadline.is_some() {
                ui.horizontal(|ui| {
                    ui.label("Dictation cancelled.");
                    if ui.button("Dismiss notice").clicked() {
                        self.orch.undo_deadline = None;
                    }
                });
            }

            if self.orch.recovered_count > 0 {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        Color32::from_rgb(245, 158, 11),
                        format!(
                            "Recovered {} unfinished recording(s) from a previous run.",
                            self.orch.recovered_count
                        ),
                    );
                    if ui.button("Open History").clicked() {
                        self.tab = ActiveTab::History;
                        self.orch.recovered_count = 0;
                    }
                });
            }

            match self.tab {
                ActiveTab::Dictate => render_dictate(ui, &mut self.orch),
                ActiveTab::History => {
                    ScrollArea::vertical().show(ui, |ui| {
                        history::render(ui, &mut self.orch, &mut self.history_state);
                    });
                }
            }
        });
    }
}

fn render_dictate(ui: &mut egui::Ui, orch: &mut Orchestrator) {
    ui.horizontal(|ui| {
        ui.label("Active language:");
        for lang in orch.config.selected_languages.clone() {
            let selected = orch.config.active_language.eq_ignore_ascii_case(&lang);
            if ui
                .selectable_label(selected, lang.to_ascii_uppercase())
                .clicked()
            {
                orch.config.active_language = lang;
                orch.save_config();
            }
        }
    });

    ui.group(|ui| {
        ui.label(RichText::new("Speech Models").strong());
        for lang in orch.config.selected_languages.clone() {
            let ready = orch.is_language_ready(&lang);
            ui.horizontal(|ui| {
                ui.label(format!(
                    "{}: {}",
                    lang.to_ascii_uppercase(),
                    if ready { "Ready" } else { "Not downloaded" }
                ));
                if !ready
                    && orch.downloading_lang.is_none()
                    && ui
                        .button(format!("Download {}", lang.to_ascii_uppercase()))
                        .clicked()
                {
                    orch.download_language(lang);
                }
            });
        }
        if let Some(ref p) = orch.download_progress {
            let frac = p
                .total_bytes
                .filter(|t| *t > 0)
                .map(|t| p.downloaded_bytes as f32 / t as f32)
                .unwrap_or(0.0);
            ui.add(egui::ProgressBar::new(frac).text(format!("{} ({})", p.filename, p.phase)));
        }
    });

    ui.horizontal(|ui| {
        let label = if orch.state_machine.is_active() {
            "Stop Dictation"
        } else {
            "Start Dictation"
        };
        if ui.button(label).clicked() {
            orch.trigger_input(InputEvent::ToggleHandsFree);
        }
        if orch.state_machine.is_active() && ui.button("Cancel (Esc)").clicked() {
            orch.trigger_input(InputEvent::Cancel);
        }
        if !orch.last_dictation.is_empty() && ui.button("Copy Last").clicked() {
            let _ = govor_platform::set_clipboard_text(&orch.last_dictation);
        }
        if !orch.last_dictation.is_empty() && ui.button("Paste Last").clicked() {
            orch.paste_last();
        }
    });

    if !orch.live_preview_text.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new("Live preview (rough)").small().weak());
            ui.label(&orch.live_preview_text);
        });
    }

    if !orch.last_dictation.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new("Last Dictation").strong());
            ui.label(&orch.last_dictation);
        });
    }
}
