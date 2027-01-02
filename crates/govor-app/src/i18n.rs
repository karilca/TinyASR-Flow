use fluent_bundle::{FluentArgs, FluentBundle, FluentResource};
use unic_langid::LanguageIdentifier;

const EN_FTL: &str = include_str!("../../../assets/locales/en.ftl");
const HR_FTL: &str = include_str!("../../../assets/locales/hr.ftl");

pub struct I18n {
    lang: String,
    bundle: FluentBundle<FluentResource>,
}

impl I18n {
    pub fn new(lang_code: &str) -> Self {
        let is_hr = lang_code.to_ascii_lowercase().starts_with("hr");
        let (canonical, source) = if is_hr {
            ("hr", HR_FTL)
        } else {
            ("en", EN_FTL)
        };
        let lid: LanguageIdentifier = canonical.parse().unwrap_or_default();
        let mut bundle = FluentBundle::new(vec![lid]);
        bundle.set_use_isolating(false);
        if let Ok(res) = FluentResource::try_new(source.to_string()) {
            let _ = bundle.add_resource(res);
        }
        Self {
            lang: canonical.to_string(),
            bundle,
        }
    }

    pub fn from_system_or_config(cfg_lang: &str) -> Self {
        if !cfg_lang.is_empty() {
            return Self::new(cfg_lang);
        }
        let sys = sys_locale::get_locale().unwrap_or_else(|| "en".to_string());
        Self::new(&sys)
    }

    pub fn lang(&self) -> &str {
        &self.lang
    }

    pub fn t(&self, key: &str) -> String {
        self.format(key, None)
    }

    /// Message with text arguments.
    pub fn t_args(&self, key: &str, args: &[(&str, &str)]) -> String {
        let mut fa = FluentArgs::new();
        for (k, v) in args {
            fa.set(*k, v.to_string());
        }
        self.format(key, Some(&fa))
    }

    /// Message whose wording depends on a count; `{ $n }` is shown with digit grouping.
    pub fn t_count(&self, key: &str, n: u64) -> String {
        let mut fa = FluentArgs::new();
        fa.set("n", n);
        fa.set("num", self.number(n));
        self.format(key, Some(&fa))
    }

    /// Integer with the thousands separator of the interface language.
    pub fn number(&self, n: u64) -> String {
        let sep = if self.lang == "hr" { '.' } else { ',' };
        let digits = n.to_string();
        let mut out = String::with_capacity(digits.len() + digits.len() / 3);
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                out.push(sep);
            }
            out.push(c);
        }
        out
    }

    fn format(&self, key: &str, args: Option<&FluentArgs>) -> String {
        let Some(pattern) = self.bundle.get_message(key).and_then(|m| m.value()) else {
            return key.to_string();
        };
        let mut errors = Vec::new();
        self.bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned()
    }
}

/// One-off translation for threads that do not own an [`I18n`].
pub fn tr(ui_language: &str, key: &str, args: &[(&str, &str)]) -> String {
    I18n::from_system_or_config(ui_language).t_args(key, args)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn extract_keys(ftl: &str) -> BTreeSet<String> {
        ftl.lines()
            .filter_map(|line| {
                let trimmed = line.trim();
                if trimmed.is_empty() || trimmed.starts_with('#') {
                    return None;
                }
                trimmed.split_once('=').map(|(k, _)| k.trim().to_string())
            })
            .collect()
    }

    #[test]
    fn en_and_hr_locales_have_exact_key_parity() {
        let en = extract_keys(EN_FTL);
        let hr = extract_keys(HR_FTL);
        assert!(!en.is_empty());
        assert_eq!(en, hr, "en.ftl and hr.ftl keys diverged");
    }

    #[test]
    fn every_key_used_in_code_exists() {
        let known = extract_keys(EN_FTL);
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut missing = Vec::new();
        for dir in [src.clone(), src.join("ui")] {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.extension().and_then(|s| s.to_str()) != Some("rs")
                    || path.ends_with("i18n.rs")
                {
                    continue;
                }
                let content = std::fs::read_to_string(&path).unwrap();
                for call in [".t(", ".t_args(", ".t_count(", ".tr("] {
                    for part in content.split(call).skip(1) {
                        let Some(rest) = part.trim_start().strip_prefix('"') else {
                            continue;
                        };
                        let key = rest.split('"').next().unwrap_or_default();
                        if !known.contains(key) {
                            missing.push(format!("{}: {key}", path.display()));
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "Unknown keys:\n{}", missing.join("\n"));
    }

    #[test]
    fn croatian_counts_and_numbers_are_grammatical() {
        let hr = I18n::new("hr");
        assert_eq!(hr.t_count("count-words", 1), "1 riječ");
        assert_eq!(hr.t_count("count-words", 3), "3 riječi");
        assert_eq!(
            hr.t_count("notice-recovered", 21),
            "Pronađena je 21 nedovršena snimka"
        );
        assert_eq!(
            hr.t_count("notice-recovered", 4),
            "Pronađene su 4 nedovršene snimke"
        );
        assert_eq!(
            hr.t_count("notice-recovered", 11),
            "Pronađeno je 11 nedovršenih snimki"
        );
        assert_eq!(hr.number(4575), "4.575");
        assert_eq!(I18n::new("en").number(1_234_567), "1,234,567");
        assert_eq!(
            hr.t_args("error-model-missing", &[("lang", "HR")]),
            "Nedostaje model za HR. Bez njega diktat ne može početi."
        );
    }

    #[test]
    fn ui_files_do_not_contain_hardcoded_english_labels() {
        let ui_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui");
        let patterns = [
            "ui.label(\"",
            "ui.button(\"",
            "RichText::new(\"",
            ".hint_text(\"",
            "stat_card(ui, \"",
        ];
        let mut offenders = Vec::new();
        for entry in std::fs::read_dir(&ui_dir).unwrap().flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) != Some("rs") {
                continue;
            }
            let content = std::fs::read_to_string(&path).unwrap();
            for (line_no, line) in content.lines().enumerate() {
                for pat in patterns {
                    if let Some(idx) = line.find(pat) {
                        let rest = &line[idx + pat.len()..];
                        if let Some(end) = rest.find('"') {
                            let literal = &rest[..end];
                            // Allow pure symbols / brand / format placeholders.
                            let has_alpha = literal.chars().any(|c| c.is_ascii_alphabetic());
                            let is_brand_or_mod = matches!(
                                literal,
                                "Govor"
                                    | "Ctrl"
                                    | "Alt"
                                    | "Shift"
                                    | "Super/Win"
                                    | "OK"
                                    | "gemma4:e2b"
                                    | "Zagreb"
                                    | "zagrib, zagreba"
                            );
                            let is_fmt_only = literal.contains('{') && literal.contains('}');
                            if has_alpha && !is_brand_or_mod && !is_fmt_only {
                                offenders.push(format!(
                                    "{}:{}: {pat}{literal}\"",
                                    path.file_name().unwrap_or_default().to_string_lossy(),
                                    line_no + 1
                                ));
                            }
                        }
                    }
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "Found hardcoded UI strings:\n{}",
            offenders.join("\n")
        );
    }
}
