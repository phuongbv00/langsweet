// LangSweet Free: an OpenAI-compatible endpoint for the app, paid by the maintainer.
// It holds the real API key, fixes the model, and limits use per device, per network and in
// total. It never stores or logs the text.

import { isAppPrompt } from "./prompts"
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
      const used = await ledgerOf(env).usedToday(`device:${device}`)
      return Response.json({
        remaining: Math.max(0, 1 - used / env.DEVICE_TOKENS),
        resetsIn: secondsToReset(),
      })
    }
    return chat(request, env, ctx, `device:${device}`, `ip:${network}`)
  },
} satisfies ExportedHandler<Env>

/** One translation: instructions, then the text. */
function parseMessages(body: unknown): Message[] | null {
  const messages = (body as { messages?: unknown } | null)?.messages
  if (!Array.isArray(messages) || messages.length !== 2) return null
  const roles = ["system", "user"] as const
  if (!messages.every((m, i) => m?.role === roles[i] && typeof m.content === "string")) return null
  return messages.map((m, i) => ({ role: roles[i], content: m.content }))
}

async function chat(request: Request, env: Env, ctx: ExecutionContext, device: string, network: string): Promise<Response> {
  // UTF-8 needs at most 3 bytes per UTF-16 unit; JSON escapes add some.
  if (Number(request.headers.get("content-length") ?? Infinity) > env.MAX_INPUT_CHARS * 6 + 4096) {
    return fail(413, "too_long", "This text is too long for LangSweet Free.")
  }
  const messages = parseMessages(await request.json().catch(() => null))
  if (!messages) return fail(400, "bad_request", "Expected one system and one user message.")
  if (messages.reduce((n, m) => n + m.content.length, 0) > env.MAX_INPUT_CHARS) {
    return fail(413, "too_long", "This text is too long for LangSweet Free.")
  }

  if (!isAppPrompt(messages)) {
    return fail(400, "unknown_prompt", "LangSweet Free does not support this version of the app. Please update LangSweet.")
  }

  const cost = (input: number, output: number) => (input * env.PRICE_INPUT + output * env.PRICE_OUTPUT) / 1e6
  const bytes = messages.reduce((n, m) => n + new TextEncoder().encode(m.content).length, 0)
  const guess = (n: number) => Math.ceil(n / 3)

  // A token is at least one byte, so the budget can never be passed. (100: the message framing.)
  const ledger = ledgerOf(env)
  const reserved = await ledger.reserve(
    device,
    network,
    guess(bytes) + env.MAX_OUTPUT_TOKENS,
    cost(bytes + 100, env.MAX_OUTPUT_TOKENS),
    { deviceTokens: env.DEVICE_TOKENS, ipTokens: env.IP_TOKENS, budget: env.BUDGET_USD },
  )
  if (!reserved.ok) {
    return reserved.reason === "quota"
      ? usedUp("quota_exceeded", "Today's free translations are used up.")
      : usedUp("budget_exceeded", "LangSweet Free has reached its limit for today.")
  }
  const settle = (input: number, output: number) => ledger.settle(reserved.id, input + output, cost(input, output))

  const abort = new AbortController()
  let upstream: AsyncIterable<Uint8Array>
  try {
    upstream = await open(env, messages, abort.signal)
  } catch (error) {
    // Only the status: the rest may describe our account.
    console.error(error instanceof UpstreamError ? error.message : "upstream cannot be reached")
    await settle(0, 0)
    return fail(502, "upstream", "The translation service is not available right now.")
  }

  // Without the real usage (the client left, or the upstream broke off), settle on the most it can
  // have been: a token is at least one byte, and 100 more may have been on their way. The quota
  // counts a likely number instead, in proportion, so that cancelling cannot use up the budget.
  const settleEstimate = (outputBytes: number) => {
    const [input, output] = [bytes + 100, Math.min(outputBytes + 100, env.MAX_OUTPUT_TOKENS)]
    return ledger.settle(reserved.id, guess(input + output), cost(input, output))
  }

  // Read on independently of the client, so that a request it cancels is settled too.
  const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>()
  ctx.waitUntil(
    relay(upstream, writable, abort).then(({ usage, outputBytes }) =>
      usage ? settle(usage.input, usage.output) : settleEstimate(outputBytes),
    ),
  )
  return new Response(readable, { headers: { "content-type": "text/event-stream", "cache-control": "no-store" } })
}

type Relayed = { usage: { input: number; output: number } | null; outputBytes: number }

/**
 * Copies the SSE stream to the client, reading the token usage on the way. It does not wait for
 * the client to read: what the upstream has written is paid for, so it has to be counted. The
 * output limit bounds what is buffered.
 */
async function relay(from: AsyncIterable<Uint8Array>, to: WritableStream<Uint8Array>, abort: AbortController): Promise<Relayed> {
  const result: Relayed = { usage: null, outputBytes: 0 }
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
    result.outputBytes += new TextEncoder().encode(event.choices?.[0]?.delta?.content ?? "").length
    if (event.usage) result.usage = { input: event.usage.prompt_tokens, output: event.usage.completion_tokens }
  } catch {
    // "[DONE]"
  }
}
