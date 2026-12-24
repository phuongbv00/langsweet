// Typed wrappers around the Rust commands and events. Keep these types in sync with the
// serde structs in src-tauri (app/commands.rs, app/settings.rs, features/*/mod.rs).

import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

export type Language = { id: string; promptName: string; displayName: string }

export type ProviderKind = "claude" | "openAICompatible"

export type ThemePreference = "system" | "light" | "dark"

/** A provider account (app/llm.rs `Profile`), shared by features. Its API key is in the OS keychain. */
export type Profile = {
  id: string
  label: string
  kind: ProviderKind
  /** OpenAI-compatible only. */
  baseURL: string
}

/** `app_profiles` entry: a profile and where it is used. */
export type ProfileInfo = Profile & {
  /** Feature titles, e.g. ["Selection", "Screenshot"]. */
  usedBy: string[]
  hasKey: boolean
}

/** What a feature sends its requests to (app/llm.rs `LlmChoice`); each feature owns its own. */
export type LlmChoice = {
  /** Profile id; null until one is picked. */
  profile: string | null
  /** Empty = the provider's default model. */
  model: string
}

export type Settings = {
  version: number
  general: { primaryLanguage: string; theme: ThemePreference; checkUpdates: boolean }
  /** Editable through `updateSettings`; add with `app.addProfile`. */
  profiles: Profile[]
  features: {
    selection: { hotkey: string; llm: LlmChoice }
    screenshot: { hotkey: string; llm: LlmChoice }
  }
}

/** A model listed by a provider; `name` is the provider's own name for it. */
export type ModelInfo = { id: string; name: string | null }

export type Catalog = {
  languages: Language[]
  defaultSettings: Settings
  openAIDefaultBaseURL: string
  claudeDefaultModel: string
  openAIDefaultModel: string
}

export type PlatformInfo = {
  os: "macos" | "windows" | "linux"
  version: string
  accessibilityTrusted: boolean
}

export type ShortcutStatus = {
  id: string
  label: string
  accelerator: string
  registered: boolean
  error: string | null
}

/** Mirrors `app::updater::UpdateView`. */
export type UpdateView = {
  status: "idle" | "checking" | "upToDate" | "available" | "downloading" | "error"
  /** The new version, once one is found. */
  version: string | null
  notes: string | null
  /** 0–1 while downloading, when the size is known. */
  progress: number | null
  error: string | null
}

// ---- app shell ----

export const app = {
  catalog: () => invoke<Catalog>("app_catalog"),
  platform: () => invoke<PlatformInfo>("app_platform"),
  getSettings: () => invoke<Settings>("app_get_settings"),
  updateSettings: (settings: Settings) => invoke<Settings>("app_update_settings", { settings }),
  profiles: () => invoke<ProfileInfo[]>("app_profiles"),
  /** `useFor`: a feature id that has no profile yet and should use the new one. */
  addProfile: (profile: Omit<Profile, "id">, useFor: string | null) =>
    invoke<Profile>("app_profile_add", { profile: { ...profile, id: "" }, useFor }),
  /** Refused while a feature uses the profile. */
  getProfileKey: (id: string) => invoke<string>("app_profile_get_key", { id }),
  /** Shared: changes the key for every feature that uses this profile. */
  setProfileKey: (id: string, key: string) => invoke<void>("app_profile_set_key", { id, key }),
  /** The models a profile can use, asked from its provider (`/models`). */
  profileModels: (id: string) => invoke<ModelInfo[]>("app_profile_models", { id }),
  testConnection: (choice: LlmChoice) => invoke<string>("app_test_connection", { choice }),
  openSettings: () => invoke<void>("app_open_settings"),
  openAccessibilitySettings: () => invoke<void>("app_open_accessibility_settings"),
  onSettingsChanged: (handler: (settings: Settings) => void): Promise<UnlistenFn> =>
    listen<Settings>("settings://changed", (e) => handler(e.payload)),
}

export const updater = {
  state: () => invoke<UpdateView>("app_update_state"),
  /** The result arrives through `onChanged`. */
  check: () => invoke<void>("app_update_check"),
  /** Downloads, installs and restarts the app. */
  install: () => invoke<void>("app_update_install"),
  onChanged: (handler: (view: UpdateView) => void): Promise<UnlistenFn> =>
    listen<UpdateView>("updater://changed", (e) => handler(e.payload)),
}

export const shortcuts = {
  status: () => invoke<ShortcutStatus[]>("shortcuts_status"),
  suspend: (suspended: boolean) => invoke<ShortcutStatus[]>("shortcuts_suspend", { suspended }),
  onChanged: (handler: (status: ShortcutStatus[]) => void): Promise<UnlistenFn> =>
    listen<ShortcutStatus[]>("shortcuts://changed", (e) => handler(e.payload)),
}

// ---- feature: selection ----

export type SelectionSession = {
  id: number
  sourceText: string
  source: Language | null
  error: string | null
  needsAccessibility: boolean
}

export type TranslationStatus = "idle" | "loading" | "streaming" | "done" | "error"

export type TranslationView = {
  sessionId: number
  status: TranslationStatus
  text: string
  providerName: string
  sourceLabel: string
  targetLabel: string
  targetOverride: string | null
  error: string | null
  needsSettings: boolean
}

export type PopupState = {
  session: SelectionSession | null
  translation: TranslationView
}

export const selection = {
  state: () => invoke<PopupState>("selection_state"),
  translate: (target: string | null) => invoke<void>("selection_translate", { target }),
  close: () => invoke<void>("selection_close"),
  /** Closes the popup and pastes the finished translation over the selected text. */
  replace: () => invoke<void>("selection_replace"),
  resize: (height: number) => invoke<void>("selection_resize", { height }),
  onSession: (handler: (session: SelectionSession) => void): Promise<UnlistenFn> =>
    listen<SelectionSession>("selection://session", (e) => handler(e.payload)),
  onTranslation: (handler: (view: TranslationView) => void): Promise<UnlistenFn> =>
    listen<TranslationView>("selection://translation", (e) => handler(e.payload)),
}

// ---- feature: screenshot ----

export type Rect = { x: number; y: number; width: number; height: number }

/** One paragraph painted over the screenshot. Coordinates are image pixels. */
export type ScreenshotBlock = {
  rect: Rect
  /** Each original line's box, erased before the translation is drawn. */
  lines: Rect[]
  lineHeight: number
  /** Font size (image pixels) that matches the original glyphs. */
  fontSize: number
  lineCount: number
  /** Plain background around the block that a longer translation may grow into. */
  space: Rect
  /** A one-line label centred in its space (a button): the translation is centred too. */
  centered: boolean
  source: string
  /** null while waiting for the model. */
  translation: string | null
  /** false for text kept as it is (numbers, URLs, already in the target language). */
  translate: boolean
  background: string
  foreground: string
  /** The original looks bold. */
  bold: boolean
}

export type ScreenshotStatus = "idle" | "preparing" | "recognizing" | "loading" | "streaming" | "done" | "error"

export type ScreenshotView = {
  sessionId: number
  status: ScreenshotStatus
  imageWidth: number
  imageHeight: number
  blocks: ScreenshotBlock[]
  providerName: string
  sourceLabel: string
  targetLabel: string
  targetOverride: string | null
  error: string | null
  needsSettings: boolean
  needsPermission: boolean
}

export type ScreenshotSupport = { supported: boolean; permissionGranted: boolean }

export const screenshot = {
  state: () => invoke<ScreenshotView>("screenshot_state"),
  /** The current screenshot as PNG bytes. */
  image: () => invoke<ArrayBuffer>("screenshot_image"),
  translate: (target: string | null) => invoke<void>("screenshot_translate", { target }),
  close: () => invoke<void>("screenshot_close"),
  trigger: () => invoke<void>("screenshot_trigger"),
  support: () => invoke<ScreenshotSupport>("screenshot_support"),
  openPermissionSettings: () => invoke<void>("screenshot_open_permission_settings"),
  onView: (handler: (view: ScreenshotView) => void): Promise<UnlistenFn> =>
    listen<ScreenshotView>("screenshot://view", (e) => handler(e.payload)),
}
