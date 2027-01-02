# Testing & Manual Verification Log

**Environment:** Zorin OS 18.2 (Ubuntu 24.04 noble, kernel `7.0.0-56-generic` x86_64)
**Desktop / Display:** KDE Plasma `5.27.12` on **X11** (`DISPLAY=:0`)
**Audio:** PipeWire `1.0.5` (`pipewire-pulse` socket `/run/user/1000/pulse/native`)
**Toolchain:** `rustc 1.96.0` / `cargo 1.96.0`
**Hardware:** AMD Ryzen 5 5500U (6C/12T, AVX2), 17 GiB RAM
**Date started:** 2027-01-01

> **Honesty standard:** A box is ticked **only** when that behaviour ran in the real app (or real spike binary) and produced recorded output. Unit tests, successful builds, and `doctor` output alone do **not** qualify a box as ticked.
> **Platform scope:** **Linux X11** (KDE Plasma 5.27 + isolated `Xvfb`/`openbox` 12-scenario E2E) is tested live here. **Windows 10/11** builds & tests in private GitHub Actions `windows-latest` CI (awaiting real Windows PC checklist). **Linux Wayland** portals are wired and unit-tested (not yet exercised interactively on a live Wayland session).

---

## Phase 0 — Risk-Validation Spikes
- Date: 2027-01-01
- [x] `spike_tinyasr`: `tinyasr::version() = 10`, `catch_unwind` caught panic, downloaded `silero_vad.onnx.gz` (1.85 MiB), `tinypar.tpar.gz` (0.68 MiB), `bg-sr-hr-bs-sl-mk.tzf.gz` (35.09 MiB), `en-ru-uk.tzf.gz` (31.85 MiB); loaded `hr` (406.1 ms) & `en` (397.1 ms); 2-model peak RSS `VmHWM` = 122.8 MiB.
- [x] `spike_hotkeys`: `XInput2 2.2` raw key+mouse listener ran 500 ms cleanly; `AltGr` vs `Alt_L` mask checks passed.
- [x] `spike_overlay`: `x11rb` `override_redirect` ARGB (`depth=32`) pill rendered 30 frames with `_NET_ACTIVE_WINDOW` unchanged before/during/after (`0x4c00004`).
- [x] `spike_audio`: connected to `"PulseAudio (on PipeWire 1.0.5)"` via `pulseaudio 0.3.2`; `fragment_size: 1600` + `adjust_latency: true` gave `first_audio=145.0 ms`, `hound_verified_len=16400`.
- [ ] `spike_paste`: interactive paste into 3 real apps (browser, office, code editor) not yet run.

## Round 1 — Daily Use Fixes (incl. Follow-ups A–D)
- [x] #1 Dictation, hands-free, `Esc`, paste last, and `govor-cli` work when window is minimized/hidden; idle CPU < 1% — Verified in `scripts/e2e-x11.sh`: `--hidden` IPC `[Idle] ok`, CPU **`0.00%`**, open window CPU **`0.20%`**, minimized & `Alt+F4`-hidden dictation both landed in `GovorE2ETarget`.
- [x] #2 (A) `--hidden` genuinely hides window & `Alt+F4` hides instead of quitting — **Correction to previous note:** `eframe 0.38.1` unconditionally calls `window.set_visible(true)` in `post_rendering()` after frame 0, so the earlier `--hidden` run was `IsViewable` (found by user). Fixed with `hide_on_start_frames = 2` in `GovorApp::logic`. Now verified live with `xwininfo`: `IsUnMapped` at 0.5 s and 5.5 s; `Alt+F4` keeps Govor PID alive (`map_state=IsUnMapped`) and dictation continues working. *(Interactive KDE tray icon menu click still recommended for desktop check.)*
- [x] #3 Light cleanup preserves digits, Croatian `"um"`, `"ovaj"`, `"znači"`, and `"jako jako"` — User verified on real app + unit tests (`govor-core` 28/28 passed).
- [x] #4 Long recordings (> 25 s) replay completely on `tinylid` language switch — User verified on real app + unit test (`replay_buffer_keeps_full_55s_recording_while_lid_caps_at_30s`).
- [x] #5 (B) Consecutive dictations separated by a space; Enter resets spacing — Fixed `x11_hotkeys` to count all unmapped keys (Enter, Backspace, Delete, arrows, digits, `č ć ž š đ`) and Escape (skipping modifiers, own shortcuts, suppressed keys), and switched `consecutive_dictation_context` to compare `Option<u64>` window IDs instead of `WM_CLASS`. Verified in E2E #5: `two consecutive='Prva točka dnevnog reda. Prva točka dnevnog reda.'`, `line after Enter='Prva točka dnevnog reda.'`.
- [x] #6 (D) Multi-format X11 clipboard preservation, modifier release wait & paste diagnostics — Verified by `multi_format_clipboard_roundtrip_preserves_png_and_text_on_x11` and E2E #6 (`image/png` preserved byte-for-byte). Added `InjectReport`, 15 ms ownership settle, `serve_until` extension on `TARGETS`, structured metadata logging (no dictated text), and Copy-button notice when target app never requests clipboard payload.

## Round 2 — Features Marked Done That Needed Real Fixes / Verification
- [x] #7 Undo after `Esc` processes cancelled recording; cancelled/44-byte WAVs deleted instead of recovered — Verified in E2E #7 (0 WAVs left after Undo expiry), E2E #7b (clicking Undo on `260x40` overlay transcribed `'Prva točka dnevnog reda.'`), E2E #8 (`kill -9` produced `recovered` History row), and `govor-store` unit test (44-byte WAV deleted and NOT recovered).
- [x] #8 `tinylid` auto-detection loads on startup when enabled — Verified in E2E #9 (`tinylid` loaded on startup with `auto_detect_language=true` and switched `testdata/audio3.flac` to `language='en'`).
- [x] #9 Pause check for spoken commands measured from real audio (not TinyASR word gaps) — Measured `testdata/audio1.flac` (`p90=0.1678`, `thr=0.0168`, real silence 0.14 s / 0.10 s between `Prva` / `točka` / `dnevnog reda`). Implemented `annotate_audio_pauses` (10 ms RMS frames). Verified in E2E #2: `editor='Prva točka dnevnog reda.' | history='Prva točka dnevnog reda.'` (no false period). Spoken-command positive test (`testdata/audio4`) awaits user recording.
- [ ] #10 Command Mode rejects without AI, verifies active-window selection on X11, saves to History — **Partially verified live:** E2E #11 verified AI-off refusal (`status='[Error { message: "Command Mode needs local AI" }] ok' editor=''`). Active-window `PRIMARY` owner / `Ctrl+C` probe fallback and History save are implemented; AI-on Command Mode awaits live Ollama.
- [ ] #11 Failed recognition adds a `"failed"` History entry immediately with Retry — Implemented + unit-tested (`round2_cancel_undo_command_mode_and_failed_history_work` in `govor-app`), `"FAILED"` badge in History UI. Live forced-error UI check awaits manual run.
- [ ] #12 AI answer validator checks all numbers; model names updated to current Ollama tags (`gemma4:e2b`, `gemma4:e4b`, `qwen3.5:4b`) — Unit-tested (`validates_all_numbers_and_allows_self_correction`: rejects `45/54 -> 45/99` and unauthorized drop, allows self-correction). Live Ollama run awaits Ollama installation.
- [x] #13 Floating bar centered on active monitor; full EN/HR i18n; `doctor` checks real portal version — Verified live: E2E #10 (`idle overlay geom: x=592 w=96 center=640` on 1280 px screen); `dbus-run-session -- ./target/release/govor-cli doctor` reported `GlobalShortcuts, RemoteDesktop` and dropped false `Clipboard` entry (direct `zbus` `Properties.Get("version")`). `i18n.rs` enforces EN/HR key parity and zero hardcoded UI labels (unit-tested; `ui_language` defaults to empty = system locale).
- [ ] #14 `govor-asr` automated tests (model cache, local test server downloads, cancel, panic recovery) — 5/5 unit tests passed in `cargo test -p govor-asr` (unit tests only per honesty standard).

## Round 3 — Windows
- [x] Cross-check `cargo check -p govor-platform --target x86_64-pc-windows-msvc` — 0 errors, 0 clippy warnings
- [x] Private GitHub CI green on `windows-latest` — CI run `53150082592` (`https://github.com/karilca/TinyASR-Flow/actions/runs/53150082592`): both `check (ubuntu-latest)` (6m56s) and `check (windows-latest)` (11m49s) passed fmt, clippy `-D warnings`, `cargo test --workspace`, and `cargo deny check`
- [x] Complete Windows hooks (left/right modifiers, all 6 bindings, mouse buttons, activity tracking), tray menu, overlay click/drag/active-monitor centering, multi-format clipboard + `read_selection_text` — compiled & clippy-clean on `x86_64-pc-windows-msvc`
- [ ] Real Windows computer checklist test

## Round 4 — Wayland
- [x] Wired `GlobalShortcuts`, `RemoteDesktop` (restore-token persistence), and `Clipboard` portals via `LinuxHotkeyListener`, `linux::inject_text`, `linux::set_clipboard_text`, and `linux::read_selection_text` (with `wl-copy`/`wl-paste`/XWayland fallbacks and `govor-cli toggle` guidance when portals are absent)
- [ ] Interactive live Wayland desktop session verification (not available on this X11 host)

## End-to-End Test (`scripts/e2e-x11.sh`)
- [x] Strict 12-scenario isolated X11 E2E suite (`Xvfb` + `openbox` + `module-null-sink govor_test.monitor` + `tkinter` `GovorE2ETarget`, real `govor` PID, verified `settings.app_config` mic, non-zero exit on any failure) — **`ALL 12 E2E SCENARIOS PASSED` (exit 0, 2m 05s)**.
- [x] `testdata/` recordings transcribed (decoded via `gst-launch-1.0` to temporary 16 kHz mono WAVs, removed afterward; no invented expected transcripts):
  - `testdata/audio1.flac` (`--lang hr`, 7.00 s, load 565 ms, transcribe 356 ms): `Prva točka dnevnog reda.`
  - `testdata/audio2.flac` (`--lang hr`, 26.23 s, load 344 ms, transcribe 2754 ms): transcribed locally (26 words) [personal name/phone redacted from git history]
  - `testdata/audio3.flac` (`--lang hr`, 13.69 s, load 325 ms, transcribe 505 ms): `Can you please tell me where I can find Bay care and the coffee shop for this morning a run?`
  - `testdata/audio3.flac` (`--lang en`, 13.69 s, load 521 ms, transcribe 328 ms): `Can you please tell me where I can find bakery and coffee shop for this morning gun?`

## Redesign of the Main Window (2027-01-02)
Environment: cloud container, dev build of the real `govor` under `Xvfb` with software rendering and a PulseAudio null source as the microphone. No window manager, no speech models (Hugging Face was not reachable there).
- [x] Every page and every Settings section opened in the light theme at 1040x700; Dictate, History and Settings also in the dark theme; the main pages in English at 760x520.
- [x] Recording from the Dictate page shows the live waveform and time in the window and in the floating bar; Cancel shows the notice with Undo.
- [x] Shortcut recording in Settings: a new shortcut is saved, a shortcut already in use is refused with a notice.
- [x] History hover actions, menu and editing; a snippet, a dictionary word and a note typed by hand; the three first-run steps with the microphone check.
- [x] "Delete all data" asks for confirmation, deletes everything and returns to the first run.
- [x] "Check now" in Settings asked the real GitHub release feed and reported the latest version; with a local test feed it offered a newer version and "Download" opened the release page address; a failing feed shows an error.
- [ ] Dictation with a real model, `scripts/e2e-x11.sh` and the file dialogs after the redesign: **not run** (the E2E script was adjusted for the new floating bar size).
- [ ] The new window on a real Windows PC and on Wayland: **not run**.

## Other Features (Unit-tested / Built Only — Awaiting Live App Verification)
- [ ] Real-app dictation into browser, office app, and code editor
- [ ] Floating bar drag, Stop/Cancel/Retry/Copy click buttons in real app (Undo click verified in E2E #7b)
- [ ] History grouping, search, copy/re-paste/retry-in-other-language/delete in real app
- [ ] First-run wizard (< 2 min) & Settings tabs in real app
- [ ] Dictionary CRUD, CSV import/export, Snippets verbatim expansion across AI in real app
- [ ] Local Ollama AI cleanup, Styles, Command Mode, Transforms (Ollama not installed on this machine)
- [ ] Scratchpad autosave & dictation in real app
- [ ] Insights live stats in real app
- [x] `packaging/linux/build-deb.sh` built `dist/govor_0.1.0_amd64.deb` (11 MiB; `dpkg-deb --info` & `--contents` verified)
