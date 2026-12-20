import { Plus, Trash2 } from "lucide-react"
import { useState } from "react"

import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { Tabs, TabsList, TabsTrigger } from "@/components/ui/tabs"
import { app, type ProviderKind } from "@/lib/ipc"
import { useSettings } from "./context"
import { CredentialSecretInput, KEY_STORE, list, useCredentials } from "./credentials"
import { Badge, Row, Section } from "./layout"

export const KIND_LABEL: Record<ProviderKind, string> = { claude: "Claude", openAICompatible: "OpenAI-compatible" }

/** The shared key registry. Which key a feature uses is chosen in that feature's tab. */
export function ApiKeysSettings() {
  const { platform } = useSettings()
  const { credentials, refresh } = useCredentials()
  const [label, setLabel] = useState("")
  const [kind, setKind] = useState<ProviderKind>("claude")
  const [error, setError] = useState<string | null>(null)

  const add = () =>
    app
      .addCredential(label, kind)
      .then(() => {
        setLabel("")
        setError(null)
      })
      .catch((e) => setError(String(e)))

  const remove = (id: string) =>
    app
      .removeCredential(id)
      .then(() => setError(null))
      .catch((e) => setError(String(e)))

  return (
    <>
      <Section
        title="API keys"
        footer={`Keys are stored in ${KEY_STORE[platform.os]}. Each feature picks its key, service and model in its own tab; changing a key here changes it for every feature listed under it.`}
      >
        {credentials.map((credential) => (
          <Row
            key={credential.id}
            htmlFor={`key-${credential.id}`}
            label={
              <>
                {credential.label}
                <Badge>{KIND_LABEL[credential.kind]}</Badge>
              </>
            }
            description={
              credential.usedBy.length > 0 ? `Used by ${list(credential.usedBy)}.` : "Not used by any feature."
            }
          >
            <CredentialSecretInput
              id={`key-${credential.id}`}
              credential={credential}
              placeholder={credential.kind === "claude" ? "sk-ant-…" : "Optional"}
              onSaved={refresh}
            />
            {!credential.builtin && (
              <Button
                variant="ghost"
                size="icon"
                aria-label={`Remove ${credential.label}`}
                title={
                  credential.usedBy.length > 0
                    ? `Used by ${list(credential.usedBy)}: pick another key there first.`
                    : "Remove this key"
                }
                disabled={credential.usedBy.length > 0}
                onClick={() => remove(credential.id)}
              >
                <Trash2 />
              </Button>
            )}
          </Row>
        ))}
      </Section>

      <Section title="Add a key">
        <Row
          label="New key"
          description="For example a second Claude key, so one feature can use its own account."
          htmlFor="new-key-label"
        >
          <Input
            id="new-key-label"
            className="w-36"
            value={label}
            placeholder="Name"
            onChange={(e) => setLabel(e.target.value)}
            onKeyDown={(e) => e.key === "Enter" && add()}
          />
          <Tabs value={kind} onValueChange={(k) => setKind(k as ProviderKind)}>
            <TabsList>
              <TabsTrigger value="claude">Claude</TabsTrigger>
              <TabsTrigger value="openAICompatible">OpenAI</TabsTrigger>
            </TabsList>
          </Tabs>
          <Button variant="secondary" onClick={add}>
            <Plus /> Add
          </Button>
        </Row>
      </Section>
      {error && <p className="selectable -mt-6 text-xs text-destructive">{error}</p>}
    </>
  )
}
