# LangSweet

A desktop translator for **macOS, Windows and Linux**: **select text in any app → press ⌥T / Alt+T → the translation streams into a popup right next to the pointer.**

- Works with a **Claude API key** (default `claude-haiku-5-5`: fast and cheap; or pick any model from the list your account offers).
- Or any **OpenAI-compatible** server: OpenAI, OpenRouter, Ollama, LM Studio…
- **AI services**: Claude, OpenAI, OpenRouter, or any OpenAI-compatible server such as Ollama or LM Studio (Custom). Add as many as you like in Settings → AI Service and switch between them with one click. Every feature uses the selected service, each with its own model; switching starts them on that service's lightest model (Claude Haiku, GPT Luna, DeepSeek Flash on OpenRouter).
- Automatic language detection: foreign text → your language (Vietnamese by default), text already in your language → English. Change it in Settings, or pick a target language right in the popup.
- Single words come with pronunciation, part of speech, meanings and examples.
- Markdown in the translation is rendered; Copy keeps the raw Markdown.
- **Replace** pastes the translation over the selected text in the app it came from (⌘↩ / Ctrl+Enter).
- Light, dark or follow-the-system theme (Settings → General → Appearance). The windows look the same on every OS.
- API keys are stored in the OS credential store: macOS Keychain, Windows Credential Manager, or Secret Service (GNOME Keyring / KWallet) on Linux.

Built with [Tauri 2](https://tauri.app), Rust, React and [shadcn/ui](https://ui.shadcn.com).

## Install

The current version is **0.1.13** ([release notes and all files](https://github.com/phuongbv00/langsweet/releases/tag/v0.1.13)). Download the file for your computer, or [build from source](#build-from-source):

| OS | Computer | Download |
|---|---|---|
| macOS 13+ | Apple Silicon (M1 and later) | [LangSweet_0.1.13_aarch64.dmg](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_aarch64.dmg) |
| Windows 10/11 | x64 (most PCs) | [LangSweet_0.1.13_x64-setup.exe](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_x64-setup.exe) or [LangSweet_0.1.13_x64_en-US.msi](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_x64_en-US.msi) |
| Windows 10/11 | ARM64 | [LangSweet_0.1.13_arm64-setup.exe](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_arm64-setup.exe) |
| Linux | x64 | [AppImage](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_amd64.AppImage) · [.deb](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_amd64.deb) · [.rpm](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet-0.1.13-1.x86_64.rpm) |
| Linux | arm64 | [AppImage](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_aarch64.AppImage) · [.deb](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet_0.1.13_arm64.deb) · [.rpm](https://github.com/phuongbv00/langsweet/releases/download/v0.1.13/LangSweet-0.1.13-1.aarch64.rpm) |

Intel Macs are not built by CI; build from source on one.

1. **Install it**
   - **macOS**: open the `.dmg` and drag LangSweet to Applications, then open it from there.
   - **Windows**: run the `-setup.exe` (or the `.msi`) and follow the steps.
   - **Linux**: one command downloads the latest package for your computer, installs it with everything it needs and opens it:
     ```bash
     curl -fsSL https://raw.githubusercontent.com/phuongbv00/langsweet/main/scripts/install-linux.sh | bash
     ```
     Or install the file you downloaded:
     ```bash
     sudo apt install ./LangSweet_0.1.13_amd64.deb      # Debian, Ubuntu
     sudo dnf install ./LangSweet-0.1.13-1.x86_64.rpm   # Fedora, RHEL
     ```
     (on arm64, use the `arm64.deb` / `aarch64.rpm` file instead.) The AppImage needs no installation (`chmod +x LangSweet_0.1.13_*.AppImage`, then run it).

   The builds are not signed with an Apple Developer ID or a Windows code-signing certificate yet, so macOS and Windows warn before the first launch: see [Opening an unsigned build](#opening-an-unsigned-build).
2. **Follow the Welcome window**, which opens the first time (later: tray icon → **Getting Started…**): it asks which language to translate into and lets you try a first translation. On macOS, click **Open System Settings** there and enable LangSweet in Privacy & Security → **Accessibility**, so it can read the text you select.
3. **Pick an AI service**: a new install translates right away with **LangSweet Free**, which needs no API key and has daily limits; the text you translate, including transcripts of live sessions, is sent through LangSweet's server to Anthropic (Claude). To use your own account instead, click **Add AI service** in Settings → **AI Service**, pick the type (Claude, OpenAI, OpenRouter, or Custom for a server such as Ollama), paste its API key and click **Add**: "Connected" means it worked. Then select it in the list. For Custom, also pick a model for each feature under **Models**.
4. **Translate**: select text in any app and press **⌥T** (macOS) or **Alt+T** (Windows, Linux).

LangSweet lives in the menu bar (macOS) or the system tray (Windows, Linux); open Settings from its icon.

### Windows
The shortcut copies the selection with Ctrl+C and restores your clipboard afterwards.

### Opening an unsigned build

**macOS**
1. Drag LangSweet from the `.dmg` to Applications and open it. When macOS says it cannot verify the app, click **Done**.
2. Open **System Settings → Privacy & Security**, scroll to **Security**, click **Open Anyway** next to the LangSweet message, confirm with your password, then click **Open**. On macOS 13–14 you can instead right-click the app → **Open** → **Open**.
3. If macOS says the app **is damaged and can't be opened**, remove the quarantine flag and open it again:
   ```bash
   xattr -dr com.apple.quarantine /Applications/LangSweet.app
   ```

Every release is signed with the same LangSweet certificate (not an Apple one, hence the warnings above), so updates keep the **Accessibility** and **Screen Recording** permissions.

LangSweet checks for a new version on its own (Settings → General → Updates, where it can be turned off). When one is out, the tray menu offers **Update to LangSweet …**: one click downloads it, checks its signature, installs it and restarts.

**Windows**
1. If the browser warns about the download, choose **Keep** (Edge: **⋯ → Keep → Show more → Keep anyway**).
2. When **Windows protected your PC** (SmartScreen) appears, click **More info → Run anyway**.
3. With **Smart App Control** on (Windows 11), unsigned apps are blocked outright. The only way around it is to turn Smart App Control off in Windows Security → App & browser control; on many Windows 11 versions it cannot be turned back on without reinstalling Windows.

**Linux**: no prompts. Make the AppImage executable first: `chmod +x LangSweet_*.AppImage`.

### Linux
LangSweet reads the PRIMARY selection, so there is no need to copy first, and Linux has no permission to grant.
- **Ubuntu and other GNOME desktops**: the shortcuts work right away. On Wayland, where apps cannot grab keys, LangSweet adds them to GNOME's own list (Settings → Keyboard → Custom Shortcuts, named "LangSweet: …") and keeps them in step with LangSweet's Settings. They stay in that list when you uninstall LangSweet: remove them there.
- **X11**: the shortcuts work as on other systems.
- **Other Wayland desktops**: bind keys to `langsweet --translate` and `langsweet --screenshot` in the desktop's keyboard settings (KDE: System Settings → Shortcuts).
- **Screenshots** (**Alt+S**): the desktop's own screenshot dialog opens; drag over the text and press Enter. The text is read on your computer, by [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR)'s models, which LangSweet downloads once from Hugging Face at its first launch (about 60 MB). They read Chinese, Japanese, Korean, English and other Latin-script languages, Russian and Thai; Vietnamese is read without many of its accents.

## Usage

| Action | How |
|---|---|
| Translate the selection | Select text → **⌥T** / **Alt+T** (change in Settings → Selection) |
| Translate part of the screen (macOS, Linux) | **⌥S** / **Alt+S**, then drag over it (change in Settings → Screenshot) |
| Translate live speech (macOS; what the Mac plays needs macOS 14.4) | **⌥L** opens a popup that shows what is said and its translation; again to stop (change in Settings → Live). Speech is recognized on your Mac: Japanese, Vietnamese, English, Spanish, Italian, Portuguese. LangSweet Free translates about half an hour a day |
| Review a live session, or get its recap | **Records** in the live popup or the menu bar: transcript, recording and your notes. They are kept on your Mac until you delete them (turn the recording off in Settings → Live); **Write recap** sends the transcript and notes to your AI service for a summary, decisions and tasks |
| Copy the translation | ⌘C / Ctrl+C in the popup or the Copy button |
| Replace the selection with the translation | ⌘↩ / Ctrl+Enter in the popup or the Replace button |
| Change the target language for this translation | The "Source → Target" menu at the top of the popup |
| Close the popup | Esc or click outside |
| Open Settings | Tray / menu bar icon → Settings…, or launch LangSweet again |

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

On macOS, `scripts/install.sh` builds, installs to /Applications and launches; `scripts/build-app.sh` only builds `build/LangSweet.app`. They sign with `APPLE_SIGNING_IDENTITY=…` if set, else the LangSweet release certificate if you have it in `~/.langsweet-signing/`, else the first "Apple Development" certificate in your Keychain, else ad-hoc. macOS keeps the Accessibility permission as long as the signature's certificate stays the same; with ad-hoc signing you have to remove LangSweet from the Accessibility list and grant it again after each rebuild.

## Architecture

```
desktop/
  crates/langsweet-core/   # no Tauri: chat providers (Claude, OpenAI-compatible), SSE, prompts,
                            # language detection, translate() with wrong-language retry (unit tested)
  crates/langsweet-ocr/    # text recognition for Linux: PaddleOCR's models, run with rten
  src-tauri/src/
    app/                    # shell: settings, credential store, tray, windows, global shortcuts, jobs
    features/               # one module per feature, each implementing the `Feature` trait
      selection/            # read the selection (per OS), popup window, commands
  src/
    windows/                # one entry per window: welcome/, popup/, settings/…
    features/               # per-feature UI; registry.ts adds each feature's Settings tab
    components/ui/          # shadcn/ui
```

A feature contributes its own shortcuts, tray items, CLI flags, settings section, events (`selection://…`) and commands (`selection_…`), so new features — such as the planned live meeting translation — plug in without touching the selection feature.

## License

LangSweet is open source under the **GNU Affero General Public License v3.0** ([AGPL-3.0-only](LICENSE)), Copyright (C) 2026 phuongbv00. You may use, change and share it, also commercially; if you distribute a changed version, or let people use one over a network, you must offer them its source code under the same license.

- Version 0.1.13 and earlier were released under the MIT license, which still applies to those versions.
- Third-party code, data and models keep their own licenses.
- The license does not cover the LangSweet name and logo: publish a changed version under another name and icon.
