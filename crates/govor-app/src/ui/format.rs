//! Turns stored values into the words shown in the interface.

use chrono::{DateTime, Datelike, Local, NaiveDate, Utc};
use govor_core::models_manifest::{base_language, language_display_name, normalize_lang_code};

use crate::i18n::I18n;

/// Readable application name from a window class such as `code / Code` or `org.kde.konsole`.
pub fn app_name(app_id: &str) -> String {
    let class = app_id.rsplit(" / ").next().unwrap_or(app_id).trim();
    let class = class
        .strip_suffix(".exe")
        .or_else(|| class.strip_suffix(".EXE"))
        .unwrap_or(class);
    let name = class.rsplit('.').next().unwrap_or(class);
    match name.to_lowercase().as_str() {
        "code" | "vscode" => "VS Code".to_owned(),
        "windowsterminal" => "Windows Terminal".to_owned(),
        "msedge" => "Microsoft Edge".to_owned(),
        _ => capitalized(name),
    }
}

pub fn capitalized(s: &str) -> String {
    let mut chars = s.chars();
    chars.next().map_or_else(String::new, |c| {
        c.to_uppercase().chain(chars).collect::<String>()
    })
}

/// Script or region of a language variant, empty for plain codes.
pub fn variant_name(code: &str, i18n: &I18n) -> String {
    let norm = normalize_lang_code(code);
    let Some((_, suffix)) = norm.split_once('-') else {
        return String::new();
    };
    let key = match suffix {
        "latn" => "variant-latn",
        "cyrl" => "variant-cyrl",
        "deva" => "variant-deva",
        "arab" => "variant-arab",
        "latin-russian" => "variant-latin-russian",
        "br" => "variant-br",
        "pt" => "variant-pt",
        "eg" => "variant-eg",
        "gb" => "variant-gb",
        "us" => "variant-us",
        _ => return govor_core::models_manifest::variant_label(code),
    };
    i18n.t(key)
}

/// Language name with its variant, such as `Srpski (latinica)`.
pub fn language_name(code: &str, i18n: &I18n) -> String {
    let name = language_display_name(&base_language(code), i18n.lang());
    let variant = variant_name(code, i18n);
    if variant.is_empty() {
        name
    } else {
        format!("{name} ({})", variant.to_lowercase())
    }
}

/// Language name inside a sentence; Croatian writes it in lower case.
pub fn language_in_text(code: &str, i18n: &I18n) -> String {
    let name = language_name(code, i18n);
    if i18n.lang() == "hr" {
        name.to_lowercase()
    } else {
        name
    }
}

/// Name on the language switch: a language is easiest to spot in its own words.
pub fn language_switch_name(code: &str, i18n: &I18n) -> String {
    match normalize_lang_code(code).as_str() {
        "hr" => language_display_name("hr", "hr"),
        "en" => language_display_name("en", "en"),
        _ => language_name(code, i18n),
    }
}

/// Orders names with Croatian letters next to their plain forms.
pub fn sort_key(name: &str) -> String {
    name.to_lowercase()
        .chars()
        .map(|c| match c {
            'č' | 'ć' => 'c',
            'đ' => 'd',
            'š' => 's',
            'ž' => 'z',
            c => c,
        })
        .collect()
}

pub fn clock(dt: DateTime<Utc>) -> String {
    dt.with_timezone(&Local).format("%H:%M").to_string()
}

/// `8 s`, `1 min 12 s`.
pub fn duration(ms: u64) -> String {
    let s = (ms + 500) / 1000;
    match (s / 60, s % 60) {
        (0, s) => format!("{} s", s.max(1)),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

/// `1 h 16 min`, `12 min`.
pub fn minutes(total: f64) -> String {
    let m = total.round().max(0.0) as u64;
    match (m / 60, m % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// `Danas`, `Jučer`, `28. prosinca`, `28. prosinca 2026.`
pub fn day(date: NaiveDate, i18n: &I18n) -> String {
    let today = Local::now().date_naive();
    if date == today {
        return i18n.t("label-today");
    }
    if Some(date) == today.pred_opt() {
        return i18n.t("label-yesterday");
    }
    let month = i18n.t(&format!("month-{}", date.month()));
    let d = date.day().to_string();
    if date.year() == today.year() {
        i18n.t_args("date-short", &[("day", &d), ("month", &month)])
    } else {
        let y = date.year().to_string();
        i18n.t_args("date-long", &[("day", &d), ("month", &month), ("year", &y)])
    }
}

/// `Danas, 09:02` for today and yesterday, otherwise the date.
pub fn day_and_clock(dt: DateTime<Utc>, i18n: &I18n) -> String {
    let date = dt.with_timezone(&Local).date_naive();
    let label = day(date, i18n);
    if (Local::now().date_naive() - date).num_days() < 2 {
        format!("{label}, {}", clock(dt))
    } else {
        label
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_classes_become_application_names() {
        assert_eq!(app_name("code / Code"), "VS Code");
        assert_eq!(app_name("Navigator / firefox"), "Firefox");
        assert_eq!(app_name("org.kde.konsole"), "Konsole");
        assert_eq!(app_name("slack.exe"), "Slack");
        assert_eq!(app_name("zoom"), "Zoom");
    }

    #[test]
    fn durations_and_languages_read_naturally() {
        assert_eq!(duration(8_200), "8 s");
        assert_eq!(duration(72_000), "1 min 12 s");
        assert_eq!(minutes(76.4), "1 h 16 min");
        let hr = I18n::new("hr");
        assert_eq!(language_in_text("en", &hr), "engleski");
        assert_eq!(language_name("sr-Latn", &hr), "Srpski (latinica)");
        assert_eq!(language_switch_name("en", &hr), "English");
        for m in 1..=12 {
            let key = format!("month-{m}");
            assert_ne!(hr.t(&key), key);
            assert_ne!(I18n::new("en").t(&key), key);
        }
    }

    #[test]
    fn language_names_sort_as_people_expect() {
        let mut names = ["Švedski", "Talijanski", "Češki", "Danski", "Ruski"];
        names.sort_by_key(|n| sort_key(n));
        assert_eq!(names, ["Češki", "Danski", "Ruski", "Švedski", "Talijanski"]);
    }
}
