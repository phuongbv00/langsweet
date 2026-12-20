import { ArrowLeft, Check, CircleCheck, CircleX } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { featureLlms } from "@/features/llm"
import { app, type ProfileInfo } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"
import { useSettingsNav } from "./nav"
import {
  createProviderProfile,
  KEY_STORE,
  list,
  profileFor,
  PROVIDER_TYPES,
  PROVIDERS,
  type ProviderType,
  useProfiles,
} from "./profiles"

/**
 * Providers: pick the one you use and enter its API key, nothing else. Each feature picks
 * its provider and model in its own tab.
 */
export function ProvidersSettings() {
  const { platform } = useSettings()
  const { go, intent } = useSettingsNav()
  const { profiles, refresh } = useProfiles()
  const from = intent ? featureLlms.find((f) => f.id === intent.from) : undefined

  if (!profiles) return null
  return (
    <>
      {from && (
        <div className="-mb-4">
          <Button variant="ghost" size="sm" onClick={() => go(from.id)}>
            <ArrowLeft /> Back to {from.title}
          </Button>
        </div>
      )}
      <Section
        title="Providers"
        footer={`Enter the API key of the provider you use. Keys are stored in ${KEY_STORE[platform.os]}.`}
      >
        {PROVIDER_TYPES.map((type) => (
          <ProviderRow
            key={type}
            type={type}
            profile={profileFor(profiles, type)}
            autoFocus={intent?.provider === type}
            onSaved={refresh}
          />
        ))}
      </Section>
    </>
  )
}

type Status = { kind: "idle" } | { kind: "busy" } | { kind: "ok" | "error"; text: string }

function ProviderRow({
  type,
  profile,
  autoFocus,
  onSaved,
}: {
  type: ProviderType
  profile?: ProfileInfo
  autoFocus: boolean
  onSaved: () => void
}) {
  const { settings, update } = useSettings()
  const provider = PROVIDERS[type]
  const custom = type === "custom"
  const [key, setKey] = useState("")
  const [savedKey, setSavedKey] = useState("")
  const [url, setURL] = useState(profile?.baseURL ?? "")
  const [status, setStatus] = useState<Status>({ kind: "idle" })

  useEffect(() => {
    if (!profile) return
    app.getProfileKey(profile.id).then((saved) => {
      setKey(saved)
      setSavedKey(saved)
    })
  }, [profile?.id])
  useEffect(() => setURL(profile?.baseURL ?? ""), [profile?.baseURL])

  const urlChanged = custom && url.trim() !== (profile?.baseURL ?? "")
  const dirty = key.trim() !== savedKey || urlChanged
  const busy = status.kind === "busy"

  const save = async () => {
    if (!dirty || busy) return
    setStatus({ kind: "busy" })
    try {
      let target = profile
      if (!target) {
        target = { ...(await createProviderProfile(type, custom ? url.trim() : undefined)), usedBy: [], hasKey: false }
      } else if (urlChanged) {
        const id = target.id
        update((draft) => {
          const stored = draft.profiles.find((p) => p.id === id)
          if (stored) stored.baseURL = url.trim()
        })
      }
      await app.setProfileKey(target.id, key)
      setSavedKey(key.trim())
      onSaved()

      if (!key.trim() && !custom) return setStatus({ kind: "ok", text: "Key removed." })
      // Check it straight away, with the model a feature uses here (or the default one).
      const model = featureLlms.map((f) => f.get(settings)).find((c) => c.profile === target.id && c.model)?.model ?? ""
      if (!model && !provider.hasDefaultModel) {
        return setStatus({ kind: "ok", text: "Saved. Now set the model name in the Selection or Screenshot tab." })
      }
      await app.testConnection({ profile: target.id, model })
      setStatus({ kind: "ok", text: "Connected" })
    } catch (error) {
      setStatus({ kind: "error", text: String(error) })
    }
  }

  const usedBy = profile?.usedBy.length ? ` Used by ${list(profile.usedBy)}.` : ""
  const description: ReactNode =
    status.kind === "ok" ? (
      <span className="flex items-center gap-1.5 text-green-600">
        <CircleCheck className="size-3.5 shrink-0" /> {status.text}
      </span>
    ) : status.kind === "error" ? (
      <span className="selectable flex items-start gap-1.5 whitespace-pre-wrap text-destructive">
        <CircleX className="mt-0.5 size-3.5 shrink-0" /> {status.text}
      </span>
    ) : (
      provider.keyHint + usedBy
    )
  const onEnter = (e: React.KeyboardEvent) => e.key === "Enter" && save()

  return (
    <Row
      label={
        <>
          {provider.label}
          {savedKey && (
            <Check className="ml-1.5 inline size-4 text-green-600" aria-label="Key saved">
              <title>Key saved</title>
            </Check>
          )}
        </>
      }
      description={description}
      htmlFor={`provider-${type}-key`}
    >
      {/* Two rows (URL, then key) in the same columns as the single-key rows above. */}
      <div className="grid grid-cols-[12rem_auto] items-center gap-2">
        {custom && (
          <>
            <Input
              aria-label="Server URL"
              spellCheck={false}
              value={url}
              placeholder="http://localhost:11434/v1"
              onChange={(e) => {
                setURL(e.target.value)
                setStatus({ kind: "idle" })
              }}
              onKeyDown={onEnter}
            />
            <span />
          </>
        )}
        <Input
          id={`provider-${type}-key`}
          type="password"
          autoFocus={autoFocus}
          autoComplete="off"
          spellCheck={false}
          value={key}
          placeholder={custom ? "API key (optional)" : "API key"}
          onChange={(e) => {
            setKey(e.target.value)
            setStatus({ kind: "idle" })
          }}
          onKeyDown={onEnter}
        />
        <Button variant="secondary" onClick={save} disabled={!dirty || busy}>
          {busy && <Spinner />} Save
        </Button>
      </div>
    </Row>
  )
}
