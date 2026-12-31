// LangSweet Free: an OpenAI-compatible endpoint for the app, paid by the maintainer.
// It holds the real API key, fixes the model, and limits use per device, per network and in
// total. It never stores or logs the text.

import type { Charge } from "./ledger"
import { type Kind, kindOf } from "./prompts"
import { deviceOf, issueToken, networkOf } from "./token"
import { type Message, open, UpstreamError } from "./upstream"

export { Ledger } from "./ledger"

const ledgerOf = (env: Env) => env.LEDGER.get(env.LEDGER.idFromName("global"))

function secondsToReset(): number {
  const now = new Date()
  return Math.ceil((Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + 1) - now.getTime()) / 1000)
}

function fail(status: number, code: string, message: string, headers?: HeadersInit): Response {
  return Response.json({ error: { code, message } }, { status, headers })
}

const usedUp = (code: string, message: string) => fail(429, code, message, { "retry-after": String(secondsToReset()) })

export default {
  async fetch(request, env, ctx): Promise<Response> {
    if (!env.TOKEN_SECRET || !env.UPSTREAM_KEY) return fail(503, "not_configured", "LangSweet Free is not set up yet.")
    const route = `${request.method} ${new URL(request.url).pathname}`
    const network = await networkOf(env.TOKEN_SECRET, request.headers.get("cf-connecting-ip") ?? "unknown")

    // Before the ledger, which every other request reaches. Not 429: the app takes that for a daily limit.
    if (!(await env.RATE_LIMITER.limit({ key: network })).success) {
      return fail(503, "too_fast", "Too many requests from this network. Wait a minute.", { "retry-after": "60" })
    }

    if (route === "POST /v1/devices") {
      if (!(await ledgerOf(env).count(`new:${network}`, env.IP_NEW_DEVICES))) {
        return usedUp("too_many_devices", "Too many new devices on this network today.")
      }
      return Response.json({ token: await issueToken(env.TOKEN_SECRET) })
    }
    if (route !== "GET /v1/quota" && route !== "POST /v1/chat/completions") return fail(404, "not_found", "Not found.")

    const device = await deviceOf(env.TOKEN_SECRET, (request.headers.get("authorization") ?? "").replace(/^Bearer /i, ""))
    if (!device) return fail(401, "invalid_token", "Unknown device token.")

    if (route === "GET /v1/quota") {
      const ledger = ledgerOf(env)
      const [used, live, minutes] = await Promise.all(["device", "live", "minutes"].map((what) => ledger.usedToday(`${what}:${device}`)))
      return Response.json({
        remaining: Math.max(0, 1 - used / env.DEVICE_TOKENS),
        // Live translation, 0–1, and how many minutes can still be written.
        live: Math.max(0, 1 - live / env.LIVE_DEVICE_USD),
        minutes: Math.max(0, env.DEVICE_MINUTES - minutes),
        resetsIn: secondsToReset(),
      })
    }
    return chat(request, env, ctx, device, network)
  },
} satisfies ExportedHandler<Env>

/** Instructions, then the text, or the turns of a live talk. */
function parseMessages(body: unknown): Message[] | null {
  const messages = (body as { messages?: unknown } | null)?.messages
  if (!Array.isArray(messages) || messages.length < 2) return null
  const roleAt = (i: number) => (i === 0 ? "system" : i % 2 ? "user" : "assistant")
  if (!messages.every((m, i) => m?.role === roleAt(i) && typeof m.content === "string")) return null
  if (messages.at(-1).role !== "user") return null
  return messages.map((m, i) => ({ role: roleAt(i), content: m.content }))
}

const bytesOf = (text: string) => new TextEncoder().encode(text).length

/**
 * The most bytes in and tokens out of the requests of a live talk (a translation has its own limits
 * in wrangler.jsonc). The app keeps to them: `Memory::Short` and `PART` in langsweet-core. A token
 * is at least one byte, so below 100,000 Haiku's higher price for long prompts never applies.
 */
const TALK_LIMITS: Record<Exclude<Kind, "translation">, { bytes: number; output: number }> = {
  live: { bytes: 48_000, output: 2048 },
  notes: { bytes: 48_000, output: 2048 },
  minutes: { bytes: 99_000, output: 8192 },
}
const LONGEST = Math.max(...Object.values(TALK_LIMITS).map((l) => l.bytes))

/** `input` includes the cached tokens. */
type Usage = { input: number; cacheRead: number; cacheWrite: number; output: number }

async function chat(request: Request, env: Env, ctx: ExecutionContext, device: string, network: string): Promise<Response> {
  const tooLong = () => fail(413, "too_long", "This text is too long for LangSweet Free.")
  // JSON escapes add some.
  if (Number(request.headers.get("content-length") ?? Infinity) > LONGEST * 1.5) return tooLong()
  const messages = parseMessages(await request.json().catch(() => null))
  if (!messages) return fail(400, "bad_request", "Expected a system message, and user and assistant ones in turn.")
  const bytes = messages.reduce((n, m) => n + bytesOf(m.content), 0)
  if (bytes > LONGEST) return tooLong()
  const kind = kindOf(messages)
  if (!kind) {
    return fail(400, "unknown_prompt", "LangSweet Free does not support this version of the app. Please update LangSweet.")
  }
  const characters = messages.reduce((n, m) => n + m.content.length, 0)
  if (kind === "translation" ? characters > env.MAX_INPUT_CHARS : bytes > TALK_LIMITS[kind].bytes) return tooLong()

  const maxTokens = kind === "translation" ? env.MAX_OUTPUT_TOKENS : TALK_LIMITS[kind].output
  const cache = kind === "live"
  const cost = ({ input, cacheRead, cacheWrite, output }: Usage) =>
    ((input - cacheRead - cacheWrite) * env.PRICE_INPUT +
      cacheRead * env.PRICE_CACHE_READ +
      cacheWrite * env.PRICE_CACHE_WRITE +
      output * env.PRICE_OUTPUT) /
    1e6
  /** What it can cost at most. */
  const most = (input: number, output: number): Usage => ({ input, cacheRead: 0, cacheWrite: cache ? input : 0, output })
  const guess = (n: number) => Math.ceil(n / 3)

  /**
   * What a request is counted under, and how much of it `usage` is. A quota counts the `likely`
   * usage where the real one is not known, a budget the most it can be.
   */
  const charges: { limit: Omit<Charge, "amount">; amount: (usage: Usage, likely: Usage) => number; code: string; message: string }[] = []
  const charge = (limit: Omit<Charge, "amount">, amount: (typeof charges)[number]["amount"], code: string, message: string) =>
    charges.push({ limit, amount, code, message })
  const everyone = "LangSweet Free has reached its limit for today."
  if (kind === "translation") {
    const tokens = (_: Usage, likely: Usage) => likely.input + likely.output
    const message = "Today's free translations are used up."
    charge({ key: "budget", limit: env.BUDGET_USD, exact: true }, cost, "budget_exceeded", everyone)
    charge({ key: `device:${device}`, limit: env.DEVICE_TOKENS }, tokens, "quota_exceeded", message)
    charge({ key: `ip:${network}`, limit: env.IP_TOKENS }, tokens, "quota_exceeded", message)
  } else {
    // A budget of their own, so that they leave the other translations theirs.
    charge({ key: "live-budget", limit: env.LIVE_BUDGET_USD, exact: true }, cost, "budget_exceeded", everyone)
    const minutes = kind === "minutes"
    const name = minutes ? "minutes" : "live"
    // Requests that failed count nothing.
    const amount = (_: Usage, likely: Usage) => (minutes ? Number(likely.output > 0) : cost(likely))
    const message = minutes ? "Today's free minutes are used up." : "Today's free live translation is used up."
    charge({ key: `${name}:${device}`, limit: minutes ? env.DEVICE_MINUTES : env.LIVE_DEVICE_USD }, amount, "quota_exceeded", message)
    charge({ key: `${name}-ip:${network}`, limit: minutes ? env.IP_MINUTES : env.LIVE_IP_USD }, amount, "quota_exceeded", message)
  }

  // A token is at least one byte, so the budget can never be passed. (100: the message framing.)
  const framing = 100 + 10 * (messages.length - 2)
  const ledger = ledgerOf(env)
  const amounts = (usage: Usage, likely = usage) => charges.map((c) => c.amount(usage, likely))
  const reserving = amounts(most(bytes + framing, maxTokens), most(guess(bytes), maxTokens))
  const reserved = await ledger.reserve(charges.map((c, i) => ({ ...c.limit, amount: reserving[i] })))
  if (!reserved.ok) return usedUp(charges[reserved.refused].code, charges[reserved.refused].message)
  const settle = (usage: Usage, likely?: Usage) => ledger.settle(reserved.id, amounts(usage, likely))

  const abort = new AbortController()
  let upstream: AsyncIterable<Uint8Array>
  try {
    upstream = await open(env, messages, { maxTokens, cache, signal: abort.signal })
  } catch (error) {
    // Only the status: the rest may describe our account.
    console.error(error instanceof UpstreamError ? error.message : "upstream cannot be reached")
    await settle(most(0, 0))
    return fail(502, "upstream", "The translation service is not available right now.")
  }

  // Without the real usage (the client left, or the upstream broke off), settle on the most it can
  // have been: a token is at least one byte, and 100 more may have been on their way. The quota
  // counts a likely number instead, in proportion, so that cancelling cannot use up the budget.
  const settleEstimate = (outputBytes: number) => {
    const [input, output] = [bytes + framing, Math.min(outputBytes + 100, maxTokens)]
    return settle(most(input, output), most(guess(input + output) - guess(output), guess(output)))
  }

  // Read on independently of the client, so that a request it cancels is settled too.
  const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>()
  ctx.waitUntil(
    relay(upstream, writable, abort, kind).then(({ usage, outputBytes }) =>
      usage ? settle(usage) : settleEstimate(outputBytes),
    ),
  )
  return new Response(readable, { headers: { "content-type": "text/event-stream", "cache-control": "no-store" } })
}

type Relayed = { usage: Usage | null; outputBytes: number; start: string }

/**
 * Copies the SSE stream to the client, reading the token usage on the way. It does not wait for
 * the client to read: what the upstream has written is paid for, so it has to be counted. The
 * output limit bounds what is buffered.
 *
 * The answer to a live talk is cut off when it does not begin with a numbered line: the app could
 * not use it, and nobody else should.
 */
async function relay(
  from: AsyncIterable<Uint8Array>,
  to: WritableStream<Uint8Array>,
  abort: AbortController,
  kind: Kind,
): Promise<Relayed> {
  const result: Relayed = { usage: null, outputBytes: 0, start: "" }
  const decoder = new TextDecoder()
  const writer = to.getWriter()
  // The client went away: stop paying for the rest.
  writer.closed.catch(() => abort.abort())
  let buffer = ""
  try {
    for await (const chunk of from) {
      buffer += decoder.decode(chunk, { stream: true })
      const lines = buffer.split("\n")
      buffer = lines.pop()!
      for (const line of lines) readEvent(line, result)
      if (kind === "live" && !/^(\[(\d{1,6}(\].*)?)?)?$/s.test(result.start)) {
        const error = { message: "The model did not translate these lines." }
        writer.write(new TextEncoder().encode(`data: ${JSON.stringify({ error })}\n\n`)).catch(() => {})
        abort.abort()
        await writer.close()
        return result
      }
      writer.write(chunk).catch(() => {})
      abort.signal.throwIfAborted()
    }
    readEvent(buffer, result)
    await writer.close()
  } catch (error) {
    // The client went away, or the upstream broke off.
    abort.abort()
    await writer.abort(error).catch(() => {})
  }
  return result
}

function readEvent(line: string, result: Relayed) {
  if (!line.startsWith("data:")) return
  try {
    const event = JSON.parse(line.slice(5))
    const text: string = event.choices?.[0]?.delta?.content ?? ""
    result.outputBytes += bytesOf(text)
    if (result.start.length < 20) result.start = (result.start + text).trimStart().slice(0, 20)
    if (event.usage) {
      const { prompt_tokens: input, prompt_tokens_details: cached, completion_tokens: output } = event.usage
      result.usage = { input, cacheRead: cached?.cached_tokens ?? 0, cacheWrite: cached?.cache_write_tokens ?? 0, output }
    }
  } catch {
    // "[DONE]"
  }
}
