import { CircleCheck, CircleX, Info, Pencil, Plus } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { Tooltip, TooltipContent, TooltipTrigger } from "@/components/ui/tooltip"
import { featureLlms, type FeatureLlm } from "@/features/llm"
import { app, type ProfileInfo } from "@/lib/ipc"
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
  const { platform } = useSettings()
  const profiles = useProfiles()
  /** The profile id being edited, or "new". */
  const [editing, setEditing] = useState<string | null>(null)
  const [checks, setChecks] = useState<Record<string, Check>>({})

  if (!profiles) return null
  const active = profiles.find((p) => p.active)
  const adding = editing === "new" || profiles.length === 0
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
        title="AI Service"
        footer={`All features use the selected service. API keys are stored in ${KEY_STORE[platform.os]}.`}
      >
        {profiles.length > 0 && (
          <div role="radiogroup" aria-label="AI service in use" className="divide-y">
            {profiles.map((profile) =>
              editing === profile.id ? (
                <ProviderForm key={profile.id} profile={profile} onCancel={() => setEditing(null)} onSaved={onSaved} />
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
          <ProviderForm onCancel={profiles.length > 0 ? () => setEditing(null) : undefined} onSaved={onSaved} />
        ) : (
          <div className="py-3">
            <Button variant="outline" onClick={() => setEditing("new")}>
              <Plus /> Add AI service
            </Button>
          </div>
        )}
      </Section>

      {active && providerOf(active) !== "free" && (
        <Section title="Models" footer="Switching to another service resets these to its default model.">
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
  const usage = useFreeUsage(type === "free" && profile.active)
  const service = type === "custom" ? profile.baseURL : PROVIDERS[type].label
  const status: ReactNode =
    check?.kind === "busy" ? (
      "Connecting…"
    ) : check?.kind === "ok" ? (
      <span className="flex items-center gap-1.5 text-success">
        <CircleCheck className="size-3.5 shrink-0" /> Connected
      </span>
    ) : check?.kind === "error" ? (
      <span className="selectable flex items-start gap-1.5 whitespace-pre-wrap text-destructive">
        <CircleX className="mt-0.5 size-3.5 shrink-0" /> {check.text}
      </span>
    ) : type === "free" ? (
      <FreeUsage usage={usage} />
    ) : !profile.hasKey && type !== "custom" ? (
      <span className="text-destructive">No API key</span>
    ) : (
      service !== profile.label && service
    )

  return (
    <div className="flex min-h-14 items-center gap-2 py-2">
      {/* The radio button lies under its content, so that the content can hold the info button. */}
      <div className={cn("relative flex min-w-0 flex-1 gap-3 py-1.5", status ? "items-start" : "items-center")}>
        <button
          type="button"
          role="radio"
          aria-checked={profile.active}
          aria-label={profile.label}
          onClick={() => !profile.active && app.useProfile(profile.id).catch((e) => console.error(e))}
          className="absolute inset-0 rounded-lg outline-none focus-visible:ring-3 focus-visible:ring-ring/50"
        />
        <span
          className={cn(
            "pointer-events-none relative flex size-4 shrink-0 items-center justify-center rounded-full border",
            // Level with the name, the first of several lines.
            status && "mt-0.5",
            profile.active ? "border-primary bg-primary" : "border-input",
          )}
        >
          {profile.active && <span className="size-1.5 rounded-full bg-primary-foreground" />}
        </span>
        <span className="pointer-events-none relative flex min-w-0 flex-1 flex-col gap-0.5">
          <span className="flex items-center gap-1">
            <span className="truncate text-sm">{profile.label}</span>
            {type === "free" && (
              <Tooltip>
                <TooltipTrigger asChild>
                  <button
                    type="button"
                    aria-label={`About ${profile.label}`}
                    className="pointer-events-auto rounded-full p-0.5 text-muted-foreground outline-none hover:text-foreground focus-visible:ring-3 focus-visible:ring-ring/50"
                  >
                    <Info className="size-3.5" />
                  </button>
                </TooltipTrigger>
                <TooltipContent side="right">{FREE_NOTE}</TooltipContent>
              </Tooltip>
            )}
          </span>
          {status && <span className="text-[13px] leading-snug break-words text-muted-foreground">{status}</span>}
        </span>
      </div>
      {/* LangSweet Free is built in and has no settings. */}
      {type !== "free" && (
        <Button variant="ghost" size="icon-sm" aria-label={`Edit ${profile.label}`} title="Edit" onClick={onEdit}>
          <Pencil />
        </Button>
      )}
    </div>
  )
}

/** Today's usage as bars. They are always there; their figures come once they are known. */
function FreeUsage({ usage }: { usage?: Usage }) {
  const started = !!usage && (usage.used > 0 || (usage.live ?? 0) > 0)
  return (
    <span className="flex flex-col gap-1.5">
      <span className="flex justify-between gap-3">
        <span>Free, with daily limits</span>
        {started && <span className="tabular-nums">Resets at {timeOf(usage.resetsAt)}</span>}
      </span>
      <UsageBar label="Translations" used={usage?.used} />
      {usage?.live !== undefined && <UsageBar label="Live translation" used={usage.live} />}
      {usage?.minutes !== undefined && (
        <span className="flex justify-between gap-3">
          <span>Session recaps</span>
          <span className={cn("tabular-nums", usage.minutes === 0 && "text-destructive")}>{usage.minutes} left today</span>
        </span>
      )}
    </span>
  )
}

function UsageBar({ label, used = 0 }: { label: string; used?: number }) {
  // Never "0%" once something is used, nor "100%" while something is left.
  const percent = used <= 0 ? 0 : used >= 1 ? 100 : Math.min(99, Math.max(1, Math.round(used * 100)))
  const full = percent === 100
  return (
    <span className="flex items-center gap-3">
      <span className="w-28 shrink-0">{label}</span>
      <span
        role="progressbar"
        aria-label={`${label}: daily limit used`}
        aria-valuenow={percent}
        className="h-1.5 flex-1 overflow-hidden rounded-full bg-muted"
      >
        <span
          className={cn("block h-full rounded-full transition-[width]", full ? "bg-destructive" : "bg-primary")}
          style={{ width: `${percent}%` }}
        />
      </span>
      <span className={cn("w-10 shrink-0 text-right tabular-nums", full && "text-destructive")}>{percent}%</span>
    </span>
  )
}

const timeOf = (time: number) => new Date(time).toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" })

/**
 * `used` and `live` are 0–1, `minutes` is how many are left; `resetsAt` is in ms, 0 when nothing
 * is used yet. `live` and `minutes` are missing when the server does not say.
 */
type Usage = { used: number; live?: number; minutes?: number; resetsAt: number }

const USAGE_KEY = "langsweet-free-usage"

/** The last known usage, so the bar is right from the first frame; undefined when unknown. */
function cachedUsage(): Usage | undefined {
  try {
    const usage: Usage | null = JSON.parse(localStorage.getItem(USAGE_KEY) ?? "null")
    if (!usage) return undefined
    // Full again since then.
    return usage.resetsAt > Date.now() ? usage : { used: 0, resetsAt: 0 }
  } catch {
    return undefined
  }
}

/**
 * Today's usage of LangSweet Free: the last known one, updated now and when the window comes to
 * the front. Not updated while another provider is in use (`update` false): nothing uses it up
 * then, and asking reads its token from the keychain.
 */
function useFreeUsage(update: boolean) {
  const [usage, setUsage] = useState(cachedUsage)
  useEffect(() => {
    if (!update) return
    let live = true
    const load = () =>
      app.freeQuota().then(
        (quota) => {
          const next = quota
            ? {
                used: 1 - quota.remaining,
                live: quota.live === null ? undefined : 1 - quota.live,
                minutes: quota.minutes ?? undefined,
                resetsAt: Date.now() + quota.resetsIn * 1000,
              }
            : { used: 0, resetsAt: 0 }
          localStorage.setItem(USAGE_KEY, JSON.stringify(next))
          if (live) setUsage(next)
        },
        (e) => console.warn(e),
      )
    load()
    window.addEventListener("focus", load)
    return () => {
      live = false
      window.removeEventListener("focus", load)
    }
  }, [update])
  return usage
}

const NEW_TYPES = PROVIDER_TYPES.filter((t) => t !== "free")

/** Creates a provider (no `profile`) or edits one, whose type then stays. */
function ProviderForm({
  profile,
  onCancel,
  onSaved,
}: {
  profile?: ProfileInfo
  onCancel?: () => void
  onSaved: (id: string) => void
}) {
  const [type, setType] = useState<ProviderType>(profile ? providerOf(profile) : NEW_TYPES[0])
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
  const ready = savedKey !== null && validURL && (custom || key.trim() !== "" || !!profile)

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
        key.trim() === savedKey ? null : key,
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
              {NEW_TYPES.map((t) => (
                <SelectItem key={t} value={t}>
                  {t === "custom" ? "Custom (OpenAI-compatible server)" : PROVIDERS[t].label}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
        )}
      </div>
      <label className={field}>
        <span>Name</span>
        <Input value={name} placeholder={provider.label} spellCheck={false} onChange={(e) => setName(e.target.value)} />
      </label>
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
              Delete this service and its API key?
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
        <Button type="submit" disabled={!ready || busy}>
          {busy && <Spinner />} {profile ? "Save" : "Add"}
        </Button>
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
      description={test.description(needsModel ? <span className="text-destructive">Choose a model.</span> : undefined)}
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
