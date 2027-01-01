use egui::{CentralPanel, Color32, Panel, RichText, Vec2};
use govor_core::APP_NAME;
use govor_core::state::InputEvent;

use crate::orchestrator::Orchestrator;

pub struct GovorApp {
    orch: Orchestrator,
}

impl GovorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, orch: Orchestrator) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "inter".to_owned(),
            egui::FontData::from_static(include_bytes!("../../../assets/fonts/Inter-Regular.ttf"))
                .into(),
        );
        if let Some(fam) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
            fam.insert(0, "inter".to_owned());
        }
        cc.egui_ctx.set_fonts(fonts);
        Self { orch }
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
                ui.separator();
                ui.label(
                    RichText::new(&self.orch.status_banner).color(Color32::from_rgb(45, 190, 152)),
                );
            });
        });

        CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);

            if let Some(ref err) = self.orch.last_error.clone() {
                ui.colored_label(Color32::from_rgb(235, 92, 92), err);
                if ui.button("Dismiss").clicked() {
                    self.orch.trigger_input(InputEvent::DismissError);
                }
            }

            ui.horizontal(|ui| {
                ui.label("Active language:");
                for lang in self.orch.config.selected_languages.clone() {
                    let selected = self.orch.config.active_language.eq_ignore_ascii_case(&lang);
                    if ui
                        .selectable_label(selected, lang.to_ascii_uppercase())
                        .clicked()
                    {
                        self.orch.config.active_language = lang;
                        self.orch.save_config();
                    }
                }
            });

            ui.group(|ui| {
                ui.label(RichText::new("Speech Models").strong());
                for lang in ["hr", "en"] {
                    let ready = self.orch.is_language_ready(lang);
                    ui.horizontal(|ui| {
                        ui.label(format!(
                            "{}: {}",
                            lang.to_ascii_uppercase(),
                            if ready { "Ready" } else { "Not downloaded" }
                        ));
                        if !ready
                            && self.orch.downloading_lang.is_none()
                            && ui
                                .button(format!("Download {}", lang.to_ascii_uppercase()))
                                .clicked()
                        {
                            self.orch.download_language(lang.to_string());
                        }
                    });
                }
                if let Some(ref p) = self.orch.download_progress {
                    let frac = p
                        .total_bytes
                        .filter(|t| *t > 0)
                        .map(|t| p.downloaded_bytes as f32 / t as f32)
                        .unwrap_or(0.0);
                    ui.add(
                        egui::ProgressBar::new(frac).text(format!("{} ({})", p.filename, p.phase)),
                    );
                }
            });

            ui.horizontal(|ui| {
                let label = if self.orch.state_machine.is_active() {
                    "Stop Dictation"
                } else {
                    "Start Dictation"
                };
                if ui.button(label).clicked() {
                    self.orch.trigger_input(InputEvent::ToggleHandsFree);
                }
                if !self.orch.last_dictation.is_empty() && ui.button("Copy Last").clicked() {
                    let _ = govor_platform::set_clipboard_text(&self.orch.last_dictation);
                }
            });

            if !self.orch.last_dictation.is_empty() {
                ui.group(|ui| {
                    ui.label(RichText::new("Last Dictation").strong());
                    ui.label(&self.orch.last_dictation);
                });
            }
        });
    }
}
