// Feature UI registry. Each feature contributes its own Settings tab and Welcome entry here; a new feature
// adds one entry and its own window entry in vite.config.ts.

import type { LucideIcon } from "lucide-react"
import type { ComponentType } from "react"

import type { PlatformInfo, Settings } from "@/lib/ipc"
import { liveSettings } from "./live/settings"
import { screenshotSettings } from "./screenshot/settings"
import { selectionSettings } from "./selection/settings"

export type SettingsSection = {
  id: string
  title: string
  icon: LucideIcon
  Component: ComponentType
  /** How the Welcome window presents the feature. */
  intro?: FeatureIntro
}

export type FeatureIntro = {
  title: string
  description: string
  hotkey: (settings: Settings) => string
  /** Where the feature is available; omitted, everywhere. */
  os?: PlatformInfo["os"][]
}

export const featureSettingsSections: SettingsSection[] = [selectionSettings, screenshotSettings, liveSettings]
