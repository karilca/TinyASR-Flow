use serde::{Deserialize, Serialize};

/// One recognized word with timestamps in seconds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub join: bool,
}

/// Surrounding text around the cursor (when readable and not a password field).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CursorContext {
    pub before: String,
    pub after: String,
}

/// Result of running the ordered 8-stage text pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineOutput {
    pub raw_text: String,
    pub light_text: String,
    pub final_text: String,
    pub press_enter_after: bool,
}

/// Stage 1: Join TinyASR words respecting `w.join` (punctuation and `\n` / `\n\n`).
pub fn join_words(words: &[Word]) -> String {
    let mut s = String::new();
    for w in words {
        if w.text.is_empty() {
            continue;
        }
        if !s.is_empty() && !w.join && !s.ends_with('\n') && !s.ends_with(' ') {
            s.push(' ');
        }
        s.push_str(&w.text);
    }
    s
}

/// Runs Stage 1 word joining (Stages 2–7 expand in Phases 4–5).
pub fn run_basic_pipeline(words: &[Word]) -> PipelineOutput {
    let joined = join_words(words);
    PipelineOutput {
        raw_text: joined.clone(),
        light_text: joined.clone(),
        final_text: joined,
        press_enter_after: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, join: bool) -> Word {
        Word {
            text: text.to_string(),
            start: 0.0,
            end: 0.2,
            join,
        }
    }

    #[test]
    fn join_words_respects_join_and_newlines() {
        let words = vec![
            w("Pozdrav", false),
            w(",", true),
            w("svijete", false),
            w(".", true),
            w("\n\n", true),
            w("Čćžšđ", false),
            w("!", true),
        ];
        assert_eq!(join_words(&words), "Pozdrav, svijete.\n\nČćžšđ!");
    }
}
