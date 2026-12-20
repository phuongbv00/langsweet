import { ArrowLeft, Plus, Trash2 } from "lucide-react"
import { useState } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { featureLlms } from "@/features/llm"
import { app, type Profile, type ProfileInfo, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"
import { Badge, Row, Section } from "./layout"
import { useSettingsNav } from "./nav"
import { KEY_STORE, KIND_LABEL, list, ProfileKeyInput, useConnectionTest, useProfiles } from "./profiles"

/**
 * Provider profiles: service, base URL and API key. Shared: each feature picks one in its own
 * tab, with its own model, so editing a profile here affects every feature that uses it.
 */
export function ProfilesSettings() {
  const { platform } = useSettings()
  const { go, intent } = useSettingsNav()
  const { profiles, refresh } = useProfiles()
  const forFeature = intent ? featureLlms.find((f) => f.id === intent.newProfileFor) : undefined
  // The profile just added: its API key field gets the focus.
  const [added, setAdded] = useState<string | null>(null)

  if (!profiles) return null
  return (
    <>
      {forFeature && (
        <div className="-mb-4">
          <Button variant="ghost" size="sm" onClick={() => go(forFeature.id)}>
            <ArrowLeft /> Back to {forFeature.title}
          </Button>
        </div>
      )}

      <AddProfile forFeature={forFeature} first={profiles.length === 0} onAdded={setAdded} />

      {profiles.map((profile) => (
        <ProfileSection key={profile.id} profile={profile} focusKey={profile.id === added} onKeySaved={refresh} />
      ))}

      {profiles.length > 0 && (
        <p className="-mt-4 text-xs text-muted-foreground">
          API keys are stored in {KEY_STORE[platform.os]}. Each feature picks a profile and its own model in its tab.
        </p>
      )}
    </>
  )
}

function ProfileSection({
  profile,
  focusKey,
  onKeySaved,
}: {
  profile: ProfileInfo
  focusKey: boolean
  onKeySaved: () => void
}) {
  const { catalog, update, updateDebounced } = useSettings()
  const [error, setError] = useState<string | null>(null)
  const test = useConnectionTest({ profile: profile.id, model: "" })
  const edit = (patch: Partial<Profile>, debounced = false) =>
    (debounced ? updateDebounced : update)((draft) => {
      const target = draft.profiles.find((p) => p.id === profile.id)
      if (target) Object.assign(target, patch)
    })
  const id = (name: string) => `profile-${profile.id}-${name}`
  const used = profile.usedBy.length > 0

  return (
    <Section
      title={profile.label}
      footer={
        used
          ? `Used by ${list(profile.usedBy)}: changes here apply to ${profile.usedBy.length > 1 ? "all of them" : "it"}.`
          : "Not used by any feature."
      }
    >
      <Row label="Name" htmlFor={id("name")}>
        <Input
          id={id("name")}
          className="w-48"
          value={profile.label}
          onChange={(e) => edit({ label: e.target.value }, true)}
        />
      </Row>
      <Row label="Service">
        <Tabs value={profile.kind} onValueChange={(kind) => edit({ kind: kind as ProviderKind })}>
          <TabsList>
            <TabsTrigger value="claude">Claude</TabsTrigger>
            <TabsTrigger value="openAICompatible">OpenAI-compatible</TabsTrigger>
          </TabsList>
        </Tabs>
      </Row>
      {profile.kind === "openAICompatible" && (
        <Row
          label="Base URL"
          description="OpenAI, OpenRouter, Ollama (http://localhost:11434/v1), LM Studio…"
          htmlFor={id("base")}
        >
          <Input
            id={id("base")}
            className="w-56"
            value={profile.baseURL}
            placeholder={catalog.openAIDefaultBaseURL}
            onChange={(e) => edit({ baseURL: e.target.value }, true)}
          />
        </Row>
      )}
      <Row
        label="API key"
        description={
          profile.kind === "claude"
            ? "Get one at console.anthropic.com → API Keys."
            : "Leave empty if the server needs none."
        }
        htmlFor={id("key")}
      >
        <ProfileKeyInput id={id("key")} profile={profile} autoFocus={focusKey} onSaved={onKeySaved} />
      </Row>
      <Row
        label="Test connection"
        description={
          error ? (
            <span className="text-destructive">{error}</span>
          ) : (
            test.description("Sends a short request with the default model.")
          )
        }
      >
        <Button
          variant="ghost"
          size="icon"
          aria-label={`Remove ${profile.label}`}
          title={used ? `Used by ${list(profile.usedBy)}: pick another profile there first.` : "Remove this profile"}
          disabled={used}
          onClick={() =>
            app
              .removeProfile(profile.id)
              .then(() => setError(null))
              .catch((e) => setError(String(e)))
          }
        >
          <Trash2 />
        </Button>
        {test.button}
      </Row>
    </Section>
  )
}

function AddProfile({
  forFeature,
  first,
  onAdded,
}: {
  forFeature?: { id: string; title: string }
  first: boolean
  onAdded: (id: string) => void
}) {
  const { catalog } = useSettings()
  const [label, setLabel] = useState("")
  const [kind, setKind] = useState<ProviderKind>("claude")
  const [error, setError] = useState<string | null>(null)

  const add = () =>
    app
      .addProfile({ label, kind, baseURL: catalog.openAIDefaultBaseURL }, forFeature?.id ?? null)
      .then((profile) => {
        setLabel("")
        setError(null)
        onAdded(profile.id)
      })
      .catch((e) => setError(String(e)))

  return (
    <Section
      title={forFeature ? `New profile for ${forFeature.title}` : "Add a profile"}
      footer={
        first
          ? "A profile is a provider account: the service, its base URL and an API key. Add one, then enter its key below."
          : forFeature
            ? `${forFeature.title} will use it. After adding it, enter its API key below.`
            : undefined
      }
    >
      <Row
        label={
          <>
            Profile
            {first && <Badge>Required</Badge>}
          </>
        }
        description="For example “Claude personal”, “Claude work”, “Ollama”."
        htmlFor="new-profile-label"
      >
        <Input
          id="new-profile-label"
          className="w-36"
          autoFocus={!!forFeature || first}
          value={label}
          placeholder={KIND_LABEL[kind]}
          onChange={(e) => setLabel(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && add()}
        />
        <Tabs value={kind} onValueChange={(k) => setKind(k as ProviderKind)}>
          <TabsList>
            <TabsTrigger value="claude">Claude</TabsTrigger>
            <TabsTrigger value="openAICompatible">OpenAI</TabsTrigger>
          </TabsList>
        </Tabs>
        <Button variant="secondary" onClick={add}>
          <Plus /> Add
        </Button>
      </Row>
      {error && <p className="pt-2 text-xs text-destructive">{error}</p>}
    </Section>
  )
}
