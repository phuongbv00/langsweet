// The only prompts the proxy sends on: the app's own, from `prompts/` (see its README). What a
// caller can choose is the text, the languages and the style, so it is of use only to translate.

import languages from "../../prompts/languages.json"
import connectionTest from "../../prompts/v1/connection-test.txt"
import directionAuto from "../../prompts/v1/direction-auto.txt"
import directionFixed from "../../prompts/v1/direction-fixed.txt"
import screenshot from "../../prompts/v1/screenshot.txt"
import selection from "../../prompts/v1/selection.txt"
import userAuto from "../../prompts/v1/user-auto.txt"
import userFixed from "../../prompts/v1/user-fixed.txt"
import userRetry from "../../prompts/v1/user-retry.txt"
import type { Message } from "./upstream"

type Files = Record<
  "connectionTest" | "directionAuto" | "directionFixed" | "screenshot" | "selection" | "userAuto" | "userFixed" | "userRetry",
  string
>

/** Every version an installed app may still use. */
const VERSIONS: Files[] = [
  { connectionTest, directionAuto, directionFixed, screenshot, selection, userAuto, userFixed, userRetry },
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

  return (system: string, user: string): boolean => {
    if (system === test) return user === "ping"
    if (auto.system.some((s) => s.test(system))) return auto.user.test(user)
    const language = fixed.system.map((s) => s.exec(system)?.groups?.language).find(Boolean)
    return language !== undefined && fixed.user.some((u) => u.exec(user)?.groups?.language === language)
  }
}

const matchers = VERSIONS.map(matcher)

/** Whether these are the messages the app sends for a translation, or to test the connection. */
export const isAppPrompt = ([system, user]: Message[]) => matchers.some((matches) => matches(system.content, user.content))
