// LangSweet Free: an OpenAI-compatible endpoint for the app, paid by the maintainer.
// It holds the real API key, fixes the model, and limits use per device, per network and in
// total. It never stores or logs the text.

import { deviceOf, issueToken, networkOf } from "./token"

export { Ledger } from "./ledger"

type Message = { role: "system" | "user"; content: string }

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

/** Exactly what the app sends for one translation: instructions, then the text. Nothing else is accepted. */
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
  let upstream: Response
  try {
    upstream = await fetch(`${env.UPSTREAM_URL}/chat/completions`, {
      method: "POST",
      headers: { authorization: `Bearer ${env.UPSTREAM_KEY}`, "content-type": "application/json" },
      body: JSON.stringify({
        ...env.UPSTREAM_EXTRA,
        model: env.UPSTREAM_MODEL,
        messages,
        max_completion_tokens: env.MAX_OUTPUT_TOKENS,
        stream: true,
        stream_options: { include_usage: true },
      }),
      signal: abort.signal,
    })
  } catch {
    await settle(0, 0)
    return fail(502, "upstream", "The translation service cannot be reached.")
  }
  if (!upstream.ok || !upstream.body) {
    // Its message may describe our account: keep it here.
    console.error(`upstream answered ${upstream.status}`)
    await upstream.body?.cancel()
    await settle(0, 0)
    return fail(502, "upstream", "The translation service is not available right now.")
  }

  // Read on independently of the client, so that a request it cancels is settled too.
  const { readable, writable } = new TransformStream<Uint8Array, Uint8Array>()
  ctx.waitUntil(
    relay(upstream.body, writable, abort).then(({ usage, outputBytes }) =>
      usage ? settle(usage.input, usage.output) : settle(guess(bytes), guess(outputBytes)),
    ),
  )
  return new Response(readable, { headers: { "content-type": "text/event-stream", "cache-control": "no-store" } })
}

type Relayed = { usage: { input: number; output: number } | null; outputBytes: number }

/** Copies the SSE stream to the client, reading the token usage on the way. */
async function relay(from: ReadableStream<Uint8Array>, to: WritableStream<Uint8Array>, abort: AbortController): Promise<Relayed> {
  const result: Relayed = { usage: null, outputBytes: 0 }
  const decoder = new TextDecoder()
  const writer = to.getWriter()
  let buffer = ""
  try {
    for await (const chunk of from) {
      buffer += decoder.decode(chunk, { stream: true })
      const lines = buffer.split("\n")
      buffer = lines.pop()!
      for (const line of lines) readEvent(line, result)
      await writer.write(chunk)
    }
    readEvent(buffer, result)
    await writer.close()
  } catch (error) {
    // The client went away, or the upstream broke off: stop paying for the rest.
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
