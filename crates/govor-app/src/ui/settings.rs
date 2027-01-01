use egui::{Color32, ProgressBar, RichText, TextEdit, Ui};
use govor_asr::ModelStatus;
use govor_core::config::{CleanupLevel, RetentionPolicy, ShortcutBinding, ThemeMode};
use govor_core::models_manifest::{group_languages, language_display_name, variant_label};

use crate::i18n::I18n;
use crate::orchestrator::Orchestrator;

#[derive(Default)]
pub struct SettingsUiState {
    pub confirm_delete_all: bool,
    pub selected_variants: std::collections::HashMap<String, String>,
    pub lang_filter: String,
    pub cached_mics: Vec<govor_audio::AudioDevice>,
    pub mics_loaded: bool,
    pub new_transform_name: String,
    pub new_transform_instruction: String,
}

pub fn render(ui: &mut Ui, orch: &mut Orchestrator, st: &mut SettingsUiState, i18n: &I18n) {
    if !st.mics_loaded {
        st.cached_mics = govor_audio::list_input_devices().unwrap_or_default();
        st.mics_loaded = true;
    }

    // 1. Microphone + live level test
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-microphone")).strong());
        ui.horizontal(|ui| {
            let current = orch
                .config
                .microphone_id
                .clone()
                .unwrap_or_else(|| "System default".to_string());
            egui::ComboBox::from_id_salt("mic_picker")
                .selected_text(current)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(&mut orch.config.microphone_id, None, "System default")
                        .clicked()
                    {
                        orch.save_config();
                    }
                    for d in &st.cached_mics {
                        let label = if d.is_default {
                            format!("{} (default)", d.name)
                        } else {
                            d.name.clone()
                        };
                        if ui
                            .selectable_value(
                                &mut orch.config.microphone_id,
                                Some(d.id.clone()),
                                label,
                            )
                            .clicked()
                        {
                            orch.save_config();
                        }
                    }
                });
            if ui.button(i18n.t("action-refresh")).clicked() {
                st.cached_mics = govor_audio::list_input_devices().unwrap_or_default();
            }
            if orch.is_testing_mic() {
                if ui.button(i18n.t("settings-stop-test")).clicked() {
                    orch.stop_mic_test();
                }
            } else if ui.button(i18n.t("settings-test-mic")).clicked() {
                orch.start_mic_test();
            }
        });
        if orch.is_testing_mic() {
            ui.add(
                ProgressBar::new((orch.mic_test_level * 8.0).clamp(0.0, 1.0)).text("Input level"),
            );
        }
    });

    // 2. Shortcuts + conflict detection
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-shortcuts")).strong());
        #[cfg(target_os = "linux")]
        if govor_platform::linux::is_wayland() {
            ui.colored_label(
                Color32::from_rgb(245, 158, 11),
                i18n.t("settings-wayland-mouse-note"),
            );
        }
        shortcut_row(ui, "Push-to-talk", &mut orch.config.push_to_talk);
        if ui
            .checkbox(
                &mut orch.config.double_tap_hands_free,
                "Double-tap push-to-talk for Hands-free",
            )
            .changed()
        {
            orch.save_config();
        }
        shortcut_row(ui, "Command Mode", &mut orch.config.command_mode);
        shortcut_row(ui, "Paste last dictation", &mut orch.config.paste_last);

        let conflicts = orch.config.shortcut_conflicts();
        for (a, b) in conflicts {
            ui.colored_label(
                Color32::from_rgb(235, 92, 92),
                format!("Shortcut conflict: {a} and {b} use the same binding."),
            );
        }
        if ui.button(i18n.t("action-save")).clicked() {
            orch.save_config();
        }
    });

    // 3. Full Model Manager (`resolve()` grouped by base language)
    ui.group(|ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(i18n.t("settings-languages")).strong());
            if ui.button(i18n.t("action-refresh")).clicked() {
                orch.refresh_manifest_async(true);
            }
            if ui
                .checkbox(
                    &mut orch.config.auto_detect_language,
                    i18n.t("settings-auto-detect"),
                )
                .changed()
            {
                orch.save_config();
                if orch.config.auto_detect_language {
                    orch.download_lid_model();
                }
            }
        });

        ui.add(
            TextEdit::singleline(&mut st.lang_filter)
                .hint_text("Filter languages…")
                .desired_width(220.0),
        );

        let groups = group_languages(
            &orch.manifest,
            govor_asr::lib_version(),
            &orch.config.selected_languages,
        );
        if groups.is_empty() {
            ui.label(RichText::new("No compatible speech models available in manifest.").weak());
        } else {
            let filter = st.lang_filter.trim().to_ascii_lowercase();
            egui::ScrollArea::vertical()
                .max_height(260.0)
                .show(ui, |ui| {
                    for g in groups {
                        let name = language_display_name(&g.base, i18n.lang());
                        if !filter.is_empty()
                            && !name.to_ascii_lowercase().contains(&filter)
                            && !g.base.to_ascii_lowercase().contains(&filter)
                        {
                            continue;
                        }
                        let active_code = st
                            .selected_variants
                            .get(&g.base)
                            .cloned()
                            .unwrap_or_else(|| g.variants[0].code.clone());
                        let variant_obj = g
                            .variants
                            .iter()
                            .find(|v| v.code == active_code)
                            .unwrap_or(&g.variants[0]);
                        let mut is_selected = orch
                            .config
                            .selected_languages
                            .iter()
                            .any(|c| c.eq_ignore_ascii_case(&variant_obj.code));

                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut is_selected, "").changed() {
                                if is_selected {
                                    orch.config
                                        .selected_languages
                                        .push(variant_obj.code.clone());
                                } else if orch.config.selected_languages.len() > 1 {
                                    orch.config
                                        .selected_languages
                                        .retain(|c| !c.eq_ignore_ascii_case(&variant_obj.code));
                                }
                                orch.save_config();
                            }
                            ui.label(RichText::new(&name).strong());
                            if g.variants.len() > 1 {
                                let vl = variant_label(&variant_obj.code);
                                egui::ComboBox::from_id_salt(format!("var_{}", g.base))
                                    .selected_text(if vl.is_empty() {
                                        variant_obj.code.clone()
                                    } else {
                                        vl
                                    })
                                    .show_ui(ui, |ui| {
                                        for v in &g.variants {
                                            let lbl = variant_label(&v.code);
                                            let display = if lbl.is_empty() {
                                                v.code.clone()
                                            } else {
                                                format!("{} ({lbl})", v.code)
                                            };
                                            if ui
                                                .selectable_label(v.code == active_code, display)
                                                .clicked()
                                            {
                                                st.selected_variants
                                                    .insert(g.base.clone(), v.code.clone());
                                            }
                                        }
                                    });
                            }
                            if variant_obj.shared_languages.len() > 1 {
                                ui.label(
                                    RichText::new(format!(
                                        "[{}]",
                                        variant_obj.shared_languages.join(", ")
                                    ))
                                    .small()
                                    .weak(),
                                );
                            }
                            let resolved = orch.model_manager.resolve_entries(&orch.manifest);
                            let status = resolved
                                .get(&govor_core::models_manifest::normalize_lang_code(
                                    &variant_obj.code,
                                ))
                                .map(|m| orch.model_manager.status_for(m))
                                .unwrap_or(ModelStatus::Missing);
                            match status {
                                ModelStatus::Ready(_) => {
                                    ui.colored_label(
                                        Color32::from_rgb(45, 190, 152),
                                        i18n.t("label-model-ready"),
                                    );
                                }
                                ModelStatus::UpdateAvailable { .. } => {
                                    if ui.button(i18n.t("label-model-update")).clicked() {
                                        orch.download_language(variant_obj.code.clone());
                                    }
                                }
                                ModelStatus::Missing => {
                                    if orch.downloading_lang.is_none()
                                        && ui.button(i18n.t("action-download")).clicked()
                                    {
                                        orch.download_language(variant_obj.code.clone());
                                    }
                                }
                            }
                        });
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
    });

    // 4. Cleanup & Preview
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-cleanup")).strong());
        ui.horizontal(|ui| {
            for (lvl, name) in [
                (CleanupLevel::None, "None"),
                (CleanupLevel::Light, "Light"),
                (CleanupLevel::Medium, "Medium (AI)"),
                (CleanupLevel::High, "High (AI)"),
            ] {
                if ui
                    .selectable_value(&mut orch.config.cleanup_level, lvl, name)
                    .changed()
                {
                    orch.save_config();
                }
            }
        });
        if ui
            .checkbox(
                &mut orch.config.allow_press_enter_command,
                i18n.t("settings-press-enter"),
            )
            .changed()
        {
            orch.save_config();
        }
        if ui
            .checkbox(
                &mut orch.config.live_preview_enabled,
                i18n.t("settings-live-preview"),
            )
            .changed()
        {
            orch.save_config();
        }
        if orch.config.live_preview_enabled
            && ui
                .checkbox(
                    &mut orch.config.live_preview_low_cpu,
                    i18n.t("settings-live-preview-low-cpu"),
                )
                .changed()
        {
            orch.save_config();
        }
    });

    // 5. Sounds, Bar, Theme, Language, Autostart, Updates
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-sounds")).strong());
        if ui
            .checkbox(&mut orch.config.play_sounds, i18n.t("settings-play-sounds"))
            .changed()
        {
            orch.save_config();
        }
        if ui
            .checkbox(
                &mut orch.config.show_idle_bar,
                i18n.t("settings-show-idle-bar"),
            )
            .changed()
        {
            orch.save_config();
        }
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-idle-unload"));
            if ui
                .add(egui::DragValue::new(&mut orch.config.idle_unload_minutes).range(0..=120))
                .changed()
            {
                orch.save_config();
            }
        });
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-ui-language"));
            if ui
                .selectable_value(&mut orch.config.ui_language, "en".to_string(), "English")
                .changed()
            {
                orch.save_config();
            }
            if ui
                .selectable_value(&mut orch.config.ui_language, "hr".to_string(), "Hrvatski")
                .changed()
            {
                orch.save_config();
            }
        });
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-theme"));
            for (t, name) in [
                (ThemeMode::System, "System"),
                (ThemeMode::Light, "Light"),
                (ThemeMode::Dark, "Dark"),
            ] {
                if ui
                    .selectable_value(&mut orch.config.theme, t, name)
                    .changed()
                {
                    orch.save_config();
                }
            }
        });
        if ui
            .checkbox(&mut orch.config.autostart, i18n.t("settings-autostart"))
            .changed()
        {
            let _ = govor_platform::set_autostart(orch.config.autostart);
            orch.save_config();
        }
        ui.horizontal(|ui| {
            if ui
                .checkbox(
                    &mut orch.config.check_updates,
                    i18n.t("settings-check-updates"),
                )
                .changed()
            {
                orch.save_config();
            }
            if orch.config.check_updates && ui.button("Check now").clicked() {
                orch.check_updates_now();
            }
            if !orch.update_status.is_empty() {
                ui.label(RichText::new(&orch.update_status).small().weak());
            }
        });
    });

    // 6. Local AI, App Styles & Transforms
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-ai")).strong());
        if ui
            .checkbox(&mut orch.config.ai_enabled, i18n.t("settings-ai-enable"))
            .changed()
        {
            orch.save_config();
        }
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-ai-endpoint"));
            if ui
                .add(TextEdit::singleline(&mut orch.config.ai_endpoint).desired_width(260.0))
                .changed()
            {
                orch.save_config();
            }
            if ui.button("Check Ollama / Refresh").clicked() {
                orch.refresh_ai_models();
            }
        });
        if !govor_ai::is_loopback_endpoint(&orch.config.ai_endpoint) {
            ui.colored_label(
                Color32::from_rgb(245, 158, 11),
                "Non-localhost endpoint detected.",
            );
        }
        if ui
            .checkbox(
                &mut orch.config.allow_remote_ai,
                i18n.t("settings-ai-remote"),
            )
            .changed()
        {
            orch.save_config();
        }
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-ai-model"));
            if orch.ai_models.is_empty() {
                if ui
                    .add(
                        TextEdit::singleline(&mut orch.config.ai_model)
                            .hint_text("e.g. gemma3:4b")
                            .desired_width(180.0),
                    )
                    .changed()
                {
                    orch.save_config();
                }
            } else {
                egui::ComboBox::from_id_salt("ai_model_combo")
                    .selected_text(if orch.config.ai_model.is_empty() {
                        "Select model".to_string()
                    } else {
                        orch.config.ai_model.clone()
                    })
                    .show_ui(ui, |ui| {
                        for m in &orch.ai_models {
                            if ui
                                .selectable_value(&mut orch.config.ai_model, m.clone(), m)
                                .clicked()
                            {
                                orch.save_config();
                            }
                        }
                    });
            }
        });
        ui.label(RichText::new(&orch.ai_status).small().weak());

        ui.separator();
        ui.label(RichText::new("App Styles").strong());
        #[cfg(target_os = "linux")]
        if govor_platform::linux::is_wayland()
            && govor_platform::linux::desktop_name()
                .to_ascii_lowercase()
                .contains("gnome")
        {
            ui.colored_label(
                Color32::from_rgb(245, 158, 11),
                i18n.t("settings-gnome-style-note"),
            );
        }
        let mut style_changed = false;
        for rule in &mut orch.config.style_rules {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&rule.group_name).strong());
                for (st_val, lbl) in [
                    (govor_core::config::AppStyle::Plain, "Plain"),
                    (govor_core::config::AppStyle::Formal, "Formal"),
                    (govor_core::config::AppStyle::Casual, "Casual"),
                    (govor_core::config::AppStyle::VeryCasual, "Very casual"),
                ] {
                    if ui.selectable_value(&mut rule.style, st_val, lbl).changed() {
                        style_changed = true;
                    }
                }
            });
        }
        if style_changed {
            orch.save_config();
        }

        ui.separator();
        ui.label(RichText::new("Transforms").strong());
        for t in orch.store.list_transforms().unwrap_or_default() {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&t.name).strong());
                if ui.button("Run on selection").clicked() {
                    orch.run_transform_on_selection(t.instruction.clone());
                }
                if !t.built_in && ui.button(i18n.t("action-delete")).clicked() {
                    let _ = orch.store.delete_transform(&t.id);
                }
            });
        }
        ui.horizontal(|ui| {
            ui.add(
                TextEdit::singleline(&mut st.new_transform_name)
                    .hint_text("Name")
                    .desired_width(130.0),
            );
            ui.add(
                TextEdit::singleline(&mut st.new_transform_instruction)
                    .hint_text("Instruction for selected text…")
                    .desired_width(240.0),
            );
            if ui.button(i18n.t("action-save")).clicked()
                && !st.new_transform_name.trim().is_empty()
                && !st.new_transform_instruction.trim().is_empty()
            {
                let _ = orch.store.upsert_transform(&govor_store::TransformEntry {
                    id: uuid::Uuid::new_v4().to_string(),
                    name: st.new_transform_name.trim().to_string(),
                    instruction: st.new_transform_instruction.trim().to_string(),
                    shortcut: None,
                    built_in: false,
                });
                st.new_transform_name.clear();
                st.new_transform_instruction.clear();
            }
        });
    });

    // 7. Privacy & Delete All Data
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("settings-privacy")).strong());
        ui.horizontal(|ui| {
            ui.label(i18n.t("settings-retention"));
            for (pol, name) in [
                (RetentionPolicy::Never, "Never"),
                (RetentionPolicy::Hours24, "24 hours"),
                (RetentionPolicy::Days30, "30 days"),
                (RetentionPolicy::Forever, "Forever"),
            ] {
                if ui
                    .selectable_value(&mut orch.config.retention, pol, name)
                    .changed()
                {
                    let _ = orch.store.apply_retention(pol);
                    orch.save_config();
                }
            }
        });
        if ui
            .checkbox(
                &mut orch.config.keep_audio_on_success,
                i18n.t("settings-keep-audio"),
            )
            .changed()
        {
            orch.save_config();
        }
        ui.add_space(6.0);
        if st.confirm_delete_all {
            ui.horizontal(|ui| {
                if ui
                    .button(
                        RichText::new(i18n.t("settings-delete-confirm"))
                            .color(Color32::from_rgb(235, 92, 92)),
                    )
                    .clicked()
                {
                    let _ = orch.store.delete_all_data();
                    orch.last_dictation.clear();
                    st.confirm_delete_all = false;
                    orch.status_banner = "All user data deleted".to_string();
                }
                if ui.button(i18n.t("action-cancel")).clicked() {
                    st.confirm_delete_all = false;
                }
            });
        } else if ui.button(i18n.t("settings-delete-all")).clicked() {
            st.confirm_delete_all = true;
        }
    });
}

fn shortcut_row(ui: &mut Ui, label: &str, b: &mut ShortcutBinding) {
    ui.horizontal(|ui| {
        ui.label(format!("{label}:"));
        ui.checkbox(&mut b.ctrl, "Ctrl");
        ui.checkbox(&mut b.alt, "Alt");
        ui.checkbox(&mut b.shift, "Shift");
        ui.checkbox(&mut b.meta, "Super/Win");
        ui.add(
            TextEdit::singleline(&mut b.key)
                .hint_text("Key / Mouse4")
                .desired_width(110.0),
        );
        ui.label(RichText::new(format!("({})", b.display())).small().weak());
    });
}
