import type { ReactNode } from "react"

import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

/** A titled group of rows, like a grouped form section. */
export function Section({ title, footer, children }: { title?: string; footer?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2">
      {title && <h3 className="px-1 text-xs font-semibold tracking-wide text-muted-foreground uppercase">{title}</h3>}
      <div className="divide-y rounded-xl border bg-card">{children}</div>
      {footer && <div className="px-1 text-xs text-muted-foreground">{footer}</div>}
    </section>
  )
}

/** One label + control row. */
export function Row({
  label,
  htmlFor,
  children,
  className,
}: {
  label: ReactNode
  htmlFor?: string
  children: ReactNode
  className?: string
}) {
  return (
    <div className={cn("flex min-h-12 items-center justify-between gap-4 px-4 py-2", className)}>
      <Label htmlFor={htmlFor} className="font-normal">
        {label}
      </Label>
      <div className="flex min-w-0 items-center gap-2">{children}</div>
    </div>
  )
}
