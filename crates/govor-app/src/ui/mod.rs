pub mod dictate;
pub mod dictionary;
pub mod first_run;
pub mod format;
pub mod history;
pub mod insights;
pub mod scratchpad;
pub mod settings;
pub mod shortcuts;
pub mod snippets;
pub mod theme;
pub mod widgets;

use std::sync::{Arc, Mutex, MutexGuard};

use egui::{CentralPanel, CornerRadius, Frame, Margin, Panel, Rect, Sense, Stroke, Ui, pos2, vec2};
use govor_core::APP_NAME;
use govor_core::config::AppConfig;
use govor_core::window::{WindowAction, WindowEvent, WindowPolicy};
use govor_store::Store;

use crate::i18n::I18n;
use crate::orchestrator::{OrchestratorHandle, UiCommand, UiPhase, UiSnapshot, WindowCommand};
use crate::ui::widgets::{self as w, Btn, Tone, ph};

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

/// Everything a page reads or changes while it is drawn.
pub struct Cx<'a> {
    pub snap: &'a UiSnapshot,
    pub config: &'a mut AppConfig,
    /// Set by a page after it changes `config`; the change is saved right after the frame.
    pub dirty: bool,
    pub handle: &'a OrchestratorHandle,
    pub i18n: &'a I18n,
    pub store: &'a Arc<Mutex<Store>>,
    pub tab: &'a mut ActiveTab,
    /// Set after all data is erased so no page keeps showing or re-saving an old copy.
    pub wiped: bool,
}

impl Cx<'_> {
    pub fn t(&self, key: &str) -> String {
        self.i18n.t(key)
    }

    pub fn db(&self) -> MutexGuard<'_, Store> {
        self.store.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn send(&self, cmd: UiCommand) {
        self.handle.send(cmd);
    }

    pub fn copy(&self, text: &str) {
        if let Err(e) = govor_platform::set_clipboard_text(text) {
            tracing::warn!(%e, "could not copy to the clipboard");
        }
    }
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
    applied_language: String,
    applied_theme: govor_core::config::ThemeMode,
    dictate_state: dictate::DictateUiState,
    history_state: history::HistoryUiState,
    dict_state: dictionary::DictionaryUiState,
    snippet_state: snippets::SnippetsUiState,
    scratchpad_state: scratchpad::ScratchpadUiState,
    insights_state: insights::InsightsUiState,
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
        theme::apply_theme(&cc.egui_ctx, applied_theme);
        let applied_language = snap.config.ui_language.clone();
        let i18n = I18n::from_system_or_config(&applied_language);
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
            applied_language,
            applied_theme,
            dictate_state: dictate::DictateUiState::default(),
            history_state: history::HistoryUiState::default(),
            dict_state: dictionary::DictionaryUiState::default(),
            snippet_state: snippets::SnippetsUiState::default(),
            scratchpad_state: scratchpad::ScratchpadUiState::default(),
            insights_state: insights::InsightsUiState::default(),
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
        if self.applied_language != self.config.ui_language {
            self.applied_language = self.config.ui_language.clone();
            self.i18n = I18n::from_system_or_config(&self.applied_language);
        }
        if self.applied_theme != self.config.theme {
            self.applied_theme = self.config.theme;
            theme::apply_theme(&ctx, self.applied_theme);
        }

        let t = theme::tok(ui);
        let page = Frame::new().fill(t.bg);
        let mut cx = Cx {
            snap: &snap,
            config: &mut self.config,
            dirty: false,
            handle: &self.handle,
            i18n: &self.i18n,
            store: &self.store,
            tab: &mut self.tab,
            wiped: false,
        };
        if !cx.config.first_run_completed {
            CentralPanel::default()
                .frame(page.fill(t.sidebar))
                .show(ui, |ui| {
                    first_run::render(ui, &mut cx, &mut self.first_run_state);
                });
        } else {
            let side = Frame::new().fill(t.sidebar).inner_margin(Margin {
                left: 12,
                right: 12,
                top: 20,
                bottom: 14,
            });
            Panel::left("sidebar")
                .exact_size(204.0)
                .resizable(false)
                .show_separator_line(false)
                .frame(side)
                .show(ui, |ui| sidebar(ui, &mut cx));

            CentralPanel::default().frame(page).show(ui, |ui| {
                ui.painter().vline(
                    ui.max_rect().left() + 0.5,
                    ui.max_rect().y_range(),
                    Stroke::new(1.0, t.line),
                );
                show_notice(ui, &mut cx, &mut self.no_tray_notice);
                match *cx.tab {
                    ActiveTab::Dictate => dictate::render(ui, &mut cx, &mut self.dictate_state),
                    ActiveTab::History => history::render(ui, &mut cx, &mut self.history_state),
                    ActiveTab::Dictionary => {
                        dictionary::render(ui, &mut cx, &mut self.dict_state);
                    }
                    ActiveTab::Snippets => snippets::render(ui, &mut cx, &mut self.snippet_state),
                    ActiveTab::Scratchpad => {
                        scratchpad::render(ui, &mut cx, &mut self.scratchpad_state);
                    }
                    ActiveTab::Insights => insights::render(ui, &mut cx, &mut self.insights_state),
                    ActiveTab::Settings => settings::render(ui, &mut cx, &mut self.settings_state),
                }
            });
        }
        if *cx.tab != ActiveTab::Settings && cx.config.first_run_completed {
            self.settings_state.leave(cx.handle, cx.snap);
        }
        let (dirty, wiped) = (cx.dirty, cx.wiped);
        if wiped {
            self.dictate_state = dictate::DictateUiState::default();
            self.history_state = history::HistoryUiState::default();
            self.dict_state = dictionary::DictionaryUiState::default();
            self.snippet_state = snippets::SnippetsUiState::default();
            self.scratchpad_state = scratchpad::ScratchpadUiState::default();
            self.insights_state = insights::InsightsUiState::default();
            self.settings_state = settings::SettingsUiState::default();
            self.first_run_state = first_run::FirstRunState::default();
            self.tab = ActiveTab::Dictate;
        }
        if dirty {
            self.handle.save_config(self.config.clone());
        }
    }
}

/// The app mark: five rounded sound bars.
fn logo(ui: &mut Ui, size: f32) {
    let c = theme::tok(ui).accent;
    let (rect, _) = ui.allocate_exact_size(vec2(size, size), Sense::hover());
    let k = size / 26.0;
    for (x, y, h) in [
        (1.0, 10.0, 6.0),
        (6.2, 6.0, 14.0),
        (11.4, 2.0, 22.0),
        (16.6, 7.0, 12.0),
        (21.8, 10.0, 6.0),
    ] {
        let bar = Rect::from_min_size(
            pos2(rect.left() + x * k, rect.top() + y * k),
            vec2(3.4 * k, h * k),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(2), c);
    }
}

fn sidebar(ui: &mut Ui, cx: &mut Cx<'_>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    ui.horizontal(|ui| {
        ui.add_space(2.0);
        ui.spacing_mut().item_spacing.x = 10.0;
        logo(ui, 26.0);
        w::section_title(ui, APP_NAME);
    });
    ui.add_space(18.0);
    for group in [
        &[
            (ActiveTab::Dictate, ph::MICROPHONE, "tab-dictate"),
            (
                ActiveTab::History,
                ph::CLOCK_COUNTER_CLOCKWISE,
                "tab-history",
            ),
            (ActiveTab::Scratchpad, ph::NOTEBOOK, "tab-scratchpad"),
        ][..],
        &[
            (ActiveTab::Dictionary, ph::BOOK_OPEN_TEXT, "tab-dictionary"),
            (ActiveTab::Snippets, ph::TEXT_AA, "tab-snippets"),
        ],
        &[(ActiveTab::Insights, ph::CHART_BAR, "tab-insights")],
    ] {
        for (tab, glyph, key) in group {
            if w::nav_item(ui, Some(glyph), &cx.t(key), *cx.tab == *tab) {
                *cx.tab = *tab;
            }
        }
        ui.add_space(14.0);
    }

    ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let lang = if cx.config.auto_detect_language {
            cx.t("status-auto-language")
        } else {
            format::language_switch_name(&cx.config.active_language, cx.i18n)
        };
        let (status, detail) = match cx.snap.phase {
            UiPhase::Recording => (
                cx.t("status-recording"),
                format!("{lang} · {}", dictate::elapsed(cx.snap.elapsed_secs)),
            ),
            _ if !cx.snap.status_banner.is_empty() => (cx.snap.status_banner.clone(), lang),
            UiPhase::Ready => (cx.t("status-ready"), lang),
            UiPhase::Processing => (cx.t("status-writing"), lang),
        };
        let t = theme::tok(ui);
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            w::small(ui, detail);
        });
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            let (dot, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, t.accent);
            w::small_strong(ui, status);
        });
        ui.add_space(12.0);
        let line = ui.cursor();
        ui.painter()
            .hline(line.x_range(), line.bottom(), Stroke::new(1.0, t.line));
        ui.add_space(12.0);
        if w::nav_item(
            ui,
            Some(ph::GEAR_SIX),
            &cx.t("tab-settings"),
            *cx.tab == ActiveTab::Settings,
        ) {
            *cx.tab = ActiveTab::Settings;
        }
    });
}

/// Splits `"First sentence. The rest."` so the first sentence can be emphasised.
fn lead_and_rest(msg: &str) -> (&str, &str) {
    msg.find(". ")
        .map_or((msg, ""), |i| (&msg[..=i], msg[i + 2..].trim()))
}

/// Shows the most important message above the page, never more than one.
fn show_notice(ui: &mut Ui, cx: &mut Cx<'_>, no_tray: &mut bool) {
    let snap = cx.snap;
    let missing = (*cx.tab == ActiveTab::Dictate
        && !snap.is_language_ready(&cx.config.active_language))
    .then(|| cx.config.active_language.clone());
    // A failed start says the same thing; the version with the download button is more useful.
    let error = snap.last_error.as_ref().filter(|err| {
        missing.as_deref().is_none_or(|lang| {
            let name = format::language_in_text(lang, cx.i18n);
            **err != cx.i18n.t_args("error-model-missing", &[("lang", &name)])
        })
    });
    let none = !snap.undo_visible
        && error.is_none()
        && missing.is_none()
        && snap.warning_text.is_none()
        && snap.recovered_count == 0
        && !*no_tray;
    if none {
        return;
    }
    let close = cx.t("action-dismiss");
    w::column(ui, |ui| {
        ui.add_space(20.0);
        if snap.undo_visible {
            let msg = cx.t("notice-cancelled");
            w::notice(
                ui,
                "undo",
                Tone::Accent,
                ph::ARROW_U_UP_LEFT,
                "",
                &msg,
                |ui| {
                    if w::icon_btn(ui, ph::X, close).clicked() {
                        cx.send(UiCommand::ClearUndo);
                    }
                    if Btn::new(cx.t("action-undo")).small().clicked(ui) {
                        cx.send(UiCommand::UndoCancel);
                    }
                },
            );
        } else if let Some(err) = error {
            let (lead, rest) = lead_and_rest(err);
            w::notice(
                ui,
                "error",
                Tone::Danger,
                ph::WARNING_CIRCLE,
                lead,
                rest,
                |ui| {
                    if w::icon_btn(ui, ph::X, close).clicked() {
                        cx.send(UiCommand::DismissNotice);
                    }
                    if *err == cx.t("error-paste")
                        && !snap.last_dictation.is_empty()
                        && Btn::new(cx.t("action-copy"))
                            .icon(ph::COPY)
                            .small()
                            .clicked(ui)
                    {
                        cx.copy(&snap.last_dictation);
                    }
                },
            );
        } else if let Some(lang) = missing {
            let name = format::language_in_text(&lang, cx.i18n);
            let msg = cx.i18n.t_args("error-model-missing", &[("lang", &name)]);
            let (lead, rest) = lead_and_rest(&msg);
            w::notice(
                ui,
                "model",
                Tone::Warning,
                ph::DOWNLOAD_SIMPLE,
                lead,
                rest,
                |ui| {
                    if snap.downloading_lang.is_some() {
                        w::progress(ui, dictate::download_fraction(snap), 150.0);
                    } else if Btn::new(cx.t("action-download")).small().clicked(ui) {
                        cx.send(UiCommand::DownloadLanguage(lang));
                    }
                },
            );
        } else if let Some(warning) = &snap.warning_text {
            let (lead, rest) = lead_and_rest(warning);
            w::notice(
                ui,
                "warning",
                Tone::Warning,
                ph::WARNING,
                lead,
                rest,
                |ui| {
                    if w::icon_btn(ui, ph::X, close).clicked() {
                        cx.send(UiCommand::DismissNotice);
                    }
                },
            );
        } else if snap.recovered_count > 0 {
            let lead = cx
                .i18n
                .t_count("notice-recovered", snap.recovered_count as u64);
            let rest = cx.t("notice-recovered-rest");
            w::notice(
                ui,
                "recovered",
                Tone::Warning,
                ph::CLOCK_COUNTER_CLOCKWISE,
                &lead,
                &rest,
                |ui| {
                    if w::icon_btn(ui, ph::X, close).clicked() {
                        cx.send(UiCommand::ClearRecovered);
                    }
                    if Btn::new(cx.t("action-open-history")).small().clicked(ui) {
                        *cx.tab = ActiveTab::History;
                        cx.send(UiCommand::ClearRecovered);
                    }
                },
            );
        } else {
            let msg = cx.t("notice-no-tray");
            let (lead, rest) = lead_and_rest(&msg);
            w::notice(ui, "tray", Tone::Warning, ph::INFO, lead, rest, |ui| {
                if w::icon_btn(ui, ph::X, close).clicked() {
                    *no_tray = false;
                }
            });
        }
    });
}
