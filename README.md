<h1>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/govor-dark.svg">
    <img src="docs/images/govor-light.svg" alt="Govor" height="48">
  </picture>
</h1>

**Hold a shortcut, speak, let go. The text is pasted where your cursor is.**

Govor is a dictation app for Windows and Linux. It understands Croatian, English and other languages, and the recognition runs on your computer. There is no account and no tracking.

[Download](https://github.com/karilca/TinyASR-Flow/releases/latest) · [First dictation](#first-dictation) · [Privacy](#privacy) · [Build from source](#build-from-source)

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/dictate-dark.png">
    <img src="docs/images/dictate-light.png" alt="The Dictate page: the shortcut, the Start dictation button, the last dictation and earlier ones from today">
  </picture>
</p>

## Download

Get the latest version from [Releases](https://github.com/karilca/TinyASR-Flow/releases/latest).

| System | File |
|---|---|
| Windows 10 and 11, installer | `Govor-<version>-per-user.msi`, no admin rights needed |
| Windows 10 and 11, without installing | `Govor-portable.exe` |
| Debian, Ubuntu and related | `govor_<version>_amd64.deb` |

The Windows files are not signed, so SmartScreen may show a warning the first time. If you prefer, [build Govor yourself](#build-from-source).

## First dictation

1. Open Govor. Three short steps check your microphone, ask which languages you speak and let you try a sentence. Each language model is downloaded once and then works offline.
2. Click into any text field, in any app.
3. Hold the shortcut, speak, and let go.

| Action | Linux | Windows |
|---|---|---|
| Dictate while holding | `Ctrl+Alt+Space` | `Ctrl+Win` |
| Dictate without holding | press the shortcut twice | `Ctrl+Win+Space` |
| Cancel, with Undo | `Esc` | `Esc` |
| Paste the last dictation again | `Alt+Shift+Z` | `Alt+Shift+Z` |
| Edit selected text by voice (needs local AI) | `Ctrl+Alt+C` | `Ctrl+Win+Alt` |

To change a shortcut, open Settings, choose the shortcut and press the new keys.

## What it does

- **Dictate** shows the shortcut, live sound and your last dictation. A small floating bar does the same over other apps without taking focus.
- **History** keeps your dictations by day, with search. If recognition or pasting fails, the recording or text is waiting there.
- **Notes** save themselves, and you can dictate straight into them.
- **Dictionary** teaches Govor names and terms, including Croatian word forms. It can be imported and exported as CSV.
- **Snippets** turn a short spoken phrase into a longer text, such as an address or a signature.
- **Statistics** show words per day, speaking speed and time saved.

Govor removes sounds like "um", tidies spacing and understands spoken commands for punctuation and new lines. It can also recognize which of your languages you are speaking. The interface is in English and Croatian, in a light and a dark theme.

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/history-dark.png">
    <img src="docs/images/history-light.png" alt="The History page: dictations grouped by day, with a search field">
  </picture>
</p>

<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/statistics-dark.png">
    <img src="docs/images/statistics-light.png" alt="The Statistics page: time saved, a chart of words per day and the apps you dictate in most">
  </picture>
</p>

<sub>The dictations in these pictures are made-up examples.</sub>

### Local AI, if you want it

Dictation works fully without AI. If you run [Ollama](https://ollama.com), LM Studio or another local server, Govor can also fix grammar, match the style to the app you are writing in and rewrite selected text. If AI fails or is too slow, you get the plain text.

## Privacy

Audio and text stay on your computer. Govor uses the network only to:

- download language models, and the list of them, from Hugging Face,
- check for a new version when you ask it to, which you can turn off,
- talk to an AI server on your own computer, if you turn that on. A remote server stays blocked unless you allow it in Settings, and then dictated text is sent to it.

A recording is deleted as soon as dictation succeeds, unless you choose to keep it. History is kept for 30 days by default, and you can change that or delete everything in Settings.

## What works where

| | Linux, X11 | Linux, Wayland | Windows 10 and 11 |
|---|---|---|---|
| Global shortcuts | keyboard and mouse | keyboard, through the desktop portal (GNOME 48 or newer) | keyboard and mouse |
| Pasting | yes | through the desktop portal | yes |
| Floating bar | yes | through XWayland, otherwise tray icon | yes |
| Style by app | yes | where the app can be detected, not on GNOME | yes |

What has been tested so far:

- **Linux, X11:** used on Zorin OS 18.2 with KDE Plasma 5.27. The 12-scenario end-to-end test passed before the 0.2.0 redesign and has not been run again since.
- **Windows:** built and tested automatically on GitHub Actions. The full manual checklist is still open.
- **Linux, Wayland:** built and unit-tested, not yet tried in a live session.
- **Local AI:** unit-tested, not yet measured with a live Ollama server.

Details are in the [test log](docs/TESTING.md) and the [AI benchmark notes](docs/AI_BENCHMARK.md).

## Build from source

You need Rust 1.95 or newer. On Debian and Ubuntu, install the libraries first:

```bash
sudo apt install pkg-config libssl-dev libxkbcommon-dev libxkbcommon-x11-0 libgl1-mesa-dev libwayland-dev
```

```bash
cargo run --release -p govor-app                                    # start the app
cargo run --release -p govor-cli -- doctor                          # check the system, microphones and models
cargo run --release -p govor-cli -- transcribe sample.wav --lang hr # transcribe a WAV file
```

`govor-cli` also controls the running app, which is useful for binding your own shortcut on Wayland: `govor-cli toggle`, `start`, `stop` and `cancel`. To compare local AI models, run `govor-cli bench-ai`.

<details>
<summary>Packages</summary>

- Debian package: `bash packaging/linux/build-deb.sh`
- AppImage: `bash packaging/linux/build-appimage.sh`
- Windows installer: `wix build packaging/windows/govor.wxs`, see the [release workflow](.github/workflows/release.yml)

</details>

<details>
<summary>Checks before a commit</summary>

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

</details>

### How it is built

Govor is written in Rust, with no web view. Speech recognition is [TinyASR](docs/tinyasr-integration.md) with Silero VAD, the window is drawn with egui, and your data is in a local SQLite database. More is in the [specification](docs/SPEC.md) and the [engineering decisions](docs/DECISIONS.md).

## License

Govor is available under `Apache-2.0 OR MIT`, whichever you prefer. The licenses of TinyASR, Silero VAD, the Inter font, SQLite and the Rust libraries are in [THIRD_PARTY_LICENSES.md](THIRD_PARTY_LICENSES.md).
