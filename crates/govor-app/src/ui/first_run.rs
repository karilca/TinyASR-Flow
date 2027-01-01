use egui::{ProgressBar, RichText, TextEdit, Ui};
use govor_core::config::AppConfig;
use govor_core::state::InputEvent;

use crate::i18n::I18n;
use crate::orchestrator::{OrchestratorHandle, UiCommand, UiSnapshot};

#[derive(Default)]
pub struct FirstRunState {
    pub step: u8,
    pub test_box: String,
    pub mics: Vec<govor_audio::AudioDevice>,
    pub loaded: bool,
}

pub fn render(
    ui: &mut Ui,
    snap: &UiSnapshot,
    config: &mut AppConfig,
    config_dirty: &mut bool,
    handle: &OrchestratorHandle,
    st: &mut FirstRunState,
    i18n: &I18n,
) -> bool {
    if !st.loaded {
        st.mics = govor_audio::list_input_devices().unwrap_or_default();
        st.loaded = true;
    }

    ui.heading(i18n.t("first-run-title"));
    ui.add_space(10.0);

    let mut finished = false;
    match st.step {
        0 => {
            ui.label(RichText::new(i18n.t("first-run-step1")).strong().size(16.0));
            ui.add_space(6.0);
            for d in &st.mics {
                let selected = config.microphone_id.as_deref() == Some(d.id.as_str())
                    || (config.microphone_id.is_none() && d.is_default);
                if ui.selectable_label(selected, &d.name).clicked() {
                    config.microphone_id = Some(d.id.clone());
                    *config_dirty = true;
                }
            }
            ui.add_space(8.0);
            if snap.is_testing_mic {
                if ui.button(i18n.t("settings-stop-test")).clicked() {
                    handle.send(UiCommand::StopMicTest);
                }
                ui.add(
                    ProgressBar::new((snap.mic_test_level * 8.0).clamp(0.0, 1.0))
                        .text(i18n.t("label-live-level")),
                );
            } else if ui.button(i18n.t("settings-test-mic")).clicked() {
                handle.send(UiCommand::StartMicTest);
            }
        }
        1 => {
            ui.label(RichText::new(i18n.t("first-run-step2")).strong().size(16.0));
            ui.add_space(6.0);
            for code in ["hr", "en"] {
                let mut enabled = config
                    .selected_languages
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(code));
                let ready = snap.is_language_ready(code);
                ui.horizontal(|ui| {
                    if ui
                        .checkbox(
                            &mut enabled,
                            format!(
                                "{} ({})",
                                govor_core::models_manifest::language_display_name(
                                    code,
                                    i18n.lang()
                                ),
                                code.to_ascii_uppercase()
                            ),
                        )
                        .changed()
                    {
                        if enabled {
                            config.selected_languages.push(code.to_string());
                        } else if config.selected_languages.len() > 1 {
                            config
                                .selected_languages
                                .retain(|c| !c.eq_ignore_ascii_case(code));
                        }
                        *config_dirty = true;
                    }
                    if ready {
                        ui.label(i18n.t("label-model-ready"));
                    } else if snap.downloading_lang.is_none()
                        && ui.button(i18n.t("action-download")).clicked()
                    {
                        handle.send(UiCommand::DownloadLanguage(code.to_string()));
                    }
                });
            }
            if let Some(ref p) = snap.download_progress {
                let frac = p
                    .total_bytes
                    .filter(|t| *t > 0)
                    .map(|t| p.downloaded_bytes as f32 / t as f32)
                    .unwrap_or(0.0);
                ui.add(ProgressBar::new(frac).text(format!("{} ({})", p.filename, p.phase)));
            }
        }
        _ => {
            ui.label(RichText::new(i18n.t("first-run-step3")).strong().size(16.0));
            ui.label(i18n.t("first-run-test-hint"));
            ui.horizontal(|ui| {
                let lbl = if snap.state_is_active {
                    i18n.t("action-stop")
                } else {
                    i18n.t("action-start")
                };
                if ui.button(lbl).clicked() {
                    handle.trigger_input(InputEvent::ToggleHandsFree);
                }
            });
            if !snap.last_dictation.is_empty() && st.test_box.is_empty() {
                st.test_box = snap.last_dictation.clone();
            }
            ui.add(
                TextEdit::multiline(&mut st.test_box)
                    .hint_text(i18n.t("label-test-box-hint"))
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
        }
    }

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if st.step > 0 && ui.button(i18n.t("action-back")).clicked() {
            handle.send(UiCommand::StopMicTest);
            st.step -= 1;
        }
        if st.step < 2 && ui.button(i18n.t("action-next")).clicked() {
            handle.send(UiCommand::StopMicTest);
            st.step += 1;
        }
        if st.step == 2 && ui.button(i18n.t("action-finish")).clicked() {
            handle.send(UiCommand::StopMicTest);
            config.first_run_completed = true;
            *config_dirty = true;
            finished = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(i18n.t("first-run-skip")).clicked() {
                handle.send(UiCommand::StopMicTest);
                config.first_run_completed = true;
                *config_dirty = true;
                finished = true;
            }
        });
    });

    finished
}
