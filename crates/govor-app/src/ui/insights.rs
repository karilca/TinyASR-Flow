use std::sync::{Arc, Mutex};

use egui::{ProgressBar, RichText, Ui};
use govor_store::Store;

use crate::i18n::I18n;
use crate::ui::theme::ThemeTokens;

pub fn render(ui: &mut Ui, store: &Arc<Mutex<Store>>, tok: &ThemeTokens, i18n: &I18n) {
    let stats = store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .compute_insights()
        .unwrap_or_default();

    ui.horizontal_wrapped(|ui| {
        stat_card(
            ui,
            &i18n.t("label-insights-dictations"),
            &stats.total_dictations.to_string(),
            tok,
        );
        stat_card(
            ui,
            &i18n.t("label-insights-words"),
            &stats.total_words.to_string(),
            tok,
        );
        stat_card(
            ui,
            &i18n.t("label-insights-avg-wpm"),
            &format!("{:.0}", stats.avg_wpm),
            tok,
        );
        stat_card(
            ui,
            &i18n.t("label-insights-streak"),
            &format!("{} {}", stats.day_streak, i18n.t("label-days")),
            tok,
        );
        stat_card(
            ui,
            &i18n.t("label-insights-time-saved"),
            &format!(
                "{:.1} {}",
                stats.estimated_minutes_saved,
                i18n.t("label-minutes")
            ),
            tok,
        );
    });

    ui.add_space(12.0);
    ui.group(|ui| {
        ui.label(RichText::new(i18n.t("label-insights-top-apps")).strong());
        if stats.top_apps.is_empty() {
            ui.label(RichText::new(i18n.t("label-insights-empty")).weak());
            return;
        }
        let max_words = stats
            .top_apps
            .iter()
            .map(|(_, c)| *c)
            .max()
            .unwrap_or(1)
            .max(1);
        for (app, words) in stats.top_apps {
            let frac = words as f32 / max_words as f32;
            ui.horizontal(|ui| {
                ui.add_sized([180.0, 20.0], egui::Label::new(app));
                ui.add(ProgressBar::new(frac).text(format!("{words} {}", i18n.t("label-words"))));
            });
        }
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new(i18n.t("label-insights-footer"))
            .small()
            .weak(),
    );
}

fn stat_card(ui: &mut Ui, label: &str, value: &str, tok: &ThemeTokens) {
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.set_min_width(135.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(label).small().color(tok.text_muted));
            ui.label(RichText::new(value).size(24.0).strong().color(tok.accent));
        });
    });
}
