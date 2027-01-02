# Govor

A local, all-Rust desktop voice dictation app for Linux and Windows powered by vendored **TinyASR** (Apache-2.0, commit `82df8aaa`, API v10) and **Silero VAD**.

Hold a global shortcut in any app, speak Croatian or English (or any model resolved from TinyASR's `models.json`), release, and clean text is pasted at the cursor in under 1 second (without AI).

## Key Guarantees

- **All Rust:** Main UI uses `eframe`/`egui`; the non-focus floating pill bar uses `tiny-skia` + `fontdue` inside native OS surfaces. Only bundled C code is SQLite via `rusqlite` (`bundled`).
- **Local by default:** Audio and dictated text never leave your computer. Network calls are limited to model downloads from Hugging Face, optional update checks (disableable), and an optional local OpenAI-compatible AI server on `127.0.0.1` (remote hosts blocked unless explicitly opted in).
- **Never lose a dictation:** Audio is streamed to crash-safe WAV files on disk during recording. Failures preserve the text or WAV in History with Retry/Copy.
- **AI is optional:** Dictation works completely with no LLM installed. Any AI failure, timeout, or validation failure falls back transparently to the Light result.
- **No admin rights required** to install or run normally.

## Features

- **Push-to-talk & Hands-free** (double-tap or dedicated shortcut), `Esc` cancel + Undo notice, `Alt+Shift+Z` Paste Last, 20-minute cap with 19-minute warning.
- **Non-focus floating pill bar** (draggable, live waveform, language badge, Stop/Cancel buttons, idle-hide option).
- **Languages & `tinylid` auto-detection** strictly following `docs/tinyasr-integration.md` `resolve()` and probability thresholds (`0.85` / `0.75` / `0.60`, final `>= 0.40`).
- **Text pipeline (8 stages):** word joining, exact + multi-form Croatian dictionary (top 64 hints to `set_context_phrases`, CSV import/export), pause-gated spoken commands (`assets/commands/{en,hr}.toml`), Light cleanup (removes pure fillers/repeats while preserving `"ovaj"` / `"znači"`), snippet placeholder protection (up to 4,000 chars), optional AI cleanup, verbatim snippet expansion, and cursor-context spacing/capitalization.
- **Optional local AI (`crates/govor-ai`):** Ollama (`http://127.0.0.1:11434/v1`) Medium/High cleanup, per-app Styles (plain text in code editors/terminals/AI chats), Command Mode, built-in & custom Transforms, strict prompt-injection delimiters, `temperature: 0.0`, thinking disabled, and output validator.
- **Dictate, History, Notes & Statistics:** a start page with the shortcut, live waveform and last dictation; day-grouped searchable History with crash recovery and Edit-to-Dictionary suggestions; autosaved Notes you can dictate into; and local words-per-day/WPM/streak/time-saved Statistics.
- **Light and dark theme** (follows the system or set by hand), shortcuts recorded by pressing them, and a three-step first run with a microphone check.
- **Localized UI:** English and Croatian (`assets/locales/{en,hr}.ftl`).

## Platform Support Matrix

| Capability | Linux X11 | Linux Wayland (KDE/Hyprland/Sway) | Linux GNOME Wayland | Windows 10/11 |
|---|---|---|---|---|
| Global hotkeys | XInput2 (key + mouse, auto-repeat filter) | `GlobalShortcuts` portal (keyboard only) | `GlobalShortcuts` portal (GNOME 48+) | `WH_KEYBOARD_LL` (ignores injected, Start-menu mask) |
| Paste | `XTEST` (`Ctrl+Shift+V` in terminals) | `RemoteDesktop` portal | `RemoteDesktop` portal | Clipboard + `SendInput` (`KEYEVENTF_UNICODE` fallback) |
| Floating bar | `override_redirect` ARGB (`tiny-skia`) | XWayland / tray fallback | XWayland / tray + sound | `WS_EX_NOACTIVATE \| WS_EX_LAYERED` |
| Active app styles | `_NET_ACTIVE_WINDOW` / `WM_CLASS` | X11/XWayland best-effort | Default style (compositor hides active window) | Foreground exe |

### Tested Platforms (Honest Scope)
- **Tested on:** Zorin OS 18.2 (Ubuntu 24.04), KDE Plasma `5.27.12`, **X11**, PipeWire `1.0.5` (`pipewire-pulse`), plus strict 12-scenario `Xvfb`/`openbox` E2E suite (`scripts/e2e-x11.sh`).
- **Windows 10/11:** complete hooks, tray menu, overlay click/drag/centering, multi-format clipboard, selection reader, and per-user MSI; verified via `x86_64-pc-windows-msvc` cross-check and private GitHub Actions `windows-latest` CI (awaiting live Windows PC checklist).
- **Linux Wayland:** `GlobalShortcuts`, `RemoteDesktop` (restore-token persistence), and `Clipboard` portals wired with `wl-copy`/`wl-paste`/XWayland fallbacks; compiled & unit-tested (not yet exercised interactively on a live Wayland session).
- **Live Ollama AI benchmark:** not executed on this machine (Ollama is not installed). See [docs/AI_BENCHMARK.md](docs/AI_BENCHMARK.md).

### Windows SmartScreen Notice
Unsigned Windows executables trigger a Windows SmartScreen warning on first run. Govor does **not** attempt to bypass or suppress SmartScreen. Review the source or build locally with Cargo if desired.

## Build & Run

```bash
# Run diagnostics
cargo run -p govor-cli -- doctor

# Transcribe a WAV file offline
cargo run -p govor-cli -- transcribe sample.wav --lang hr

# Launch desktop app
cargo run -p govor-app

# Control running app (e.g. Wayland compositor shortcut binding)
govor-cli toggle
govor-cli start
govor-cli stop
govor-cli cancel

# Benchmark local Ollama models (20 Croatian + 20 English samples)
govor-cli bench-ai --endpoint http://127.0.0.1:11434/v1 --models gemma4:e2b,gemma4:e4b,qwen3.5:4b
```

## Quality Gates

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

## Packaging

- Linux `.deb`: `bash packaging/linux/build-deb.sh`
- Linux AppImage: `bash packaging/linux/build-appimage.sh`
- Windows per-user MSI: `wix build packaging/windows/govor.wxs` (CI: `.github/workflows/release.yml`)

## Licenses

Govor source code is dual-licensed under `Apache-2.0 OR MIT`. See [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md) for TinyASR (Apache-2.0), Silero VAD (MIT), Inter font (SIL OFL-1.1), SQLite (Public Domain), and Rust crate attributions.
