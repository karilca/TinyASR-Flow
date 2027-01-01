use egui::{ProgressBar, RichText, TextEdit, Ui};
use govor_core::state::InputEvent;

use crate::i18n::I18n;
use crate::orchestrator::Orchestrator;

#[derive(Default)]
pub struct FirstRunState {
    pub step: u8,
    pub test_box: String,
    pub mics: Vec<govor_audio::AudioDevice>,
    pub loaded: bool,
}

pub fn render(ui: &mut Ui, orch: &mut Orchestrator, st: &mut FirstRunState, i18n: &I18n) -> bool {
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
                let selected = orch.config.microphone_id.as_deref() == Some(d.id.as_str())
                    || (orch.config.microphone_id.is_none() && d.is_default);
                if ui.selectable_label(selected, &d.name).clicked() {
                    orch.config.microphone_id = Some(d.id.clone());
                    orch.save_config();
                }
            }
            ui.add_space(8.0);
            if orch.is_testing_mic() {
                if ui.button(i18n.t("settings-stop-test")).clicked() {
                    orch.stop_mic_test();
                }
                ui.add(
                    ProgressBar::new((orch.mic_test_level * 8.0).clamp(0.0, 1.0))
                        .text("Live level"),
                );
            } else if ui.button(i18n.t("settings-test-mic")).clicked() {
                orch.start_mic_test();
            }
        }
        1 => {
            ui.label(RichText::new(i18n.t("first-run-step2")).strong().size(16.0));
            ui.add_space(6.0);
            for code in ["hr", "en"] {
                let mut enabled = orch
                    .config
                    .selected_languages
                    .iter()
                    .any(|c| c.eq_ignore_ascii_case(code));
                let ready = orch.is_language_ready(code);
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
                            orch.config.selected_languages.push(code.to_string());
                        } else if orch.config.selected_languages.len() > 1 {
                            orch.config
                                .selected_languages
                                .retain(|c| !c.eq_ignore_ascii_case(code));
                        }
                        orch.save_config();
                    }
                    if ready {
                        ui.label(i18n.t("label-model-ready"));
                    } else if orch.downloading_lang.is_none()
                        && ui.button(i18n.t("action-download")).clicked()
                    {
                        orch.download_language(code.to_string());
                    }
                });
            }
            if let Some(ref p) = orch.download_progress {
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
                let lbl = if orch.state_machine.is_active() {
                    i18n.t("action-stop")
                } else {
                    i18n.t("action-start")
                };
                if ui.button(lbl).clicked() {
                    orch.trigger_input(InputEvent::ToggleHandsFree);
                }
            });
            if !orch.last_dictation.is_empty() && st.test_box.is_empty() {
                st.test_box = orch.last_dictation.clone();
            }
            ui.add(
                TextEdit::multiline(&mut st.test_box)
                    .hint_text("Your test dictation appears here…")
                    .desired_rows(4)
                    .desired_width(f32::INFINITY),
            );
        }
    }

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        if st.step > 0 && ui.button(i18n.t("action-back")).clicked() {
            orch.stop_mic_test();
            st.step -= 1;
        }
        if st.step < 2 && ui.button(i18n.t("action-next")).clicked() {
            orch.stop_mic_test();
            st.step += 1;
        }
        if st.step == 2 && ui.button(i18n.t("action-finish")).clicked() {
            orch.stop_mic_test();
            orch.config.first_run_completed = true;
            orch.save_config();
            finished = true;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button(i18n.t("first-run-skip")).clicked() {
                orch.stop_mic_test();
                orch.config.first_run_completed = true;
                orch.save_config();
                finished = true;
            }
        });
    });

    finished
}
