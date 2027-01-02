# Engineering Decisions Log

## D-001: Linux Audio Backend — Pure-Rust `pulseaudio 0.3.2`
- **Context:** This Linux dev environment has PipeWire 1.0.5 (`pipewire-pulse` listening on `/run/user/1000/pulse/native`), no `libasound2-dev` headers installed, and `sudo` requires a password. Section 2 prefers all-Rust without extra C deps.
- **Decision:** Use `pulseaudio 0.3.2` (MIT, pure-Rust PulseAudio protocol client) on Linux for microphone capture, source listing, and chime playback against `pipewire-pulse` / PulseAudio. Use `cpal 0.18.2` (WASAPI) on Windows.
- **Trade-off:** Pure ALSA-only Linux systems without PipeWire/PulseAudio are not covered by the default Linux build; can be added behind an opt-in Cargo feature later if needed.

## D-002: Floating Pill Bar — Shared `tiny-skia` + `fontdue` Renderer in Native Surfaces
- **Context:** `eframe`/`winit` cannot create true X11 `override_redirect` windows or Wayland `wlr-layer-shell` surfaces, and cannot reliably prevent focus stealing across desktops.
- **Decision:** Keep `eframe`/`egui` for main windows (Settings, History, Dictionary, Snippets, Scratchpad, Insights) and implement `platform::Overlay` with native non-focus surfaces (X11 `override_redirect` via `x11rb`, Wayland `zwlr_layer_surface_v1` via `smithay-client-toolkit`, Win32 `WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED`) sharing one pure-Rust `tiny-skia` + `fontdue` renderer.
- **Approval:** Confirmed by user before Pre-Phase 0.

## D-003: Pure-Rust Gzip & OS Native TLS
- **Context:** `reqwest` default features pull `aws-lc-rs` (requires C/CMake compilation), and `flate2` default features can pull C zlib depending on configuration.
- **Decision:** Configure `reqwest = { default-features = false, features = ["native-tls", "json", "stream"] }` (uses system OpenSSL on Linux and SChannel on Windows) and `flate2 = { default-features = false, features = ["rust_backend"] }` (pure-Rust `miniz_oxide`).

## D-004: Tray Icon — `ksni` on Linux, `tray-icon` on Windows
- **Context:** `tray-icon` on Linux pulls GTK3 and libappindicator C dependencies.
- **Decision:** Use pure-Rust `ksni 0.4.0` (Unlicense, StatusNotifierItem over D-Bus) on Linux, and `tray-icon 0.29.0` (MIT OR Apache-2.0, Win32 `Shell_NotifyIconW`) on Windows.

## D-005: Vendored `tinyasr` at Commit `82df8aaa`
- **Context:** crates.io `tinyasr 0.1.0` is API version 9 (incompatible with `models.json` v10) and licensed GPL-3.0-or-later, while upstream commit `82df8aaa266baacd80f54f80459028dd24e55b31` is API version 10 and Apache-2.0. The git repo contains ~1.3 GB of model binaries.
- **Decision:** Sparse-checkout only `src`, `include`, `Cargo.toml`, `LICENSE`, `README.md`, `INTEGRATION.md`, `models.json` into `vendor/tinyasr/`. Exclude `vendor` from `[workspace]`, set `[profile.dev.package.tinyasr] opt-level = 3`, and enforce `panic = "unwind"` in the root workspace profile so ASR panics are recoverable via `std::panic::catch_unwind`.

## D-006: Bundled Open-License Font — Inter (SIL OFL-1.1)
- **Context:** UI and floating bar require a crisp sans-serif font with complete Croatian Latin Extended glyphs (`č ć ž š đ Č Ć Ž Š Đ`).
- **Decision:** Bundle `Inter-{Regular,Medium,SemiBold,Bold}.ttf` (SIL Open Font License 1.1) in `assets/fonts/` for both `egui` and `fontdue` overlay rendering.

## D-007: Workspace Edition
- **Context:** `vendor/tinyasr` uses `edition = "2024"`, and local toolchain is `rustc 1.96.0`.
- **Decision:** Use `edition = "2024"` across Govor crates (with `rust-version = "1.95"` to satisfy `eframe 0.38.1`).

## D-008: PulseAudio Low-Latency Fragment Sizing (Learned in Phase 0)
- **Context:** Default `pulseaudio::protocol::RecordStreamParams` produced 2102.2 ms startup-to-first-audio latency on `pipewire-pulse`.
- **Decision:** Always set `buffer_attr.fragment_size = 1280` (20 ms at 16 kHz mono f32le) and `flags.adjust_latency = true` on capture streams (measured 145.1 ms with `1600`, well under the 150 ms target) and keep the `pulseaudio::Client` connection alive across dictations.

## D-009: `ashpd 0.14.3` Feature Requirement
- **Context:** Enabling `remote_desktop` in `ashpd 0.14.3` without `screencast` fails to compile due to an internal `super::screencast` import.
- **Decision:** Include `"screencast"` alongside `"global_shortcuts"`, `"remote_desktop"`, and `"clipboard"` in `ashpd` workspace features.

## D-010: TinyASR `staticlib` Kept Unmodified
- **Context:** `vendor/tinyasr/Cargo.toml` defines `crate-type = ["rlib", "staticlib"]` and `[profile.release] panic = "abort"`. Cargo ignores `[profile.*]` on path dependencies, and Phase 0 verified `std::panic::catch_unwind` catches panics properly with zero build errors.
- **Decision:** Keep `vendor/tinyasr` completely unmodified from commit `82df8aaa266baacd80f54f80459028dd24e55b31`.

## D-011: Redesigned Main Window — Sidebar, Icon Font and Native File Dialogs
- **Context:** The first UI was a row of tabs with default egui controls. The user approved a full redesign (layout, palette, wording and functions) on 2027-01-02.
- **Decision:** Group pages in a left sidebar (Dictate, History, Notes / Dictionary, Snippets / Statistics / Settings), draw all controls from one set in `ui/widgets.rs` with the colours of `ui/theme.rs`, and use the same palette in the floating bar. Transforms stay inside Settings, "Local AI".
- **Dependencies:** `egui-phosphor 0.15.0` (MIT, icons as a font, no image decoding) and `rfd 0.18.0` (MIT, `xdg-portal` feature, so no GTK on Linux) for dictionary import and export.
- **Trade-off:** On Linux the file dialog needs a running XDG desktop portal with a file chooser.
