import { ChevronDown, Plus } from "lucide-react"

import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select"
import { featureLlms } from "@/features/llm"
import type { LlmChoice } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"
import { useSettingsNav } from "./nav"
import { KIND_LABEL, list, useConnectionTest, useProfiles } from "./profiles"

const ADD = "__add__"

/**
 * A feature's model: a profile (picked from the Profiles tab's list) and the feature's own
 * model. Changing either here never changes another feature.
 */
export function ModelSettings({ featureId }: { featureId: string }) {
  const { settings, catalog, update, updateDebounced } = useSettings()
  const { go } = useSettingsNav()
  const { profiles } = useProfiles()
  const feature = featureLlms.find((f) => f.id === featureId)!
  const choice = feature.get(settings)
  const test = useConnectionTest(choice)

  const change = (patch: Partial<LlmChoice>, debounced = false) =>
    (debounced ? updateDebounced : update)((draft) => void Object.assign(feature.get(draft), patch))
  const addProfile = () => go("profiles", { newProfileFor: featureId })

  if (!profiles) return null
  const profile = profiles.find((p) => p.id === choice.profile)
  const kind = profile?.kind ?? "claude"
  const defaultModel = kind === "claude" ? catalog.claudeDefaultModel : catalog.openAIDefaultModel
  const others = profile?.usedBy.filter((f) => f !== feature.title) ?? []

  return (
    <Section
      title="Model"
      footer={
        profile && others.length > 0
          ? `The profile “${profile.label}” is also used by ${list(others)}; the model is set per feature.`
          : undefined
      }
    >
      <Row
        label="Profile"
        description={
          profiles.length === 0 ? (
            <span className="text-destructive">No profile yet. Add one with your API key to start translating.</span>
          ) : !profile ? (
            <span className="text-destructive">Pick the profile {feature.title} sends its requests with.</span>
          ) : (
            `${KIND_LABEL[profile.kind]}${profile.hasKey ? "" : profile.kind === "claude" ? " · no API key yet" : ""}. Profiles are managed in the Profiles tab.`
          )
        }
      >
        {profiles.length === 0 ? (
          <Button onClick={addProfile}>
            <Plus /> Add profile
          </Button>
        ) : (
          <Select
            value={profile ? profile.id : ""}
            onValueChange={(id) => {
              if (id === ADD) return addProfile()
              const next = profiles.find((p) => p.id === id)
              // The model of another service would not exist there: back to that service's default.
              change({
                profile: id,
                model: next && next.kind !== kind ? "" : choice.model,
              })
            }}
          >
            <SelectTrigger className="w-56" aria-label="Profile">
              <SelectValue placeholder="Pick a profile" />
            </SelectTrigger>
            <SelectContent>
              {profiles.map((p) => (
                <SelectItem key={p.id} value={p.id}>
                  {p.label}
                  <span className="text-muted-foreground"> · {KIND_LABEL[p.kind]}</span>
                </SelectItem>
              ))}
              <SelectSeparator />
              <SelectItem value={ADD}>
                <Plus /> Add profile…
              </SelectItem>
            </SelectContent>
          </Select>
        )}
      </Row>

      {profile && (
        <>
          <Row
            label="Model"
            description={
              kind === "claude"
                ? "Pick a preset or enter any model ID. Empty = the default."
                : "The model name the server expects. Empty = the default."
            }
            htmlFor={`${featureId}-model`}
          >
            <Input
              id={`${featureId}-model`}
              className={kind === "claude" ? "w-44" : "w-56"}
              value={choice.model}
              placeholder={defaultModel}
              onChange={(e) => change({ model: e.target.value }, true)}
            />
            {kind === "claude" && (
              <DropdownMenu>
                <DropdownMenuTrigger asChild>
                  <Button variant="secondary" size="icon" aria-label="Model presets">
                    <ChevronDown />
                  </Button>
                </DropdownMenuTrigger>
                <DropdownMenuContent align="end">
                  {catalog.claudePresets.map((preset) => (
                    <DropdownMenuItem key={preset.id} onSelect={() => change({ model: preset.id })}>
                      {preset.label}
                    </DropdownMenuItem>
                  ))}
                </DropdownMenuContent>
              </DropdownMenu>
            )}
          </Row>
          <Row
            label="Test connection"
            description={test.description("Sends a short request with this profile and model.")}
          >
            {test.button}
          </Row>
        </>
      )}
    </Section>
  )
}
