import React from "react"
import ReactDOM from "react-dom/client"

import { TooltipProvider } from "@/components/ui/tooltip"
import { syncTheme } from "@/lib/theme"
import "@/index.css"
import { Transcripts } from "./Transcripts"

syncTheme()
document.documentElement.classList.add("frameless-window")

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    <TooltipProvider delayDuration={600}>
      <Transcripts />
    </TooltipProvider>
  </React.StrictMode>,
)
