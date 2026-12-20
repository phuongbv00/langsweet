import { ChevronDown } from "lucide-react"

import { Button } from "@/components/ui/button"
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuTrigger } from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { featureLlms } from "@/features/llm"
import type { LlmChoice } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"
import { useSettingsNav } from "./nav"
import {
  createProviderProfile,
  profileFor,
  providerOf,
  PROVIDER_TYPES,
  PROVIDERS,
  type ProviderType,
  useConnectionTest,
  useProfiles,
} from "./profiles"

/**
 * A feature's provider and model. The provider's key is set in the Providers tab; the model
 * is this feature's own, so changing it never changes another feature.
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

  if (!profiles) return null
  const profile = profiles.find((p) => p.id === choice.profile)
  const type = profile ? providerOf(profile) : undefined
  const provider = type ? PROVIDERS[type] : undefined
  const setKey = () => type && go("providers", { provider: type, from: featureId })

  const pick = async (next: ProviderType) => {
    if (next === type) return
    const existing = profileFor(profiles, next)
    // Another provider's model would not exist there: back to its default.
    if (existing) change({ profile: existing.id, model: "" })
    else await createProviderProfile(next, undefined, featureId)
  }

  const needsKey = profile && !profile.hasKey && type !== "custom"
  const needsModel = provider && !provider.hasDefaultModel && !choice.model.trim()
  const defaultModel = type === "claude" ? catalog.claudeDefaultModel : catalog.openAIDefaultModel

  return (
    <Section title="Model">
      <Row
        label="Provider"
        description={
          !profile ? (
            <span className="text-destructive">Pick the provider {feature.title} translates with.</span>
          ) : needsKey ? (
            <span className="text-destructive">No API key yet. Enter it in the Providers tab.</span>
          ) : (
            "Its API key is set in the Providers tab."
          )
        }
      >
        {needsKey && <Button onClick={setKey}>Enter key</Button>}
        <Select value={type ?? ""} onValueChange={(t) => pick(t as ProviderType)}>
          <SelectTrigger className="w-44" aria-label="Provider">
            <SelectValue placeholder="Pick a provider" />
          </SelectTrigger>
          <SelectContent>
            {PROVIDER_TYPES.map((t) => (
              <SelectItem key={t} value={t}>
                {PROVIDERS[t].label}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </Row>

      {profile && provider && (
        <>
          <Row
            label="Model"
            description={
              needsModel ? (
                <span className="text-destructive">Required: the model name, e.g. {provider.modelExample}.</span>
              ) : provider.hasDefaultModel ? (
                type === "claude" ? (
                  "Pick a preset or enter any model ID. Empty = the default."
                ) : (
                  "Any OpenAI model ID. Empty = the default."
                )
              ) : (
                "The model name the provider expects."
              )
            }
            htmlFor={`${featureId}-model`}
          >
            <Input
              id={`${featureId}-model`}
              className={type === "claude" ? "w-44" : "w-56"}
              value={choice.model}
              placeholder={provider.hasDefaultModel ? defaultModel : provider.modelExample}
              aria-invalid={!!needsModel}
              onChange={(e) => change({ model: e.target.value }, true)}
            />
            {type === "claude" && (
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
          <Row label="Test connection" description={test.description("Sends a short request with this provider and model.")}>
            {test.button}
          </Row>
        </>
      )}
    </Section>
  )
}
