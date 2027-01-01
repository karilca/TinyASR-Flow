pub mod dictionary;
pub mod first_run;
pub mod history;
pub mod insights;
pub mod scratchpad;
pub mod settings;
pub mod snippets;
pub mod theme;

use egui::{CentralPanel, Panel, RichText, ScrollArea, Vec2};
use govor_core::APP_NAME;
use govor_core::state::InputEvent;

use crate::i18n::I18n;
use crate::orchestrator::Orchestrator;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Dictate,
    History,
    Dictionary,
    Snippets,
    Scratchpad,
    Insights,
    Settings,
}

pub struct GovorApp {
    pub orch: Orchestrator,
    tab: ActiveTab,
    i18n: I18n,
    tokens: theme::ThemeTokens,
    applied_theme: govor_core::config::ThemeMode,
    history_state: history::HistoryUiState,
    dict_state: dictionary::DictionaryUiState,
    snippet_state: snippets::SnippetsUiState,
    scratchpad_state: scratchpad::ScratchpadUiState,
    settings_state: settings::SettingsUiState,
    first_run_state: first_run::FirstRunState,
}

impl GovorApp {
    pub fn new(cc: &eframe::CreationContext<'_>, orch: Orchestrator) -> Self {
        theme::install_fonts(&cc.egui_ctx);
        let applied_theme = orch.config.theme;
        let tokens = theme::apply_theme(&cc.egui_ctx, applied_theme);
        let i18n = I18n::from_system_or_config(&orch.config.ui_language);
        Self {
            orch,
            tab: ActiveTab::Dictate,
            i18n,
            tokens,
            applied_theme,
            history_state: history::HistoryUiState::default(),
            dict_state: dictionary::DictionaryUiState::default(),
            snippet_state: snippets::SnippetsUiState::default(),
            scratchpad_state: scratchpad::ScratchpadUiState::default(),
            settings_state: settings::SettingsUiState::default(),
            first_run_state: first_run::FirstRunState::default(),
        }
    }
}

impl eframe::App for GovorApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.orch.tick();
        if self.i18n.lang() != self.orch.config.ui_language {
            self.i18n = I18n::new(&self.orch.config.ui_language);
        }
        if self.applied_theme != self.orch.config.theme {
            self.applied_theme = self.orch.config.theme;
            self.tokens = theme::apply_theme(&ctx, self.applied_theme);
        }
        if self.orch.quit_requested {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if self.orch.show_window_requested {
            self.orch.show_window_requested = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(50));

        if !self.orch.config.first_run_completed {
            CentralPanel::default().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                first_run::render(ui, &mut self.orch, &mut self.first_run_state, &self.i18n);
            });
            return;
        }

        let tok = self.tokens;
        Panel::top("header").show(ui, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(APP_NAME)
                        .size(18.0)
                        .strong()
                        .color(tok.accent),
                );
                ui.add_space(10.0);
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Dictate,
                    self.i18n.t("tab-dictate"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::History,
                    self.i18n.t("tab-history"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Dictionary,
                    self.i18n.t("tab-dictionary"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Snippets,
                    self.i18n.t("tab-snippets"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Scratchpad,
                    self.i18n.t("tab-scratchpad"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Insights,
                    self.i18n.t("tab-insights"),
                );
                ui.selectable_value(
                    &mut self.tab,
                    ActiveTab::Settings,
                    self.i18n.t("tab-settings"),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new(&self.orch.status_banner)
                            .small()
                            .color(tok.accent),
                    );
                });
            });
            ui.add_space(4.0);
        });

        CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);

            if let Some(ref err) = self.orch.last_error.clone() {
                ui.horizontal(|ui| {
                    ui.colored_label(tok.danger, err);
                    if !self.orch.last_dictation.is_empty()
                        && ui.button(self.i18n.t("action-copy-last")).clicked()
                    {
                        let _ = govor_platform::set_clipboard_text(&self.orch.last_dictation);
                    }
                    if ui.button(self.i18n.t("action-dismiss")).clicked() {
                        self.orch.trigger_input(InputEvent::DismissError);
                    }
                });
            }

            if self.orch.undo_deadline.is_some() {
                ui.horizontal(|ui| {
                    ui.label(self.i18n.t("status-cancelled"));
                    if ui.button(self.i18n.t("action-dismiss")).clicked() {
                        self.orch.undo_deadline = None;
                    }
                });
            }

            if self.orch.recovered_count > 0 {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        tok.warning,
                        format!(
                            "Recovered {} unfinished recording(s) from a previous run.",
                            self.orch.recovered_count
                        ),
                    );
                    if ui.button(self.i18n.t("tab-history")).clicked() {
                        self.tab = ActiveTab::History;
                        self.orch.recovered_count = 0;
                    }
                });
            }

            match self.tab {
                ActiveTab::Dictate => render_dictate(ui, &mut self.orch, &self.i18n, &tok),
                ActiveTab::History => {
                    ScrollArea::vertical().show(ui, |ui| {
                        history::render(ui, &mut self.orch, &mut self.history_state);
                    });
                }
                ActiveTab::Dictionary => {
                    ScrollArea::vertical().show(ui, |ui| {
                        dictionary::render(ui, &mut self.orch, &mut self.dict_state, &self.i18n);
                    });
                }
                ActiveTab::Snippets => {
                    ScrollArea::vertical().show(ui, |ui| {
                        snippets::render(ui, &mut self.orch, &mut self.snippet_state, &self.i18n);
                    });
                }
                ActiveTab::Scratchpad => {
                    scratchpad::render(ui, &mut self.orch, &mut self.scratchpad_state, &self.i18n);
                }
                ActiveTab::Insights => {
                    ScrollArea::vertical().show(ui, |ui| {
                        insights::render(ui, &self.orch, &tok);
                    });
                }
                ActiveTab::Settings => {
                    ScrollArea::vertical().show(ui, |ui| {
                        settings::render(ui, &mut self.orch, &mut self.settings_state, &self.i18n);
                    });
                }
            }
        });
    }
}

fn render_dictate(
    ui: &mut egui::Ui,
    orch: &mut Orchestrator,
    i18n: &I18n,
    tok: &theme::ThemeTokens,
) {
    ui.horizontal(|ui| {
        ui.label(i18n.t("label-active-language"));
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
        ui.label(RichText::new(i18n.t("label-speech-models")).strong());
        for lang in orch.config.selected_languages.clone() {
            let ready = orch.is_language_ready(&lang);
            ui.horizontal(|ui| {
                let status_txt = if ready {
                    RichText::new(i18n.t("label-model-ready")).color(tok.accent)
                } else {
                    RichText::new(i18n.t("label-model-missing")).color(tok.text_muted)
                };
                ui.label(format!("{}:", lang.to_ascii_uppercase()));
                ui.label(status_txt);
                if !ready
                    && orch.downloading_lang.is_none()
                    && ui
                        .button(format!(
                            "{} {}",
                            i18n.t("action-download"),
                            lang.to_ascii_uppercase()
                        ))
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
            i18n.t("action-stop")
        } else {
            i18n.t("action-start")
        };
        let btn =
            egui::Button::new(RichText::new(label).color(egui::Color32::WHITE)).fill(tok.accent);
        if ui.add(btn).clicked() {
            orch.trigger_input(InputEvent::ToggleHandsFree);
        }
        if orch.state_machine.is_active() && ui.button(i18n.t("action-cancel")).clicked() {
            orch.trigger_input(InputEvent::Cancel);
        }
        if !orch.last_dictation.is_empty() && ui.button(i18n.t("action-copy-last")).clicked() {
            let _ = govor_platform::set_clipboard_text(&orch.last_dictation);
        }
        if !orch.last_dictation.is_empty() && ui.button(i18n.t("action-paste-last")).clicked() {
            orch.paste_last();
        }
    });

    if !orch.live_preview_text.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new(i18n.t("label-live-preview")).small().weak());
            ui.label(&orch.live_preview_text);
        });
    }

    if !orch.last_dictation.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new(i18n.t("label-last-dictation")).strong());
            ui.label(&orch.last_dictation);
        });
    }
}
