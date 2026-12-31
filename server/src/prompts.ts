// The only prompts the proxy sends on: the app's own, from `prompts/` (see its README). What a
// caller can choose is the text, the languages and the style, so it is of use only to translate and
// to write minutes.

import languages from "../../prompts/languages.json"
import connectionTest from "../../prompts/v1/connection-test.txt"
import directionAuto from "../../prompts/v1/direction-auto.txt"
import directionFixed from "../../prompts/v1/direction-fixed.txt"
import liveBackground from "../../prompts/v1/live-background.txt"
import liveMinutesPart from "../../prompts/v1/live-minutes-part.txt"
import liveMinutes from "../../prompts/v1/live-minutes.txt"
import liveSession from "../../prompts/v1/live-session.txt"
import liveSummary from "../../prompts/v1/live-summary.txt"
import screenshot from "../../prompts/v1/screenshot.txt"
import selection from "../../prompts/v1/selection.txt"
import userAuto from "../../prompts/v1/user-auto.txt"
import userFixed from "../../prompts/v1/user-fixed.txt"
import userRetry from "../../prompts/v1/user-retry.txt"
import type { Message } from "./upstream"

/**
 * What a request is for: a translation (or a connection test), the next lines of a live talk, notes
 * on its earlier part, or its minutes.
 */
export type Kind = "translation" | "live" | "notes" | "minutes"

type Files = Record<
  | "connectionTest"
  | "directionAuto"
  | "directionFixed"
  | "liveBackground"
  | "liveMinutes"
  | "liveMinutesPart"
  | "liveSession"
  | "liveSummary"
  | "screenshot"
  | "selection"
  | "userAuto"
  | "userFixed"
  | "userRetry",
  string
>

/** Every version an installed app may still use. */
const VERSIONS: Files[] = [
  {
    connectionTest,
    directionAuto,
    directionFixed,
    liveBackground,
    liveMinutes,
    liveMinutesPart,
    liveSession,
    liveSummary,
    screenshot,
    selection,
    userAuto,
    userFixed,
    userRetry,
  },
]

const escape = (text: string) => text.replace(/[\\^$.*+?()[\]{}|]/g, "\\$&")
const oneOf = (names: string[]) => names.map(escape).join("|")

const offered = oneOf(languages.offered)
const PLACEHOLDERS: Record<string, string> = {
  primary: offered,
  secondary: offered,
  language: offered,
  wrong: oneOf([...languages.offered, ...languages.detected]),
  text: "[^]*",
  background: "[^]*",
}

/** The source of a pattern for `template`; a placeholder that comes again must have the same value. */
function pattern(template: string): string {
  const seen = new Set<string>()
  return template
    .trimEnd()
    .split(/\{(\w+)\}/)
    .map((part, i) => {
      if (i % 2 === 0) return escape(part)
      if (!(part in PLACEHOLDERS)) throw new Error(`unknown placeholder {${part}}`)
      if (seen.has(part)) return `\\k<${part}>`
      seen.add(part)
      return `(?<${part}>${PLACEHOLDERS[part]})`
    })
    .join("")
}

const whole = (source: string) => new RegExp(`^${source}$`, "u")

/** The highest number of `[n] text` lines; null when there is anything else. */
function lastNumber(text: string): number | null {
  const numbers = text.split("\n").map((line) => Number(/^\[(\d{1,6})\] .*$/u.exec(line)?.[1] ?? NaN))
  return numbers.every((n) => n > 0) ? Math.max(...numbers) : null
}

/**
 * A live talk: numbered lines and their translations in turn, before the first ones perhaps the
 * background. Someone can still make up a talk that never was, but only in this form.
 */
function liveTalk(files: Files) {
  const background = new RegExp(`^${pattern(files.liveBackground)}\n\n`, "u")
  return (turns: Message[]): boolean => {
    let last = 0
    return turns.every(({ role, content }, i) => {
      if (role !== (i % 2 ? "assistant" : "user")) return false
      const number = lastNumber(i === 0 ? content.replace(background, "") : content)
      if (number === null) return false
      // An answer translates lines that were sent.
      if (role === "assistant") return number <= last
      last = Math.max(last, number)
      return true
    })
  }
}

function matcher(files: Files) {
  const system = (direction: string, outputLanguage: string) =>
    [files.selection, files.screenshot].map((style) =>
      whole(pattern(style.replace("{direction}", () => direction.trimEnd()).replaceAll("{output_language}", outputLanguage))),
    )
  const auto = { system: system(files.directionAuto, "the target language"), user: whole(pattern(files.userAuto)) }
  const fixed = {
    system: system(files.directionFixed, "{language}"),
    // On a retry one more sentence follows.
    user: [files.userFixed, `${files.userFixed.trimEnd()} ${files.userRetry}`].map((user) => whole(pattern(user))),
  }
  const test = files.connectionTest.trimEnd()

  const live = whole(pattern(files.liveSession.replace("{direction}", () => files.directionFixed.trimEnd())))
  const notes = whole(pattern(files.liveSummary))
  const minutes = [files.liveMinutes, files.liveMinutesPart].map((file) => whole(pattern(file)))
  const isTalk = liveTalk(files)

  const isTranslation = (system: string, user: string): boolean => {
    if (system === test) return user === "ping"
    if (auto.system.some((s) => s.test(system))) return auto.user.test(user)
    const language = fixed.system.map((s) => s.exec(system)?.groups?.language).find(Boolean)
    return language !== undefined && fixed.user.some((u) => u.exec(user)?.groups?.language === language)
  }

  return ([{ content: system }, ...turns]: Message[]): Kind | null => {
    if (live.test(system)) return isTalk(turns) ? "live" : null
    if (turns.length !== 1) return null
    if (notes.test(system)) return "notes"
    if (minutes.some((m) => m.test(system))) return "minutes"
    return isTranslation(system, turns[0].content) ? "translation" : null
  }
}

const matchers = VERSIONS.map(matcher)

/** What the app asks for with these messages (a system one first, a user one last); null if they are not the app's. */
export const kindOf = (messages: Message[]): Kind | null => matchers.map((kind) => kind(messages)).find(Boolean) ?? null
