import { CircleCheck, CircleX } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"

import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { app, type LlmChoice, type Profile, type ProfileInfo, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"

export type ProviderType = "free" | "claude" | "openai" | "openrouter" | "custom"

/** What using LangSweet Free means for the user's text (see server/). */
export const FREE_NOTE =
  "No API key required. The text you translate, including transcripts of live sessions, is sent through LangSweet's server to Anthropic (Claude). LangSweet does not store it."

/** The types a provider can be created with. Stored as a profile's `kind` and `baseURL`. */
export const PROVIDERS: Record<ProviderType, { label: string; kind: ProviderKind; baseURL?: string; keyHint: string }> = {
  free: {
    label: "LangSweet Free",
    kind: "openAICompatible",
    baseURL: "langsweet://free", // FREE_BASE_URL in app/llm.rs
    keyHint: "",
  },
  claude: { label: "Claude", kind: "claude", keyHint: "Create one at console.anthropic.com → API Keys." },
  openai: {
    label: "OpenAI",
    kind: "openAICompatible",
    baseURL: "https://api.openai.com/v1",
    keyHint: "Create one at platform.openai.com → API keys.",
  },
  openrouter: {
    label: "OpenRouter",
    kind: "openAICompatible",
    baseURL: "https://openrouter.ai/api/v1",
    keyHint: "Create one at openrouter.ai → Keys.",
  },
  custom: { label: "Custom", kind: "openAICompatible", keyHint: "Optional. Local servers such as Ollama do not need one." },
}

export const PROVIDER_TYPES = Object.keys(PROVIDERS) as ProviderType[]

/** The type of a stored profile, by its service and host (as `Service::of` in llm/openai.rs). */
export function providerOf(profile: Pick<Profile, "kind" | "baseURL">): ProviderType {
  if (profile.kind === "claude") return "claude"
  const url = profile.baseURL.trim()
  if (url === PROVIDERS.free.baseURL) return "free"
  if (!url) return "openai" // the backend's default
  const host = URL.canParse(url) ? new URL(url).host : ""
  return PROVIDER_TYPES.find((t) => PROVIDERS[t].baseURL && new URL(PROVIDERS[t].baseURL).host === host) ?? "custom"
}

export const KEY_STORE: Record<string, string> = {
  macos: "the macOS Keychain",
  windows: "Windows Credential Manager",
  linux: "your keyring (Secret Service)",
}

/** The profiles, loaded again whenever settings change (which every profile command does). */
export function useProfiles() {
  const { settings } = useSettings()
  const [profiles, setProfiles] = useState<ProfileInfo[] | null>(null)
  useEffect(() => {
    let live = true
    app.profiles().then((p) => live && setProfiles(p))
    return () => {
      live = false
    }
  }, [settings])
  return profiles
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
      <span className="flex items-center gap-1.5 text-success">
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
