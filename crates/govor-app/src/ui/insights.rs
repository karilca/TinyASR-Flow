use egui::{ProgressBar, RichText, Ui};

use crate::orchestrator::Orchestrator;
use crate::ui::theme::ThemeTokens;

pub fn render(ui: &mut Ui, orch: &Orchestrator, tok: &ThemeTokens) {
    let stats = orch.store.compute_insights().unwrap_or_default();

    ui.horizontal_wrapped(|ui| {
        stat_card(ui, "Dictations", &stats.total_dictations.to_string(), tok);
        stat_card(ui, "Words", &stats.total_words.to_string(), tok);
        stat_card(ui, "Avg WPM", &format!("{:.0}", stats.avg_wpm), tok);
        stat_card(
            ui,
            "Day streak",
            &format!("{} day(s)", stats.day_streak),
            tok,
        );
        stat_card(
            ui,
            "Time saved",
            &format!("{:.1} min", stats.estimated_minutes_saved),
            tok,
        );
    });

    ui.add_space(12.0);
    ui.group(|ui| {
        ui.label(RichText::new("Top Apps (by words dictated)").strong());
        if stats.top_apps.is_empty() {
            ui.label(RichText::new("No usage data recorded yet.").weak());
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
                ui.add(ProgressBar::new(frac).text(format!("{words} words")));
            });
        }
    });

    ui.add_space(6.0);
    ui.label(
        RichText::new(
            "All metrics are computed locally from your SQLite history. Estimated time saved compares against 40 WPM typing.",
        )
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
