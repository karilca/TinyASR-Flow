use std::collections::{BTreeMap, HashMap};

use serde::{Deserialize, Serialize};

/// Helper model codes present in `models.json` that are not spoken languages.
pub const HELPER_CODES: &[&str] = &["silero-vad", "tinylid", "tinypar"];

/// Raw entry in TinyASR's `models.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub languages: Vec<String>,
    pub model: String,
    pub version: u32,
}

/// Resolved binding from one language/helper code to its winning manifest entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedModel {
    pub code: String,
    pub url: String,
    pub version: u32,
    pub shared_languages: Vec<String>,
}

/// One UI row grouped by base language (part before first `-` or `_`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LanguageGroup {
    pub base: String,
    pub variants: Vec<ResolvedModel>,
}

/// Normalizes language codes case-insensitively with `_` treated identically to `-`.
pub fn normalize_lang_code(code: &str) -> String {
    code.trim().to_ascii_lowercase().replace('_', "-")
}

/// Case- and separator-insensitive equality check (`sr_latn` == `sr-Latn`).
pub fn lang_codes_equal(a: &str, b: &str) -> bool {
    normalize_lang_code(a) == normalize_lang_code(b)
}

/// Returns the base language segment before the first `-` or `_`.
pub fn base_language(code: &str) -> String {
    let norm = normalize_lang_code(code);
    norm.split('-').next().unwrap_or(&norm).to_string()
}

/// Returns `true` if `code` is one of TinyASR's non-speech helper models.
pub fn is_helper_code(code: &str) -> bool {
    let norm = normalize_lang_code(code);
    HELPER_CODES.iter().any(|h| *h == norm)
}

/// Resolves `models.json` entries according to `docs/tinyasr-integration.md`:
/// for each normalized code, pick the entry with the highest `version <= lib_version`;
/// on ties, the first entry in file order wins.
/// Preserves original file order of first appearance.
pub fn resolve(entries: &[ManifestEntry], lib_version: u32) -> HashMap<String, ResolvedModel> {
    let mut best: HashMap<String, ResolvedModel> = HashMap::new();
    for entry in entries {
        if entry.version > lib_version {
            continue;
        }
        for raw_code in &entry.languages {
            let key = normalize_lang_code(raw_code);
            let should_replace = match best.get(&key) {
                None => true,
                Some(prev) => entry.version > prev.version,
            };
            if should_replace {
                best.insert(
                    key,
                    ResolvedModel {
                        code: raw_code.clone(),
                        url: entry.model.clone(),
                        version: entry.version,
                        shared_languages: entry.languages.clone(),
                    },
                );
            }
        }
    }
    best
}

/// Groups resolved speech languages (skipping helpers) by base language,
/// putting `preferred_bases` first in order, followed by manifest order.
pub fn group_languages(
    entries: &[ManifestEntry],
    lib_version: u32,
    preferred_bases: &[String],
) -> Vec<LanguageGroup> {
    let resolved = resolve(entries, lib_version);
    let mut order: Vec<String> = Vec::new();
    let mut groups: BTreeMap<String, Vec<ResolvedModel>> = BTreeMap::new();

    for entry in entries {
        if entry.version > lib_version {
            continue;
        }
        for raw_code in &entry.languages {
            if is_helper_code(raw_code) {
                continue;
            }
            let key = normalize_lang_code(raw_code);
            let Some(model) = resolved.get(&key) else {
                continue;
            };
            let base = base_language(raw_code);
            let list = groups.entry(base.clone()).or_insert_with(|| {
                order.push(base);
                Vec::new()
            });
            if !list.iter().any(|m| lang_codes_equal(&m.code, &model.code)) {
                list.push(model.clone());
            }
        }
    }

    let mut result = Vec::with_capacity(order.len());
    let mut emitted = std::collections::HashSet::new();

    for pref in preferred_bases {
        let base = base_language(pref);
        if let Some(variants) = groups.remove(&base)
            && emitted.insert(base.clone())
        {
            result.push(LanguageGroup { base, variants });
        }
    }
    for base in order {
        if let Some(variants) = groups.remove(&base)
            && emitted.insert(base.clone())
        {
            result.push(LanguageGroup { base, variants });
        }
    }
    result
}

/// Human-friendly label for a language variant suffix.
pub fn variant_label(code: &str) -> String {
    let norm = normalize_lang_code(code);
    let Some((_, suffix)) = norm.split_once('-') else {
        return String::new();
    };
    match suffix {
        "latn" => "Latin".to_string(),
        "cyrl" => "Cyrillic".to_string(),
        "deva" => "Devanagari".to_string(),
        "arab" => "Arabic".to_string(),
        "latin-russian" => "Latin, Russian".to_string(),
        "sorani" => "Sorani".to_string(),
        "kurmanji" => "Kurmanji".to_string(),
        "gulf" => "Gulf".to_string(),
        "eg" => "Egypt".to_string(),
        "us" => "US".to_string(),
        "gb" => "UK".to_string(),
        "br" => "Brazil".to_string(),
        "pt" => "Portugal".to_string(),
        other => other
            .split('-')
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(", "),
    }
}

/// Friendly display name for common language base codes (fallback to uppercased code).
pub fn language_display_name(base: &str, ui_lang: &str) -> String {
    let code = base_language(base);
    let hr = lang_codes_equal(ui_lang, "hr");
    let name = match code.as_str() {
        "hr" => {
            if hr {
                "Hrvatski"
            } else {
                "Croatian"
            }
        }
        "en" => {
            if hr {
                "Engleski"
            } else {
                "English"
            }
        }
        "de" => {
            if hr {
                "Njemački"
            } else {
                "German"
            }
        }
        "fr" => {
            if hr {
                "Francuski"
            } else {
                "French"
            }
        }
        "es" => {
            if hr {
                "Španjolski"
            } else {
                "Spanish"
            }
        }
        "it" => {
            if hr {
                "Talijanski"
            } else {
                "Italian"
            }
        }
        "sl" => {
            if hr {
                "Slovenski"
            } else {
                "Slovenian"
            }
        }
        "sr" => {
            if hr {
                "Srpski"
            } else {
                "Serbian"
            }
        }
        "bs" => {
            if hr {
                "Bosanski"
            } else {
                "Bosnian"
            }
        }
        "mk" => {
            if hr {
                "Makedonski"
            } else {
                "Macedonian"
            }
        }
        "bg" => {
            if hr {
                "Bugarski"
            } else {
                "Bulgarian"
            }
        }
        "ru" => {
            if hr {
                "Ruski"
            } else {
                "Russian"
            }
        }
        "uk" => {
            if hr {
                "Ukrajinski"
            } else {
                "Ukrainian"
            }
        }
        "pl" => {
            if hr {
                "Poljski"
            } else {
                "Polish"
            }
        }
        "cs" => {
            if hr {
                "Češki"
            } else {
                "Czech"
            }
        }
        "sk" => {
            if hr {
                "Slovački"
            } else {
                "Slovak"
            }
        }
        "nl" => {
            if hr {
                "Nizozemski"
            } else {
                "Dutch"
            }
        }
        "pt" => {
            if hr {
                "Portugalski"
            } else {
                "Portuguese"
            }
        }
        "tr" => {
            if hr {
                "Turski"
            } else {
                "Turkish"
            }
        }
        "uz" => {
            if hr {
                "Uzbečki"
            } else {
                "Uzbek"
            }
        }
        "ku" => {
            if hr {
                "Kurdski"
            } else {
                "Kurdish"
            }
        }
        "ar" => {
            if hr {
                "Arapski"
            } else {
                "Arabic"
            }
        }
        "hi" => {
            if hr {
                "Hindski"
            } else {
                "Hindi"
            }
        }
        "zh" => {
            if hr {
                "Kineski"
            } else {
                "Chinese"
            }
        }
        "ja" => {
            if hr {
                "Japanski"
            } else {
                "Japanese"
            }
        }
        "ko" => {
            if hr {
                "Korejski"
            } else {
                "Korean"
            }
        }
        _ => return code.to_ascii_uppercase(),
    };
    name.to_string()
}

/// Extracts filename without `.gz` from a manifest model URL.
pub fn unpacked_filename(url: &str) -> String {
    let tail = url.rsplit('/').next().unwrap_or(url);
    tail.strip_suffix(".gz").unwrap_or(tail).to_string()
}

/// Builds the exact `tinylid` candidate list strictly from user-selected languages.
/// Never adds unselected languages (e.g. `sr`/`bs` sharing `hr`'s model file).
pub fn lid_candidates(
    selected_languages: &[String],
    resolved: &HashMap<String, ResolvedModel>,
) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen_bases = std::collections::HashSet::new();
    for code in selected_languages {
        let norm = normalize_lang_code(code);
        if is_helper_code(&norm) || !resolved.contains_key(&norm) {
            continue;
        }
        let base = base_language(&norm);
        if seen_bases.insert(base.clone()) {
            // Guide Section 4: pass plain "ku" so tinylid hears Sorani vs Kurmanji.
            if base == "ku" {
                out.push("ku".to_string());
            } else {
                out.push(code.clone());
            }
        }
    }
    out
}

/// Returns the `tinylid` probability threshold for switching languages based on speech duration.
/// From `docs/tinyasr-integration.md` Section 4:
/// - 1 s: 0.85
/// - 2 s: 0.75
/// - 5+ s: 0.60
pub fn lid_switch_threshold(speech_secs: f32) -> f32 {
    if speech_secs >= 5.0 {
        0.60
    } else if speech_secs >= 2.0 {
        0.75
    } else {
        0.85
    }
}

/// Final probability threshold when recording ends.
pub const LID_END_THRESHOLD: f32 = 0.40;

/// Checkpoint intervals (in seconds of detected speech) for `tinylid`.
pub const LID_CHECKPOINTS_SECS: &[f32] = &[1.0, 2.0, 5.0, 10.0, 20.0];

/// Decides the active language and whether to update the saved fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LidDecision {
    pub language: String,
    pub confident: bool,
}

/// Applies the Section 4 threshold and fallback rule at a checkpoint or end of recording.
pub fn decide_lid(
    detected: Option<(&str, f32)>,
    speech_secs: f32,
    is_final: bool,
    fallback: &str,
) -> LidDecision {
    let Some((lang, prob)) = detected else {
        return LidDecision {
            language: fallback.to_string(),
            confident: false,
        };
    };
    let switch_thresh = lid_switch_threshold(speech_secs);
    if prob >= switch_thresh {
        return LidDecision {
            language: lang.to_string(),
            confident: true,
        };
    }
    if is_final && prob >= LID_END_THRESHOLD {
        return LidDecision {
            language: lang.to_string(),
            confident: false,
        };
    }
    LidDecision {
        language: fallback.to_string(),
        confident: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolve_matches_guide_en_ru_uk_example() {
        let entries = vec![
            ManifestEntry {
                languages: vec!["en".into(), "ru".into(), "uk".into()],
                model: "https://example.com/en-ru-uk-v10.tzf.gz".into(),
                version: 10,
            },
            ManifestEntry {
                languages: vec!["uk".into()],
                model: "https://example.com/uk-v11.tzf.gz".into(),
                version: 11,
            },
        ];

        let v10 = resolve(&entries, 10);
        assert_eq!(v10["en"].url, "https://example.com/en-ru-uk-v10.tzf.gz");
        assert_eq!(v10["ru"].url, "https://example.com/en-ru-uk-v10.tzf.gz");
        assert_eq!(v10["uk"].url, "https://example.com/en-ru-uk-v10.tzf.gz");

        let v11 = resolve(&entries, 11);
        assert_eq!(v11["en"].url, "https://example.com/en-ru-uk-v10.tzf.gz");
        assert_eq!(v11["ru"].url, "https://example.com/en-ru-uk-v10.tzf.gz");
        assert_eq!(v11["uk"].url, "https://example.com/uk-v11.tzf.gz");
    }

    #[test]
    fn resolve_same_version_first_entry_wins() {
        let entries = vec![
            ManifestEntry {
                languages: vec!["hr".into()],
                model: "https://example.com/first.tzf.gz".into(),
                version: 10,
            },
            ManifestEntry {
                languages: vec!["hr".into()],
                model: "https://example.com/second.tzf.gz".into(),
                version: 10,
            },
        ];
        let res = resolve(&entries, 10);
        assert_eq!(res["hr"].url, "https://example.com/first.tzf.gz");
    }

    #[test]
    fn normalizes_sr_latn_separator_and_case() {
        assert!(lang_codes_equal("sr_latn", "sr-Latn"));
        assert_eq!(base_language("uz_Cyrl"), "uz");
        assert_eq!(variant_label("uz-Latin-Russian"), "Latin, Russian");
    }

    #[test]
    fn group_languages_skips_helpers_and_orders_preferred_first() {
        let entries = vec![
            ManifestEntry {
                languages: vec!["silero-vad".into()],
                model: "https://example.com/vad.onnx.gz".into(),
                version: 10,
            },
            ManifestEntry {
                languages: vec!["uz-Latn".into(), "uz-Cyrl".into()],
                model: "https://example.com/uz.tzf.gz".into(),
                version: 10,
            },
            ManifestEntry {
                languages: vec!["en".into(), "hr".into()],
                model: "https://example.com/en-hr.tzf.gz".into(),
                version: 10,
            },
        ];
        let groups = group_languages(&entries, 10, &["hr".into(), "en".into()]);
        assert_eq!(groups.len(), 3);
        assert_eq!(groups[0].base, "hr");
        assert_eq!(groups[1].base, "en");
        assert_eq!(groups[2].base, "uz");
        assert_eq!(groups[2].variants.len(), 2);
    }

    #[test]
    fn lid_candidates_never_leak_shared_file_languages() {
        let entries = vec![
            ManifestEntry {
                languages: vec!["bg".into(), "sr".into(), "hr".into(), "bs".into()],
                model: "https://example.com/south-slavic.tzf.gz".into(),
                version: 10,
            },
            ManifestEntry {
                languages: vec!["en".into(), "ru".into(), "uk".into()],
                model: "https://example.com/en-ru-uk.tzf.gz".into(),
                version: 10,
            },
        ];
        let resolved = resolve(&entries, 10);
        let cands = lid_candidates(&["hr".into(), "en".into()], &resolved);
        assert_eq!(cands, vec!["hr".to_string(), "en".to_string()]);
    }

    #[test]
    fn lid_thresholds_match_guide_section_4() {
        // At 1 s, 0.80 is below 0.85 -> keep fallback
        let d1 = decide_lid(Some(("en", 0.80)), 1.0, false, "hr");
        assert_eq!(d1.language, "hr");
        assert!(!d1.confident);

        // At 2 s, 0.80 >= 0.75 -> switch and mark confident
        let d2 = decide_lid(Some(("en", 0.80)), 2.0, false, "hr");
        assert_eq!(d2.language, "en");
        assert!(d2.confident);

        // At 5 s, 0.61 >= 0.60 -> switch and mark confident
        let d3 = decide_lid(Some(("en", 0.61)), 5.0, false, "hr");
        assert_eq!(d3.language, "en");
        assert!(d3.confident);

        // At recording end, 0.45 >= 0.40 -> use guess WITHOUT updating fallback (confident=false)
        let d4 = decide_lid(Some(("en", 0.45)), 3.0, true, "hr");
        assert_eq!(d4.language, "en");
        assert!(!d4.confident);

        // At recording end, 0.30 < 0.40 -> keep fallback
        let d5 = decide_lid(Some(("en", 0.30)), 3.0, true, "hr");
        assert_eq!(d5.language, "hr");
        assert!(!d5.confident);
    }
}
