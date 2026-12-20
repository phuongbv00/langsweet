import { CircleCheck, CircleX } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { app, type LlmChoice, type Profile, type ProfileInfo, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"

export type ProviderType = "claude" | "openai" | "openrouter" | "custom"

/**
 * The providers offered in Settings. The user picks one and enters its key. Each is stored
 * as one profile (`kind`, `label`, `baseURL`), created the first time it is needed;
 * `providerOf` maps a profile back to its provider.
 */
export const PROVIDERS: Record<
  ProviderType,
  {
    label: string
    kind: ProviderKind
    baseURL?: string
    keyHint: string
    /** Whether an empty model works (the app's default exists there). */
    hasDefaultModel: boolean
    /** Example model ID, for providers with no default. */
    modelExample?: string
  }
> = {
  claude: { label: "Claude", kind: "claude", keyHint: "Get one at console.anthropic.com → API Keys.", hasDefaultModel: true },
  openai: {
    label: "OpenAI",
    kind: "openAICompatible",
    baseURL: "https://api.openai.com/v1",
    keyHint: "Get one at platform.openai.com → API keys.",
    hasDefaultModel: true,
  },
  openrouter: {
    label: "OpenRouter",
    kind: "openAICompatible",
    baseURL: "https://openrouter.ai/api/v1",
    keyHint: "Get one at openrouter.ai → Keys.",
    hasDefaultModel: false,
    modelExample: "openai/gpt-4o-mini",
  },
  custom: {
    label: "Custom",
    kind: "openAICompatible",
    keyHint: "Any OpenAI-compatible server, such as Ollama or LM Studio. The key is optional.",
    hasDefaultModel: false,
    modelExample: "llama3.2",
  },
}

export const PROVIDER_TYPES = Object.keys(PROVIDERS) as ProviderType[]

const sameURL = (a: string, b: string) => a.trim().replace(/\/+$/, "") === b.replace(/\/+$/, "")

/** Which provider a stored profile is: by its kind, then the label it was created with, then its URL. */
export function providerOf(profile: Pick<Profile, "kind" | "label" | "baseURL">): ProviderType {
  if (profile.kind === "claude") return "claude"
  const byLabel = PROVIDER_TYPES.find((t) => t !== "claude" && PROVIDERS[t].label === profile.label)
  if (byLabel) return byLabel
  const byURL = PROVIDER_TYPES.find((t) => PROVIDERS[t].baseURL && sameURL(profile.baseURL, PROVIDERS[t].baseURL!))
  return byURL ?? "custom"
}

/** The profile that stores `type` (the one a feature uses first, if there are several). */
export function profileFor(profiles: ProfileInfo[], type: ProviderType): ProfileInfo | undefined {
  const matching = profiles.filter((p) => providerOf(p) === type)
  return matching.find((p) => p.usedBy.length > 0) ?? matching[0]
}

/** Creates the profile of `type`; with `useFor`, that feature switches to it. */
export function createProviderProfile(type: ProviderType, baseURL?: string, useFor?: string) {
  const provider = PROVIDERS[type]
  return app.addProfile(
    { label: provider.label, kind: provider.kind, baseURL: baseURL ?? provider.baseURL ?? "" },
    useFor ?? null,
  )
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

type TestState = { kind: "idle" } | { kind: "running" } | { kind: "success" | "failure"; text: string }

/** "Test" button with its result shown as the row description. */
export function useConnectionTest(choice: LlmChoice) {
  const [test, setTest] = useState<TestState>({ kind: "idle" })
  const key = JSON.stringify(choice)
  useEffect(() => setTest({ kind: "idle" }), [key])

  const run = async () => {
    setTest({ kind: "running" })
    try {
      await app.testConnection(choice)
      setTest({ kind: "success", text: "Connected" })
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
