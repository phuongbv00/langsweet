// Feature UI registry. Each feature contributes its own Settings tab here; a new feature
// (e.g. live translation) adds one entry and its own window entry in vite.config.ts.

import type { LucideIcon } from "lucide-react"
import type { ComponentType } from "react"

import { screenshotSettings } from "./screenshot/settings"
import { selectionSettings } from "./selection/settings"

export type SettingsSection = {
  id: string
  title: string
  icon: LucideIcon
  Component: ComponentType
}

export const featureSettingsSections: SettingsSection[] = [selectionSettings, screenshotSettings]
