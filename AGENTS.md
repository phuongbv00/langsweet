# AGENTS.md

This file provides guidance to AI coding agents working with code in this repository.

qTranslate is a tray/menu-bar desktop app (Tauri 2 + Rust + React/shadcn): select text in any app, press a global shortcut, and the LLM translation streams into a popup by the pointer. It targets macOS, Windows and Linux.

## Commands

All of these run from `desktop/`, which holds both the npm project and the Cargo workspace (`src-tauri` + `crates/*`).

```bash
npm ci
npm run tauri dev                              # run the app (Vite on fixed port 1420)
npm run tauri dev -- -- -- --preview-popup     # popup with sample content, no API call
npm run build                                  # tsc + vite build (the only frontend check; there is no JS linter or test runner)
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test -p qtranslate-core <test_name>      # one test in the core crate
cargo test -p qtranslate <test_name>           # one test in the Tauri app crate
npm run tauri build                            # installers in desktop/target/release/bundle/
```

CI (`.github/workflows/build.yml`) runs `npm run build`, then clippy with `-D warnings`, then `cargo test --workspace` on Ubuntu, and builds installers for macOS arm64, Windows x64/arm64 and Linux x64/arm64. Pushing a `v*` tag creates a draft release. Linux builds need `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`.

On macOS, `scripts/build-app.sh` builds `build/qTranslate.app` and `scripts/install.sh` builds, installs it to /Applications and launches it. Both sign with the first "Apple Development" identity (or `APPLE_SIGNING_IDENTITY`), because macOS ties the Accessibility permission to the signature. With ad-hoc signing the permission must be granted again after each rebuild.

The version appears in three places: `desktop/package.json`, `desktop/src-tauri/Cargo.toml` and `desktop/src-tauri/tauri.conf.json`.

## Architecture

There are three layers, and each one depends only on the layer below it:

1. **`crates/qtranslate-core`** has no Tauri dependency and holds all the logic that is unit-tested (with `wiremock` for HTTP).
   - `llm/`: a generic streaming `ChatProvider` trait (`ChatRequest` → `TextStream`) with `ClaudeProvider` and `OpenAICompatibleProvider`, sharing one SSE parser (`stream_sse`, `sse.rs`). Request building is kept as plain data (`HttpRequest`), so request shapes can be tested without the network. It contains nothing translation-specific, so later features can reuse it with multi-turn context.
   - `screenshot/`: OCR lines → paragraph blocks (`layout`), background/text colours and boldness sampled from the pixels (`color`), the `[n] text` request format and its streaming parser (`protocol`), and a translation cache. Only text is sent to the model, never the picture.
   - `translate/`: languages and on-device detection (`whatlang`), prompts, and `translate()`. That function streams `TranslateEvent::Delta`, and when the model answers in the source language it retries once, sending `TranslateEvent::Restart` first so the UI discards the text it already has.
2. **`src-tauri/src/app/`** is the shell that every feature shares: settings (one JSON value in `settings.json` via tauri-plugin-store), `secrets` (API keys in the OS keychain via `keyring`, never in settings), `llm` (provider profiles and model choices, below), tray, windows, global shortcuts, `Jobs` (background tasks keyed by feature, where starting a job aborts the previous job with the same key), and the `app_*` commands.
3. **`src-tauri/src/features/`** holds one module per feature, each implementing the `Feature` trait (`setup`, `shortcuts`, `tray_items`, `on_tray`, `on_cli`). The shell only iterates over `features::all()`. Today there are two features, `selection` and `screenshot` (macOS only for now). A planned "live meeting translation" feature should plug in the same way, without changes to `selection`.

### Provider profiles and model choices

Profiles are shared; the model choice is per feature.
- `app::llm::Profile { id, label, kind, baseURL }` is a provider account. Its API key is in the keychain under account = `id` (`Secrets`, whose cache is shared). Profiles live in `Settings.profiles` and are managed in the Settings "Profiles" tab. The window may edit them through `app_update_settings` (label, service, base URL; see `Settings::merged_from_window`) but adding and removing go through `app_profile_add` / `app_profile_remove`, and keys through `app_profile_get_key` / `app_profile_set_key`. `app_profiles` lists them with `usedBy`. Removing a profile a feature uses is refused. A profile's key or base URL applies to every feature that uses it, so the UI names them (and asks before saving a key used by several).
- `app::llm::LlmChoice { profile, model }` is reusable: each feature owns its choice(s) in its own settings section (`features.selection.llm`, …), lists them in `FeatureSettings::llm_choices()` (and `src/features/llm.ts`), and builds its provider with `app::llm::provider(app, &settings, &choice)` (and `missing_claude_key`). An empty model means the provider's default. A feature never reads another feature's section.
- The feature tab UI is `<ModelSettings featureId=… />` (`src/windows/settings/ModelSettings.tsx`): a profile select box and the model. With no profile it shows "Add profile", which opens the Profiles tab for that feature (`useSettingsNav().go("profiles", { newProfileFor })`); the new profile is then used by that feature. Settings opens on Profiles when there is none. `app_test_connection(choice)` tests a profile and model.
- Settings version 2 introduced this. A v1 file (one shared `provider`) is upgraded on load: both v1 services become profiles whose ids are the old keychain accounts (`claude-api-key`, `openai-api-key`), so saved keys keep working, and every feature gets the active service's profile with its v1 model. It is saved at once, so it happens once. The `provider` field is still written, unchanged, but never read after that, so an older version still works after a downgrade (it drops the v2 fields when it saves, and the next upgrade runs again).
- After a save, the shell re-registers shortcuts only if an accelerator changed, then calls `Feature::on_settings_changed(previous, current)`; a feature reacts only to its own choice and profile (screenshot clears its translation cache when they change), so e.g. a new screenshot model never cancels a selection translation.

### Adding or changing a feature

A feature owns its commands, named with a prefix (`selection_*`), and its events (`selection://…`). Wiring one touches these places:
- the module in `features/` and an entry in `features::all()`
- a settings section under `app::settings::FeatureSettings`, with its own `LlmChoice` if it calls a model (listed in `FeatureSettings::llm_choices()` and `src/features/llm.ts`)
- its commands in the `generate_handler!` list in `src-tauri/src/lib.rs`
- frontend: a window entry in `vite.config.ts` `rollupOptions.input` plus a root `*.html`, a Settings tab in `src/features/registry.ts`, and window labels/permissions in `src-tauri/capabilities/*.json`

### Frontend ↔ Rust contract

- `src/lib/ipc.ts` is the single typed wrapper around every command and event. Its TS types mirror the serde structs by hand (`app/settings.rs`, `app/commands.rs`, `features/*/mod.rs`, which use `rename_all = "camelCase"`), so any change to a Rust struct must be made in `ipc.ts` too.
- The backend owns all state. For example, the selection feature emits the whole `TranslationView` on every update rather than deltas, and windows load the current state with a `*_state` command and then listen for events.
- Every settings struct uses `#[serde(default)]`, so files written by older versions still load. `Settings.version` is `CURRENT_VERSION` (2); upgrades of older files happen once, in `settings::parse`, and are saved right away by `settings::load`.

### Selection flow and per-OS code

Shortcut, tray item or `--translate` → `selection::trigger` → `reader::read_selected_text()` (blocking, so it runs off the main thread) → language detection → a `Jobs` task streams `translate()` into `selection://translation` events → the popup window, which is created once at setup and reused.

Screenshot flow: shortcut, tray item, `--screenshot` or `--translate-image <png>` → the native region picker (`screencapture -i`, needs Screen Recording) → Vision OCR (`ocr/macos.rs`) → blocks with colours → one `PromptStyle::Screenshot` request with the distinct, uncached segments → `screenshot://view` events → the `screenshot` window paints each translation over its paragraph. Capture and OCR on Windows/Linux are not implemented yet (`capture::supported()`).

Selection reading differs per OS (`features/selection/reader/{macos,windows,linux}.rs`):
- macOS: Accessibility `AXSelectedText`, falling back to ⌘C with the pasteboard restored.
- Windows: Ctrl+C with the clipboard restored.
- Linux: the PRIMARY selection, falling back to Ctrl+C. Wayland cannot register global shortcuts, so users bind `qtranslate --translate` themselves.

The app enforces a single instance: a second launch forwards its CLI args through `tauri-plugin-single-instance`, and a plain relaunch opens Settings. On macOS it runs as an Accessory app (no Dock icon), and closing every window must not quit it (`prevent_exit`).

### UI

The UI uses React 19, Tailwind 4 and shadcn/ui (`src/components/ui/`, added via `components.json`; the `@` alias points to `src/`). There is one entry per window under `src/windows/` (popup, settings). Windows use a custom `WindowFrame` so they look the same on every OS. The theme (`src/lib/theme.ts`) toggles shadcn's `.dark` class and caches the choice in localStorage so a window opens in the right theme before settings load. Markdown in translations is rendered with `marked` and sanitized with DOMPurify. The CSP in `tauri.conf.json` is strict, so no remote resources load.
