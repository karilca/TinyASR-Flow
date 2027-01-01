//! Ordered 8-stage text processing pipeline:
//! 1. Join words (`w.join`).
//! 2. Apply dictionary corrections (whole-word Unicode matching, multi-form Croatian support).
//! 3. Apply pause-gated spoken commands and optional Light rule-based cleanup.
//! 4. Replace snippet triggers with unique placeholder tokens (`⟪GOVOR_SNIPPET_N⟫`).
//! 5. (External) AI cleanup & style (see `govor-ai`).
//! 6. Expand snippet placeholders back to verbatim saved text.
//! 7. Fix spacing and leading capitalization around cursor context.
//! 8. (External) Paste via `govor-platform`.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::config::CleanupLevel;
use crate::models_manifest::base_language;

const EN_COMMANDS_TOML: &str = include_str!("../../../assets/commands/en.toml");
const HR_COMMANDS_TOML: &str = include_str!("../../../assets/commands/hr.toml");

/// One recognized word with timestamps in seconds and optional audio-measured pauses.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Word {
    pub text: String,
    pub start: f32,
    pub end: f32,
    pub join: bool,
    #[serde(default)]
    pub pause_before_secs: Option<f32>,
    #[serde(default)]
    pub pause_after_secs: Option<f32>,
}

/// Measures actual acoustic silence (10 ms RMS frames, adaptive threshold) between
/// consecutive words and populates `pause_before_secs` / `pause_after_secs`.
/// Prevents inflated ASR token gaps from falsely triggering spoken commands.
pub fn annotate_audio_pauses(words: &mut [Word], samples_16k: &[f32]) {
    const FRAME: usize = 160; // 10 ms at 16 kHz
    const FRAME_SECS: f32 = 0.01;
    if words.len() < 2 || samples_16k.len() < FRAME {
        return;
    }

    let num_frames = samples_16k.len() / FRAME;
    let mut rms = Vec::with_capacity(num_frames);
    for i in 0..num_frames {
        let slice = &samples_16k[i * FRAME..(i + 1) * FRAME];
        let sum_sq: f32 = slice.iter().map(|&x| x * x).sum();
        rms.push((sum_sq / FRAME as f32).sqrt());
    }

    let mut sorted = rms.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let p90 = sorted[((sorted.len() - 1) as f32 * 0.90) as usize];
    let thr = (p90 * 0.10).clamp(0.004, 0.025);

    for w in words.iter_mut() {
        w.pause_before_secs = None;
        w.pause_after_secs = None;
    }

    for i in 1..words.len() {
        let prev = &words[i - 1];
        let curr = &words[i];
        let win_start_s = prev.start.max(prev.end - 0.15).max(0.0);
        let win_end_s = curr.end.min(curr.start + 0.15).max(win_start_s);
        let f_start = ((win_start_s / FRAME_SECS).floor() as usize).min(num_frames);
        let f_end = ((win_end_s / FRAME_SECS).ceil() as usize).min(num_frames);

        let mut longest = 0usize;
        let mut run = 0usize;
        for &val in &rms[f_start..f_end] {
            if val < thr {
                run += 1;
                if run > longest {
                    longest = run;
                }
            } else {
                run = 0;
            }
        }
        let silence_secs = longest as f32 * FRAME_SECS;
        words[i - 1].pause_after_secs = Some(silence_secs);
        words[i].pause_before_secs = Some(silence_secs);
    }
}

/// Surrounding text around the cursor (when readable and not a password field).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CursorContext {
    pub before: String,
    pub after: String,
}

/// Pure dictionary entry passed into Stage 2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DictEntry {
    pub write_as: String,
    pub heard_as: Vec<String>,
    pub language: String,
    pub uses: i64,
}

/// Pure snippet definition passed into Stages 4 & 6.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnippetDef {
    pub trigger: String,
    pub body: String,
}

/// Map of placeholder tokens (`⟪GOVOR_SNIPPET_0⟫`) to verbatim saved bodies.
pub type SnippetMap = HashMap<String, String>;

/// Result of Stages 1–4 before optional Stage 5 AI cleanup.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreAiResult {
    pub raw_text: String,
    pub light_text: String,
    pub protected_text: String,
    pub snippets: SnippetMap,
    pub press_enter_after: bool,
}

/// Final output of the ordered 8-stage pipeline.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PipelineOutput {
    pub raw_text: String,
    pub light_text: String,
    pub final_text: String,
    pub press_enter_after: bool,
}

#[derive(Debug, Clone, Deserialize)]
struct CommandSpecFile {
    pause_threshold_secs: f32,
    commands: Vec<CommandSpec>,
}

#[derive(Debug, Clone, Deserialize)]
struct CommandSpec {
    phrases: Vec<String>,
    action: String,
    value: String,
}

fn load_command_file(lang: &str) -> Option<CommandSpecFile> {
    let base = base_language(lang);
    let raw = match base.as_str() {
        "hr" | "sr" | "bs" => HR_COMMANDS_TOML,
        "en" => EN_COMMANDS_TOML,
        _ => return None,
    };
    toml::from_str(raw).ok()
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

/// Convenience wrapper for Stage 1-only callers.
pub fn run_basic_pipeline(words: &[Word]) -> PipelineOutput {
    let joined = join_words(words);
    PipelineOutput {
        raw_text: joined.clone(),
        light_text: joined.clone(),
        final_text: joined,
        press_enter_after: false,
    }
}

/// Returns up to 64 most relevant dictionary terms for `Transcription::set_context_phrases`.
pub fn top_context_phrases(entries: &[DictEntry], max: usize) -> Vec<String> {
    let mut sorted: Vec<&DictEntry> = entries
        .iter()
        .filter(|e| !e.write_as.trim().is_empty())
        .collect();
    sorted.sort_by_key(|e| std::cmp::Reverse(e.uses));
    sorted
        .into_iter()
        .take(max.min(64))
        .map(|e| e.write_as.clone())
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn match_case_like(source: &str, replacement: &str) -> String {
    let mut s_chars = source.chars();
    let first_upper = s_chars.next().is_some_and(|c| c.is_uppercase());
    let rep_has_upper = replacement.chars().any(|c| c.is_uppercase());
    if first_upper && !rep_has_upper {
        let mut r_chars = replacement.chars();
        if let Some(first) = r_chars.next() {
            return format!("{}{}", first.to_uppercase(), r_chars.as_str());
        }
    }
    replacement.to_string()
}

/// Case-insensitive Unicode whole-word replacement of `needle` with `replacement`.
fn replace_whole_phrase(input: &str, needle: &str, replacement: &str) -> String {
    let needle_trimmed = needle.trim();
    if needle_trimmed.is_empty() {
        return input.to_string();
    }
    let hay_lower: Vec<char> = input.chars().flat_map(|c| c.to_lowercase()).collect();
    let ndl_lower: Vec<char> = needle_trimmed
        .chars()
        .flat_map(|c| c.to_lowercase())
        .collect();
    let orig_chars: Vec<char> = input.chars().collect();
    if ndl_lower.is_empty() || hay_lower.len() != orig_chars.len() {
        // Fallback byte-safe slice replacement if case-folding changed char count.
        return input.replace(needle_trimmed, replacement);
    }

    let mut out = String::with_capacity(input.len());
    let mut i = 0usize;
    let n = ndl_lower.len();
    while i < orig_chars.len() {
        if i + n <= orig_chars.len() && hay_lower[i..i + n] == ndl_lower[..] {
            let left_ok = i == 0 || !is_word_char(orig_chars[i - 1]);
            let right_ok = i + n == orig_chars.len() || !is_word_char(orig_chars[i + n]);
            if left_ok && right_ok {
                let matched: String = orig_chars[i..i + n].iter().collect();
                out.push_str(&match_case_like(&matched, replacement));
                i += n;
                continue;
            }
        }
        out.push(orig_chars[i]);
        i += 1;
    }
    out
}

/// Stage 2: Apply exact spelling and multi-form `"heard as → write as"` dictionary rules.
pub fn apply_dictionary(text: &str, entries: &[DictEntry]) -> String {
    let mut result = text.to_string();
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    for entry in entries {
        let target = entry.write_as.trim();
        if target.is_empty() {
            continue;
        }
        // Normalize exact casing/spelling of write_as itself.
        pairs.push((target, target));
        for form in &entry.heard_as {
            let f = form.trim();
            if !f.is_empty() {
                pairs.push((f, target));
            }
        }
    }
    // Longest phrase first so multi-word corrections win over shorter substrings.
    pairs.sort_by_key(|(heard, _)| std::cmp::Reverse(heard.chars().count()));
    for (heard, write_as) in pairs {
        result = replace_whole_phrase(&result, heard, write_as);
    }
    result
}

/// Exports dictionary entries to CSV (`write_as,heard_as,language`).
pub fn export_dictionary_csv(entries: &[DictEntry]) -> Result<String, csv::Error> {
    let mut wtr = csv::Writer::from_writer(Vec::new());
    wtr.write_record(["write_as", "heard_as", "language"])?;
    for e in entries {
        wtr.write_record([&e.write_as, &e.heard_as.join("|"), &e.language])?;
    }
    let bytes = wtr.into_inner().unwrap_or_default();
    Ok(String::from_utf8_lossy(&bytes).to_string())
}

/// Imports dictionary entries from CSV (`write_as,heard_as,language`).
pub fn import_dictionary_csv(raw_csv: &str) -> Result<Vec<DictEntry>, csv::Error> {
    let mut rdr = csv::Reader::from_reader(raw_csv.as_bytes());
    let mut out = Vec::new();
    for rec in rdr.records() {
        let rec = rec?;
        let write_as = rec.get(0).unwrap_or("").trim().to_string();
        if write_as.is_empty() {
            continue;
        }
        let heard_as: Vec<String> = rec
            .get(1)
            .unwrap_or("")
            .split('|')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        let language = rec.get(2).unwrap_or("hr").trim().to_string();
        out.push(DictEntry {
            write_as,
            heard_as,
            language: if language.is_empty() {
                "hr".to_string()
            } else {
                language
            },
            uses: 0,
        });
    }
    Ok(out)
}

fn clean_token(s: &str) -> String {
    s.trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

fn has_pause_boundary(words: &[Word], start_idx: usize, end_idx: usize, threshold: f32) -> bool {
    let gap_before = if start_idx == 0 {
        None
    } else {
        words[start_idx]
            .pause_before_secs
            .or_else(|| Some((words[start_idx].start - words[start_idx - 1].end).max(0.0)))
    };
    let gap_after = if end_idx + 1 >= words.len() {
        None
    } else {
        words[end_idx]
            .pause_after_secs
            .or_else(|| Some((words[end_idx + 1].start - words[end_idx].end).max(0.0)))
    };
    match (gap_before, gap_after) {
        (Some(b), Some(a)) => b >= threshold && a >= threshold,
        // At start/end of utterance, require pause on the adjacent word boundary (or standalone).
        (None, Some(a)) => a >= threshold,
        (Some(b), None) => b >= threshold,
        (None, None) => true,
    }
}

fn strip_trailing_punct_from_words(out: &mut Vec<Word>) {
    while let Some(last) = out.last_mut() {
        if last.join && matches!(last.text.trim(), "." | "," | "?" | "!" | ":" | ";" | "…") {
            out.pop();
            continue;
        }
        let trimmed = last
            .text
            .trim_end_matches(['.', ',', '?', '!', ':', ';'])
            .to_string();
        if trimmed != last.text {
            last.text = trimmed;
        }
        break;
    }
}

fn scratch_last_sentence(out: &mut Vec<Word>) {
    // Remove trailing punctuation/spaces first, then pop until previous sentence boundary.
    while let Some(last) = out.last() {
        if last.text.trim().is_empty()
            || (last.join && matches!(last.text.as_str(), "." | "?" | "!" | "\n" | "\n\n"))
        {
            out.pop();
        } else {
            break;
        }
    }
    while let Some(last) = out.last() {
        let is_boundary = matches!(last.text.as_str(), "\n" | "\n\n")
            || last.text.ends_with('.')
            || last.text.ends_with('?')
            || last.text.ends_with('!');
        if is_boundary {
            break;
        }
        out.pop();
    }
}

/// Stage 3a: Apply pause-gated spoken commands loaded from `assets/commands/{en,hr}.toml`.
/// Returns `(transformed_words, press_enter_after)`.
pub fn apply_spoken_commands(
    words: &[Word],
    lang: &str,
    allow_press_enter: bool,
) -> (Vec<Word>, bool) {
    let Some(spec) = load_command_file(lang) else {
        return (words.to_vec(), false);
    };
    let mut parsed_cmds: Vec<(Vec<String>, &str, &str)> = Vec::new();
    for cmd in &spec.commands {
        for phrase in &cmd.phrases {
            let tokens: Vec<String> = phrase.split_whitespace().map(clean_token).collect();
            if !tokens.is_empty() {
                parsed_cmds.push((tokens, cmd.action.as_str(), cmd.value.as_str()));
            }
        }
    }
    parsed_cmds.sort_by_key(|(toks, _, _)| std::cmp::Reverse(toks.len()));

    let mut out: Vec<Word> = Vec::with_capacity(words.len());
    let mut press_enter = false;
    let mut i = 0usize;

    while i < words.len() {
        let mut matched = false;
        for (tokens, action, value) in &parsed_cmds {
            let end_idx = i + tokens.len() - 1;
            if end_idx >= words.len() {
                continue;
            }
            let text_ok = words[i..=end_idx]
                .iter()
                .zip(tokens.iter())
                .all(|(w, t)| !w.join && clean_token(&w.text) == *t);
            if !text_ok {
                continue;
            }
            if !has_pause_boundary(words, i, end_idx, spec.pause_threshold_secs) {
                continue;
            }
            match *action {
                "punct" => {
                    strip_trailing_punct_from_words(&mut out);
                    out.push(Word {
                        text: (*value).to_string(),
                        start: words[i].start,
                        end: words[end_idx].end,
                        join: true,
                        pause_before_secs: words[i].pause_before_secs,
                        pause_after_secs: words[end_idx].pause_after_secs,
                    });
                }
                "newline" => {
                    out.push(Word {
                        text: (*value).to_string(),
                        start: words[i].start,
                        end: words[end_idx].end,
                        join: true,
                        pause_before_secs: words[i].pause_before_secs,
                        pause_after_secs: words[end_idx].pause_after_secs,
                    });
                }
                "press_enter" => {
                    if allow_press_enter {
                        press_enter = true;
                    }
                }
                "scratch_sentence" => {
                    scratch_last_sentence(&mut out);
                }
                _ => continue,
            }
            i = end_idx + 1;
            matched = true;
            break;
        }
        if !matched {
            out.push(words[i].clone());
            i += 1;
        }
    }
    (out, press_enter)
}

/// Per-language pure vocal filler tokens removed by Light cleanup.
/// Real lexical words (Croatian `"um"`, `"ovaj"`, `"znači"`) are NEVER included.
fn filler_tokens_for(lang: &str) -> &'static [&'static str] {
    match base_language(lang).as_str() {
        "en" => &["um", "uh", "uhh", "umm", "hmm", "hm", "erm", "er", "ah"],
        "hr" | "sr" | "bs" => &["uh", "uhh", "hmm", "hm", "erm", "eee", "mmm", "aaa"],
        _ => &["uh", "uhh", "hmm", "erm"],
    }
}

/// Short per-language function-word list eligible for accidental immediate-repeat collapse.
/// Numbers and content words (`"jako jako"`, `"333 333"`, `"20 20"`) are never collapsed.
fn repeatable_function_words_for(lang: &str) -> &'static [&'static str] {
    match base_language(lang).as_str() {
        "en" => &[
            "the", "a", "an", "to", "of", "in", "is", "it", "i", "and", "that", "we", "you", "for",
            "on", "at", "but", "or",
        ],
        "hr" | "sr" | "bs" => &[
            "i", "u", "na", "je", "se", "da", "za", "od", "do", "su", "pa", "te", "ja", "ti", "mi",
            "vi", "ne", "ali", "ili", "koji", "što",
        ],
        _ => &[],
    }
}

/// Stage 3b: Safe per-language rule-based Light cleanup.
/// - Never drops any token containing an ASCII digit.
/// - Removes only language-specific non-lexical fillers (`"um"` is preserved in Croatian).
/// - Collapses consecutive identical tokens only for short function-word lists.
pub fn light_cleanup(text: &str, lang: &str) -> String {
    let fillers = filler_tokens_for(lang);
    let func_words = repeatable_function_words_for(lang);
    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        let mut kept: Vec<String> = Vec::new();
        let mut prev_norm = String::new();
        for raw_tok in line.split_whitespace() {
            // Never remove tokens containing digits (phone numbers, counts, dates).
            if raw_tok.chars().any(|c| c.is_ascii_digit()) {
                prev_norm.clear();
                kept.push(raw_tok.to_string());
                continue;
            }
            let norm = clean_token(raw_tok);
            // Strip pure non-lexical filler sounds for the active language.
            if !norm.is_empty() && fillers.contains(&norm.as_str()) {
                continue;
            }
            // Collapse accidental immediate repeats only for short function words.
            if !norm.is_empty() && norm == prev_norm && func_words.contains(&norm.as_str()) {
                continue;
            }
            if !norm.is_empty() {
                prev_norm = norm;
            }
            kept.push(raw_tok.to_string());
        }
        let mut joined = kept.join(" ");
        // Tidy stray spaces before punctuation created by filler removal.
        for p in [".", ",", "?", "!", ":"] {
            let bad = format!(" {p}");
            while joined.contains(&bad) {
                joined = joined.replace(&bad, p);
            }
        }
        out_lines.push(joined);
    }
    out_lines.join("\n")
}

/// Builds a synthetic [`CursorContext`] for consecutive dictations into the same window ID
/// when real cursor reading (AT-SPI / UI Automation) is unavailable and the user has not
/// typed or clicked since the previous dictation.
pub fn consecutive_dictation_context(
    prev_window_id: Option<u64>,
    curr_window_id: Option<u64>,
    prev_activity_seq: u64,
    curr_activity_seq: u64,
    prev_text: &str,
) -> Option<CursorContext> {
    let (Some(pw), Some(cw)) = (prev_window_id, curr_window_id) else {
        return None;
    };
    if pw == 0 || pw != cw || prev_activity_seq != curr_activity_seq {
        return None;
    }
    if prev_text.is_empty() || prev_text.ends_with(|c: char| c.is_whitespace()) {
        return None;
    }
    let tail: String = prev_text
        .chars()
        .rev()
        .take(64)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    Some(CursorContext {
        before: tail,
        after: String::new(),
    })
}

/// Stage 4: Replace snippet triggers with unique placeholder tokens (`⟪GOVOR_SNIPPET_N⟫`).
pub fn protect_snippets(text: &str, snippets: &[SnippetDef]) -> (String, SnippetMap) {
    let mut out = text.to_string();
    let mut map = SnippetMap::new();
    let mut ordered: Vec<&SnippetDef> = snippets
        .iter()
        .filter(|s| !s.trigger.trim().is_empty())
        .collect();
    ordered.sort_by_key(|s| std::cmp::Reverse(s.trigger.chars().count()));

    for (idx, snip) in ordered.into_iter().enumerate() {
        let token = format!("⟪GOVOR_SNIPPET_{idx}⟫");
        let replaced = replace_whole_phrase(&out, &snip.trigger, &token);
        if replaced != out {
            map.insert(token, snip.body.clone());
            out = replaced;
        }
    }
    (out, map)
}

/// Stage 6: Expand snippet placeholders verbatim back to their saved content.
pub fn expand_snippets(text: &str, map: &SnippetMap) -> String {
    let mut out = text.to_string();
    for (token, body) in map {
        out = out.replace(token, body);
    }
    out
}

/// Stage 7: Adjust leading space and first letter capitalization around the cursor.
pub fn apply_cursor_context(text: &str, ctx: Option<&CursorContext>) -> String {
    let trimmed = text.trim_start();
    if trimmed.is_empty() {
        return String::new();
    }
    let Some(ctx) = ctx else {
        return text.to_string();
    };
    let before = ctx.before.as_str();
    if before.is_empty() {
        return trimmed.to_string();
    }

    let last_char = before.chars().last().unwrap_or(' ');
    let needs_space =
        !last_char.is_whitespace() && !matches!(last_char, '(' | '[' | '{' | '"' | '\'');
    let after_sentence_end = before
        .trim_end()
        .chars()
        .last()
        .is_none_or(|c| matches!(c, '.' | '?' | '!' | '\n'));

    let mut adjusted = trimmed.to_string();
    if !after_sentence_end {
        let mut chars = adjusted.chars();
        if let Some(first) = chars.next() {
            adjusted = format!("{}{}", first.to_lowercase(), chars.as_str());
        }
    } else {
        let mut chars = adjusted.chars();
        if let Some(first) = chars.next()
            && first.is_lowercase()
        {
            adjusted = format!("{}{}", first.to_uppercase(), chars.as_str());
        }
    }

    if needs_space && !adjusted.starts_with(['.', ',', '?', '!', ':', ';']) {
        format!(" {adjusted}")
    } else {
        adjusted
    }
}

/// Runs Stages 1–4 before optional Stage 5 AI cleanup.
pub fn run_pre_ai_pipeline(
    words: &[Word],
    lang: &str,
    cleanup_level: CleanupLevel,
    dictionary: &[DictEntry],
    snippets: &[SnippetDef],
    allow_press_enter: bool,
) -> PreAiResult {
    // Stage 1: raw join
    let raw_text = join_words(words);

    // Stage 3a runs on timestamped words before flattening so pause gating is exact.
    let (cmd_words, press_enter_after) = if matches!(cleanup_level, CleanupLevel::None) {
        (words.to_vec(), false)
    } else {
        apply_spoken_commands(words, lang, allow_press_enter)
    };
    let joined_after_cmds = join_words(&cmd_words);

    // Stage 2: dictionary corrections
    let after_dict = apply_dictionary(&joined_after_cmds, dictionary);

    // Stage 3b: Light rule-based cleanup
    let light_text = if matches!(cleanup_level, CleanupLevel::None) {
        raw_text.clone()
    } else {
        light_cleanup(&after_dict, lang)
    };

    // Stage 4: protect snippets with placeholder tokens before AI sees the text
    let (protected_text, snippet_map) = protect_snippets(&light_text, snippets);

    PreAiResult {
        raw_text,
        light_text,
        protected_text,
        snippets: snippet_map,
        press_enter_after,
    }
}

/// Runs Stages 6–7 after optional Stage 5 AI output.
pub fn finish_post_ai_pipeline(
    pre: &PreAiResult,
    stage5_text: &str,
    cursor: Option<&CursorContext>,
) -> PipelineOutput {
    // Stage 6: expand snippets verbatim
    let expanded = expand_snippets(stage5_text, &pre.snippets);
    // Stage 7: cursor spacing & capitalization
    let final_text = apply_cursor_context(&expanded, cursor);
    PipelineOutput {
        raw_text: pre.raw_text.clone(),
        light_text: pre.light_text.clone(),
        final_text,
        press_enter_after: pre.press_enter_after,
    }
}

/// Detects a simple single-word substitution between original and edited text
/// so History can offer `"Add 'old → new' to Dictionary"`.
pub fn detect_edited_word_pair(before: &str, after: &str) -> Option<(String, String)> {
    let bw: Vec<&str> = before.split_whitespace().collect();
    let aw: Vec<&str> = after.split_whitespace().collect();
    if bw.len() != aw.len() {
        return None;
    }
    let mut diffs = Vec::new();
    for (b, a) in bw.iter().zip(aw.iter()) {
        let bc = b.trim_matches(|c: char| !c.is_alphanumeric());
        let ac = a.trim_matches(|c: char| !c.is_alphanumeric());
        if !bc.is_empty() && !ac.is_empty() && bc != ac {
            diffs.push((bc.to_string(), ac.to_string()));
        }
    }
    if diffs.len() == 1 {
        diffs.into_iter().next()
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, start: f32, end: f32, join: bool) -> Word {
        Word {
            text: text.to_string(),
            start,
            end,
            join,
            pause_before_secs: None,
            pause_after_secs: None,
        }
    }

    #[test]
    fn audio_pause_annotation_prevents_false_period_and_keeps_real_command() {
        // Build 3.0 s of 16 kHz audio:
        // Case 1: Continuous speech (0.10 s dips only) even though ASR timestamps claim 0.50 s gaps.
        let mut continuous = vec![0.15f32; 3 * 16_000];
        for s in &mut continuous[(0.50 * 16_000.0) as usize..(0.60 * 16_000.0) as usize] {
            *s = 0.0;
        }
        for s in &mut continuous[(1.50 * 16_000.0) as usize..(1.59 * 16_000.0) as usize] {
            *s = 0.0;
        }
        let mut words_fake_gap = vec![
            w("Prva", 0.0, 0.50, false),
            w("točka", 1.00, 1.50, false),
            w("dnevnog", 2.00, 2.40, false),
            w("reda", 2.42, 2.90, false),
        ];
        annotate_audio_pauses(&mut words_fake_gap, &continuous);
        let (out1, _) = apply_spoken_commands(&words_fake_gap, "hr", false);
        assert_eq!(join_words(&out1), "Prva točka dnevnog reda");

        // Case 2: Genuine 0.35 s silence before and after "točka" -> becomes ".".
        let mut paused_audio = vec![0.15f32; 3 * 16_000];
        for s in &mut paused_audio[(0.50 * 16_000.0) as usize..(0.85 * 16_000.0) as usize] {
            *s = 0.0;
        }
        for s in &mut paused_audio[(1.35 * 16_000.0) as usize..(1.70 * 16_000.0) as usize] {
            *s = 0.0;
        }
        let mut words_real_gap = vec![
            w("Prva", 0.0, 0.50, false),
            w("točka", 0.85, 1.35, false),
            w("dnevnog", 1.70, 2.20, false),
            w("reda", 2.22, 2.80, false),
        ];
        annotate_audio_pauses(&mut words_real_gap, &paused_audio);
        let (out2, _) = apply_spoken_commands(&words_real_gap, "hr", false);
        assert_eq!(join_words(&out2), "Prva. dnevnog reda");
    }

    #[test]
    fn join_words_respects_join_and_newlines() {
        let words = vec![
            w("Pozdrav", 0.0, 0.3, false),
            w(",", 0.3, 0.3, true),
            w("svijete", 0.35, 0.7, false),
            w(".", 0.7, 0.7, true),
            w("\n\n", 0.8, 0.8, true),
            w("Čćžšđ", 1.0, 1.4, false),
            w("!", 1.4, 1.4, true),
        ];
        assert_eq!(join_words(&words), "Pozdrav, svijete.\n\nČćžšđ!");
    }

    #[test]
    fn croatian_spoken_command_pause_gated_and_literal() {
        // Continuous speech: "točka dnevnog reda" -> NO pause around "točka", stays literal!
        let literal = vec![
            w("točka", 0.0, 0.3, false),
            w("dnevnog", 0.35, 0.7, false),
            w("reda", 0.75, 1.0, false),
        ];
        let (out_lit, _) = apply_spoken_commands(&literal, "hr", false);
        assert_eq!(join_words(&out_lit), "točka dnevnog reda");

        // Paused command: "Dobar dan" ...pause... "točka" -> replaces with "." without doubling
        let paused = vec![
            w("Dobar", 0.0, 0.3, false),
            w("dan.", 0.35, 0.6, false),
            w("točka", 1.0, 1.3, false),
        ];
        let (out_cmd, _) = apply_spoken_commands(&paused, "hr", false);
        assert_eq!(join_words(&out_cmd), "Dobar dan.");

        // "obriši to" removes previous sentence
        let scratch = vec![
            w("Prva", 0.0, 0.2, false),
            w("rečenica.", 0.25, 0.6, false),
            w("Kriva", 0.9, 1.1, false),
            w("fraza", 1.15, 1.4, false),
            w("obriši", 1.8, 2.0, false),
            w("to", 2.05, 2.2, false),
        ];
        let (out_sc, _) = apply_spoken_commands(&scratch, "hr", false);
        assert_eq!(join_words(&out_sc), "Prva rečenica.");
    }

    #[test]
    fn english_spoken_commands_and_press_enter_gating() {
        let words = vec![
            w("Hello", 0.0, 0.3, false),
            w("world", 0.35, 0.6, false),
            w("question", 1.0, 1.2, false),
            w("mark", 1.22, 1.4, false),
            w("new", 1.8, 1.9, false),
            w("line", 1.92, 2.1, false),
            w("press", 2.6, 2.8, false),
            w("enter", 2.82, 3.0, false),
        ];
        let (out_off, enter_off) = apply_spoken_commands(&words, "en", false);
        assert!(!enter_off);
        assert_eq!(join_words(&out_off), "Hello world?\n");

        let (_, enter_on) = apply_spoken_commands(&words, "en", true);
        assert!(enter_on);
    }

    #[test]
    fn light_cleanup_removes_fillers_and_preserves_ovaj_and_znaci() {
        assert_eq!(
            light_cleanup("uh ovaj znači hmm eee ja ja mislim da je dobro.", "hr"),
            "ovaj znači ja mislim da je dobro."
        );
        assert_eq!(
            light_cleanup("um I think the the plan works.", "en"),
            "I think the plan works."
        );
    }

    #[test]
    fn light_cleanup_preserves_numbers_croatian_um_and_content_repeats() {
        assert_eq!(
            light_cleanup("nazovi 091 333 333", "hr"),
            "nazovi 091 333 333"
        );
        assert_eq!(
            light_cleanup("Ispunio je 20 20 obrazaca", "hr"),
            "Ispunio je 20 20 obrazaca"
        );
        assert_eq!(
            light_cleanup("zdrav um u zdravom tijelu", "hr"),
            "zdrav um u zdravom tijelu"
        );
        assert_eq!(
            light_cleanup("to je jako jako bitno", "hr"),
            "to je jako jako bitno"
        );
    }

    #[test]
    fn consecutive_dictation_spacing_respects_window_and_activity() {
        let ctx = consecutive_dictation_context(
            Some(0x1001),
            Some(0x1001),
            10,
            10,
            "Sastanak s klijentom.",
        );
        assert!(ctx.is_some());
        assert_eq!(
            apply_cursor_context("Danas ćemo nastaviti.", ctx.as_ref()),
            " Danas ćemo nastaviti."
        );

        // User typed or clicked between dictations -> no forced space.
        assert!(
            consecutive_dictation_context(
                Some(0x1001),
                Some(0x1001),
                10,
                11,
                "Sastanak s klijentom.",
            )
            .is_none()
        );

        // Switched windows (even same WM_CLASS, different window ID) -> no forced space.
        assert!(
            consecutive_dictation_context(
                Some(0x1001),
                Some(0x2002),
                10,
                10,
                "Sastanak s klijentom.",
            )
            .is_none()
        );
    }

    #[test]
    fn dictionary_croatian_multiform_and_csv_roundtrip() {
        let entries = vec![DictEntry {
            write_as: "Zagreb".into(),
            heard_as: vec!["zagrib".into(), "zagreba".into()],
            language: "hr".into(),
            uses: 5,
        }];
        let out = apply_dictionary("Idem u zagrib i okolinu zagreba.", &entries);
        assert_eq!(out, "Idem u Zagreb i okolinu Zagreb.");

        let csv = export_dictionary_csv(&entries).unwrap();
        let back = import_dictionary_csv(&csv).unwrap();
        assert_eq!(back[0].write_as, "Zagreb");
        assert_eq!(back[0].heard_as, vec!["zagrib", "zagreba"]);
    }

    #[test]
    fn snippet_placeholder_protection_survives_ai_stage() {
        let snippets = vec![SnippetDef {
            trigger: "moj potpis".into(),
            body: "Srdačan pozdrav,\nIvan Horvat\nTel: +385 1 234 5678".into(),
        }];
        let words = vec![
            w("Hvala", 0.0, 0.2, false),
            w("vam", 0.25, 0.4, false),
            w("moj", 0.45, 0.6, false),
            w("potpis", 0.65, 0.9, false),
        ];
        let pre = run_pre_ai_pipeline(&words, "hr", CleanupLevel::Light, &[], &snippets, false);
        assert!(pre.protected_text.contains("⟪GOVOR_SNIPPET_0⟫"));
        assert!(!pre.protected_text.contains("Ivan Horvat"));

        let simulated_ai = format!("{}!", pre.protected_text.replace("Hvala vam", "Hvala Vam"));
        let fin = finish_post_ai_pipeline(&pre, &simulated_ai, None);
        assert!(
            fin.final_text
                .contains("Srdačan pozdrav,\nIvan Horvat\nTel: +385 1 234 5678")
        );
    }

    #[test]
    fn cursor_context_spacing_and_capitalization() {
        let ctx_mid = CursorContext {
            before: "We met yesterday".into(),
            after: String::new(),
        };
        assert_eq!(
            apply_cursor_context("At noon.", Some(&ctx_mid)),
            " at noon."
        );

        let ctx_end = CursorContext {
            before: "Done.".into(),
            after: String::new(),
        };
        assert_eq!(
            apply_cursor_context("next item.", Some(&ctx_end)),
            " Next item."
        );
    }

    #[test]
    fn detects_single_edited_word_pair() {
        assert_eq!(
            detect_edited_word_pair("Bok zagrib prijatelju", "Bok Zagreb prijatelju"),
            Some(("zagrib".to_string(), "Zagreb".to_string()))
        );
        assert_eq!(detect_edited_word_pair("one two", "one two three"), None);
    }
}
