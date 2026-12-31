# AGENTS.md

This file provides guidance to AI coding agents working with code in this repository.

LangSweet is a tray/menu-bar desktop app (Tauri 2 + Rust + React/shadcn): select text in any app, press a global shortcut, and the LLM translation streams into a popup by the pointer. It targets macOS, Windows and Linux.

## Commands

All of these run from `desktop/`, which holds both the npm project and the Cargo workspace (`src-tauri` + `crates/*`).

```bash
npm ci
npm run tauri dev                              # run the app (Vite on fixed port 1420)
npm run tauri dev -- -- -- --preview-popup     # popup with sample content, no API call
npm run build                                  # tsc + vite build (the only frontend check; there is no JS linter or test runner)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p langsweet-core <test_name>      # one test in the core crate
cargo test -p langsweet <test_name>           # one test in the Tauri app crate
npm run tauri build                            # installers in desktop/target/release/bundle/
```

`server/` is a separate npm project: the Cloudflare Worker behind LangSweet Free (below). From there: `npm ci`, `npm run check` (types), `npm test`. Changes to it alone do not bump the app version; it also reads `prompts/`; `server/README.md` says how to run and deploy it.

CI (`.github/workflows/build.yml`) checks `server/`, runs `npm run build`, then clippy with `-D warnings`, then `cargo test --workspace` on Ubuntu, and builds installers for macOS arm64, Windows x64/arm64 and Linux x64/arm64. On a `v*` tag the builds attach their installers to that tag's release, and a final `publish` job publishes it once every build has succeeded (see Releasing below). Linux builds need `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`.

On macOS, `scripts/build-app.sh` builds `build/LangSweet.app` and `scripts/install.sh` builds, installs it to /Applications and launches it. macOS ties the Accessibility (and Screen Recording) permission to the signature's designated requirement, so signing decides whether a new build keeps it:
- Releases are signed with the self-signed "LangSweet Self-Signed" certificate. Its designated requirement is `identifier "io.github.phuongbv00.langsweet" and certificate root = H"d95b65…"`, the same for every build, so updates keep the permission. CI gets it from the secrets `LANGSWEET_SIGNING_P12` (base64 `.p12`) and `LANGSWEET_SIGNING_PASSWORD`; `scripts/signing-keychain.sh` imports it into a throwaway keychain and the build signs with `APPLE_SIGNING_IDENTITY="LangSweet Self-Signed"`. Tauri's own `APPLE_CERTIFICATE` import is not used: it only accepts certificates named like Apple's. A CI step fails the macOS build if the bundle is not signed with it.
- `scripts/build-app.sh` uses the same certificate when it is in `~/.langsweet-signing/` (`langsweet-signing.p12`, `p12-password.txt`), so a local build and a release share the permission; else the first "Apple Development" identity, else ad-hoc (the permission must then be granted again after each build). `APPLE_SIGNING_IDENTITY` overrides all of these.
- Without any identity (CI without the secrets, e.g. pull requests from forks) `bundle.macOS.signingIdentity: "-"` in `tauri.conf.json` signs the whole bundle ad-hoc. Without it only the executable is signed, the bundle fails `codesign --verify`, and macOS calls a downloaded copy "damaged".
- The certificate's private key exists only in that `.p12`, in the secrets and in the maintainer's backup. Losing it means a new certificate, and every user then grants the permission once more. Its `.p12` must use 3DES (export it with macOS's `/usr/bin/openssl`, LibreSSL): macOS's `security import` rejects the AES format of OpenSSL 3 and later.

In-app updates (`app/updater.rs`, tauri-plugin-updater) are signed with a second, separate key: a minisign key pair from `npx tauri signer generate`. Its public key is `plugins.updater.pubkey` in `tauri.conf.json`; the private key and its password are the CI secrets `TAURI_SIGNING_PRIVATE_KEY` and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (the maintainer keeps them in `~/.langsweet-signing/`: `updater.key`, `updater.key.pub`, `updater-password.txt`). With the secret, CI passes `--config src-tauri/tauri.updater.conf.json` (`createUpdaterArtifacts: true`; the CLI ignores `TAURI_CONFIG`), so each build also makes a `.sig` for its update file; without it (forks) no update files are made, and a tag build fails. Local builds never make them. Losing the private key means a new pubkey, and installed copies then cannot verify updates: users must download the next release by hand once.

### Versioning

Every commit that changes the app, a fix or a feature alike, bumps the patch version in the same commit: 0.1.0 → 0.1.1 → 0.1.2. The app changes often, so the minor version (0.1.x → 0.2.0) goes up only when the maintainer asks for it, never on your own judgement.

Changes that do not reach the app (docs, CI, scripts, tests only) keep the version. Several changes going out in one commit get one bump.

The version is in three files: `desktop/package.json`, `desktop/src-tauri/Cargo.toml` and `desktop/src-tauri/tauri.conf.json`. Update all three, then refresh the two lockfiles that record it, `desktop/package-lock.json` (`npm install --package-lock-only` from `desktop/`) and `desktop/Cargo.lock` (any `cargo build`), and commit them too.

### Releasing

A release ships the version that is already on `main` (every fix or feature bumped it, see Versioning); it never bumps the version itself. The tag must match that version, since the installers are named after it. With `V` set to it, e.g. `V=0.1.0`:

1. **README.** The "Install" section names the files of one version (`LangSweet_${V}_aarch64.dmg`, …) in its download table and commands: replace the previous version there. This is a docs commit, so no version bump. Push `main`.
2. **Wait for `main` to pass CI** (test and the five builds), and tag only a commit that passed:
   ```bash
   gh run watch "$(gh run list --branch main -L 1 --json databaseId --jq '.[0].databaseId')" --exit-status
   ```
3. **Tag the commit, push the tag, and create the draft release right away:**
   ```bash
   git tag -a "v$V" -m "LangSweet $V"
   git push origin "v$V"
   gh release create "v$V" --draft --verify-tag --title "LangSweet v$V" --notes ""
   ```
   Create the draft yourself, not CI. tauri-action has been refused when it tried to create a release ("Resource not accessible by integration") although the job had `contents: write`, and the cause was not found. When a draft for the tag already exists, tauri-action finds it and only uploads the installers, which works.
4. **Watch the tag's run.** CI builds the five targets and uploads 11 installers to the draft (`.dmg`, `.app.tar.gz`, `-setup.exe` ×2, `.msi`, `.AppImage` ×2, `.deb` ×2, `.rpm` ×2), each update file with its `.sig`. The `publish` job then writes `latest.json` from those signatures (`scripts/updater-manifest.sh`, which fails if one of the five targets has none) and publishes the release, which becomes the latest one; installed copies find it at `releases/latest/download/latest.json`:
   ```bash
   gh run watch "$(gh run list --branch "v$V" -L 1 --json databaseId --jq '.[0].databaseId')" --exit-status
   gh release view "v$V" --json isDraft,assets --jq '"draft=\(.isDraft) files=\(.assets|length) manifest=\(any(.assets[]; .name == "latest.json"))"'   # draft=false manifest=true
   ```
   If a build fails, nothing is published: re-run it with `gh run rerun <run-id> --failed` (then `publish` runs again), or fix the cause on `main`, delete the draft and the tag (`gh release delete "v$V" --cleanup-tag -y`), bump the patch version, and release that one.
5. **Check the README links**: each download link in the "Install" section should now answer 200.
6. **Delete the previous release and its tag**, so only the newest release stays. Do it only once the new one is published with its installers and `latest.json` (step 4), and say which one you delete:
   ```bash
   gh release list                                   # the new one is "Latest"
   gh release delete "v$OLD" --cleanup-tag -y && git tag -d "v$OLD"
   ```

Pushing and `gh` need a GitHub account with write access to `phuongbv00/langsweet` (`gh auth status` shows which account is active; `gh auth switch` changes it).

The bundle identifier `io.github.phuongbv00.langsweet` (`tauri.conf.json`) is also the keychain service in `app/secrets.rs`; changing it moves the settings file and loses stored API keys.

The icons are generated from `desktop/src-tauri/icons/source/`: `npx tauri icon src-tauri/icons/source/app-icon.svg` (from `desktop/`, then delete the `android/` and `ios/` folders it adds). The menu bar `tray-template.png` is a separate 44×44 black-on-transparent template image: `rsvg-convert src-tauri/icons/source/tray-template.svg -o src-tauri/icons/tray-template.png`. There is one logo mark: these two files and `src/components/Logo.tsx` hold the same three paths, so change them together.


## Architecture

There are three layers, and each one depends only on the layer below it (`crates/langsweet-ocr`, used by the screenshot feature on Linux, `crates/langsweet-asr`, the speech recognition of the live feature, and `crates/langsweet-bench` sit beside the first):

1. **`crates/langsweet-core`** has no Tauri dependency and holds all the logic that is unit-tested (with `wiremock` for HTTP).
   - `llm/`: a generic streaming `ChatProvider` trait (`ChatRequest` → `TextStream`) with `ClaudeProvider` and `OpenAICompatibleProvider`, sharing one SSE parser (`stream_sse`, `sse.rs`). Request building is kept as plain data (`HttpRequest`), so request shapes can be tested without the network. It contains nothing translation-specific, so later features can reuse it with multi-turn context.
   - `screenshot/`: OCR lines → paragraph blocks (`layout`), background/text colours and boldness sampled from the pixels (`color`), the `[n] text` request format and its streaming parser (`protocol`), and a translation cache. Only text is sent to the model, never the picture.
   - `stt/`: what every speech-to-text looks like to the app (`SttProvider`, whole-state `SttEvent`s), the rules an adapter must keep (`conformance::Checker`, which its tests run), a scripted fake, and sound conversion (`audio`).
   - `live/`: a running talk, `run()`: speech events in, lines with translations out (see Live flow).
   - `translate/`: languages and on-device detection (`whatlang`), prompts, and `translate()`. The prompt texts are in `prompts/` at the root of the repository, shared with `server/`, which refuses any other prompt: read `prompts/README.md` before changing one or adding a language (never edit a released version; deploy the server before the app). That function streams `TranslateEvent::Delta`, and when the model answers in the source language it retries once, sending `TranslateEvent::Restart` first so the UI discards the text it already has.
2. **`src-tauri/src/app/`** is the shell that every feature shares: settings (one JSON value in `settings.json` via tauri-plugin-store), `secrets` (API keys in the OS keychain via `keyring`, never in settings), `llm` (provider profiles and model choices, below), tray, windows, global shortcuts, `updater` (checks the latest release at launch and every 6 hours while `general.checkUpdates` is on; a new version shows in the tray and in General → Updates, and installs with one click, then restarts), `Jobs` (background tasks keyed by feature, where starting a job aborts the previous job with the same key), and the `app_*` commands.
3. **`src-tauri/src/features/`** holds one module per feature, each implementing the `Feature` trait (`setup`, `shortcuts`, `tray_items`, `on_tray`, `on_cli`, `on_exit`). The shell only iterates over `features::all()`. Today there are three features: `selection`, `screenshot` (macOS and Linux) and `live` (macOS).

### Provider profiles and model choices

One profile is in use at a time, by every feature; the model is per feature.
- `app::llm::Profile { id, label, kind, baseURL }` is a provider account. Its API key is in the keychain under account = `id` (`Secrets`). macOS may ask the user before a new build reads it, and the read waits for the answer: so `Secrets::get` never runs on the main thread and only when the key is about to be used; `Secrets::has` tells whether there is one without asking. Profiles live in `Settings.profiles`; the UI calls them AI services (say "AI service", never "provider", in text the user sees). The user creates them in the "AI Service" tab (id `providers`) from a type (Claude, OpenAI, OpenRouter, Custom; `PROVIDERS` in `src/windows/settings/profiles.tsx`), which is stored as `kind` + `baseURL`; `providerOf` maps a profile back to its type. They change only through `app_profile_save` (add or edit, with the key), `app_profile_use` and `app_profile_remove`; `app_update_settings` ignores changes to them (`Settings::merged_from_window`).
- `app::llm::LlmChoice { profile, model }` is owned by each feature, in its own settings section (`features.selection.llm`, …), listed in `FeatureSettings::llm_choices()` / `llm_choices_mut()` (and `src/features/llm.ts`), and turned into a provider with `app::llm::provider(app, &settings, &choice).await` (and `provider_name`, `missing_claude_key`, which need no key). A feature never reads another feature's section. All choices point to the same profile: `Settings::use_profile` switches them together and resets their models, and `settings::read` puts older files (one profile per feature, before 0.1.6) on one profile.
- An empty model means the provider's default, its lightest model: `ClaudeProvider::DEFAULT_MODEL` and, by host, `OPENAI_DEFAULT_MODEL` / `OPENROUTER_DEFAULT_MODEL` in `llm/openai.rs` (sent with reasoning off, for speed). A custom server has none (`LlmError::MissingModel` until one is picked).
- The "Models" section of the AI Service tab has a `<ModelPicker>` per feature, which lists what the provider's `/models` endpoint returns (`llm/models.rs`, `app_profile_models`), so new models need no app change; an unlisted ID can be typed once the list has loaded or failed. A new Claude model may still need an entry in `FALLBACK_MODELS` / `EFFORT_MODEL_PREFIXES` (`claude.rs`). Settings opens on AI Service when there is no profile. `app_test_connection(choice)` tests a profile and model.
- LangSweet Free lets a new install translate without an API key. `FreeProvider` (`llm/free.rs`) talks to `server/`, which holds the real key, picks the model and enforces daily limits; it gets a device token on first use (keychain account `langsweet-free`) and a new one if refused. In settings it is a profile with the fixed id `FREE_ID` and `baseURL` `langsweet://free`, not a new `ProviderKind` (older versions reset settings with a kind they do not know); `is_free()` / `providerOf` recognise it, and it has no model choice. The address is `FREE_URL` in `app/llm.rs`: while it is empty the app does not offer the provider. A debug build takes `LANGSWEET_FREE_URL` instead. It is built in: `settings::load` puts it first in `profiles` at every launch, and it cannot be added, edited or removed. The provider in use stays when the app is updated; only without one (a new install, or none set up yet) `load` selects LangSweet Free, and the Welcome window opens; `FREE_NOTE`, what happens to the text, is the tooltip of its info button in Settings and is shown in Welcome. When the provider in use is removed, another of the user's own takes over before LangSweet Free does.
- After a save, the shell re-registers shortcuts only if an accelerator changed, then calls `Feature::on_settings_changed(previous, current)`; a feature reacts only to its own choice and profile (screenshot clears its translation cache when they change), so e.g. a new screenshot model never cancels a selection translation.

### Adding or changing a feature

A feature owns its commands, named with a prefix (`selection_*`), and its events (`selection://…`). Wiring one touches these places:
- the module in `features/` and an entry in `features::all()`
- a settings section under `app::settings::FeatureSettings`, with its own `LlmChoice` if it calls a model (listed in `FeatureSettings::llm_choices()` and `src/features/llm.ts`)
- its commands in the `generate_handler!` list in `src-tauri/src/lib.rs`
- frontend: a window entry in `vite.config.ts` `rollupOptions.input` plus a root `*.html`, a Settings tab and an `intro` (its description in the Welcome window) in `src/features/registry.ts`, and window labels/permissions in `src-tauri/capabilities/*.json`

### Frontend ↔ Rust contract

- `src/lib/ipc.ts` is the single typed wrapper around every command and event. Its TS types mirror the serde structs by hand (`app/settings.rs`, `app/commands.rs`, `features/*/mod.rs`, which use `rename_all = "camelCase"`), so any change to a Rust struct must be made in `ipc.ts` too.
- The backend owns all state. For example, the selection feature emits the whole `TranslationView` on every update rather than deltas, and windows load the current state with a `*_state` command and then listen for events.
- Every settings struct uses `#[serde(default)]`, so files written by older versions still load. `Settings.version` is `CURRENT_VERSION` (1); a change of layout that `#[serde(default)]` cannot absorb bumps it and converts older files in `settings::read`.

### First launch

`settings::load` returns true when there are no settings yet, or no provider was ever set up. `lib.rs` then opens the Welcome window (`windows::open_welcome`, `src/windows/welcome/`), one step at a time (`STEPS`): what each feature does (`intro` in the registry), the target language, the Accessibility permission on macOS, and a sample to translate with the real shortcut. Only on the very first launch is the target language taken from the system (its first language that is offered, English only without another). The system's Accessibility prompt is not shown at that launch, since Welcome asks for it on a click. People who update with a provider in use never see the window by itself; the tray's "Getting Started…" opens it. To try it as a new install without touching your own settings, run with another identifier: `npm run tauri dev -- --config '{"identifier":"io.github.phuongbv00.langsweet.fresh"}'` (keychain entries are still shared).

### Selection flow and per-OS code

Shortcut, tray item or `--translate` → `selection::trigger` → `reader::read_selected_text()` (blocking, so it runs off the main thread) → language detection → a `Jobs` task streams `translate()` into `selection://translation` events → the popup window, which is created once at setup and reused.

Screenshot flow: shortcut, tray item, `--screenshot` or `--translate-image <png>` → the native region picker (`screencapture -i`, needs Screen Recording) → Vision OCR (`ocr/macos.rs`) → blocks with colours → one `PromptStyle::Screenshot` request with the distinct, uncached segments → `screenshot://view` events → the `screenshot` window paints each translation over its paragraph. On Linux the picker is the desktop's own dialog through the XDG screenshot portal (`interactive`, so no permission is asked; the file it saves is deleted; GNOME's odd answers are handled in `capture/linux.rs`), and OCR is `crates/langsweet-ocr`: PaddleOCR's PP-OCRv5 mobile models run by `rten` (pure Rust, nothing to install; nothing in it is Linux-specific). A detector finds the lines, the widest ones tell which script's model reads the picture, and the whole picture is read with it. The model files (`MODELS`, pinned by revision and sha256) are downloaded at the first launch into the app's local data folder (`ocr/linux.rs`); their dictionaries are in `dict/`, taken from each model's `inference.yml`. To try it on a picture: `cargo run --release -p langsweet-ocr --example read -- <model folder> <png>`. Windows is not implemented yet (`capture::supported()`). On macOS, Vision prepares its models again for each new build of the app, about a minute in total, so `ocr::warm_up` does it at launch on pictures chosen to need every model; a screenshot taken meanwhile waits with status `preparing`.

Live flow (`features/live`): shortcut (a toggle), tray item, `--live` or `--live-recording <wav>` (the whole flow on a file, without a device or permission) → sound (`capture/macos.rs`: Core Audio, a process tap for what the Mac plays, the chosen or default input for the microphone; one of them or both at once, each with a speech session of its own) → speech-to-text → `langsweet_core::live::run` → `live://view`, `live://line`, `live://reset` → the `live` window.
- **Context**: a session is one conversation with the model (`live/conversation.rs`), never separate translations. Each request repeats everything before it and adds the newest lines as `[12] text`; the answer translates them and may correct the last `RECENT` lines when the new ones made them clearer. It only grows at its end, so providers cache it (`ChatRequest::continues` turns that on for Claude). Past about 24,000 tokens the older part becomes notes, written in the background. One request at a time; lines that come meanwhile go together into the next one, and lines of a failed request are tried again.
- **Two languages**: a meeting is heard in the source and in the target language (`speech::spoken`, when there is a model for both). `langsweet-asr` cuts the sound into pieces and asks tinylid which of the two each one is, also after short pauses and while someone speaks, since people take turns without a pause. A line said in the target language is `Kept`: shown and saved as it is, not translated, but part of the conversation, as a turn the model never had to answer (`record_kept`). `Line.heard_from` tells the microphone from the computer; what both heard at the same time is an echo and counts once (`live/echo.rs`).
- **Transcripts** (`features/live/transcripts.rs`): every talk is saved as `transcripts/<start in ms>.json` in the app's local data folder, every 3 seconds while something is said and when it ends, until the user deletes it. Beside it are the user's notes (`<id>.notes.txt`, written in the popup or the window) and, unless `keepAudio` is off, the sound (`recording.rs`: everything listened to, mixed into one 16 kHz WAV while the talk goes on, then made into `<id>.m4a` with `afconvert`); the sound never leaves the computer. The `transcripts` window, called Records in the UI (popup, tray, Settings → Live), shows them and plays the sound (asset protocol, its scope limited to these files). Minutes, called Recap in the UI, are written only on request (`langsweet_core::live::minutes`, `live-minutes*.txt`; a long transcript is read in parts first) into a second file, `<id>.minutes.json`, in the talk's target language; the notes go into their request.
- **Popup**: a portrait window with only what a talk needs: languages, sound, start/stop, notes, Records. The user is asked where the talk is, not what to listen to (`SoundPicker.tsx`): Online is the computer's sound (`system`, or `both` with "Include my voice"), In person the microphone. While listening, `Meters.tsx` shows each source and how loud it is (`level.rs`, `live://level`). Closing it ends the talk. It is moved by dragging anything but its controls, the text too, so text is selected and copied in Records. Its place and size are kept in `live-window.json` (`window.rs`), used again only while that monitor is there; on macOS the app moves and resizes it itself while it is dragged (`drag.ts`, `window::drag`).
- **Speech-to-text**: `features/live/speech.rs` is the only place that names a vendor. Today it is `crates/langsweet-asr`: tinyasr (pure Rust, copied into `vendor/`, see `VENDORED.md`) with an adapter that cuts speech at pauses and keeps sentences tinyasr drops. Models (about 40 MB per language group, pinned by revision and sha256 in `models.rs`) are downloaded on first use into the app's local data folder. A new adapter must pass `conformance::Checker` and gets an entry in `langsweet-bench/src/vendors.rs`.
- **Benchmark**: `crates/langsweet-bench` runs this same flow for every speech-to-text × model × with or without context and reports recognition errors, terms, delays and a judge's grade; run it before and after changing a vendor, a model or a `live-*.txt` prompt. See its README.
- **LangSweet Free** takes live talks and minutes as well, with quotas and a budget of their own. Its server recognizes them by their form (`server/src/prompts.ts`: the system prompt, then `[n] text` turns, the note and older notes in a `<background>` before the first lines) and limits their size, so a change to `conversation.rs`, `minutes.rs` or a `live-*.txt` prompt must be made on both sides; `prompts/v1/live-examples.json` has the app's requests for the server's tests. The app uses `Memory::Short` with it, a shorter context: an hour of steady speech then costs about $0.06, by estimate.
- Core Audio is linked weakly (`build.rs`), since the tap's functions are missing on macOS 13. The permissions' texts are in `Info.plist`, and `Entitlements.plist` has the one for the microphone (without it, macOS refuses the microphone and never asks); test them with a bundled app, not `tauri dev`, where macOS asks for the terminal instead.

Selection reading differs per OS (`features/selection/reader/{macos,windows,linux}.rs`):
- macOS: Accessibility `AXSelectedText`, falling back to ⌘C with the pasteboard restored.
- Windows: Ctrl+C with the clipboard restored.
- Linux: the PRIMARY selection, falling back to Ctrl+C.

Wayland does not let apps grab keys. On GNOME (Ubuntu) `app/linux.rs` writes the shortcuts into GNOME's custom keybindings with `gsettings`, each running `langsweet <ShortcutSpec::cli_flag>`; it touches only its own entries, and accepts one the user made by hand. On other Wayland desktops users bind the commands themselves (`app::manual_shortcuts()`). Start system programs with `app::linux::system_command`, which drops the AppImage's library paths.

The app enforces a single instance: a second launch forwards its CLI args through `tauri-plugin-single-instance`, and a plain relaunch opens Settings. On macOS it runs as an Accessory app (no Dock icon), and closing every window must not quit it (`prevent_exit`).

### UI

Words in the UI: one use of live is a "session" (not talk), its summary a "recap" (not minutes), its sound "audio" or a "recording"; the user "chooses" (not picks). Short, plain and professional sentences.

The UI uses React 19, Tailwind 4 and shadcn/ui (`src/components/ui/`, added via `components.json`; the `@` alias points to `src/`). There is one entry per window under `src/windows/` (popup, screenshot, live, transcripts, settings, welcome). Windows use a custom `WindowFrame` so they look the same on every OS. The theme (`src/lib/theme.ts`) toggles shadcn's `.dark` class and caches the choice in localStorage so a window opens in the right theme before settings load. Colours are tokens in `src/index.css`, light and dark (besides shadcn's: `highlight`, the peach accent, `success` and `warning`); use them, not Tailwind's palette. The font is Google Sans, bundled; Chinese, Japanese and Korean use the system's fonts. Markdown in translations is rendered with `marked` and sanitized with DOMPurify. The CSP in `tauri.conf.json` is strict, so no remote resources load.
