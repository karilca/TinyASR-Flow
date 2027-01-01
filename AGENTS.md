# Govor — Agent & Engineering Rules

Full specification: [docs/SPEC.md](docs/SPEC.md).
TinyASR integration guide: [docs/tinyasr-integration.md](docs/tinyasr-integration.md).
Engineering decisions: [docs/DECISIONS.md](docs/DECISIONS.md).
Manual test log: [docs/TESTING.md](docs/TESTING.md).

## Core Invariants (Section 2)

- **All Rust.** Application code and UI are pure Rust (`eframe`/`egui` for main windows; `tiny-skia` + `fontdue` inside native non-focus `platform::Overlay` surfaces for the floating bar). No Electron, Tauri, WebView, JS, Python, or bundled browser. The only bundled C code allowed is SQLite through `rusqlite` (`bundled`).
- **Local by default.** Audio and dictated text never leave the computer. Network calls are only: downloading models from Hugging Face, optional app update checks (disableable), and a local AI server on `127.0.0.1` when enabled (non-localhost blocked unless explicitly opted in). No telemetry, no accounts.
- **Never lose a dictation.** Stream audio incrementally to disk during recording. If ASR, AI cleanup, or pasting fails, the text or WAV remains in History with Retry/Copy.
- **AI is optional.** Dictation works fully with zero LLM installed. If AI fails, times out, or fails validation, fall back to the uncleaned / Light result.
- **Original product.** Reference Wispr Flow only for workflow behavior. Never copy its name, logo, icons, sounds, wording, screens, or code. Keep the app name in one constant (`govor_core::APP_NAME`).
- **No admin rights** required to install or run normally.

## TinyASR Rules (Section 3)

- Never run `cargo add tinyasr` (crates.io 0.1.0 is v9 and GPL-3.0) and never use a Cargo git dependency (~1.3 GB repo).
- Use the vendored source in `vendor/tinyasr` pinned to commit `82df8aaa266baacd80f54f80459028dd24e55b31` (`version() == 10`, Apache-2.0).
- Root `Cargo.toml` must keep `exclude = ["vendor"]`, `[profile.dev.package.tinyasr] opt-level = 3`, and `panic = "unwind"` (never `panic = "abort"`).
- Final text always comes from `Transcription` fed during recording (plus 250 ms post-release tail). `Session` is strictly for optional live preview.
- Keep all `Models`, `Transcription`, `Session`, and `lid::Model` on one dedicated ASR thread; communicate over channels; catch panics with `std::panic::catch_unwind`.
- Compare language codes case-insensitively with `_` == `-` (`sr_latn` == `sr-Latn`).
- Follow `docs/tinyasr-integration.md` `resolve()` rule strictly (`version <= tinyasr::version()`).
- Never add unselected languages (e.g., `sr`/`bs`) to `tinylid` candidates just because they share `hr`'s model file.

## Quality Bar (Section 10)

- Before every commit, pass all four:
  1. `cargo fmt --check`
  2. `cargo clippy --workspace --all-targets -- -D warnings`
  3. `cargo test --workspace`
  4. `cargo deny check`
- No `unwrap()` or `expect()` outside tests and startup.
- `unsafe` is allowed **only** in `crates/govor-platform`, each block preceded by a `// SAFETY:` comment.
- No `todo!()`, `unimplemented!()`, stubs, fake data, or dead buttons.
- Never log dictated text (`tracing` logs durations, states, and metadata only).
- Be exact about what was tested. Never claim Windows or Wayland works by hand when only tested on Linux KDE/X11.
- Never invent expected transcripts for recognition tests; ask for real user WAVs when unavailable.
