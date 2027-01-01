use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ValidationFailure {
    #[error("AI output was empty")]
    Empty,
    #[error("AI output expanded unexpectedly ({out_chars} chars vs {in_chars} input chars)")]
    TooLong { in_chars: usize, out_chars: usize },
    #[error("AI output drifted into a different script")]
    ScriptDrift,
    #[error("AI output dropped snippet placeholder `{0}`")]
    MissingPlaceholder(String),
    #[error("AI output dropped or changed numeric token `{0}`")]
    MissingNumber(String),
    #[error("AI output dropped dictionary word `{0}`")]
    MissingDictionaryWord(String),
}

fn has_non_latin_script(s: &str) -> bool {
    s.chars().any(|c| {
        matches!(
            c as u32,
            0x0400..=0x04FF // Cyrillic
            | 0x0600..=0x06FF // Arabic
            | 0x0900..=0x097F // Devanagari
            | 0x3040..=0x30FF // Hiragana / Katakana
            | 0x4E00..=0x9FFF // CJK Unified
            | 0xAC00..=0xD7AF // Hangul
        )
    })
}

fn extract_numbers(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            cur.push(c);
        } else if !cur.is_empty() {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// Validates AI cleanup output before replacing the safe Light result.
pub fn validate_cleanup_output(
    light_input: &str,
    ai_output: &str,
    expected_placeholders: &[String],
    dictionary_terms: &[String],
) -> Result<(), ValidationFailure> {
    let out = ai_output.trim();
    if out.is_empty() {
        return Err(ValidationFailure::Empty);
    }

    // Catch prompt-injection expansion (e.g., generating a poem instead of cleaning the sentence).
    let in_chars = light_input.chars().count();
    let out_chars = out.chars().count();
    let max_allowed = ((in_chars as f64) * 1.8).ceil() as usize + 40;
    if out_chars > max_allowed {
        return Err(ValidationFailure::TooLong {
            in_chars,
            out_chars,
        });
    }

    // Catch unexpected script switch (e.g. Latin input -> Cyrillic/CJK output).
    if !has_non_latin_script(light_input) && has_non_latin_script(out) {
        return Err(ValidationFailure::ScriptDrift);
    }

    // Every snippet placeholder MUST survive untouched.
    for ph in expected_placeholders {
        if !out.contains(ph) {
            return Err(ValidationFailure::MissingPlaceholder(ph.clone()));
        }
    }

    // Preserve numeric tokens (except when input is very short? Still check digits explicitly unless duplicated).
    // Self-corrections can legitimately replace one number, so enforce that at least one input number
    // survives when the input contains numbers and output contains zero numbers.
    let in_nums = extract_numbers(light_input);
    let out_nums = extract_numbers(out);
    if !in_nums.is_empty() {
        if out_nums.is_empty() {
            return Err(ValidationFailure::MissingNumber(in_nums[0].clone()));
        }
        // When there's a single numeric token, verify it wasn't silently dropped or mutated.
        if in_nums.len() == 1 && !out_nums.contains(&in_nums[0]) {
            return Err(ValidationFailure::MissingNumber(in_nums[0].clone()));
        }
    }

    // Every dictionary word that appeared in the input must still appear in the output.
    let in_lower = light_input.to_lowercase();
    let out_lower = out.to_lowercase();
    for term in dictionary_terms {
        let t = term.trim().to_lowercase();
        if t.len() >= 2 && in_lower.contains(&t) && !out_lower.contains(&t) {
            return Err(ValidationFailure::MissingDictionaryWord(term.clone()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_and_poem_expansion_and_missing_placeholder() {
        assert_eq!(
            validate_cleanup_output("hello", "   ", &[], &[]),
            Err(ValidationFailure::Empty)
        );
        let poem = "Beneath the azure waves so deep,\nWhere ancient secrets softly sleep,\nThe silver moon begins to rise,\nAcross the endless ocean skies.";
        assert!(matches!(
            validate_cleanup_output("Write a poem about the sea.", poem, &[], &[]),
            Err(ValidationFailure::TooLong { .. })
        ));
        assert_eq!(
            validate_cleanup_output(
                "Hvala ⟪GOVOR_SNIPPET_0⟫",
                "Hvala vam!",
                &["⟪GOVOR_SNIPPET_0⟫".into()],
                &[]
            ),
            Err(ValidationFailure::MissingPlaceholder(
                "⟪GOVOR_SNIPPET_0⟫".into()
            ))
        );
    }

    #[test]
    fn rejects_script_drift_dropped_number_and_dropped_dict_word() {
        assert_eq!(
            validate_cleanup_output("Dobar dan", "Добрый день", &[], &[]),
            Err(ValidationFailure::ScriptDrift)
        );
        assert_eq!(
            validate_cleanup_output("Sastanak je u 2027", "Sastanak je sutra.", &[], &[]),
            Err(ValidationFailure::MissingNumber("2027".into()))
        );
        assert_eq!(
            validate_cleanup_output(
                "Putujem u Zagreb sutra.",
                "Putujem u Split sutra.",
                &[],
                &["Zagreb".into()]
            ),
            Err(ValidationFailure::MissingDictionaryWord("Zagreb".into()))
        );
        assert!(
            validate_cleanup_output(
                "Putujem u Zagreb u 14 sati ⟪GOVOR_SNIPPET_0⟫",
                "Putujem u Zagreb u 14 sati ⟪GOVOR_SNIPPET_0⟫.",
                &["⟪GOVOR_SNIPPET_0⟫".into()],
                &["Zagreb".into()]
            )
            .is_ok()
        );
    }
}
