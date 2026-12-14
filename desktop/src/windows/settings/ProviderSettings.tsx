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

  const keyStore = `Stored in ${KEY_STORE[platform.os]}.`

  return (
    <>
      <Section title="Provider">
        <Row label="Service" description="Where translations are sent.">
          <Tabs
            value={provider.kind}
            onValueChange={(kind) => {
              setTest({ kind: "idle" })
              update((s) => void (s.provider.kind = kind as ProviderKind))
            }}
          >
            <TabsList>
              <TabsTrigger value="claude">Claude</TabsTrigger>
              <TabsTrigger value="openAICompatible">OpenAI-compatible</TabsTrigger>
            </TabsList>
          </Tabs>
        </Row>
      </Section>

      {provider.kind === "claude" ? (
        <Section title="Claude">
          <Row
            label="API key"
            description={`Get one at console.anthropic.com → API Keys. ${keyStore}`}
            htmlFor="claude-key"
          >
            <ApiKeyInput id="claude-key" kind="claude" placeholder="sk-ant-…" />
          </Row>
          <Row label="Model" description="Pick a preset or enter any model ID." htmlFor="claude-model">
            <Input
              id="claude-model"
              className="w-44"
              value={provider.claudeModel}
              placeholder={catalog.defaultSettings.provider.claudeModel}
              onChange={(e) => updateDebounced((s) => void (s.provider.claudeModel = e.target.value))}
            />
            <DropdownMenu>
              <DropdownMenuTrigger asChild>
                <Button variant="secondary" size="icon" aria-label="Model presets">
                  <ChevronDown />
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
        <Section title="OpenAI-compatible">
          <Row
            label="Base URL"
            description="OpenAI, OpenRouter, Ollama (http://localhost:11434/v1), LM Studio…"
            htmlFor="openai-base"
          >
            <Input
              id="openai-base"
              className="w-56"
              value={provider.openAIBaseURL}
              placeholder={catalog.openAIDefaultBaseURL}
              onChange={(e) => updateDebounced((s) => void (s.provider.openAIBaseURL = e.target.value))}
            />
          </Row>
          <Row label="API key" description={`Leave empty if the server needs none. ${keyStore}`} htmlFor="openai-key">
            <ApiKeyInput id="openai-key" kind="openAICompatible" placeholder="Optional" />
          </Row>
          <Row label="Model" description="The model name the server expects." htmlFor="openai-model">
            <Input
              id="openai-model"
              className="w-56"
              value={provider.openAIModel}
              placeholder={catalog.defaultSettings.provider.openAIModel}
              onChange={(e) => updateDebounced((s) => void (s.provider.openAIModel = e.target.value))}
            />
          </Row>
        </Section>
      )}

      <Section>
        <Row
          label="Test connection"
          description={
            test.kind === "idle" ? (
              "Sends a short request with the settings above."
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
          }
        >
          <Button variant="secondary" onClick={runTest} disabled={test.kind === "running"}>
            {test.kind === "running" && <Spinner />} Test
          </Button>
        </Row>
      </Section>
    </>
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
        className="w-56"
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
