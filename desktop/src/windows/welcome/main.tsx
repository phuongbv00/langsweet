import React from "react"
import ReactDOM from "react-dom/client"

import { TooltipProvider } from "@/components/ui/tooltip"
import { syncTheme } from "@/lib/theme"
import "@/index.css"
import { SettingsProvider } from "@/windows/settings/context"
import { Welcome } from "./Welcome"

syncTheme()
document.documentElement.classList.add("frameless-window")

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>
      <SettingsProvider>
        <Welcome />
      </SettingsProvider>
    </TooltipProvider>
  </React.StrictMode>,
)
