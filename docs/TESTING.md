# Testing & Manual Verification Log

**Environment:** Zorin OS 18.2 (Ubuntu 24.04 noble, kernel `7.0.0-56-generic` x86_64)
**Desktop / Display:** KDE Plasma `5.27.12` on **X11** (`DISPLAY=:0`)
**Audio:** PipeWire `1.0.5` (`pipewire-pulse` socket `/run/user/1000/pulse/native`)
**Toolchain:** `rustc 1.96.0` / `cargo 1.96.0`
**Hardware:** AMD Ryzen 5 5500U (6C/12T, AVX2), 17 GiB RAM
**Date started:** 2027-01-01

> **Platform scope:** Only **Linux KDE Plasma 5.27 / X11** is tested by hand on this machine.
> **Windows 10/11** and **Linux Wayland (KDE/Hyprland/Sway/GNOME)** backends are marked *"compiles in CI, not tested by hand"* until verified on those systems.
> **Real speech WAVs:** User indicated WAV files will be supplied later. No expected transcripts have been invented; run `govor-cli transcribe <file.wav> --lang hr|en` once real recordings are available.

---

## Phase 0 — Risk-Validation Spikes
- Date: 2027-01-01 (Zorin OS 18.2 / KDE Plasma 5.27.12 / X11 / PipeWire 1.0.5)
- [x] `spike_tinyasr`: `tinyasr::version() = 10`, `catch_unwind recovery check: caught=true`, resolved 97 codes from `models.json`; downloaded `silero_vad.onnx.gz` (1.85 MiB), `tinypar.tpar.gz` (0.68 MiB), `bg-sr-hr-bs-sl-mk.tzf.gz` (35.09 MiB), `en-ru-uk.tzf.gz` (31.85 MiB). Loaded `hr` (`["bg", "sr", "sr_latn", "hr", "bs", "sl", "mk"]`) in **406.1 ms** and `en` (`["en", "ru", "uk"]`) in **397.1 ms**. Synthetic 2 s smoke: `hr` total=6.9 ms / post_release=0.8 ms; `en` total=6.5 ms / post_release=0.8 ms. **Peak RSS (`VmHWM`, both models loaded) = 122.8 MiB.** Real-speech accuracy awaits user WAV files.
- [x] `spike_hotkeys`: `AltGr` vs `Alt_L` mask checks PASS; `XInput2 2.2` raw key+mouse listener ran 500 ms cleanly; `org.freedesktop.portal.GlobalShortcuts` probe returned `available (interface version 1)`.
- [x] `spike_paste`: `XTEST 2.2` available; atoms `CLIPBOARD=369`, `UTF8_STRING=438`, `TARGETS=371`; active window `0x4c00004` (`WM_CLASS="antigravity-app / antigravity-app"`, `is_terminal=false`, chord `Ctrl+V`); terminal classifier + Croatian UTF-8 (`č ć ž š đ Č Ć Ž Š Đ — @{}[]€`) PASS. Note: manual interactive paste into 3 real apps (browser, office, code editor) pending interactive desktop test.
- [x] `spike_overlay`: `x11rb` `override_redirect` ARGB (`depth=32`) pill rendered 30 animated frames with `tiny-skia` + `fontdue` (`Inter-Regular.ttf`, Croatian `čćžšđ`) at `(840, 988)`; `_NET_ACTIVE_WINDOW` before=`0x4c00004`, during=`0x4c00004`, after=`0x4c00004` → **zero focus steal PASS**.
- [x] `spike_audio`: Connected to `"PulseAudio (on PipeWire 1.0.5)"` via pure-Rust `pulseaudio 0.3.2`; default source `alsa_input.pci-0000_04_00.6.analog-stereo` (48 kHz, 2 ch). Setting `fragment_size: 1600` (25 ms) + `adjust_latency: true` dropped start-to-first-audio latency from **2102.2 ms → 145.1 ms** (captured 16,400 samples, 1.02 s, RMS `0.43369`, `hound_verified_len=16400`).

## Phase 1 — End-to-End Dictation & CI
- Date: 2027-01-01 (Zorin OS 18.2 / KDE Plasma 5.27.12 / X11)
- [x] `govor-cli doctor` executed cleanly: TinyASR v10, Zorin OS 18.2 x86_64, KDE/X11, portals `GlobalShortcuts, RemoteDesktop`, XInput2 + XTEST + X11 CLIPBOARD + `override_redirect` pill, microphone `Family 17h/19h HD Audio Controller Analogni stereo (default)`.
- [ ] `govor-cli transcribe` real-speech accuracy verification awaits user WAV files.
- [ ] Interactive hold key → speak → release → paste into browser, office app, code editor awaits user microphone/WAV session.
- [x] Single-instance lock (`fslock`) + local IPC (`interprocess`) for `govor-cli toggle|start|stop|cancel|status`.
- [x] CI workflow `.github/workflows/ci.yml` configured for `ubuntu-latest` & `windows-latest` (Windows compiles in CI, not tested by hand on this Linux machine).

## Phase 2 — Reliable
- Date: 2027-01-01
- [x] Non-focus floating pill bar (`tiny-skia` + `fontdue`): X11 `override_redirect` (tested in Phase 0, zero focus steal), Win32 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED` + `UpdateLayeredWindow` (compiles in CI, not tested by hand), Wayland `GlobalShortcuts` / `RemoteDesktop` portal module + XWayland fallback (not tested by hand on Wayland).
- [x] Hands-free double-tap (350 ms), `Esc` cancel + Undo notice, Paste Last (`Alt+Shift+Z`), 20-min cap / 19-min warning (unit-tested in `govor-core`).
- [x] Start/stop chimes synthesized via PCM (`PlayStartChime` fires strictly after first audio chunk arrives — verified in `push_to_talk_full_cycle`).
- [x] History UI: day grouping, search, app/language/duration/RECOVERED badges, Copy, Paste again, Retry in another language (on retained WAVs), Show original / Use original, inline Edit, Delete, retention policy enforcement, orphaned WAV crash recovery banner.

## Phase 3 — Languages, Auto-Detection, Settings & i18n
- Date: 2027-01-01
- [x] Full `resolve()` model manager UI in Settings (`group_languages`, variant selector, shared-file badges, manifest refresh, hides speech rows if empty).
- [x] `tinylid` thresholds & fallback state machine unit-tested (`lid_thresholds_match_guide_section_4`, `lid_candidates_never_leak_shared_file_languages`) + `ensure_lid_ready` download & `AsrCommand::LoadLid` wired.
- [x] Persistent `Session` live preview with real monotonic `clock`, `low_cpu` toggle, and auto-disable on lag.
- [x] First-run wizard (`ui/first_run.rs`), full Settings tabs (`ui/settings.rs` incl. live mic meter, shortcut conflict detection, Wayland note, retention, double-confirmed Delete All Data).
- [x] EN/HR Fluent localization (`assets/locales/en.ftl`, `hr.ftl`) with automated key-parity unit test (`en_and_hr_locales_have_exact_key_parity`).

## Phase 4 — Text Features
- Date: 2027-01-01
- [x] Dictionary (exact + multi-form Croatian `"heard as → write as"`, top 64 hints to `set_context_phrases`, CSV import/export, Dictionary UI tab + History edit-to-dictionary prompt).
- [x] Snippets (up to 4,000 chars with line breaks, `⟪GOVOR_SNIPPET_N⟫` placeholder protection & verbatim Stage 6 expansion, Snippets UI tab).
- [x] Spoken commands (`assets/commands/en.toml`, `assets/commands/hr.toml`), word-timestamp pause gating (`"točka dnevnog reda"` literal vs paused `"točka"` -> `.` without doubling; `obriši to`/`scratch that`; opt-in `press enter`/`pritisni enter`).
- [x] Light cleanup removes fillers (`um`, `uh`, `hmm`, `eee`) & immediate repeats while preserving `"ovaj"` / `"znači"`.
- [x] Cursor-context spacing/capitalization & password-title/field exclusion (`read_primary_selection`, Win32 clipboard sequence-checked restore).

## Phase 5 — AI Features
- Date: 2027-01-01
- [x] `crates/govor-ai` OpenAI-compatible engine (`127.0.0.1:11434/v1` default), strict loopback-only URL guard unless `allow_remote_ai == true`.
- [x] Delimiter prompt (`<transcript_data>...</transcript_data>`, `temperature: 0.0`, `think: false`), `validator.rs` (empty, poem expansion, script drift, snippet placeholder, number, dictionary word checks), 4 s / 30 s timeouts.
- [x] In-process mock `127.0.0.1` HTTP integration tests pass (prompt-injection rejection, model list, remote-URL block, Command Mode).
- [x] Medium/High cleanup, per-app Styles rules editor (code/terminal/AI chat plain text, GNOME Wayland notice), Command Mode, Transforms (built-in `Polish` & `Turn into an AI prompt` + custom CRUD).
- [ ] Live Ollama Gemma vs Qwen benchmark: **not executed on this machine** (Ollama not installed); run `govor-cli bench-ai` once Ollama is available. See `docs/AI_BENCHMARK.md`.

## Phase 6 — Finish
- Date: 2027-01-01
- [x] Scratchpad UI (`ui/scratchpad.rs`: tabbed notes, SQLite autosave, Insert last dictation, dictation toggle, copy).
- [x] Insights UI (`ui/insights.rs`: dictations, words, avg WPM, day streak, estimated time saved vs 40 WPM, top apps bar breakdown).
- [x] Autostart (`govor-platform` XDG `.desktop` / Win32 HKCU Run) & optional update checker (`updater.rs`, `GOVOR_UPDATE_URL` env opt-in, `semver`, disableable).
- [x] Visual polish (`ui/theme.rs`: calm teal accent `#2DBE98`/`#0F9474`, light/dark palettes syncing with `ThemeMode::{System, Light, Dark}`, bundled `Inter-Regular` + `Inter-SemiBold` with full `č ć ž š đ` glyphs).
- [x] Packaging: `packaging/linux/build-deb.sh` executed on this machine → `dist/govor_0.1.0_amd64.deb` (**11 MiB**, `dpkg-deb --info` & `--contents` verified; release binaries `govor` 27 MiB, `govor-cli` 8.3 MiB). `build-appimage.sh`, `packaging/windows/govor.wxs`, and `.github/workflows/release.yml` created.
- [x] `README.md` (with honest Windows SmartScreen notice) and `THIRD_PARTY_LICENSES.md` (TinyASR Apache-2.0, Silero VAD MIT, Inter SIL OFL-1.1, SQLite Public Domain, 584 crates from `cargo metadata`).
- [x] Final quality & invariant audits passed: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (36/36 pass), `cargo deny check`, `cargo build --release --workspace`, `./target/release/govor-cli doctor`; zero `unsafe` outside `govor-platform`, zero `todo!()`/`unimplemented!()`, zero non-test `unwrap()`/`expect()`, zero dictated text logged, `panic = "unwind"` confirmed in dev & release.
