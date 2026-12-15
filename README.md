# qTranslate

A desktop translator for **macOS, Windows and Linux**: **select text in any app → press ⌥T / Alt+T → the translation streams into a popup right next to the pointer.**

- Works with a **Claude API key** (default `claude-haiku-5-5`: fast and cheap; switch to Sonnet 5.5 / Opus 5.5 or enter any model ID).
- Or any **OpenAI-compatible** server: OpenAI, OpenRouter, Ollama, LM Studio…
- Automatic language detection: foreign text → your language (Vietnamese by default), text already in your language → English. Change it in Settings, or pick a target language right in the popup.
- Single words come with pronunciation, part of speech, meanings and examples.
- Markdown in the translation is rendered; Copy keeps the raw Markdown.
- Light, dark or follow-the-system theme (Settings → General → Appearance). The windows look the same on every OS.
- API keys are stored in the OS credential store: macOS Keychain, Windows Credential Manager, or Secret Service (GNOME Keyring / KWallet) on Linux.

Built with [Tauri 2](https://tauri.app), Rust, React and [shadcn/ui](https://ui.shadcn.com).

## Install

Download the installer for your OS from the [Releases](https://github.com/phuongbv00/qtranslate/releases) page, or build from source below:

| OS | Architectures | Files |
|---|---|---|
| macOS | Apple Silicon (arm64) | `.dmg` |
| Windows | x64, ARM64 | `.msi` / `-setup.exe` (ARM64: `-setup.exe` only) |
| Linux | x64, arm64 | `.AppImage` / `.deb` |

Intel Macs are not built by CI; build from source on one.

On first launch Settings opens → **Provider** tab → paste your API key → **Test connection**.

### macOS
macOS 13+. macOS asks for **Accessibility** access: enable qTranslate in System Settings → Privacy & Security → Accessibility (needed to read the selected text).

### Windows
Windows 10/11. The shortcut copies the selection with Ctrl+C and restores your clipboard afterwards.

### Linux
qTranslate reads the PRIMARY selection, so there is no need to copy first. The `.deb` depends on `libxdo3`.
- **X11**: the global shortcut works as on other systems.
- **Wayland**: apps cannot register global shortcuts. Bind a key to `qtranslate --translate` in your desktop's keyboard settings instead (GNOME: Settings → Keyboard → Custom Shortcuts; KDE: System Settings → Shortcuts).

## Usage

| Action | How |
|---|---|
| Translate the selection | Select text → **⌥T** / **Alt+T** (change in Settings → Selection) |
| Copy the translation | ⌘C / Ctrl+C in the popup or the Copy button |
| Change the target language for this translation | The "Source → Target" menu at the top of the popup |
| Close the popup | Esc or click outside |
| Open Settings | Tray / menu bar icon → Settings…, or launch qTranslate again |

## Build from source

Requirements: Rust (stable), Node.js 20+, and the [Tauri prerequisites](https://tauri.app/start/prerequisites/) for your OS (on Linux also `libxdo-dev`).

```bash
cd desktop
npm ci
npm run tauri dev                 # run in development
npm run tauri dev -- -- -- --preview-popup   # show the popup with sample content
npm run tauri build               # installers in desktop/target/release/bundle/
cargo test --workspace            # Rust tests
```

On macOS, `scripts/install.sh` builds, installs to /Applications and launches; `scripts/build-app.sh` only builds `build/qTranslate.app`. They sign with the first "Apple Development" certificate in your Keychain (or `APPLE_SIGNING_IDENTITY=…`). A stable signature keeps the Accessibility permission across rebuilds; with ad-hoc signing you have to remove qTranslate from the Accessibility list and grant it again after each rebuild.

## Architecture

```
desktop/
  crates/qtranslate-core/   # no Tauri: chat providers (Claude, OpenAI-compatible), SSE, prompts,
                            # language detection, translate() with wrong-language retry (unit tested)
  src-tauri/src/
    app/                    # shell: settings, credential store, tray, windows, global shortcuts, jobs
    features/               # one module per feature, each implementing the `Feature` trait
      selection/            # read the selection (per OS), popup window, commands
  src/
    windows/                # one entry per window: popup/, settings/
    features/               # per-feature UI; registry.ts adds each feature's Settings tab
    components/ui/          # shadcn/ui
```

A feature contributes its own shortcuts, tray items, CLI flags, settings section, events (`selection://…`) and commands (`selection_…`), so new features — such as the planned live meeting translation — plug in without touching the selection feature.

## License

MIT — see [LICENSE](LICENSE).
