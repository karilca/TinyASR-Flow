//! Settings in eight sections. Every change is saved right away.

use std::collections::HashMap;

use egui::{Align, Frame, Layout, Margin, ScrollArea, Ui, vec2};
use govor_core::config::{AppConfig, AppStyle, CleanupLevel, RetentionPolicy, ThemeMode};
use govor_core::models_manifest::{group_languages, lang_codes_equal, language_display_name};
use govor_store::TransformEntry;

use crate::orchestrator::{OrchestratorHandle, UiCommand, UiModelStatus, UiSnapshot};
use crate::ui::shortcuts::{self, ShortcutsUiState};
use crate::ui::widgets::{self as w, Btn, Field, Rows, Tone, ph};
use crate::ui::{Cx, dictate, format};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Section {
    #[default]
    General,
    Microphone,
    Shortcuts,
    Languages,
    Cleanup,
    Styles,
    Ai,
    Privacy,
}

#[derive(Default)]
pub struct SettingsUiState {
    section: Section,
    mic: MicState,
    shortcuts: ShortcutsUiState,
    language_search: String,
    variants: HashMap<String, String>,
    advanced: bool,
    ai_checked: bool,
    new_transform: Option<(String, String)>,
    confirm_erase: bool,
}

impl SettingsUiState {
    /// Ends the microphone test and shortcut recording when the section is left.
    pub fn leave(&mut self, handle: &OrchestratorHandle, snap: &UiSnapshot) {
        if snap.is_testing_mic && self.mic.started {
            handle.send(UiCommand::StopMicTest);
        }
        self.mic.started = false;
        self.shortcuts.stop(handle);
        self.ai_checked = false;
    }
}

/// Microphone list and test, shared with the first-run guide.
#[derive(Default)]
pub struct MicState {
    devices: Option<Vec<govor_audio::AudioDevice>>,
    pub started: bool,
    heard: bool,
    restart: bool,
}

impl MicState {
    pub fn start(&mut self, cx: &Cx<'_>) {
        self.started = true;
        self.heard = false;
        cx.send(UiCommand::StartMicTest);
    }

    /// Dropdown with every input device; choosing one restarts a running test.
    pub fn picker(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        if std::mem::take(&mut self.restart) {
            self.start(cx);
        }
        let devices = self
            .devices
            .get_or_insert_with(|| govor_audio::list_input_devices().unwrap_or_default());
        let mut options = vec![(None, cx.t("mic-default"))];
        options.extend(devices.iter().map(|d| (Some(d.id.clone()), d.name.clone())));
        if !options.iter().any(|(id, _)| *id == cx.config.microphone_id) {
            options.push((cx.config.microphone_id.clone(), cx.t("mic-missing")));
        }
        let name = cx.t("settings-microphone");
        let (changed, opened) = w::select_opened(ui, &options, &mut cx.config.microphone_id, &name);
        if opened {
            self.devices = None;
        }
        if changed {
            cx.dirty = true;
            // The new device reaches the recorder after this frame.
            self.restart = cx.snap.is_testing_mic;
            ui.ctx().request_repaint();
        }
    }

    /// Whether speech has been heard since the test started.
    pub fn heard(&mut self, cx: &Cx<'_>) -> bool {
        self.heard |= cx.snap.is_testing_mic
            && cx
                .snap
                .levels
                .iter()
                .filter(|l| govor_audio::resample::is_likely_speech(**l))
                .count()
                >= 3;
        self.heard
    }
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SettingsUiState) {
    let sections = [
        (Section::General, cx.t("settings-general")),
        (Section::Microphone, cx.t("settings-sound")),
        (Section::Shortcuts, cx.t("settings-shortcuts")),
        (Section::Languages, cx.t("settings-languages")),
        (Section::Cleanup, cx.t("settings-cleanup")),
        (Section::Styles, cx.t("settings-styles")),
        (Section::Ai, cx.t("settings-ai")),
        (Section::Privacy, cx.t("settings-privacy")),
    ];
    let before = st.section;
    let mut picked = st.section;
    let heading = sections
        .iter()
        .find(|(s, _)| *s == before)
        .map(|(_, l)| l.clone())
        .unwrap_or_default();
    let margin = Margin {
        left: 26,
        right: 0,
        top: 28,
        bottom: 0,
    };
    let settings_title = cx.t("tab-settings");
    let mut open_ai = before;
    Frame::new().inner_margin(margin).show(ui, |ui| {
        w::panes(
            ui,
            186.0,
            0.0,
            |ui| {
                ui.set_width(170.0);
                ui.horizontal(|ui| {
                    ui.add_space(2.0);
                    w::title(ui, settings_title);
                });
                ui.add_space(8.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for (section, label) in &sections {
                    if w::nav_item(ui, None, label, *section == before) {
                        picked = *section;
                    }
                }
            },
            |ui| {
                ui.add_space(4.0);
                w::section_title(ui, heading);
                ui.add_space(4.0);
                ScrollArea::vertical()
                    .id_salt(("settings", before as u8))
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        let width = (ui.available_width() - 36.0).min(680.0);
                        ui.set_max_width(width);
                        ui.set_width(width);
                        ui.add_space(4.0);
                        match before {
                            Section::General => general(ui, cx),
                            Section::Microphone => microphone(ui, cx, &mut st.mic),
                            Section::Shortcuts => shortcuts::render(ui, cx, &mut st.shortcuts),
                            Section::Languages => languages(ui, cx, st),
                            Section::Cleanup => cleanup(ui, cx, &mut open_ai),
                            Section::Styles => styles(ui, cx, &mut open_ai),
                            Section::Ai => local_ai(ui, cx, st),
                            Section::Privacy => privacy(ui, cx, st),
                        }
                        ui.add_space(28.0);
                    });
            },
        );
    });
    if open_ai != before {
        picked = open_ai;
    }
    if picked != before && !cx.wiped {
        st.leave(cx.handle, cx.snap);
        st.section = picked;
    }
}

fn group_title(ui: &mut Ui, label: String, first: bool) {
    if !first {
        ui.add_space(12.0);
    }
    w::subheading(ui, label);
}

fn general(ui: &mut Ui, cx: &mut Cx<'_>) {
    group_title(ui, cx.t("general-look"), true);
    Rows::card(ui, "look", |ui, rows| {
        let name = cx.t("general-ui-language");
        rows.row(ui, &name, "", |ui| {
            // Each language is listed in its own words so it can always be found again.
            let options = [
                ("hr".to_owned(), language_display_name("hr", "hr")),
                ("en".to_owned(), language_display_name("en", "en")),
            ];
            let mut lang = cx.i18n.lang().to_owned();
            if w::select(ui, &options, &mut lang, &name) {
                cx.config.ui_language = lang;
                cx.dirty = true;
            }
        });
        rows.row(
            ui,
            &cx.t("general-theme"),
            &cx.t("general-theme-note"),
            |ui| {
                let options = [
                    (ThemeMode::System, cx.t("theme-system")),
                    (ThemeMode::Light, cx.t("theme-light")),
                    (ThemeMode::Dark, cx.t("theme-dark")),
                ];
                cx.dirty |= w::segmented(ui, &options, &mut cx.config.theme);
            },
        );
        let (name, note) = (cx.t("general-idle-bar"), cx.t("general-idle-bar-note"));
        cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.show_idle_bar);
    });

    group_title(ui, cx.t("general-startup"), false);
    Rows::card(ui, "startup", |ui, rows| {
        let (name, note) = (cx.t("general-autostart"), cx.t("general-autostart-note"));
        if rows.toggle(ui, &name, &note, &mut cx.config.autostart) {
            match govor_platform::set_autostart(cx.config.autostart) {
                Ok(()) => cx.dirty = true,
                Err(e) => {
                    tracing::warn!(%e, "could not change autostart");
                    cx.config.autostart = !cx.config.autostart;
                }
            }
        }
        let name = cx.t("general-updates");
        let note = if cx.snap.update_status.is_empty() {
            let version = [("version", env!("CARGO_PKG_VERSION"))];
            cx.i18n.t_args("general-version", &version)
        } else {
            cx.snap.update_status.clone()
        };
        rows.row(ui, &name, &note, |ui| {
            cx.dirty |= w::toggle(ui, &mut cx.config.check_updates, &name);
            if !cx.config.check_updates {
                return;
            }
            if let Some(url) = &cx.snap.update_url {
                if Btn::new(cx.t("action-open-release")).small().clicked(ui) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            } else if Btn::new(cx.t("action-check-now")).small().clicked(ui) {
                cx.send(UiCommand::CheckUpdates);
            }
        });
    });

    group_title(ui, cx.t("general-memory"), false);
    Rows::card(ui, "memory", |ui, rows| {
        let name = cx.t("general-unload");
        rows.row(ui, &name, &cx.t("general-unload-note"), |ui| {
            let mut minutes = vec![2, 5, 10, 30, 60];
            let current = cx.config.idle_unload_minutes;
            if current != 0 && !minutes.contains(&current) {
                minutes.push(current);
                minutes.sort_unstable();
            }
            let mut options: Vec<(u32, String)> = minutes
                .into_iter()
                .map(|m| {
                    let n = m.to_string();
                    (m, cx.i18n.t_args("general-unload-after", &[("n", &n)]))
                })
                .collect();
            options.push((0, cx.t("general-unload-never")));
            cx.dirty |= w::select(ui, &options, &mut cx.config.idle_unload_minutes, &name);
        });
    });
}

fn microphone(ui: &mut Ui, cx: &mut Cx<'_>, mic: &mut MicState) {
    Rows::card(ui, "mic", |ui, rows| {
        let name = cx.t("settings-microphone");
        rows.row(ui, &name, &cx.t("mic-note"), |ui| mic.picker(ui, cx));
        let testing = cx.snap.is_testing_mic;
        let note = if testing {
            cx.t("mic-test-note")
        } else {
            cx.t("mic-test-idle")
        };
        rows.row(ui, &cx.t("mic-test"), &note, |ui| {
            if testing {
                if Btn::new(cx.t("action-stop"))
                    .icon(ph::STOP)
                    .small()
                    .clicked(ui)
                {
                    cx.send(UiCommand::StopMicTest);
                }
            } else if Btn::new(cx.t("action-test"))
                .icon(ph::MICROPHONE)
                .small()
                .clicked(ui)
            {
                mic.start(cx);
            }
        });
        Frame::new()
            .inner_margin(Margin {
                left: 16,
                right: 16,
                top: 4,
                bottom: 16,
            })
            .show(ui, |ui| {
                w::waveform(ui, if testing { &cx.snap.levels } else { &[] }, 56.0);
                if testing && mic.heard(cx) {
                    ui.add_space(14.0);
                    w::confirmed(ui, cx.t("mic-heard"));
                }
            });
    });
    group_title(ui, cx.t("sound-title"), false);
    Rows::card(ui, "sound", |ui, rows| {
        let (name, note) = (cx.t("sound-chime"), cx.t("sound-chime-note"));
        cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.play_sounds);
    });
}

/// Removes a language and keeps a valid active one. The last language always stays.
fn remove_language(config: &mut AppConfig, code: &str) {
    if config.selected_languages.len() < 2 {
        return;
    }
    config
        .selected_languages
        .retain(|c| !lang_codes_equal(c, code));
    if lang_codes_equal(&config.active_language, code)
        && let Some(first) = config.selected_languages.first()
    {
        config.active_language = first.clone();
    }
}

/// Selected languages with model state; also used by the first-run guide.
pub fn language_row(ui: &mut Ui, cx: &mut Cx<'_>, rows: &mut Rows, code: &str, guide: bool) {
    let name = format::language_name(code, cx.i18n);
    let selected = cx
        .config
        .selected_languages
        .iter()
        .any(|c| lang_codes_equal(c, code));
    let status = cx.snap.model_status(code);
    let downloading = cx
        .snap
        .downloading_lang
        .as_deref()
        .is_some_and(|l| lang_codes_equal(l, code));
    let fraction = dictate::download_fraction(cx.snap);
    let last = selected && cx.config.selected_languages.len() == 1;
    let mut flip = false;
    let (mut activate, mut remove) = (false, false);
    rows.lead(
        ui,
        |ui| {
            ui.add_enabled_ui(!last, |ui| flip = w::checkbox(ui, selected, &name));
        },
        |ui| {
            if !guide && cx.config.selected_languages.len() > 1 {
                let more = w::icon_btn(ui, ph::DOTS_THREE, cx.t("action-more"));
                w::menu(&more, |ui| {
                    let label = cx.t("language-use-now");
                    activate = w::menu_item(ui, ph::MICROPHONE, &label, false);
                    let label = cx.t("language-remove");
                    remove = w::menu_item(ui, ph::TRASH, &label, true);
                });
            }
            if downloading {
                w::progress(ui, fraction, if guide { 90.0 } else { 150.0 });
            } else if status == UiModelStatus::Ready {
                w::badge(ui, &cx.t("status-ready"), Tone::Accent);
            } else if selected {
                let key = if status == UiModelStatus::Missing {
                    "action-download"
                } else {
                    "action-update"
                };
                ui.add_enabled_ui(cx.snap.downloading_lang.is_none(), |ui| {
                    if Btn::new(cx.t(key))
                        .icon(ph::DOWNLOAD_SIMPLE)
                        .small()
                        .clicked(ui)
                    {
                        cx.send(UiCommand::DownloadLanguage(code.to_owned()));
                    }
                });
            }
        },
        |ui| {
            w::strong(ui, &name);
            if downloading {
                let n = format!("{:.0}", fraction * 100.0);
                w::small(ui, cx.i18n.t_args("language-downloading", &[("n", &n)]));
            } else if selected && status == UiModelStatus::Missing {
                w::small(ui, cx.t("language-missing"));
            } else if selected && status == UiModelStatus::UpdateAvailable {
                w::small(ui, cx.t("language-update"));
            } else if !guide && lang_codes_equal(&cx.config.active_language, code) {
                w::small(ui, cx.t("language-active"));
            }
        },
    );
    if flip || remove {
        if selected {
            remove_language(cx.config, code);
        } else {
            cx.config.selected_languages.push(code.to_owned());
        }
        cx.dirty = true;
    }
    if activate {
        cx.config.active_language = code.to_owned();
        cx.dirty = true;
    }
}

fn languages(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SettingsUiState) {
    group_title(ui, cx.t("languages-yours"), true);
    Rows::card(ui, "languages", |ui, rows| {
        for code in cx.config.selected_languages.clone() {
            language_row(ui, cx, rows, &code, false);
        }
    });
    ui.add_space(4.0);
    Rows::card(ui, "detect", |ui, rows| {
        let (name, note) = (cx.t("languages-detect"), cx.t("languages-detect-note"));
        if rows.toggle(ui, &name, &note, &mut cx.config.auto_detect_language) {
            cx.dirty = true;
            if cx.config.auto_detect_language {
                cx.send(UiCommand::DownloadLid);
            }
        }
    });

    ui.add_space(12.0);
    w::bar(ui, 36.0, |ui| {
        w::subheading(ui, cx.t("languages-add"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if w::icon_btn(ui, ph::ARROWS_CLOCKWISE, cx.t("languages-refresh")).clicked() {
                cx.send(UiCommand::RefreshManifest { force: true });
            }
            if !cx.snap.manifest.is_empty() {
                Field::new(&mut st.language_search, cx.t("languages-search"))
                    .icon(ph::MAGNIFYING_GLASS)
                    .width(220.0)
                    .show(ui, "language-search");
            }
        });
    });
    let needle = st.language_search.trim().to_lowercase();
    let selected = cx.config.selected_languages.clone();
    let mut groups: Vec<(String, _)> =
        group_languages(&cx.snap.manifest, govor_asr::lib_version(), &selected)
            .into_iter()
            .filter_map(|mut g| {
                g.variants
                    .retain(|v| !selected.iter().any(|s| lang_codes_equal(s, &v.code)));
                let name = language_display_name(&g.base, cx.i18n.lang());
                let hit = needle.is_empty()
                    || name.to_lowercase().contains(&needle)
                    || g.base.to_lowercase() == needle;
                (!g.variants.is_empty() && hit).then_some((name, g))
            })
            .collect();
    groups.sort_by_key(|(name, _)| format::sort_key(name));
    if groups.is_empty() {
        let key = if cx.snap.manifest.is_empty() {
            "languages-no-list"
        } else {
            "label-nothing-found"
        };
        w::muted(ui, cx.t(key));
        return;
    }
    Rows::card(ui, "add-language", |ui, rows| {
        for (name, g) in &groups {
            let first = &g.variants[0].code;
            let code = st
                .variants
                .get(&g.base)
                .filter(|c| g.variants.iter().any(|v| v.code == **c))
                .unwrap_or(first)
                .clone();
            let model = g
                .variants
                .iter()
                .find(|v| v.code == code)
                .unwrap_or(&g.variants[0]);
            let same_as = selected.iter().find(|s| {
                model
                    .shared_languages
                    .iter()
                    .any(|other| lang_codes_equal(other, s))
            });
            let note = same_as.map_or_else(String::new, |s| {
                let other = format::language_in_text(s, cx.i18n);
                cx.i18n.t_args("languages-same-model", &[("lang", &other)])
            });
            let ready = cx.snap.is_language_ready(&code);
            rows.row(ui, name, &note, |ui| {
                let idle = ready || cx.snap.downloading_lang.is_none();
                ui.add_enabled_ui(idle, |ui| {
                    let add = if ready {
                        Btn::new(cx.t("action-enable"))
                    } else {
                        Btn::new(cx.t("action-download")).icon(ph::DOWNLOAD_SIMPLE)
                    };
                    if add.small().clicked(ui) {
                        cx.config.selected_languages.push(code.clone());
                        cx.dirty = true;
                        if !ready {
                            cx.send(UiCommand::DownloadLanguage(code.clone()));
                        }
                    }
                });
                if g.variants.len() > 1 {
                    let options: Vec<(String, String)> = g
                        .variants
                        .iter()
                        .map(|v| {
                            let label = format::variant_name(&v.code, cx.i18n);
                            let label = if label.is_empty() {
                                cx.t("variant-standard")
                            } else {
                                label
                            };
                            (v.code.clone(), label)
                        })
                        .collect();
                    let mut pick = code.clone();
                    if w::select(ui, &options, &mut pick, name) {
                        st.variants.insert(g.base.clone(), pick);
                    }
                }
            });
        }
    });
}

/// Warning that a choice has no effect until local AI is on.
fn needs_ai(ui: &mut Ui, cx: &Cx<'_>, text: &str, section: &mut Section) {
    ui.add_space(6.0);
    w::notice(ui, "needs-ai", Tone::Warning, ph::INFO, "", text, |ui| {
        if Btn::new(cx.t("action-open-ai")).small().clicked(ui) {
            *section = Section::Ai;
        }
    });
}

fn cleanup(ui: &mut Ui, cx: &mut Cx<'_>, section: &mut Section) {
    group_title(ui, cx.t("cleanup-amount"), true);
    Rows::card(ui, "cleanup", |ui, rows| {
        for (level, name, note, ai) in [
            (
                CleanupLevel::None,
                cx.t("cleanup-none"),
                cx.t("cleanup-none-note"),
                false,
            ),
            (
                CleanupLevel::Light,
                cx.t("cleanup-light"),
                cx.t("cleanup-light-note"),
                false,
            ),
            (
                CleanupLevel::Medium,
                cx.t("cleanup-medium"),
                cx.t("cleanup-medium-note"),
                true,
            ),
            (
                CleanupLevel::High,
                cx.t("cleanup-high"),
                cx.t("cleanup-high-note"),
                true,
            ),
        ] {
            let on = cx.config.cleanup_level == level;
            let mut pick = false;
            rows.lead(
                ui,
                |ui| pick = w::radio(ui, on, &name),
                |_| {},
                |ui| {
                    ui.horizontal(|ui| {
                        w::strong(ui, &name);
                        if ai {
                            w::badge(ui, &cx.t("badge-needs-ai"), Tone::Neutral);
                        }
                    });
                    w::small(ui, note);
                },
            );
            if pick && !on {
                cx.config.cleanup_level = level;
                cx.dirty = true;
            }
        }
    });
    let wants_ai = matches!(
        cx.config.cleanup_level,
        CleanupLevel::Medium | CleanupLevel::High
    );
    if wants_ai && !cx.config.ai_enabled {
        needs_ai(ui, cx, &cx.t("cleanup-ai-off"), section);
    }
    group_title(ui, cx.t("cleanup-live"), false);
    Rows::card(ui, "live", |ui, rows| {
        let (name, note) = (cx.t("settings-live-preview"), cx.t("cleanup-preview-note"));
        cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.live_preview_enabled);
        if cx.config.live_preview_enabled {
            let (name, note) = (cx.t("cleanup-low-cpu"), cx.t("cleanup-low-cpu-note"));
            cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.live_preview_low_cpu);
        }
        let (name, note) = (cx.t("cleanup-enter"), cx.t("cleanup-enter-note"));
        cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.allow_press_enter_command);
    });
}

/// Draws one cell of the style table; the number is the style's column.
type StyleCell<'a> = Box<dyn FnMut(&mut Ui, usize) + 'a>;

/// Translated name and examples of a built-in application group.
fn style_group(cx: &Cx<'_>, rule: &govor_core::config::AppStyleRule) -> (String, String) {
    match rule.group_name.as_str() {
        "Code editors" => (cx.t("group-code"), cx.t("group-code-apps")),
        "Terminals" => (cx.t("group-terminal"), cx.t("group-terminal-apps")),
        "AI chats" => (cx.t("group-ai"), cx.t("group-ai-apps")),
        "Email" => (cx.t("group-email"), cx.t("group-email-apps")),
        "Work chat" => (cx.t("group-work"), cx.t("group-work-apps")),
        "Personal messages" => (cx.t("group-personal"), cx.t("group-personal-apps")),
        other => (other.to_owned(), rule.pattern.replace(',', ", ")),
    }
}

fn styles(ui: &mut Ui, cx: &mut Cx<'_>, section: &mut Section) {
    w::muted(ui, cx.t("styles-intro"));
    ui.add_space(6.0);
    let options = [
        (AppStyle::Plain, cx.t("style-plain")),
        (AppStyle::Formal, cx.t("style-formal")),
        (AppStyle::Casual, cx.t("style-casual")),
        (AppStyle::VeryCasual, cx.t("style-very-casual")),
    ];
    let wide = ui.available_width() >= 540.0;
    const CELL: f32 = 94.0;
    Rows::card(ui, "styles", |ui, rows| {
        let cells = |ui: &mut Ui, mut cell: StyleCell<'_>| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for i in (0..options.len()).rev() {
                ui.allocate_ui_with_layout(
                    vec2(CELL, 24.0),
                    Layout::centered_and_justified(egui::Direction::LeftToRight),
                    |ui| {
                        ui.set_width(CELL);
                        cell(ui, i);
                    },
                );
            }
        };
        if wide {
            rows.header(
                ui,
                |ui| {
                    cells(
                        ui,
                        Box::new(|ui, i| {
                            w::overline(ui, &options[i].1);
                        }),
                    );
                },
                |ui| drop(w::overline(ui, cx.t("styles-apps"))),
            );
        }
        for i in 0..cx.config.style_rules.len() {
            let rule = cx.config.style_rules[i].clone();
            let (name, apps) = style_group(cx, &rule);
            let mut style = rule.style;
            rows.row(ui, &name, &apps, |ui| {
                if wide {
                    cells(
                        ui,
                        Box::new(|ui, k| {
                            let label = format!("{name}: {}", options[k].1);
                            let size = vec2((CELL - 24.0) / 2.0, 0.0);
                            let area = ui.max_rect().shrink2(size);
                            let mut c = w::child(ui, area, Layout::left_to_right(Align::Center), k);
                            if w::radio(&mut c, style == options[k].0, &label) {
                                style = options[k].0;
                            }
                        }),
                    );
                } else {
                    w::select(ui, &options, &mut style, &name);
                }
            });
            if style != rule.style {
                cx.config.style_rules[i].style = style;
                cx.dirty = true;
            }
        }
    });
    if !cx.config.ai_enabled {
        needs_ai(ui, cx, &cx.t("styles-ai-off"), section);
    }
    #[cfg(target_os = "linux")]
    if govor_platform::linux::is_wayland()
        && govor_platform::linux::desktop_name()
            .to_ascii_lowercase()
            .contains("gnome")
    {
        ui.add_space(6.0);
        w::small(ui, cx.t("styles-gnome-note"));
    }
}

fn local_ai(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SettingsUiState) {
    if cx.config.ai_enabled && !st.ai_checked {
        st.ai_checked = true;
        cx.send(UiCommand::RefreshAiModels);
    }
    let local = govor_ai::is_loopback_endpoint(&cx.config.ai_endpoint);
    let server = if cx.config.ai_endpoint.contains(":11434") {
        "Ollama".to_owned()
    } else {
        cx.t("ai-server")
    };
    Rows::card(ui, "ai", |ui, rows| {
        let (name, note) = (cx.t("ai-enable"), cx.t("ai-enable-note"));
        if rows.toggle(ui, &name, &note, &mut cx.config.ai_enabled) {
            cx.dirty = true;
            st.ai_checked = false;
        }
        let status = cx.snap.ai_status.as_str();
        let name = cx.t("ai-model");
        let mut model = cx.config.ai_model.clone();
        rows.row_with(
            ui,
            |ui| {
                if status == "ai-offline" && Btn::new(cx.t("action-check")).small().clicked(ui) {
                    cx.send(UiCommand::RefreshAiModels);
                }
                if cx.snap.ai_models.is_empty() {
                    Field::new(&mut model, "gemma4:e2b")
                        .width(170.0)
                        .show(ui, "ai-model");
                } else {
                    let mut options: Vec<(String, String)> = cx
                        .snap
                        .ai_models
                        .iter()
                        .map(|m| (m.clone(), m.clone()))
                        .collect();
                    if model.is_empty() {
                        options.insert(0, (String::new(), cx.t("ai-pick-model")));
                    } else if !cx.snap.ai_models.contains(&model) {
                        options.insert(0, (model.clone(), model.clone()));
                    }
                    w::select(ui, &options, &mut model, &name);
                }
            },
            |ui| {
                w::strong(ui, &name);
                match status {
                    "ai-not-checked" => drop(w::small(ui, cx.t("ai-not-checked"))),
                    "ai-checking" => drop(w::small(ui, cx.t("ai-checking"))),
                    "ai-connected" => {
                        let count = cx.i18n.t_count("ai-models", cx.snap.ai_models.len() as u64);
                        let args = [("server", server.as_str()), ("models", &count)];
                        w::small_accent(ui, cx.i18n.t_args("ai-connected", &args));
                    }
                    "ai-offline" => {
                        let args = [("server", server.as_str())];
                        w::small(ui, cx.i18n.t_args("ai-offline", &args));
                    }
                    other => drop(w::small(ui, other)),
                }
            },
        );
        if model != cx.config.ai_model {
            cx.config.ai_model = model;
            cx.dirty = true;
        }
        let name = cx.t("ai-advanced");
        let remote = if cx.config.allow_remote_ai {
            cx.t("ai-remote-on")
        } else {
            cx.t("ai-remote-off")
        };
        let args = [("url", cx.config.ai_endpoint.as_str()), ("remote", &remote)];
        let note = cx.i18n.t_args("ai-advanced-note", &args);
        rows.row(ui, &name, &note, |ui| {
            let glyph = if st.advanced {
                ph::CARET_UP
            } else {
                ph::CARET_DOWN
            };
            if w::icon_btn(ui, glyph, &name).clicked() {
                st.advanced = !st.advanced;
            }
        });
        if st.advanced {
            let name = cx.t("ai-address");
            rows.row(ui, &name, &cx.t("ai-address-note"), |ui| {
                if Btn::new(cx.t("action-check")).small().clicked(ui) {
                    cx.send(UiCommand::RefreshAiModels);
                }
                let hint = "http://127.0.0.1:11434/v1";
                let room = (ui.available_width() - 130.0).clamp(140.0, 260.0);
                cx.dirty |= Field::new(&mut cx.config.ai_endpoint, hint)
                    .width(room)
                    .show(ui, "ai-endpoint")
                    .changed();
            });
            let (name, note) = (cx.t("ai-remote"), cx.t("ai-remote-note"));
            cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.allow_remote_ai);
        }
    });
    if !local {
        ui.add_space(6.0);
        let text = if cx.config.allow_remote_ai {
            cx.t("ai-remote-warning")
        } else {
            cx.t("ai-remote-blocked")
        };
        w::notice(ui, "remote", Tone::Warning, ph::WARNING, "", &text, |_| {});
    }
    transforms(ui, cx, st);
}

/// Built-in transforms are stored in English; their shown text follows the interface.
fn transform_text(cx: &Cx<'_>, t: &TransformEntry) -> (String, String) {
    match t.id.as_str() {
        "builtin-polish" => (cx.t("transform-polish"), cx.t("transform-polish-note")),
        "builtin-ai-prompt" => (cx.t("transform-prompt"), cx.t("transform-prompt-note")),
        _ => (t.name.clone(), t.instruction.clone()),
    }
}

fn transforms(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SettingsUiState) {
    ui.add_space(14.0);
    w::bar(ui, 30.0, |ui| {
        w::subheading(ui, cx.t("transforms-title"));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if st.new_transform.is_none()
                && Btn::new(cx.t("action-new"))
                    .icon(ph::PLUS)
                    .small()
                    .clicked(ui)
            {
                st.new_transform = Some(Default::default());
            }
        });
    });
    w::small(ui, cx.t("transforms-note"));
    if let Some((name, instruction)) = st.new_transform.as_mut() {
        let mut done = false;
        w::card(ui, vec2(16.0, 16.0), |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            w::field_label(ui, cx.t("transform-name"), "");
            Field::new(name, "").show(ui, "transform-name");
            ui.add_space(6.0);
            w::field_label(ui, cx.t("transform-instruction"), "");
            Field::new(instruction, cx.t("transform-hint"))
                .multiline(84.0)
                .show(ui, "transform-text");
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let ok = !name.trim().is_empty() && !instruction.trim().is_empty();
                ui.add_enabled_ui(ok, |ui| {
                    if Btn::new(cx.t("action-save")).primary().small().clicked(ui) {
                        let _ = cx.db().upsert_transform(&TransformEntry {
                            id: uuid::Uuid::new_v4().to_string(),
                            name: name.trim().to_string(),
                            instruction: instruction.trim().to_string(),
                            shortcut: None,
                            built_in: false,
                        });
                        done = true;
                    }
                });
                done |= Btn::new(cx.t("action-cancel")).small().clicked(ui);
            });
        });
        if done {
            st.new_transform = None;
        }
    }
    let list = cx.db().list_transforms().unwrap_or_default();
    let ready = cx.config.ai_enabled && !cx.config.ai_model.trim().is_empty();
    Rows::card(ui, "transforms", |ui, rows| {
        for t in &list {
            let (name, note) = transform_text(cx, t);
            rows.row(ui, &name, &note, |ui| {
                if !t.built_in {
                    let more = w::icon_btn(ui, ph::DOTS_THREE, cx.t("action-more"));
                    w::menu(&more, |ui| {
                        if w::menu_item(ui, ph::TRASH, &cx.t("action-delete"), true) {
                            let _ = cx.db().delete_transform(&t.id);
                        }
                    });
                }
                ui.add_enabled_ui(ready, |ui| {
                    if Btn::new(cx.t("action-run"))
                        .icon(ph::PLAY)
                        .small()
                        .clicked(ui)
                    {
                        cx.send(UiCommand::RunTransform(t.instruction.clone()));
                    }
                });
            });
        }
    });
}

fn privacy(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut SettingsUiState) {
    let remote =
        cx.config.allow_remote_ai && !govor_ai::is_loopback_endpoint(&cx.config.ai_endpoint);
    if remote && cx.config.ai_enabled {
        let text = cx.t("ai-remote-warning");
        w::notice(ui, "privacy", Tone::Warning, ph::WARNING, "", &text, |_| {});
    } else {
        let text = cx.t("privacy-note");
        w::notice(
            ui,
            "privacy",
            Tone::Accent,
            ph::LOCK_SIMPLE,
            "",
            &text,
            |_| {},
        );
    }
    ui.add_space(8.0);
    Rows::card(ui, "privacy", |ui, rows| {
        let name = cx.t("privacy-history");
        rows.row(ui, &name, &cx.t("privacy-history-note"), |ui| {
            let options = [
                (RetentionPolicy::Never, cx.t("retention-never")),
                (RetentionPolicy::Hours24, cx.t("retention-day")),
                (RetentionPolicy::Days30, cx.t("retention-month")),
                (RetentionPolicy::Forever, cx.t("retention-forever")),
            ];
            if w::select(ui, &options, &mut cx.config.retention, &name) {
                let _ = cx.db().apply_retention(cx.config.retention);
                cx.dirty = true;
            }
        });
        let (name, note) = (cx.t("privacy-audio"), cx.t("privacy-audio-note"));
        cx.dirty |= rows.toggle(ui, &name, &note, &mut cx.config.keep_audio_on_success);
    });
    group_title(ui, cx.t("privacy-erase-title"), false);
    Rows::card(ui, "erase", |ui, rows| {
        let (name, note) = (cx.t("privacy-erase"), cx.t("privacy-erase-note"));
        rows.row(ui, &name, &note, |ui| {
            if Btn::new(cx.t("action-erase")).danger().small().clicked(ui) {
                st.confirm_erase = true;
            }
        });
    });
    if st.confirm_erase {
        let answer = w::confirm(
            ui.ctx(),
            &cx.t("privacy-erase-confirm"),
            &cx.t("privacy-erase-note"),
            &cx.t("action-erase-now"),
            &cx.t("action-cancel"),
        );
        if let Some(yes) = answer {
            st.confirm_erase = false;
            if yes {
                erase_everything(cx);
            }
        }
    }
}

fn erase_everything(cx: &mut Cx<'_>) {
    if let Err(e) = cx.db().delete_all_data() {
        tracing::warn!(%e, "could not erase all data");
        return;
    }
    if cx.config.autostart {
        let _ = govor_platform::set_autostart(false);
    }
    cx.send(UiCommand::ClearLastDictation);
    cx.send(UiCommand::ClearRecovered);
    *cx.config = AppConfig::default();
    cx.dirty = true;
    cx.wiped = true;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removing_a_language_keeps_a_valid_active_one() {
        let mut c = AppConfig::default();
        remove_language(&mut c, "HR");
        assert_eq!(c.selected_languages, ["en"]);
        assert_eq!(c.active_language, "en");
        remove_language(&mut c, "en");
        assert_eq!(c.selected_languages, ["en"]);
    }
}
