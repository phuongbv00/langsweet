import { CircleCheck, CircleX } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { app, type LlmChoice, type ProfileInfo, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"

export const KIND_LABEL: Record<ProviderKind, string> = {
  claude: "Claude",
  openAICompatible: "OpenAI-compatible",
}

export const KEY_STORE: Record<string, string> = {
  macos: "the macOS Keychain",
  windows: "Windows Credential Manager",
  linux: "your keyring (Secret Service)",
}

/** The profiles with their usage, refreshed whenever settings change. */
export function useProfiles() {
  const { settings } = useSettings()
  const [profiles, setProfiles] = useState<ProfileInfo[] | null>(null)
  const [version, setVersion] = useState(0)
  useEffect(() => {
    let live = true
    app.profiles().then((p) => live && setProfiles(p))
    return () => {
      live = false
    }
  }, [settings, version])
  return { profiles, refresh: () => setVersion((v) => v + 1) }
}

export function list(names: string[]) {
  return names.length <= 1 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`
}

/**
 * API key of a profile. A profile may be used by several features, so saving a key that more
 * than one feature uses names them and asks first.
 */
export function ProfileKeyInput({
  id,
  profile,
  autoFocus,
  onSaved,
}: {
  id?: string
  profile: ProfileInfo
  autoFocus?: boolean
  onSaved?: () => void
}) {
  const [saved, setSaved] = useState("")
  const [value, setValue] = useState("")
  const [confirming, setConfirming] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setConfirming(false)
    setError(null)
    app.getProfileKey(profile.id).then((key) => {
      setSaved(key)
      setValue(key)
    })
  }, [profile.id])

  const dirty = value.trim() !== saved
  const save = () => {
    setConfirming(false)
    app
      .setProfileKey(profile.id, value)
      .then(() => {
        setSaved(value.trim())
        setError(null)
        onSaved?.()
      })
      .catch((e) => setError(String(e)))
  }
  const submit = () => {
    if (!dirty) return
    if (profile.usedBy.length > 1) setConfirming(true)
    else save()
  }

  return (
    <div className="flex flex-col items-end gap-1.5">
      <div className="flex items-center gap-2">
        <Input
          id={id}
          type="password"
          className="w-48"
          autoFocus={autoFocus}
          autoComplete="off"
          spellCheck={false}
          value={value}
          placeholder={profile.kind === "claude" ? "sk-ant-…" : "Optional"}
          onChange={(e) => {
            setValue(e.target.value)
            setConfirming(false)
          }}
          onKeyDown={(e) => e.key === "Enter" && submit()}
          aria-invalid={!!error}
        />
        <Button variant="secondary" onClick={submit} disabled={!dirty}>
          Save
        </Button>
      </div>
      {confirming && (
        <div className="flex max-w-72 flex-col items-end gap-1.5 text-right text-xs text-muted-foreground">
          <span>
            This key is used by {list(profile.usedBy)}. Saving changes it for all of them. To use a different key for
            one feature, add another profile.
          </span>
          <div className="flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
              Cancel
            </Button>
            <Button size="sm" onClick={save}>
              Save for all
            </Button>
          </div>
        </div>
      )}
      {error && <span className="text-xs text-destructive">{error}</span>}
    </div>
  )
}

type TestState = { kind: "idle" } | { kind: "running" } | { kind: "success" | "failure"; text: string }

/** "Test" button with its result shown as the row description. */
export function useConnectionTest(choice: LlmChoice) {
  const [test, setTest] = useState<TestState>({ kind: "idle" })
  const key = JSON.stringify(choice)
  useEffect(() => setTest({ kind: "idle" }), [key])

  const run = async () => {
    setTest({ kind: "running" })
    try {
      const reply = await app.testConnection(choice)
      setTest({
        kind: "success",
        text: "Connected" + (reply ? ` — "${reply}"` : ""),
      })
    } catch (error) {
      setTest({ kind: "failure", text: String(error) })
    }
  }

  const description = (idle: ReactNode): ReactNode =>
    test.kind === "idle" ? (
      idle
    ) : test.kind === "running" ? (
      "Connecting…"
    ) : test.kind === "success" ? (
      <span className="flex items-center gap-1.5 text-green-600">
        <CircleCheck className="size-3.5 shrink-0" /> {test.text}
      </span>
    ) : (
      <span className="selectable flex items-start gap-1.5 whitespace-pre-wrap text-destructive">
        <CircleX className="mt-0.5 size-3.5 shrink-0" /> {test.text}
      </span>
    )

  const button = (
    <Button variant="secondary" onClick={run} disabled={test.kind === "running"}>
      {test.kind === "running" && <Spinner />} Test
    </Button>
  )
  return { description, button }
}
