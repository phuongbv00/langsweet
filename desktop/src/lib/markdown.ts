import DOMPurify from "dompurify"
import { marked } from "marked"

marked.setOptions({ gfm: true, breaks: true })

/** Markdown from the model → sanitized HTML. Unfinished syntax while streaming renders as text. */
export function renderMarkdown(markdown: string): string {
  const html = marked.parse(markdown.trim(), { async: false })
  return DOMPurify.sanitize(html, { USE_PROFILES: { html: true } })
}
