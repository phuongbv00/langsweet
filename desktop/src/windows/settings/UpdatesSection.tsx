import { CircleCheck } from "lucide-react"
import { useEffect, useState } from "react"

import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { Switch } from "@/components/ui/switch"
import { updater, type UpdateView } from "@/lib/ipc"
import { useSettings } from "./context"
import { Row, Section } from "./layout"

/** The updater's state, kept current; null until it is loaded. */
export function useUpdateView() {
  const [view, setView] = useState<UpdateView | null>(null)

  useEffect(() => {
    updater.state().then(setView)
    const unlisten = updater.onChanged(setView)
    return () => void unlisten.then((f) => f())
  }, [])

  return view
}

/** General → Updates: the current version, a new one if found, and the automatic check. */
export function UpdatesSection() {
  const { settings, platform, update } = useSettings()
  const view = useUpdateView()

  if (!view) return null
  const current = platform.version
  const found = view.version

  let description: React.ReactNode
  let action: React.ReactNode
  switch (view.status) {
    case "checking":
      description = "Checking for a new version…"
      action = (
        <Button variant="secondary" disabled>
          <Spinner /> Checking
        </Button>
      )
      break
    case "upToDate":
      description = `LangSweet ${current} is the latest version.`
      action = (
        <>
          <span className="flex items-center gap-1.5 text-sm text-muted-foreground">
            <CircleCheck className="size-4 text-green-600" /> Up to date
          </span>
          <Button variant="secondary" onClick={() => updater.check()}>
            Check again
          </Button>
        </>
      )
      break
    case "available":
      description = `LangSweet ${found} is available (you have ${current}). LangSweet restarts to finish.`
      action = <Button onClick={() => updater.install()}>Update and restart</Button>
      break
    case "downloading":
      description = `Downloading LangSweet ${found}…${view.progress != null ? ` ${Math.round(view.progress * 100)}%` : ""}`
      action = (
        <Button disabled>
          <Spinner /> Updating
        </Button>
      )
      break
    case "error":
      description = <span className="text-destructive">{view.error}</span>
      action = found ? (
        <Button onClick={() => updater.install()}>Update and restart</Button>
      ) : (
        <Button variant="secondary" onClick={() => updater.check()}>
          Try again
        </Button>
      )
      break
    default:
      description = `LangSweet ${current}.`
      action = (
        <Button variant="secondary" onClick={() => updater.check()}>
          Check for updates
        </Button>
      )
  }

  return (
    <Section title="Updates">
      <Row label="Version" description={description}>
        {action}
      </Row>
      <Row
        label="Check automatically"
        description="Look for a new version when LangSweet starts and every few hours. Nothing is installed until you choose to."
        htmlFor="check-updates"
      >
        <Switch
          id="check-updates"
          checked={settings.general.checkUpdates}
          onCheckedChange={(on) => update((s) => void (s.general.checkUpdates = on))}
        />
      </Row>
    </Section>
  )
}
