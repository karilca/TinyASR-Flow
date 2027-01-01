pub mod dictionary;
pub mod first_run;
pub mod history;
pub mod insights;
pub mod scratchpad;
pub mod settings;
pub mod snippets;
pub mod theme;

use std::sync::{Arc, Mutex};

use egui::{CentralPanel, Panel, RichText, ScrollArea, Vec2};
use govor_core::APP_NAME;
use govor_core::config::AppConfig;
use govor_core::state::InputEvent;
use govor_core::window::{WindowAction, WindowEvent, WindowPolicy};
use govor_store::Store;

use crate::i18n::I18n;
use crate::orchestrator::{OrchestratorHandle, UiCommand, UiSnapshot, WindowCommand};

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
    handle: OrchestratorHandle,
    store: Arc<Mutex<Store>>,
    config: AppConfig,
    last_config_rev: u64,
    window_policy: WindowPolicy,
    hide_on_start_frames: u8,
    no_tray_notice: bool,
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
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        handle: OrchestratorHandle,
        store: Arc<Mutex<Store>>,
        start_hidden: bool,
    ) -> Self {
        handle.set_ui_context(cc.egui_ctx.clone());
        let snap = handle.snapshot();
        theme::install_fonts(&cc.egui_ctx);
        let applied_theme = snap.config.theme;
        let tokens = theme::apply_theme(&cc.egui_ctx, applied_theme);
        let i18n = I18n::from_system_or_config(&snap.config.ui_language);
        let window_policy = WindowPolicy::new(handle.has_tray());
        Self {
            config: snap.config,
            last_config_rev: snap.config_rev,
            handle,
            store,
            window_policy,
            hide_on_start_frames: if start_hidden { 2 } else { 0 },
            no_tray_notice: false,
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

    fn apply_window_action(&mut self, ctx: &egui::Context, action: WindowAction) {
        match action {
            WindowAction::HideToTray => {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            }
            WindowAction::MinimizeNoTray { show_notice } => {
                if show_notice {
                    self.no_tray_notice = true;
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            WindowAction::RestoreAndFocus => {
                ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            WindowAction::AllowClose => {
                self.handle.shutdown();
            }
        }
    }
}

impl eframe::App for GovorApp {
    /// Runs even when the window is hidden so tray Show / Quit commands always wake the app.
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        for cmd in self.handle.drain_window_cmds() {
            match cmd {
                WindowCommand::Show => {
                    self.hide_on_start_frames = 0;
                    let act = self.window_policy.handle(WindowEvent::TrayShowRequested);
                    self.apply_window_action(ctx, act);
                }
                WindowCommand::Quit => {
                    self.hide_on_start_frames = 0;
                    let act = self.window_policy.handle(WindowEvent::TrayQuitRequested);
                    self.apply_window_action(ctx, act);
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
        }

        // eframe 0.38.1 unconditionally calls window.set_visible(true) in post_rendering()
        // after frame 0; hide immediately on startup frames when launched with --hidden.
        if self.hide_on_start_frames > 0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            self.hide_on_start_frames -= 1;
            if self.hide_on_start_frames > 0 {
                ctx.request_repaint();
            }
        }

        if ctx.input(|i| i.viewport().close_requested()) {
            let act = self.window_policy.handle(WindowEvent::CloseRequested);
            self.apply_window_action(ctx, act);
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let snap = self.handle.snapshot();
        if snap.config_rev != self.last_config_rev {
            self.config = snap.config.clone();
            self.last_config_rev = snap.config_rev;
        }
        if !self.config.ui_language.is_empty() && self.i18n.lang() != self.config.ui_language {
            self.i18n = I18n::new(&self.config.ui_language);
        }
        if self.applied_theme != self.config.theme {
            self.applied_theme = self.config.theme;
            self.tokens = theme::apply_theme(&ctx, self.applied_theme);
        }

        let mut config_dirty = false;
        if !self.config.first_run_completed {
            CentralPanel::default().show(ui, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                first_run::render(
                    ui,
                    &snap,
                    &mut self.config,
                    &mut config_dirty,
                    &self.handle,
                    &mut self.first_run_state,
                    &self.i18n,
                );
            });
            if config_dirty {
                self.handle.save_config(self.config.clone());
            }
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
                    ui.label(RichText::new(&snap.status_banner).small().color(tok.accent));
                });
            });
            ui.add_space(4.0);
        });

        CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);

            if self.no_tray_notice {
                ui.horizontal(|ui| {
                    ui.colored_label(tok.warning, self.i18n.t("status-no-tray-notice"));
                    if ui.button(self.i18n.t("action-dismiss")).clicked() {
                        self.no_tray_notice = false;
                    }
                });
            }

            if let Some(ref warn_msg) = snap.warning_text {
                ui.colored_label(tok.warning, warn_msg);
            }

            if let Some(ref err) = snap.last_error {
                ui.horizontal(|ui| {
                    ui.colored_label(tok.danger, err);
                    if !snap.last_dictation.is_empty()
                        && ui.button(self.i18n.t("action-copy-last")).clicked()
                    {
                        let _ = govor_platform::set_clipboard_text(&snap.last_dictation);
                    }
                    if ui.button(self.i18n.t("action-dismiss")).clicked() {
                        self.handle.trigger_input(InputEvent::DismissError);
                    }
                });
            }

            if snap.undo_visible {
                ui.horizontal(|ui| {
                    ui.label(self.i18n.t("status-cancelled"));
                    if ui.button(self.i18n.t("action-undo")).clicked() {
                        self.handle.send(UiCommand::UndoCancel);
                    }
                    if ui.button(self.i18n.t("action-dismiss")).clicked() {
                        self.handle.send(UiCommand::ClearUndo);
                    }
                });
            }

            if snap.recovered_count > 0 {
                ui.horizontal(|ui| {
                    ui.colored_label(
                        tok.warning,
                        format!(
                            "{} ({})",
                            self.i18n.t("status-recovered"),
                            snap.recovered_count
                        ),
                    );
                    if ui.button(self.i18n.t("tab-history")).clicked() {
                        self.tab = ActiveTab::History;
                        self.handle.send(UiCommand::ClearRecovered);
                    }
                });
            }

            match self.tab {
                ActiveTab::Dictate => render_dictate(
                    ui,
                    &snap,
                    &mut self.config,
                    &mut config_dirty,
                    &self.handle,
                    &self.i18n,
                    &tok,
                ),
                ActiveTab::History => {
                    ScrollArea::vertical().show(ui, |ui| {
                        history::render(
                            ui,
                            &self.store,
                            &self.config,
                            &self.handle,
                            &mut self.history_state,
                            &self.i18n,
                        );
                    });
                }
                ActiveTab::Dictionary => {
                    ScrollArea::vertical().show(ui, |ui| {
                        dictionary::render(
                            ui,
                            &self.store,
                            &self.config,
                            &mut self.dict_state,
                            &self.i18n,
                        );
                    });
                }
                ActiveTab::Snippets => {
                    ScrollArea::vertical().show(ui, |ui| {
                        snippets::render(ui, &self.store, &mut self.snippet_state, &self.i18n);
                    });
                }
                ActiveTab::Scratchpad => {
                    scratchpad::render(
                        ui,
                        &self.store,
                        &snap,
                        &self.handle,
                        &mut self.scratchpad_state,
                        &self.i18n,
                    );
                }
                ActiveTab::Insights => {
                    ScrollArea::vertical().show(ui, |ui| {
                        insights::render(ui, &self.store, &tok, &self.i18n);
                    });
                }
                ActiveTab::Settings => {
                    ScrollArea::vertical().show(ui, |ui| {
                        settings::render(
                            ui,
                            &self.store,
                            &snap,
                            &mut self.config,
                            &mut config_dirty,
                            &self.handle,
                            &mut self.settings_state,
                            &self.i18n,
                        );
                    });
                }
            }
        });

        if config_dirty {
            self.handle.save_config(self.config.clone());
        }
    }
}

fn render_dictate(
    ui: &mut egui::Ui,
    snap: &UiSnapshot,
    config: &mut AppConfig,
    config_dirty: &mut bool,
    handle: &OrchestratorHandle,
    i18n: &I18n,
    tok: &theme::ThemeTokens,
) {
    ui.horizontal(|ui| {
        ui.label(i18n.t("label-active-language"));
        for lang in config.selected_languages.clone() {
            let selected = config.active_language.eq_ignore_ascii_case(&lang);
            if ui
                .selectable_label(selected, lang.to_ascii_uppercase())
                .clicked()
            {
                config.active_language = lang;
                *config_dirty = true;
            }
        }
    });

    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("label-speech-models")).strong());
        for lang in config.selected_languages.clone() {
            let ready = snap.is_language_ready(&lang);
            ui.horizontal(|ui| {
                let status_txt = if ready {
                    RichText::new(i18n.t("label-model-ready")).color(tok.accent)
                } else {
                    RichText::new(i18n.t("label-model-missing")).color(tok.text_muted)
                };
                ui.label(format!("{}:", lang.to_ascii_uppercase()));
                ui.label(status_txt);
                if !ready
                    && snap.downloading_lang.is_none()
                    && ui
                        .button(format!(
                            "{} {}",
                            i18n.t("action-download"),
                            lang.to_ascii_uppercase()
                        ))
                        .clicked()
                {
                    handle.send(UiCommand::DownloadLanguage(lang));
                }
            });
        }
        if let Some(ref p) = snap.download_progress {
            let frac = p
                .total_bytes
                .filter(|t| *t > 0)
                .map(|t| p.downloaded_bytes as f32 / t as f32)
                .unwrap_or(0.0);
            ui.add(egui::ProgressBar::new(frac).text(format!("{} ({})", p.filename, p.phase)));
        }
    });

    ui.horizontal(|ui| {
        let label = if snap.state_is_active {
            i18n.t("action-stop")
        } else {
            i18n.t("action-start")
        };
        let btn =
            egui::Button::new(RichText::new(label).color(egui::Color32::WHITE)).fill(tok.accent);
        if ui.add(btn).clicked() {
            handle.trigger_input(InputEvent::ToggleHandsFree);
        }
        if snap.state_is_active && ui.button(i18n.t("action-cancel")).clicked() {
            handle.trigger_input(InputEvent::Cancel);
        }
        if !snap.last_dictation.is_empty() && ui.button(i18n.t("action-copy-last")).clicked() {
            let _ = govor_platform::set_clipboard_text(&snap.last_dictation);
        }
        if !snap.last_dictation.is_empty() && ui.button(i18n.t("action-paste-last")).clicked() {
            handle.send(UiCommand::PasteLast);
        }
    });

    if !snap.live_preview_text.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new(i18n.t("label-live-preview")).small().weak());
            ui.label(&snap.live_preview_text);
        });
    }

    if !snap.last_dictation.is_empty() {
        ui.group(|ui| {
            ui.label(RichText::new(i18n.t("label-last-dictation")).strong());
            ui.label(&snap.last_dictation);
        });
    }
}
