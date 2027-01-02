//! What dictation has saved so far, computed only from the local history.

use std::time::{Duration, Instant};

use chrono::Datelike;
use egui::{Sense, Stroke, Ui, pos2, vec2};
use govor_store::InsightsSummary;

use crate::ui::widgets as w;
use crate::ui::{Cx, format, theme};

#[derive(Default)]
pub struct InsightsUiState {
    cached: Option<(Instant, InsightsSummary)>,
}

pub fn render(ui: &mut Ui, cx: &mut Cx<'_>, st: &mut InsightsUiState) {
    let fresh = Duration::from_secs(2);
    if st
        .cached
        .as_ref()
        .is_none_or(|(at, _)| at.elapsed() > fresh)
    {
        let stats = cx.db().compute_insights().unwrap_or_default();
        st.cached = Some((Instant::now(), stats));
    }
    let Some((_, stats)) = &st.cached else {
        return;
    };
    w::page_header(ui, cx.t("tab-insights"), |_| {});
    w::scroll_column(ui, "insights", |ui| {
        if stats.total_words == 0 {
            if w::empty_state(
                ui,
                w::ph::CHART_BAR,
                &cx.t("insights-empty-title"),
                &cx.t("insights-empty-text"),
                &cx.t("tab-dictate"),
            ) {
                *cx.tab = crate::ui::ActiveTab::Dictate;
            }
            return;
        }
        ui.scope(|ui| {
            ui.set_max_width(620.0);
            const MARK: &str = "\u{1}";
            // "0 min saved" would be a poor greeting, so short use counts words instead.
            let (sentence, value) = if stats.estimated_minutes_saved >= 1.0 {
                let time = format::minutes(stats.estimated_minutes_saved);
                (cx.i18n.t_args("insights-saved", &[("time", MARK)]), time)
            } else {
                let words = cx.i18n.t_count("count-words", stats.total_words);
                (cx.i18n.t_args("insights-so-far", &[("words", MARK)]), words)
            };
            let (before, after) = sentence.split_once(MARK).unwrap_or((&sentence, ""));
            w::hero(ui, before, &value, after);
        });
        ui.add_space(14.0);
        figures(ui, cx, stats);
        ui.add_space(18.0);
        w::subheading(ui, cx.t("insights-daily"));
        let days: Vec<w::Bar> = stats
            .daily_words
            .iter()
            .map(|(day, words)| w::Bar {
                label: format!("{}.", day.day()),
                value: cx.i18n.number(*words),
                tip: format!(
                    "{}: {}",
                    format::day(*day, cx.i18n),
                    cx.i18n.t_count("count-words", *words)
                ),
                amount: *words,
            })
            .collect();
        w::day_bars(ui, &days);
        ui.add_space(12.0);
        w::subheading(ui, cx.t("insights-apps"));
        let max = stats.top_apps.iter().map(|a| a.1).max().unwrap_or(1).max(1);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (app, words) in &stats.top_apps {
                let name = if app.is_empty() {
                    cx.t("label-unknown-app")
                } else {
                    format::app_name(app)
                };
                let value = cx.i18n.t_count("count-words", *words);
                w::value_bar(ui, &name, &value, *words as f32 / max as f32);
            }
        });
        ui.add_space(14.0);
        w::small(ui, cx.t("insights-note"));
    });
}

fn figures(ui: &mut Ui, cx: &Cx<'_>, stats: &InsightsSummary) {
    let n = |key: &str, v: u64| (cx.i18n.number(v), cx.i18n.t_count(key, v));
    let cells = [
        n("unit-words", stats.total_words),
        n("unit-dictations", stats.total_dictations),
        n("unit-wpm", stats.avg_wpm.round() as u64),
        n("unit-streak", stats.day_streak),
    ];
    let t = theme::tok(ui);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::hover());
    let line = Stroke::new(1.0, t.line);
    ui.painter().hline(rect.x_range(), rect.top(), line);
    ui.painter().hline(rect.x_range(), rect.bottom(), line);
    let cell_w = rect.width() / cells.len() as f32;
    for (i, (value, label)) in cells.iter().enumerate() {
        let mut x = rect.left() + i as f32 * cell_w;
        if i > 0 {
            ui.painter()
                .vline(x, rect.top() + 14.0..=rect.bottom() - 14.0, line);
            x += (cell_w * 0.1).min(20.0);
        }
        let p = ui.painter();
        p.text(
            pos2(x, rect.top() + 27.0),
            egui::Align2::LEFT_CENTER,
            value,
            theme::font(theme::Weight::SemiBold, 20.0),
            t.text,
        );
        p.text(
            pos2(x, rect.top() + 50.0),
            egui::Align2::LEFT_CENTER,
            label,
            theme::font(theme::Weight::Regular, 13.0),
            t.muted,
        );
    }
}
