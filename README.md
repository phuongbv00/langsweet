# qTranslate

A desktop translator for **macOS, Windows and Linux**: **select text in any app → press ⌥T / Alt+T → the translation streams into a popup right next to the pointer.**

- Works with a **Claude API key** (default `claude-haiku-5-5`: fast and cheap; switch to Sonnet 5.5 / Opus 5.5 or enter any model ID).
- Or any **OpenAI-compatible** server: OpenAI, OpenRouter, Ollama, LM Studio…
- Provider **profiles** (service, base URL, API key) are managed in Settings → Profiles. Each feature (Selection, Screenshot) picks a profile and its own model, e.g. a cheap model for selections and a stronger one for screenshots, or a separate key per feature.
- Automatic language detection: foreign text → your language (Vietnamese by default), text already in your language → English. Change it in Settings, or pick a target language right in the popup.
- Single words come with pronunciation, part of speech, meanings and examples.
- Markdown in the translation is rendered; Copy keeps the raw Markdown.
- **Replace** pastes the translation over the selected text in the app it came from (⌘↩ / Ctrl+Enter).
- Light, dark or follow-the-system theme (Settings → General → Appearance). The windows look the same on every OS.
- API keys are stored in the OS credential store: macOS Keychain, Windows Credential Manager, or Secret Service (GNOME Keyring / KWallet) on Linux.

Built with [Tauri 2](https://tauri.app), Rust, React and [shadcn/ui](https://ui.shadcn.com).

## Install

Download the installer for your OS from the [Releases](https://github.com/phuongbv00/qtranslate/releases) page, or build from source below:

| OS | Architectures | Files |
|---|---|---|
| macOS | Apple Silicon (arm64) | `.dmg` |
| Windows | x64, ARM64 | `.msi` / `-setup.exe` (ARM64: `-setup.exe` only) |
| Linux | x64, arm64 | `.AppImage` / `.deb` / `.rpm` |

Intel Macs are not built by CI; build from source on one.

The builds are not signed with an Apple Developer ID or a Windows code-signing certificate yet, so macOS and Windows warn before the first launch: see [Opening an unsigned build](#opening-an-unsigned-build).

On first launch Settings opens on **Profiles** → add a profile → paste your API key. In the **Selection** (and **Screenshot**) tab, pick that profile and **Test connection**; "Add profile" there takes you to Profiles too.

Upgrading from 0.4 or earlier keeps everything as it was: the old Claude and OpenAI-compatible settings become two profiles with the same stored keys, and every feature uses the one you had selected, with the same model. From then on each feature's model is set independently.

### macOS
macOS 13+. macOS asks for **Accessibility** access: enable qTranslate in System Settings → Privacy & Security → Accessibility (needed to read the selected text).

### Windows
Windows 10/11. The shortcut copies the selection with Ctrl+C and restores your clipboard afterwards.

### Opening an unsigned build

**macOS**
1. Drag qTranslate from the `.dmg` to Applications and open it. When macOS says it cannot verify the app, click **Done**.
2. Open **System Settings → Privacy & Security**, scroll to **Security**, click **Open Anyway** next to the qTranslate message, confirm with your password, then click **Open**. On macOS 13–14 you can instead right-click the app → **Open** → **Open**.
3. If macOS says the app **is damaged and can't be opened**, remove the quarantine flag and open it again:
   ```bash
   xattr -dr com.apple.quarantine /Applications/qTranslate.app
   ```
4. After each update, macOS sees the unsigned new version as a different app: in **Accessibility** (and **Screen Recording**), remove qTranslate with **–** and enable it again.

**Windows**
1. If the browser warns about the download, choose **Keep** (Edge: **⋯ → Keep → Show more → Keep anyway**).
2. When **Windows protected your PC** (SmartScreen) appears, click **More info → Run anyway**.
3. With **Smart App Control** on (Windows 11), unsigned apps are blocked outright. The only way around it is to turn Smart App Control off in Windows Security → App & browser control; on many Windows 11 versions it cannot be turned back on without reinstalling Windows.

**Linux**: no prompts. Make the AppImage executable first: `chmod +x qTranslate_*.AppImage`.

### Linux
qTranslate reads the PRIMARY selection, so there is no need to copy first. The `.deb` depends on `libxdo3`.
- **X11**: the global shortcut works as on other systems.
- **Wayland**: apps cannot register global shortcuts. Bind a key to `qtranslate --translate` in your desktop's keyboard settings instead (GNOME: Settings → Keyboard → Custom Shortcuts; KDE: System Settings → Shortcuts).

## Usage

| Action | How |
|---|---|
| Translate the selection | Select text → **⌥T** / **Alt+T** (change in Settings → Selection) |
| Copy the translation | ⌘C / Ctrl+C in the popup or the Copy button |
| Replace the selection with the translation | ⌘↩ / Ctrl+Enter in the popup or the Replace button |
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
