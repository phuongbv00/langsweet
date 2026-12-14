import { ChevronDown, CircleCheck, CircleX } from "lucide-react"
import { useEffect, useRef, useState } from "react"

import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { app, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"

type TestState = { kind: "idle" } | { kind: "running" } | { kind: "success" | "failure"; text: string }

const KEY_STORE: Record<string, string> = {
  macos: "the macOS Keychain",
  windows: "Windows Credential Manager",
  linux: "your keyring (Secret Service)",
}

export function ProviderSettings() {
  const { settings, catalog, platform, update, updateDebounced } = useSettings()
  const provider = settings.provider
  const [test, setTest] = useState<TestState>({ kind: "idle" })

  const runTest = async () => {
    setTest({ kind: "running" })
    try {
      const reply = await app.testConnection()
      setTest({ kind: "success", text: "Connected" + (reply ? ` — "${reply}"` : "") })
    } catch (error) {
      setTest({ kind: "failure", text: String(error) })
    }
  }

  return (
    <div className="flex flex-col gap-6">
      <Tabs
        value={provider.kind}
        onValueChange={(kind) => {
          setTest({ kind: "idle" })
          update((s) => void (s.provider.kind = kind as ProviderKind))
        }}
      >
        <TabsList className="w-full">
          <TabsTrigger value="claude">Claude (Anthropic)</TabsTrigger>
          <TabsTrigger value="openAICompatible">OpenAI-compatible</TabsTrigger>
        </TabsList>
      </Tabs>

      {provider.kind === "claude" ? (
        <Section
          title="Claude"
          footer={`Get an API key at console.anthropic.com → API Keys. Keys are stored in ${KEY_STORE[platform.os]}.`}
        >
          <Row label="API key" htmlFor="claude-key">
            <ApiKeyInput id="claude-key" kind="claude" placeholder="sk-ant-…" />
          </Row>
          <Row label="Model" htmlFor="claude-model">
            <Input
              id="claude-model"
              className="w-56"
              value={provider.claudeModel}
              placeholder={catalog.defaultSettings.provider.claudeModel}
              onChange={(e) => updateDebounced((s) => void (s.provider.claudeModel = e.target.value))}
            />
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="outline">
                  Presets <ChevronDown />
                </Button>
              </DropdownMenuTrigger>
              <DropdownMenuContent align="end">
                {catalog.claudePresets.map((preset) => (
                  <DropdownMenuItem key={preset.id} onSelect={() => update((s) => void (s.provider.claudeModel = preset.id))}>
                    {preset.label}
                  </DropdownMenuItem>
                ))}
              </DropdownMenuContent>
            </DropdownMenu>
          </Row>
        </Section>
      ) : (
        <Section
          title="OpenAI-compatible"
          footer="Examples: OpenAI https://api.openai.com/v1 · OpenRouter https://openrouter.ai/api/v1 · Ollama http://localhost:11434/v1"
        >
          <Row label="Base URL" htmlFor="openai-base">
            <Input
              id="openai-base"
              className="w-80"
              value={provider.openAIBaseURL}
              placeholder={catalog.openAIDefaultBaseURL}
              onChange={(e) => updateDebounced((s) => void (s.provider.openAIBaseURL = e.target.value))}
            />
          </Row>
          <Row label="API key" htmlFor="openai-key">
            <ApiKeyInput id="openai-key" kind="openAICompatible" placeholder="Leave empty if the server needs none (e.g. Ollama)" />
          </Row>
          <Row label="Model" htmlFor="openai-model">
            <Input
              id="openai-model"
              className="w-80"
              value={provider.openAIModel}
              placeholder={catalog.defaultSettings.provider.openAIModel}
              onChange={(e) => updateDebounced((s) => void (s.provider.openAIModel = e.target.value))}
            />
          </Row>
        </Section>
      )}

      <Section>
        <div className="flex min-h-12 items-center gap-3 px-4 py-2">
          <Button variant="outline" onClick={runTest} disabled={test.kind === "running"}>
            Test connection
          </Button>
          {test.kind === "running" && <Spinner />}
          {test.kind === "success" && (
            <span className="flex items-center gap-1.5 text-sm text-green-600">
              <CircleCheck className="size-4 shrink-0" /> {test.text}
            </span>
          )}
          {test.kind === "failure" && (
            <span className="selectable flex items-start gap-1.5 text-sm whitespace-pre-wrap text-destructive">
              <CircleX className="mt-0.5 size-4 shrink-0" /> {test.text}
            </span>
          )}
        </div>
      </Section>
    </div>
  )
}

/** Password field backed by the OS credential store; saved after a short pause. */
function ApiKeyInput({ id, kind, placeholder }: { id: string; kind: ProviderKind; placeholder: string }) {
  const [value, setValue] = useState("")
  const [error, setError] = useState<string | null>(null)
  const timer = useRef<number | undefined>(undefined)

  useEffect(() => {
    app.getApiKey(kind).then(setValue)
  }, [kind])

  const save = (next: string) => {
    setValue(next)
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => {
      app
        .setApiKey(kind, next)
        .then(() => setError(null))
        .catch((e) => setError(String(e)))
    }, 400)
  }

  return (
    <div className="flex flex-col items-end gap-1">
      <Input
        id={id}
        type="password"
        className="w-80"
        autoComplete="off"
        spellCheck={false}
        value={value}
        placeholder={placeholder}
        onChange={(e) => save(e.target.value)}
        aria-invalid={!!error}
      />
      {error && <span className="text-xs text-destructive">{error}</span>}
    </div>
  )
}
