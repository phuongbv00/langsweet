import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { app, type CredentialInfo } from "@/lib/ipc"
import { useSettings } from "./context"

export const KEY_STORE: Record<string, string> = {
  macos: "the macOS Keychain",
  windows: "Windows Credential Manager",
  linux: "your keyring (Secret Service)",
}

/** The key registry with usage, refreshed whenever settings change. */
export function useCredentials() {
  const { settings } = useSettings()
  const [credentials, setCredentials] = useState<CredentialInfo[]>([])
  const [version, setVersion] = useState(0)
  useEffect(() => {
    let live = true
    app.credentials().then((c) => live && setCredentials(c))
    return () => {
      live = false
    }
  }, [settings, version])
  return { credentials, refresh: () => setVersion((v) => v + 1) }
}

export function list(names: string[]) {
  return names.length <= 1 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`
}

/**
 * Password field for one registry key. A key may be shared by several features, so saving
 * a key that a feature other than `currentFeature` uses asks for confirmation first.
 */
export function CredentialSecretInput({
  id,
  credential,
  currentFeature,
  placeholder,
  onSaved,
}: {
  id?: string
  credential: CredentialInfo
  /** Title of the feature being edited; omitted in the key registry. */
  currentFeature?: string
  placeholder: string
  onSaved?: () => void
}) {
  const [saved, setSaved] = useState("")
  const [value, setValue] = useState("")
  const [confirming, setConfirming] = useState(false)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    setConfirming(false)
    setError(null)
    app.getCredentialSecret(credential.id).then((secret) => {
      setSaved(secret)
      setValue(secret)
    })
  }, [credential.id])

  const others = credential.usedBy.filter((feature) => feature !== currentFeature)
  const dirty = value.trim() !== saved

  const save = () => {
    setConfirming(false)
    app
      .setCredentialSecret(credential.id, value)
      .then(() => {
        setSaved(value.trim())
        setError(null)
        onSaved?.()
      })
      .catch((e) => setError(String(e)))
  }
  const submit = () => {
    if (!dirty) return
    if (others.length > 0) setConfirming(true)
    else save()
  }

  return (
    <div className="flex flex-col items-end gap-1.5">
      <div className="flex items-center gap-2">
        <Input
          id={id}
          type="password"
          className="w-48"
          autoComplete="off"
          spellCheck={false}
          value={value}
          placeholder={placeholder}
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
            “{credential.label}” is also used by {list(others)}. Changing it changes the key there too. To give this
            feature its own key, add a new key instead.
          </span>
          <div className="flex gap-2">
            <Button size="sm" variant="ghost" onClick={() => setConfirming(false)}>
              Cancel
            </Button>
            <Button size="sm" onClick={save}>
              Change for all
            </Button>
          </div>
        </div>
      )}
      {error && <span className="text-xs text-destructive">{error}</span>}
    </div>
  )
}
