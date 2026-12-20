import { ChevronDown, CircleCheck, CircleX, Copy } from "lucide-react"
import { useState } from "react"

import { Button } from "@/components/ui/button"
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu"
import { Input } from "@/components/ui/input"
import { Select, SelectContent, SelectItem, SelectSeparator, SelectTrigger, SelectValue } from "@/components/ui/select"
import { Spinner } from "@/components/ui/spinner"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { featureEndpoints } from "@/features/endpoints"
import { app, type LlmEndpoint, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"
import { CredentialSecretInput, list, useCredentials } from "./credentials"
import { Row, Section } from "./layout"

type TestState = { kind: "idle" } | { kind: "running" } | { kind: "success" | "failure"; text: string }

const NO_KEY = "__none__"
const NEW_KEY = "__new__"

/**
 * Service, model, base URL and API key of one feature. Every feature has its own endpoint:
 * changing it here never changes another feature's; only the keys themselves are shared.
 */
export function EndpointSettings({ featureId }: { featureId: string }) {
  const { settings, catalog, update, updateDebounced } = useSettings()
  const { credentials, refresh } = useCredentials()
  const [test, setTest] = useState<TestState>({ kind: "idle" })

  const feature = featureEndpoints.find((f) => f.id === featureId)!
  const endpoint = feature.get(settings)
  const others = featureEndpoints.filter((f) => f.id !== featureId)
  const change = (patch: Partial<LlmEndpoint>, debounced = false) => {
    setTest({ kind: "idle" })
    ;(debounced ? updateDebounced : update)((draft) => void Object.assign(feature.get(draft), patch))
  }

  const ofKind = credentials.filter((c) => c.kind === endpoint.kind)
  const selected = credentials.find((c) => c.id === endpoint.credential)

  const switchKind = (kind: ProviderKind) => {
    const keepKey = credentials.find((c) => c.id === endpoint.credential)?.kind === kind
    change({
      kind,
      model: kind === "claude" ? catalog.claudeDefaultModel : catalog.openAIDefaultModel,
      credential: keepKey ? endpoint.credential : (credentials.find((c) => c.kind === kind && c.builtin)?.id ?? null),
    })
  }

  const pickKey = (value: string) => {
    if (value === NEW_KEY) {
      app
        .addCredential(`${feature.title} key`, endpoint.kind)
        .then((credential) => change({ credential: credential.id }))
        .catch((e) => console.error(e))
    } else {
      change({ credential: value === NO_KEY ? null : value })
    }
  }

  const runTest = async () => {
    setTest({ kind: "running" })
    try {
      const reply = await app.testConnection(endpoint)
      setTest({ kind: "success", text: "Connected" + (reply ? ` — "${reply}"` : "") })
    } catch (error) {
      setTest({ kind: "failure", text: String(error) })
    }
  }

  const sharedWith = selected?.usedBy.filter((f) => f !== feature.title) ?? []
  const id = (name: string) => `${featureId}-${name}`

  return (
    <Section
      title="Model"
      footer={
        sharedWith.length > 0
          ? `The key “${selected!.label}” is also used by ${list(sharedWith)}. Service and model are set per feature.`
          : "Service, model and key are set per feature."
      }
    >
      <Row label="Service" description="Where this feature sends its requests.">
        <Tabs value={endpoint.kind} onValueChange={(kind) => switchKind(kind as ProviderKind)}>
          <TabsList>
            <TabsTrigger value="claude">Claude</TabsTrigger>
            <TabsTrigger value="openAICompatible">OpenAI-compatible</TabsTrigger>
          </TabsList>
        </Tabs>
      </Row>

      {endpoint.kind === "openAICompatible" && (
        <Row
          label="Base URL"
          description="OpenAI, OpenRouter, Ollama (http://localhost:11434/v1), LM Studio…"
          htmlFor={id("base")}
        >
          <Input
            id={id("base")}
            className="w-56"
            value={endpoint.baseURL}
            placeholder={catalog.openAIDefaultBaseURL}
            onChange={(e) => change({ baseURL: e.target.value }, true)}
          />
        </Row>
      )}

      <Row
        label="Model"
        description={endpoint.kind === "claude" ? "Pick a preset or enter any model ID." : "The model name the server expects."}
        htmlFor={id("model")}
      >
        <Input
          id={id("model")}
          className={endpoint.kind === "claude" ? "w-44" : "w-56"}
          value={endpoint.model}
          placeholder={endpoint.kind === "claude" ? catalog.claudeDefaultModel : catalog.openAIDefaultModel}
          onChange={(e) => change({ model: e.target.value }, true)}
        />
        {endpoint.kind === "claude" && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="secondary" size="icon" aria-label="Model presets">
                <ChevronDown />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {catalog.claudePresets.map((preset) => (
                <DropdownMenuItem key={preset.id} onSelect={() => change({ model: preset.id })}>
                  {preset.label}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
      </Row>

      <Row
        label="API key"
        description={
          endpoint.kind === "claude"
            ? "Get one at console.anthropic.com → API Keys. Keys are managed under API keys."
            : "Leave empty if the server needs none. Keys are managed under API keys."
        }
      >
        <Select value={endpoint.credential ?? NO_KEY} onValueChange={pickKey}>
          <SelectTrigger className="w-48" aria-label="API key">
            <SelectValue placeholder="Pick a key" />
          </SelectTrigger>
          <SelectContent>
            {endpoint.kind === "openAICompatible" && <SelectItem value={NO_KEY}>No key</SelectItem>}
            {ofKind.map((c) => (
              <SelectItem key={c.id} value={c.id}>
                {c.label}
                {!c.hasSecret && <span className="text-muted-foreground"> (empty)</span>}
              </SelectItem>
            ))}
            {/* A key of the other kind picked before: keep it visible. */}
            {selected && selected.kind !== endpoint.kind && <SelectItem value={selected.id}>{selected.label}</SelectItem>}
            <SelectSeparator />
            <SelectItem value={NEW_KEY}>New key for {feature.title}…</SelectItem>
          </SelectContent>
        </Select>
      </Row>

      {selected && (
        <Row label={`Key “${selected.label}”`} description="Saved in the OS credential store." htmlFor={id("secret")}>
          <CredentialSecretInput
            id={id("secret")}
            credential={selected}
            currentFeature={feature.title}
            placeholder={selected.kind === "claude" ? "sk-ant-…" : "Optional"}
            onSaved={refresh}
          />
        </Row>
      )}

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
        {others.length > 0 && (
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button variant="ghost">
                <Copy /> Copy from…
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {others.map((other) => (
                <DropdownMenuItem key={other.id} onSelect={() => change(structuredClone(other.get(settings)))}>
                  {other.title}
                </DropdownMenuItem>
              ))}
            </DropdownMenuContent>
          </DropdownMenu>
        )}
        <Button variant="secondary" onClick={runTest} disabled={test.kind === "running"}>
          {test.kind === "running" && <Spinner />} Test
        </Button>
      </Row>
    </Section>
  )
}
