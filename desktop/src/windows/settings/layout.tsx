import type { ReactNode } from "react"

import { Label } from "@/components/ui/label"
import { cn } from "@/lib/utils"

/** A titled group of rows separated by hairlines. */
export function Section({ title, footer, children }: { title?: string; footer?: ReactNode; children: ReactNode }) {
  return (
    <section className="flex flex-col">
      {title && <h2 className="mb-1 text-base font-semibold text-secondary-foreground">{title}</h2>}
      <div className="divide-y">{children}</div>
      {footer && <div className="mt-2 text-xs text-muted-foreground">{footer}</div>}
    </section>
  )
}

/** Title + description on the left, the control on the right. */
export function Row({
  label,
  description,
  htmlFor,
  children,
  className,
}: {
  label: ReactNode
  description?: ReactNode
  htmlFor?: string
  children?: ReactNode
  className?: string
}) {
  return (
    <div className={cn("flex min-h-16 items-center justify-between gap-6 py-3.5", className)}>
      <div className="flex min-w-0 flex-col gap-1">
        <Label htmlFor={htmlFor} className="text-sm font-medium">
          {label}
        </Label>
        {description && <div className="text-[13px] leading-snug text-muted-foreground">{description}</div>}
      </div>
      {children && <div className="flex shrink-0 items-center gap-2">{children}</div>}
    </div>
  )
}

/** Muted inline badge next to a row title, e.g. "macOS only". */
export function Badge({ children }: { children: ReactNode }) {
  return <span className="ml-2 rounded-md bg-muted px-1.5 py-0.5 text-xs text-muted-foreground">{children}</span>
}
