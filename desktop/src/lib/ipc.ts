// Typed wrappers around the Rust commands and events. Keep these types in sync with the
// serde structs in src-tauri (app/commands.rs, app/settings.rs, features/*/mod.rs).

import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

export type Language = { id: string; promptName: string; displayName: string }

export type ProviderKind = "claude" | "openAICompatible"

export type ThemePreference = "system" | "light" | "dark"

export type Settings = {
  version: number
  general: { primaryLanguage: string; theme: ThemePreference }
  provider: {
    kind: ProviderKind
    claudeModel: string
    openAIBaseURL: string
    openAIModel: string
  }
  features: {
    selection: { hotkey: string }
  }
}

export type Catalog = {
  languages: Language[]
  claudePresets: { id: string; label: string }[]
  defaultSettings: Settings
  openAIDefaultBaseURL: string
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
  getApiKey: (kind: ProviderKind) => invoke<string>("app_get_api_key", { kind }),
  setApiKey: (kind: ProviderKind, key: string) => invoke<void>("app_set_api_key", { kind, key }),
  testConnection: () => invoke<string>("app_test_connection"),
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
  resize: (height: number) => invoke<void>("selection_resize", { height }),
  onSession: (handler: (session: SelectionSession) => void): Promise<UnlistenFn> =>
    listen<SelectionSession>("selection://session", (e) => handler(e.payload)),
  onTranslation: (handler: (view: TranslationView) => void): Promise<UnlistenFn> =>
    listen<TranslationView>("selection://translation", (e) => handler(e.payload)),
}
