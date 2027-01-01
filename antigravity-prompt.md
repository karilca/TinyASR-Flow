# Build "Govor": a local voice dictation app in Rust for Windows and Linux

You are the lead Rust engineer on this project. Build a desktop app that does what Wispr Flow (https://wisprflow.ai) does, with all speech recognition running on the user's computer through the open-source TinyASR library.

The core experience: hold a key in any app, speak, release, and clean text appears at the cursor in under a second.

`Govor` is a working name. Keep it in one constant so it can be renamed.

The TinyASR integration guide is in this workspace (`docs/tinyasr-integration.md`, or the attached guide file). Read all of it before planning.

---

## 1. How to work

1. Use Planning mode. Your first output is a plan, not code. Section 12 says exactly what it must contain.
2. Before Phase 0, create `AGENTS.md` in the repo root with the rules from sections 2, 3 and 10 in short form. Keep it under 20 KB, because longer rule files get truncated. Save this whole prompt as `docs/SPEC.md` and refer to it from `AGENTS.md`.
3. Work one phase at a time (section 9). At the end of each phase, run its checks, show me a walkthrough with real command output and screenshots, commit, and stop until I approve.
4. Look up crate versions and APIs on docs.rs or in the crate source before using them. Do not rely on memory for `windows`, `eframe`, `ashpd`, `cpal` or any Wayland protocol.
5. Be exact about what you tested. You run on one operating system, so the other one is "compiles in CI, not tested by hand" until I confirm it. Never write "works on Linux" or "works on Windows" without having run it there.
6. No stubs, `todo!()`, fake data or buttons that do nothing in a phase you call finished. If something cannot be done on a platform, say so and show that in the app.
7. Make ordinary engineering decisions yourself and record them in `docs/DECISIONS.md`. Ask me only when a choice changes what the user gets, adds a cloud dependency, or breaks a rule in section 2.

## 2. Rules that always apply

- **All Rust.** Application code and UI are Rust. No Electron, Tauri, WebView, JavaScript, Python or bundled browser. The only bundled C code allowed is SQLite through `rusqlite`. Ask before adding anything else that needs a C or C++ compiler.
- **Local by default.** Audio and text never leave the computer. The only network calls are downloading models, checking for app updates (can be turned off), and a local AI server on `127.0.0.1` if the user enables it. No telemetry, no account.
- **Never lose a dictation.** Write audio to disk while recording. If recognition, AI cleanup or pasting fails, the text or audio is still in History with a Retry or Copy button.
- **AI is optional.** Dictation must work fully with no language model installed. If AI cleanup fails or is slow, paste the uncleaned text.
- **Original product.** Use Wispr Flow only as a reference for behaviour. Do not copy its name, logo, icons, sounds, wording, screens or code.
- **No admin rights** needed to install or run normally.

## 3. TinyASR: verified facts

I checked these against the TinyASR source at commit `82df8aaa266baacd80f54f80459028dd24e55b31`. The guide explains the C API. **We use the Rust API directly**, so ignore its C, JNI and static library steps, and follow it for models, the version rule, languages and detection.

**Getting the library**
- **Do not run `cargo add tinyasr`.** Version 0.1.0 on crates.io is an older release whose `version()` is 9. Every entry in `models.json` needs 10, so it would find no usable models.
- **Do not use a Cargo git dependency.** The repository contains about 1.3 GB of models.
- Vendor only the source, at the pinned commit:

```bash
mkdir -p vendor/tinyasr && cd vendor/tinyasr
git init && git remote add origin https://github.com/dkaraush/tinyasr.git
git sparse-checkout set src include
git fetch --depth 1 --filter=blob:none origin 82df8aaa266baacd80f54f80459028dd24e55b31
git checkout FETCH_HEAD
# then delete vendor/tinyasr/.git and benchmark.*; keep LICENSE
```

- In the root `Cargo.toml`, add `exclude = ["vendor"]` to `[workspace]`, and this, or debug builds are about 30 times slower:

```toml
[profile.dev.package.tinyasr]
opt-level = 3
```

- Do not set `panic = "abort"`. A panic in the recognition thread must be caught, reported and recovered from.

**Using it.** This code compiles and runs against that commit:

```rust
use std::path::Path;
use tinyasr::{DEFAULT_BEAM, Models, Transcription, Word};

fn load(asr: &Path, vad: &Path, para: &Path) -> Result<Models, String> {
    let mut m = Models::load_file(asr, vad).map_err(str::to_owned)?;
    m.set_para_file(Some(para)).map_err(str::to_owned)?; // optional paragraphs
    m.set_threads(4); // physical (performance) cores, max 4
    Ok(m)
}

/// Runs on the ASR thread while the user is still speaking. `chunks`: 16 kHz mono f32, ends on key release.
fn dictate(m: &Models, lang: &str, hints: &[&str], chunks: impl Iterator<Item = Vec<f32>>) -> Result<Vec<Word>, String> {
    let mut t = Transcription::new(m, lang, DEFAULT_BEAM)?; // exactly one language code
    t.set_context_phrases(hints, 0.0); // 0.0 = default score; max 64 phrases
    let mut words = Vec::new();
    for pcm in chunks {
        t.push(&pcm);
        while let Some(piece) = t.next() { words.extend(piece); } // finished sentences, decoded early
    }
    t.finish();
    while let Some(piece) = t.next() { words.extend(piece); }
    Ok(words)
}

fn join(words: &[Word]) -> String {
    let mut s = String::new();
    for w in words {
        if !s.is_empty() && !w.join { s.push(' '); }
        s.push_str(&w.text); // "\n" and "\n\n" arrive as words with join = true
    }
    s
}
```

**How to use it well**
- **Final text comes from `Transcription`, fed during recording** as above. The text is the same as running it at the end, but the wait after release stays short. Measured on a 2-core server with 133 s of audio: 0.8 s after release, against 7.3 s when everything is processed at the end.
- **Live preview comes from `Session`** and is never the final text, because it is less accurate. It is also heavy (about 60% of real time on that server), so it is a setting, and it turns itself off with a notice if it falls behind. Pass a real `clock` in `Options`, and `low_cpu: true` on weak machines.
- `Session` and `Transcription` borrow `Models`, and `Session` is not `Send`. Let one dedicated ASR thread own all of them and talk to it over channels.
- Short silence around speech helps recognition. Keep recording 250 ms after key release.
- `set_context_phrases` is only a nudge, so correct dictionary words after recognition too.
- The model files name Serbian Latin `sr_latn`, while `models.json` says `sr-Latn`. Compare codes ignoring case, with `_` equal to `-`.
- Croatian (`hr`) and English (`en`) are in different model files. Switching between them means loading another model (about 0.3 s, about 120 MB of RAM each). Keep the two most recently used loaded.
- One recognition is in one language. Mixed Croatian and English in one sentence is not supported, so handle common foreign terms through the dictionary.

## 4. Architecture

A Cargo workspace:

| Crate | Contains |
|---|---|
| `core` | Pure logic with no OS calls: state machine, text pipeline, dictionary, snippets, styles, statistics. Fully unit tested. |
| `asr` | TinyASR wrapper, model manager (the guide's `resolve()` rule, downloads, updates), language detection. |
| `audio` | Microphone capture (`cpal`), resampling to 16 kHz mono (`rubato`), level meter, crash-safe recording file. |
| `platform` | Traits `Hotkeys`, `TextInjector`, `ActiveApp`, `SelectionReader`, `Overlay`, `Autostart`, with `windows` and `linux` modules. |
| `ai` | Trait `TextEngine` and a client for an OpenAI-compatible server on localhost. |
| `store` | SQLite with migrations: history, dictionary, snippets, notes, settings. |
| `app` | The UI (`eframe`/`egui`), tray icon and wiring. |
| `cli` | `transcribe file.wav --lang hr`, `doctor`, and `toggle`, `start`, `stop`, `cancel` for a running app. |

`doctor` prints the OS, desktop, display server, portals found, microphone, models and which hotkey and paste method will be used. Use the CLI to test your own work without a microphone or a screen.

**State machine** (in `core`, tested without hardware): `Idle → Recording(PushToTalk | HandsFree | Command) → Finalizing → Processing → Injecting → Idle`. Cancel and error are reachable from every state. The UI thread never blocks.

**Text pipeline, in this order:**
1. Join words.
2. Apply dictionary corrections.
3. Apply spoken commands and rule-based cleanup.
4. Replace snippet triggers with placeholder tokens.
5. AI cleanup and style, if enabled.
6. Expand the snippets. They must come out exactly as saved, which is why the AI never sees their content.
7. Fix the spacing and first capital letter around the cursor, if the surrounding text can be read.
8. Paste.

Store the raw text and the final text for every dictation.

## 5. Features

**Dictation**
- Push-to-talk: hold, speak, release. Hands-free: double-tap the same key or use its own shortcut, then press again to stop.
- `Esc` cancels, and the notice offers Undo. A press shorter than 0.3 s with no speech does nothing.
- "Paste last dictation" shortcut. Limit of 20 minutes with a warning at 19, then transcribe what was recorded.
- Optional start and stop sounds. The start sound plays only once audio is really arriving.
- Every shortcut can be changed, including mouse buttons, with conflict detection.

| Action | Windows default | Linux default |
|---|---|---|
| Push-to-talk | `Ctrl+Win` | `Ctrl+Alt+Space` |
| Hands-free | `Ctrl+Win+Space` | double-tap push-to-talk |
| Command Mode | `Ctrl+Win+Alt` | `Ctrl+Alt+C` |
| Paste last | `Alt+Shift+Z` | `Alt+Shift+Z` |

**Floating bar.** A small pill at the bottom centre of the active screen. Idle: thin and quiet, can be hidden. Recording: live waveform, language, stop and cancel buttons. Processing: subtle progress. Errors: one clear sentence and an action. It can be dragged, and it **never takes keyboard focus** from the app being typed in.

**Languages**
- All languages from `resolve()`, downloaded on demand, shown as the guide describes. Preselect Croatian and English on first run.
- One language selected: no detection. Several: follow section 4 of the guide exactly, including the probability thresholds and the fallback to the last language. Never add Serbian or Bosnian as a candidate just because they share Croatian's model file.
- Change language with one click on the bar or with a shortcut.

**Spoken commands**, from one data file per language. Ship Croatian and English:

| Result | English | Croatian |
|---|---|---|
| `.` `,` `?` `!` `:` | period, comma, question mark, exclamation point, colon | točka, zarez, upitnik, uskličnik, dvotočka |
| New line, new paragraph | new line, new paragraph | novi red, novi odlomak |
| Press Enter after pasting (off by default) | press enter | pritisni enter |
| Delete the sentence just spoken | scratch that | obriši to |

Some of these are also ordinary words ("točka dnevnog reda"). Treat a word as a command only when there is a pause around it, using the word timestamps, and test both cases. Spoken punctuation replaces automatic punctuation and never doubles it.

**Dictionary.** Words with exact spelling, and "heard as → write as" corrections matched on whole words. Croatian words change form, so allow several "heard as" forms per entry. Pass the 64 most relevant entries to `set_context_phrases`. Import and export CSV. When the user edits a dictation in History, offer to add the changed word.

**Snippets.** A spoken trigger expands to saved text of up to 4,000 characters, with line breaks.

**Cleanup levels**
- *None*: exactly what was recognized.
- *Light*: rules only, no AI. Removes filler sounds (um, uh, hmm, eee) and accidental repeats. Never removes real words such as "ovaj" or "znači".
- *Medium*: AI fixes grammar, removes fillers, applies self-corrections ("at 2, actually 3" → "at 3"; "u 2, ne, u 3" → "u 3") and formats spoken lists.
- *High*: AI also shortens and polishes.

The default is Light, or Medium once AI is set up. History has "Show original" and "Use original".

**Styles.** Formal, Casual or Very casual for each app group (personal messages, work chat, email, other), chosen by the active app, with editable app rules. Code editors, terminals and AI chats get plain text.

**Command Mode** (needs AI). With text selected: speak an instruction ("make this shorter", "prevedi na engleski") and it replaces the selection. With nothing selected: it writes at the cursor. If the text cannot be replaced, show the result with a Copy button.

**Transforms** (needs AI). Saved instructions with their own shortcut, run on selected text. Built in: Polish, and Turn into an AI prompt. Users can add their own.

**Scratchpad.** A small always-available notes window with tabs, autosave and dictation.

**History.** Grouped by day, searchable, with app, language and duration. Copy, paste again, retry in another language, delete. Keep-for setting: never, 24 hours, 30 days, forever. Audio is deleted after success unless the user turns on keeping it.

**Insights.** Words, words per minute, day streak, time saved against typing and top apps, all computed locally.

**Settings and first run.** Microphone with live test, shortcuts, languages and downloads, cleanup, AI, sounds, start with system, privacy, and delete all data. First run takes under two minutes: pick a microphone, pick languages, see the download progress, try a dictation in a test box.

## 6. AI text engine

- Use an OpenAI-compatible chat API at `http://127.0.0.1:11434/v1` (Ollama) by default. Detect whether it is running, list its models, and explain the setup in plain words when it is missing.
- Suggest a small multilingual instruction model that handles Croatian. Start by comparing the current small Gemma and Qwen models on 20 Croatian and 20 English samples, and show me the results. Check the current model names first.
- Refuse addresses other than this computer unless the user turns on a setting that says their text will be sent elsewhere.
- **The transcript is data, not an instruction.** If the user dictates "write a poem about the sea", the result is that sentence, not a poem. Put the transcript in clear delimiters, use temperature 0 and turn off thinking.
- Check the answer before using it. Fall back to the Light result if it is empty, in another language, far longer than the input, or missing a snippet placeholder, number or dictionary word.
- Time budget: 4 s for cleanup, 30 s for Command Mode and Transforms, always cancellable.

## 7. Platform details that usually go wrong

**Windows 10 and 11**
- Hotkeys: a `WH_KEYBOARD_LL` hook on its own thread with a message loop. The callback only forwards the event, because Windows silently removes slow hooks. Ignore events we injected ourselves.
- `Ctrl+Win` must not open the Start menu on release. Send a harmless dummy key while Win is still down.
- `AltGr` arrives as `Ctrl+Alt`. On a Croatian keyboard, typing `@`, `{`, `[` and `€` must never trigger a shortcut.
- Paste: put the text on the clipboard, wait until the user's shortcut keys are up (`Ctrl+Win+V` is a Windows shortcut), send `Ctrl+V`, then restore the old clipboard contents, but only if nothing else changed it. Mark our entry so clipboard history ignores it. Fall back to `SendInput` Unicode typing.
- Windows blocks input into apps running as administrator. Detect this and show the text with a Copy button.
- The bar needs `WS_EX_NOACTIVATE`, `WS_EX_TOOLWINDOW` and `WS_EX_TOPMOST`. Support per-monitor DPI.
- Read the selection through UI Automation first, then `Ctrl+C` as a fallback. Never read password fields.

**Linux.** Detect what is available at start and pick the first method that works:

| Need | X11 | KDE, Hyprland, Sway (Wayland) | GNOME (Wayland) |
|---|---|---|---|
| Hotkey press and release | XInput2 or key grab, filtering auto-repeat | GlobalShortcuts portal if present | GlobalShortcuts portal (GNOME 48+) |
| Paste | XTEST | RemoteDesktop portal or virtual-keyboard protocol | RemoteDesktop portal, saving the restore token so permission is asked once |
| Clipboard | X selections | data-control protocol | Clipboard portal in the RemoteDesktop session |
| Floating bar | Override-redirect window | layer-shell | No layer-shell: try an XWayland window, else tray icon and sound |

- If no method for press and release exists, offer toggle mode through `cli toggle`, which the user binds in their desktop settings. Direct `evdev`/`uinput` access is an opt-in fallback that explains the permission it needs.
- Terminals paste with `Ctrl+Shift+V`.
- GNOME does not tell apps which window is active, so styles use the default there. Say so in Settings.
- Use a StatusNotifierItem tray icon. Audio must work on PipeWire and PulseAudio.

## 8. Design and performance

**Look.** Calm, modern and compact, with its own identity. One accent colour, light and dark themes that follow the system, generous spacing, one good bundled open-licence font with full Croatian characters (č ć ž š đ), and smooth short animations. Define colours, spacing and type sizes once as theme tokens. It must not look like default egui. Full keyboard use and readable contrast. The interface is in English and Croatian, with every string in language files.

**Targets** on an ordinary 4-core laptop, release build:

| Measure | Target |
|---|---|
| Key press to recording | under 150 ms |
| Key release to pasted text, no AI | under 1 s, for any dictation length |
| CPU when idle | under 1% |
| Memory with one model loaded | under 300 MB |

Unload models after 10 idle minutes and load again on key press while audio is already being recorded. Log timings for every stage, but never log the dictated text.

## 9. Phases

**Phase 0: plan and risk tests.** Small throwaway programs that prove the risky parts on this machine: global press and release, paste into three different apps, a bar that does not take focus, and TinyASR transcribing a WAV. *Done when* each has a real result and the plan is updated with what you learned.

**Phase 1: it works end to end.** Hold key, speak, release, text appears. Model download with progress, resume and retry. Tray icon, single instance. CI on GitHub Actions builds and tests on `windows-latest` and `ubuntu-latest`. *Done when* I can dictate Croatian and English into a browser, an office app and a code editor.

**Phase 2: reliable.** Floating bar, hands-free, cancel and undo, paste last, History, recovery after a crash, all error messages. *Done when* killing the app during a recording loses nothing, and so does unplugging the microphone.

**Phase 3: languages and settings.** Full model manager, auto-detection, first run, settings, interface in two languages.

**Phase 4: text features.** Dictionary, snippets, spoken commands, Light cleanup.

**Phase 5: AI features.** Medium and High cleanup, styles, Command Mode, Transforms.

**Phase 6: finish.** Scratchpad, Insights, start with system, updates, visual polish. Installers: Windows per-user installer and portable `.exe`, Linux AppImage and `.deb`. README with screenshots, `THIRD_PARTY_LICENSES` including TinyASR (Apache-2.0) and Silero VAD (MIT).

**Phase 7: meeting notes, only if I ask for it.** Record the microphone and the system sound as two tracks, transcribe both, and label them "Me" and "Others". TinyASR cannot tell several speakers apart, so do not promise names. Summarize with the local AI. Show a clear recording indicator and a reminder to ask for consent.

## 10. Quality bar

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` and `cargo deny check` pass before every commit.
- No `unwrap()` or `expect()` outside tests and startup. `unsafe` only in `platform`, each with a `SAFETY` comment.
- Unit tests for the state machine, every pipeline step, `resolve()` (including the example from the guide), snippet protection, spoken commands in both languages, and "the transcript is not an instruction".
- Recognition tests run through the CLI on real recordings. Ask me for three short WAV files in Phase 0. Do not invent expected transcripts.
- For every phase, keep a short manual checklist in `docs/TESTING.md` with the OS, desktop and date of each run.
- Unsigned Windows apps trigger a SmartScreen warning. Mention it in the README and do not try to get around it.

## 11. Not included

Accounts, cloud sync, teams, billing, leaderboards, mobile apps, macOS, training models, and any cloud speech service. Do not build these or leave placeholders for them.

## 12. Your first reply

Do not write application code yet. Read the guide, check which operating system and desktop you are on, then give me:

1. A summary of the goal in five lines or fewer, so I can see you understood it.
2. The implementation plan, with files and crates for Phases 0 and 1 in detail and the later phases in outline.
3. Each main dependency with its current version, licence and reason.
4. The five biggest risks and how Phase 0 tests each one.
5. Anything in this document that is wrong, out of date or contradictory, with your suggested fix.
6. At most three questions, only if the answers change the plan.

Then stop and wait for my approval.
