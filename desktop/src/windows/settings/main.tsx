import React from "react"
import ReactDOM from "react-dom/client"

import { TooltipProvider } from "@/components/ui/tooltip"
import { followSystemTheme } from "@/lib/theme"
import "@/index.css"
import { SettingsProvider } from "./context"
import { Settings } from "./Settings"

followSystemTheme()

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider>
      <SettingsProvider>
        <Settings />
      </SettingsProvider>
    </TooltipProvider>
  </React.StrictMode>,
)
