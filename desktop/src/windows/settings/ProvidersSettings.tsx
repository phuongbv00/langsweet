import { CircleCheck, CircleX, Pencil, Plus } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { featureLlms, type FeatureLlm } from "@/features/llm"
import { app, type FreeQuota, type ProfileInfo } from "@/lib/ipc"
import { cn } from "@/lib/utils"
import { useSettings } from "./context"
import { Row, Section } from "./layout"
import { ModelPicker } from "./ModelPicker"
import { FREE_NOTE, KEY_STORE, PROVIDER_TYPES, providerOf, PROVIDERS, type ProviderType, useConnectionTest, useProfiles } from "./profiles"

/** Result of the check made after a provider is saved. */
type Check = { kind: "busy" } | { kind: "ok" } | { kind: "error"; text: string }

/**
 * Providers: the user's own list, one of them in use, and the model of each feature on it.
 * Switching provider puts every feature on the new one's default (lightest) model.
 */
export function ProvidersSettings() {
  const { platform, catalog } = useSettings()
  const profiles = useProfiles()
  /** The profile id being edited, or "new". */
  const [editing, setEditing] = useState<string | null>(null)
  const [checks, setChecks] = useState<Record<string, Check>>({})

  if (!profiles) return null
  const active = profiles.find((p) => p.active)
  const adding = editing === "new" || profiles.length === 0
  // One LangSweet Free is enough: it has no settings.
  const types = PROVIDER_TYPES.filter(
    (t) => t !== "free" || (catalog.freeAvailable && !profiles.some((p) => providerOf(p) === "free")),
  )
  const setCheck = (id: string, check: Check) => setChecks((all) => ({ ...all, [id]: check }))

  const onSaved = async (id: string) => {
    setEditing(null)
    const saved = (await app.profiles()).find((p) => p.id === id)
    // Without a key there is nothing to check; a custom server needs a model first.
    if (!saved || !saved.defaultModel || !saved.hasKey) {
      return setChecks(({ [id]: _, ...rest }) => rest)
    }
    setCheck(id, { kind: "busy" })
    app.testConnection({ profile: id, model: "" }).then(
      () => setCheck(id, { kind: "ok" }),
      (e) => setCheck(id, { kind: "error", text: String(e) }),
    )
  }

  return (
    <>
      <Section
        title="Providers"
        footer={`Every feature translates with the selected provider. API keys are stored in ${KEY_STORE[platform.os]}.`}
      >
        {profiles.length > 0 && (
          <div role="radiogroup" aria-label="Provider in use" className="divide-y">
            {profiles.map((profile) =>
              editing === profile.id ? (
                <ProviderForm key={profile.id} types={types} profile={profile} onCancel={() => setEditing(null)} onSaved={onSaved} />
              ) : (
                <ProviderRow
                  key={profile.id}
                  profile={profile}
                  check={checks[profile.id]}
                  onEdit={() => setEditing(profile.id)}
                />
              ),
            )}
          </div>
        )}
        {adding ? (
          <ProviderForm types={types} onCancel={profiles.length > 0 ? () => setEditing(null) : undefined} onSaved={onSaved} />
        ) : (
          <div className="py-3">
            <Button variant="outline" onClick={() => setEditing("new")}>
              <Plus /> Add provider
            </Button>
          </div>
        )}
      </Section>

      {active && providerOf(active) !== "free" && (
        <Section title="Models" footer="Selecting another provider resets these to its default model.">
          {featureLlms
            .filter((f) => !f.os || f.os.includes(platform.os))
            .map((feature) => (
              <ModelRow key={`${active.id} ${feature.id}`} feature={feature} profile={active} />
            ))}
        </Section>
      )}
    </>
  )
}

function ProviderRow({ profile, check, onEdit }: { profile: ProfileInfo; check?: Check; onEdit: () => void }) {
  const type = providerOf(profile)
  const quota = useFreeQuota(type === "free" && profile.active)
  const service = type === "custom" ? profile.baseURL : PROVIDERS[type].label
  const status: ReactNode =
    check?.kind === "busy" ? (
      "Connecting…"
    ) : check?.kind === "ok" ? (
      <span className="flex items-center gap-1.5 text-green-600">
        <CircleCheck className="size-3.5 shrink-0" /> Connected
      </span>
    ) : check?.kind === "error" ? (
      <span className="selectable flex items-start gap-1.5 whitespace-pre-wrap text-destructive">
        <CircleX className="mt-0.5 size-3.5 shrink-0" /> {check.text}
      </span>
    ) : type === "free" ? (
      <>
        {quota && (
          <span className={cn("block text-foreground", quota.remaining === 0 && "text-destructive")}>
            {quota.remaining === 0 ? "Used up" : `${Math.max(1, Math.round(quota.remaining * 100))}% left`} today, full again at{" "}
            {resetTime(quota)}
          </span>
        )}
        {FREE_NOTE}
      </>
    ) : !profile.hasKey && type !== "custom" ? (
      <span className="text-destructive">No API key yet</span>
    ) : (
      service !== profile.label && service
    )

  return (
    <div className="flex min-h-14 items-center gap-2 py-2">
      <button
        type="button"
        role="radio"
        aria-checked={profile.active}
        aria-label={profile.label}
        onClick={() => !profile.active && app.useProfile(profile.id).catch((e) => console.error(e))}
        className="flex min-w-0 flex-1 items-center gap-3 rounded-lg py-1.5 text-left outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
      >
        <span
          className={cn(
            "flex size-4 shrink-0 items-center justify-center rounded-full border",
            profile.active ? "border-primary bg-primary" : "border-input",
          )}
        >
          {profile.active && <span className="size-1.5 rounded-full bg-primary-foreground" />}
        </span>
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="truncate text-sm">{profile.label}</span>
          {status && <span className="text-[13px] leading-snug break-words text-muted-foreground">{status}</span>}
        </span>
      </button>
      <Button variant="ghost" size="icon-sm" aria-label={`Edit ${profile.label}`} title="Edit" onClick={onEdit}>
        <Pencil />
      </Button>
    </div>
  )
}

const resetTime = (quota: FreeQuota) =>
  new Date(Date.now() + quota.resetsIn * 1000).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })

/** Today's quota, asked again when the window comes back to the front; null when unknown. */
function useFreeQuota(enabled: boolean) {
  const [quota, setQuota] = useState<FreeQuota | null>(null)
  useEffect(() => {
    if (!enabled) return
    let live = true
    const load = () =>
      app.freeQuota().then(
        (q) => live && setQuota(q),
        (e) => console.warn(e),
      )
    load()
    window.addEventListener("focus", load)
    return () => {
      live = false
      window.removeEventListener("focus", load)
    }
  }, [enabled])
  return quota
}

/** Creates a provider (no `profile`) or edits one, whose type then stays. */
function ProviderForm({
  types,
  profile,
  onCancel,
  onSaved,
}: {
  /** The types that can be created. */
  types: ProviderType[]
  profile?: ProfileInfo
  onCancel?: () => void
  onSaved: (id: string) => void
}) {
  const [type, setType] = useState<ProviderType>(profile ? providerOf(profile) : types[0])
  const [name, setName] = useState(profile?.label ?? "")
  const [url, setURL] = useState(profile?.baseURL ?? "")
  const [key, setKey] = useState("")
  /** The stored key; null until it is read. */
  const [savedKey, setSavedKey] = useState<string | null>(profile ? null : "")
  const [busy, setBusy] = useState(false)
  const [confirming, setConfirming] = useState(false)
  const [error, setError] = useState("")
  const provider = PROVIDERS[type]
  const custom = type === "custom"
  const free = type === "free"
  const id = profile?.id

  useEffect(() => {
    if (!id) return
    let live = true
    app.getProfileKey(id).then(
      (stored) => {
        if (!live) return
        setSavedKey(stored)
        setKey(stored)
      },
      (e) => live && setError(String(e)),
    )
    return () => {
      live = false
    }
  }, [id])

  const validURL = !custom || /^https?:\/\/[^/]/.test(url.trim())
  const ready = savedKey !== null && validURL && (custom || free || key.trim() !== "" || !!profile)

  const run = async (action: () => Promise<void>) => {
    setBusy(true)
    setError("")
    try {
      await action()
    } catch (e) {
      setError(String(e))
      setBusy(false)
    }
  }

  const save = () => {
    if (!ready || busy) return
    run(async () => {
      const saved = await app.saveProfile(
        {
          id: id ?? "",
          label: name.trim() || provider.label,
          kind: provider.kind,
          baseURL: custom ? url.trim() : (provider.baseURL ?? ""),
        },
        free || key.trim() === savedKey ? null : key,
      )
      onSaved(saved.id)
    })
  }

  const field = "grid grid-cols-[7rem_1fr] items-center gap-3 text-sm"
  return (
    <form
      className="flex flex-col gap-3 py-4"
      onSubmit={(e) => {
        e.preventDefault()
        save()
      }}
      onKeyDown={(e) => e.key === "Escape" && onCancel?.()}
    >
      <div className={field}>
        <span>Type</span>
        {profile ? (
          <span className="text-muted-foreground">{provider.label}</span>
        ) : (
          <Select value={type} onValueChange={(t) => setType(t as ProviderType)}>
            <SelectTrigger className="w-full" aria-label="Type">
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {types.map((t) => (
                <SelectItem key={t} value={t}>
                  {t === "custom" ? "Custom (OpenAI-compatible server)" : PROVIDERS[t].label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </div>
      {free && <p className="text-[13px] leading-snug text-muted-foreground">{FREE_NOTE}</p>}
      {!free && (
        <label className={field}>
          <span>Name</span>
          <Input value={name} placeholder={provider.label} spellCheck={false} onChange={(e) => setName(e.target.value)} />
        </label>
      )}
      {custom && (
        <label className={field}>
          <span>Server URL</span>
          <Input
            value={url}
            placeholder="http://localhost:11434/v1"
            spellCheck={false}
            onChange={(e) => setURL(e.target.value)}
          />
        </label>
      )}
      {!free && (
        <label className={cn(field, "items-start")}>
          <span className="pt-1.5">API key</span>
          <span className="flex flex-col gap-1.5">
            <Input
              type="password"
              autoComplete="off"
              spellCheck={false}
              value={key}
              disabled={savedKey === null}
              onChange={(e) => setKey(e.target.value)}
            />
            <span className="text-xs text-muted-foreground">{provider.keyHint}</span>
          </span>
        </label>
      )}
      {error && <div className="selectable text-[13px] whitespace-pre-wrap text-destructive">{error}</div>}
      <div className="flex items-center justify-end gap-2">
        {profile &&
          (confirming ? (
            <Button
              type="button"
              variant="destructive"
              className="mr-auto"
              disabled={busy}
              onClick={() =>
                run(async () => {
                  await app.removeProfile(profile.id)
                  onCancel?.()
                })
              }
            >
              {free ? "Delete it?" : "Delete it and its API key?"}
            </Button>
          ) : (
            <Button type="button" variant="ghost" className="mr-auto" onClick={() => setConfirming(true)}>
              Delete
            </Button>
          ))}
        {onCancel && (
          <Button type="button" variant="ghost" onClick={onCancel}>
            Cancel
          </Button>
        )}
        {!(free && profile) && (
          <Button type="submit" disabled={!ready || busy}>
            {busy && <Spinner />} {profile ? "Save" : "Add"}
          </Button>
        )}
      </div>
    </form>
  )
}

/** A feature's own model on the provider in use. */
function ModelRow({ feature, profile }: { feature: FeatureLlm; profile: ProfileInfo }) {
  const { settings, update } = useSettings()
  const { model } = feature.get(settings)
  const test = useConnectionTest({ profile: profile.id, model })
  const needsKey = !profile.hasKey && providerOf(profile) !== "custom"
  const needsModel = !model && !profile.defaultModel

  return (
    <Row
      label={feature.title}
      description={test.description(needsModel ? <span className="text-destructive">Pick a model.</span> : undefined)}
    >
      <ModelPicker
        profileId={profile.id}
        value={model}
        defaultModel={profile.defaultModel ?? undefined}
        disabled={needsKey}
        label={`${feature.title} model`}
        // With the profile it was picked for: the backend drops it if another one is in use by then.
        onChange={(next) =>
          update((draft) => void Object.assign(feature.get(draft), { profile: profile.id, model: next }))
        }
      />
      {!needsKey && !needsModel && test.button}
    </Row>
  )
}
