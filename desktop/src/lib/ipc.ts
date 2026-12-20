// Typed wrappers around the Rust commands and events. Keep these types in sync with the
// serde structs in src-tauri (app/commands.rs, app/settings.rs, features/*/mod.rs).

import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

export type Language = { id: string; promptName: string; displayName: string }

export type ProviderKind = "claude" | "openAICompatible"

export type ThemePreference = "system" | "light" | "dark"

/** A key in the shared registry (app/llm.rs `CredentialMeta`). The secret is in the OS keychain. */
export type CredentialMeta = { id: string; label: string; kind: ProviderKind }

/** `app_credentials` entry: the registry plus where each key is used. */
export type CredentialInfo = CredentialMeta & {
  builtin: boolean
  /** Feature titles, e.g. ["Selection", "Screenshot"]. */
  usedBy: string[]
  hasSecret: boolean
}

/** Where a feature sends its requests (app/llm.rs `LlmEndpoint`); each feature owns its own. */
export type LlmEndpoint = {
  kind: ProviderKind
  /** OpenAI-compatible only. */
  baseURL: string
  model: string
  /** Credential id; null sends no key. */
  credential: string | null
}

export type Settings = {
  version: number
  general: { primaryLanguage: string; theme: ThemePreference }
  /** Legacy (settings v1) shared provider: kept for downgrades, never read. Do not use. */
  provider: {
    kind: ProviderKind
    claudeModel: string
    openAIBaseURL: string
    openAIModel: string
  }
  /** Owned by the backend: change it with the `app.credential*` calls, not `updateSettings`. */
  credentials: CredentialMeta[]
  features: {
    selection: { hotkey: string; endpoint: LlmEndpoint }
    screenshot: { hotkey: string; endpoint: LlmEndpoint }
  }
}

export type Catalog = {
  languages: Language[]
  claudePresets: { id: string; label: string }[]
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

// ---- app shell ----

export const app = {
  catalog: () => invoke<Catalog>("app_catalog"),
  platform: () => invoke<PlatformInfo>("app_platform"),
  getSettings: () => invoke<Settings>("app_get_settings"),
  updateSettings: (settings: Settings) => invoke<Settings>("app_update_settings", { settings }),
  credentials: () => invoke<CredentialInfo[]>("app_credentials"),
  credentialUsage: (id: string) => invoke<string[]>("app_credential_usage", { id }),
  addCredential: (label: string, kind: ProviderKind) => invoke<CredentialMeta>("app_credential_add", { label, kind }),
  /** Refused for built-in keys and while a feature uses the key. */
  removeCredential: (id: string) => invoke<void>("app_credential_remove", { id }),
  getCredentialSecret: (id: string) => invoke<string>("app_credential_get_secret", { id }),
  /** Shared: changes the key of every feature that uses this credential. */
  setCredentialSecret: (id: string, secret: string) => invoke<void>("app_credential_set_secret", { id, secret }),
  testConnection: (endpoint: LlmEndpoint) => invoke<string>("app_test_connection", { endpoint }),
  openSettings: () => invoke<void>("app_open_settings"),
  openAccessibilitySettings: () => invoke<void>("app_open_accessibility_settings"),
  onSettingsChanged: (handler: (settings: Settings) => void): Promise<UnlistenFn> =>
    listen<Settings>("settings://changed", (e) => handler(e.payload)),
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

export type ScreenshotStatus = "idle" | "recognizing" | "loading" | "streaming" | "done" | "error"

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
