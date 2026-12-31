// Typed wrappers around the Rust commands and events. Keep these types in sync with the
// serde structs in src-tauri (app/commands.rs, app/settings.rs, features/*/mod.rs).

import { invoke } from "@tauri-apps/api/core"
import { listen, type UnlistenFn } from "@tauri-apps/api/event"

export type Language = { id: string; promptName: string; displayName: string }

export type ProviderKind = "claude" | "openAICompatible"

export type ThemePreference = "system" | "light" | "dark"

/** A provider account (app/llm.rs `Profile`). Its API key is in the OS keychain. */
export type Profile = {
  id: string
  label: string
  kind: ProviderKind
  /** OpenAI-compatible only. */
  baseURL: string
}

/** `app_profiles` entry. */
export type ProfileInfo = Profile & {
  /** The one in use, by every feature. */
  active: boolean
  /** The model an empty choice means; null for a custom server. */
  defaultModel: string | null
  hasKey: boolean
}

/** What a feature sends its requests to (app/llm.rs `LlmChoice`): the profile in use, and its own model. */
export type LlmChoice = {
  /** Profile id; null until there is one. Changed with `app.useProfile` only. */
  profile: string | null
  /** Empty = the provider's default model. */
  model: string
}

export type Settings = {
  version: number
  general: { primaryLanguage: string; theme: ThemePreference; checkUpdates: boolean }
  /** Not changed by `updateSettings`; see `app.saveProfile`, `useProfile`, `removeProfile`. */
  profiles: Profile[]
  features: {
    selection: { hotkey: string; llm: LlmChoice }
    screenshot: { hotkey: string; llm: LlmChoice }
    live: {
      hotkey: string
      llm: LlmChoice
      /** What the user's talks are about, names, terms: for the translation. */
      context: string
      /** Keep the sound of a talk with its transcript. */
      keepAudio: boolean
    } & LiveOptions
  }
}

/** A model listed by a provider; `name` is the provider's own name for it. */
export type ModelInfo = { id: string; name: string | null }

export type Catalog = {
  languages: Language[]
  defaultSettings: Settings
}

/** Mirrors `langsweet_core::llm::FreeQuota`. */
export type FreeQuota = {
  /** 0–1. */
  remaining: number
  /** The same for live translation, which is counted apart; null when the server does not say. */
  live: number | null
  /** How many times minutes can still be written today. */
  minutes: number | null
  /** Seconds until it is full again. */
  resetsIn: number
}

export type PlatformInfo = {
  os: "macos" | "windows" | "linux"
  version: string
  accessibilityTrusted: boolean
  /** Linux: LangSweet cannot set up its shortcuts here; the user binds its commands to keys. */
  manualShortcuts: boolean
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
  /** Adds a profile (empty id) or edits one; a null `key` leaves its API key as it is. */
  saveProfile: (profile: Profile, key: string | null) => invoke<Profile>("app_profile_save", { profile, key }),
  /** Switches every feature to this profile, with its default model. */
  useProfile: (id: string) => invoke<void>("app_profile_use", { id }),
  /** Removes a profile and its key; if it was in use, the first remaining one takes over. */
  removeProfile: (id: string) => invoke<void>("app_profile_remove", { id }),
  getProfileKey: (id: string) => invoke<string>("app_profile_get_key", { id }),
  /** The models a profile can use, asked from its provider (`/models`). */
  profileModels: (id: string) => invoke<ModelInfo[]>("app_profile_models", { id }),
  /** Today's LangSweet Free quota; null before the first translation. */
  freeQuota: () => invoke<FreeQuota | null>("app_free_quota"),
  testConnection: (choice: LlmChoice) => invoke<string>("app_test_connection", { choice }),
  /** `tab`: a Settings tab id, e.g. "providers"; omitted, Settings opens where it was. */
  openSettings: (tab?: string) => invoke<void>("app_open_settings", { tab: tab ?? null }),
  onSettingsTab: (handler: (tab: string) => void): Promise<UnlistenFn> =>
    listen<string>("settings://tab", (e) => handler(e.payload)),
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

// ---- feature: live ----

export type LiveAudio = "system" | "microphone" | "both"

/** A microphone that is connected. `id` stays the same when it is connected again. */
/** `level` is from 0 (nothing heard) to 1. */
export type LiveLevel = { source: "system" | "microphone"; level: number }

export type LiveMicrophone = {
  id: string
  name: string
  isDefault: boolean
  /** Such as AirPods, whose name is whatever the user gave them. */
  bluetooth: boolean
}

/** What the user chooses for a session; saved in `Settings.features.live`. */
export type LiveOptions = {
  audio: LiveAudio
  /** null, or one that is not connected = the system's default. */
  microphone: string | null
  sourceLanguage: string
  /** null = the primary language in General. */
  targetLanguage: string | null
}

/** `preparing`: downloading or loading the speech model. */
export type LiveStatus = "idle" | "preparing" | "listening" | "stopped" | "error"

export type LiveView = {
  sessionId: number
  /** Where this talk is kept, once it has started. */
  transcriptId: number | null
  status: LiveStatus
  audio: LiveAudio
  sourceLanguage: string
  targetLanguage: string
  providerName: string
  /** Time listened before `runningSince`. */
  elapsedMs: number
  /** Epoch ms, while listening. */
  runningSince: number | null
  /** Why listening stopped. */
  error: string | null
  /** What the user must open to fix `error` or `notice`. */
  needs: "settings" | "microphone" | "systemAudio" | null
  /** A translation problem; listening goes on. */
  notice: string | null
  /** While the speech model is downloaded. */
  downloadPercent: number | null
}

export type LiveLine = {
  id: number
  startMs: number
  /** Final text. Empty together with `tentative`: only noise, not shown. */
  source: string
  /** Follows `source` and may still change. */
  tentative: string
  translation: string | null
  /** `waiting` can last while there is a `notice`; `kept`: already in the target language, so there is no translation. */
  status: "speaking" | "waiting" | "translating" | "done" | "kept" | "error"
  /** The translation was corrected after later speech made it clearer. */
  revised: boolean
  /** What was spoken; null until it is known. */
  language: string | null
  /** null for a recording, and in talks saved by older versions. */
  heardFrom: "system" | "microphone" | null
}

export type LiveState = { view: LiveView; lines: LiveLine[] }

export type LiveSupport = {
  supported: boolean
  systemAudio: boolean
  /** Spoken languages, ids as in `Catalog.languages`. */
  languages: string[]
}

/** A saved talk, in the list. `id` is when it began (epoch ms). */
export type TranscriptInfo = {
  id: number
  /** From the minutes, else how the talk begins. */
  title: string
  durationMs: number
  hasMinutes: boolean
  /** Still in the popup: it may go on, and cannot be deleted. */
  current: boolean
}

/** Minutes that are being written, or just were. */
export type MinutesView = {
  transcriptId: number
  status: "writing" | "done" | "error"
  /** Markdown. */
  text: string
  error: string | null
  needsSettings: boolean
}

export type Transcript = {
  id: number
  sourceLanguage: string
  targetLanguage: string
  context: string
  durationMs: number
  lines: LiveLine[]
  /** `lines`: how many the transcript had then. */
  minutes: { text: string; lines: number } | null
  writing: MinutesView | null
  /** The file with its sound; null while the talk goes on, or if it was not kept. */
  audio: string | null
}

export const live = {
  state: () => invoke<LiveState>("live_state"),
  start: () => invoke<void>("live_start"),
  stop: () => invoke<void>("live_stop"),
  /** Stops and hides the popup; the talk is kept as a transcript. */
  close: () => invoke<void>("live_close"),
  /** Saves to the settings; a running session goes on with them and keeps its lines. */
  configure: (options: LiveOptions) => invoke<void>("live_configure", { options }),
  support: () => invoke<LiveSupport>("live_support"),
  /** The user's own notes about a talk. */
  notes: (id: number) => invoke<string>("live_notes", { id }),
  saveNotes: (id: number, text: string) => invoke<void>("live_notes_save", { id, text }),
  /** macOS: an edge of the popup, e.g. "NorthWest", or all of it ("") was grabbed (`start`), or is dragged. */
  drag: (edges: string, start: boolean) => invoke<void>("live_drag", { edges, start }),
  microphones: () => invoke<LiveMicrophone[]>("live_microphones"),
  openPermissionSettings: (kind: "microphone" | "systemAudio") =>
    invoke<void>("live_open_permission_settings", { kind }),
  onView: (handler: (view: LiveView) => void): Promise<UnlistenFn> =>
    listen<LiveView>("live://view", (e) => handler(e.payload)),
  /** One whole line: it replaces the one with its id, or is new. Lines are ordered by id. */
  onLine: (handler: (line: LiveLine) => void): Promise<UnlistenFn> =>
    listen<LiveLine>("live://line", (e) => handler(e.payload)),
  /** How loud a source is, about ten times a second while listening. */
  onLevel: (handler: (level: LiveLevel) => void): Promise<UnlistenFn> =>
    listen<LiveLevel>("live://level", (e) => handler(e.payload)),
  /** A microphone was connected or disconnected. */
  onMicrophones: (handler: () => void): Promise<UnlistenFn> => listen("live://microphones", () => handler()),
  /** Replaces everything. */
  onReset: (handler: (state: LiveState) => void): Promise<UnlistenFn> =>
    listen<LiveState>("live://reset", (e) => handler(e.payload)),
}

/** Saved talks and their minutes (features/live/transcripts.rs). */
export const transcripts = {
  /** Newest first. */
  list: () => invoke<TranscriptInfo[]>("live_transcripts"),
  get: (id: number) => invoke<Transcript>("live_transcript", { id }),
  /** For good, with its minutes. */
  remove: (id: number) => invoke<void>("live_transcript_delete", { id }),
  /** Saves a Markdown file in Downloads and shows it there. */
  export: (name: string, text: string) => invoke<void>("live_transcript_export", { name, text }),
  /** Sends the transcript to the model; the minutes arrive through `onMinutes` and are saved. */
  writeMinutes: (id: number) => invoke<void>("live_minutes_write", { id }),
  cancelMinutes: () => invoke<void>("live_minutes_cancel"),
  /** Opens the window, at `id` if given. */
  open: (id?: number) => invoke<void>("live_open_transcripts", { id: id ?? null }),
  onChanged: (handler: () => void): Promise<UnlistenFn> => listen("live://transcripts", () => handler()),
  onMinutes: (handler: (view: MinutesView) => void): Promise<UnlistenFn> =>
    listen<MinutesView>("live://minutes", (e) => handler(e.payload)),
  onSelect: (handler: (id: number) => void): Promise<UnlistenFn> =>
    listen<number>("live://select", (e) => handler(e.payload)),
}
