import { createExecutionContext, waitOnExecutionContext } from "cloudflare:test"
import { env as testEnv } from "cloudflare:workers"
import { afterEach, beforeEach, expect, test, vi } from "vitest"

import worker from "../src/index"
import { deviceOf, issueToken, prefix64 } from "../src/token"

const encoder = new TextEncoder()
const upstream = vi.fn<(input: RequestInfo | URL, init?: RequestInit) => Promise<Response>>()
let env: Env

/** Each test has its own ledger, so its own budget. */
beforeEach(() => {
  const ledger = testEnv.LEDGER.newUniqueId()
  const LEDGER = { idFromName: () => ledger, get: (id: DurableObjectId) => testEnv.LEDGER.get(id) } as unknown as Env["LEDGER"]
  env = { ...testEnv, LEDGER } as Env
  upstream.mockReset().mockImplementation(async () => sse(answer("Xin chào", { prompt_tokens: 100, completion_tokens: 20 })))
  vi.stubGlobal("fetch", upstream)
})
afterEach(() => vi.unstubAllGlobals())

const data = (value: unknown) => `data: ${JSON.stringify(value)}\n\n`
const delta = (content: string) => data({ choices: [{ delta: { content } }] })
const answer = (text: string, usage?: object) => [delta(text), ...(usage ? [data({ choices: [], usage })] : []), "data: [DONE]\n\n"]

const sse = (events: string[]) =>
  new Response(
    new ReadableStream({
      start(controller) {
        events.forEach((e) => controller.enqueue(encoder.encode(e)))
        controller.close()
      },
    }),
  )

async function call(path: string, init: RequestInit & { ip?: string; token?: string; json?: unknown } = {}) {
  const { ip = "203.0.113.1", token, json, ...rest } = init
  const body = json === undefined ? undefined : JSON.stringify(json)
  const headers: Record<string, string> = { "cf-connecting-ip": ip }
  if (token) headers.authorization = `Bearer ${token}`
  if (body) headers["content-length"] = String(encoder.encode(body).length)
  const ctx = createExecutionContext()
  const request = new Request(`https://free.test${path}`, { ...rest, headers, body }) as Request<unknown, IncomingRequestCfProperties>
  const response = await worker.fetch(request, env, ctx)
  return { response, done: () => waitOnExecutionContext(ctx) }
}

const translate = (token: string, text = "Hello", ip?: string) =>
  call("/v1/chat/completions", {
    method: "POST",
    token,
    ip,
    json: { model: "gpt-expensive", messages: [{ role: "system", content: "Translate" }, { role: "user", content: text }] },
  })

/** Translates to the end; the status and body. */
async function finish(...args: Parameters<typeof translate>) {
  const { response, done } = await translate(...args)
  const body = await response.text()
  await done()
  return { status: response.status, body, code: response.ok ? undefined : JSON.parse(body).error.code }
}

const device = async (ip?: string) => {
  const { response } = await call("/v1/devices", { method: "POST", ip })
  return ((await response.json()) as { token: string }).token
}
const remaining = async (token: string) => {
  const { response } = await call("/v1/quota", { token })
  return ((await response.json()) as { remaining: number }).remaining
}

test("tokens are only valid as issued", async () => {
  const token = await issueToken("s")
  expect(await deviceOf("s", token)).toMatch(/^[\w-]{22}$/)
  expect(await deviceOf("other", token)).toBeNull()
  expect(await deviceOf("s", token.replace(/^lsf_./, (m) => (m.endsWith("A") ? "lsf_B" : "lsf_A")))).toBeNull()
  expect(await deviceOf("s", "")).toBeNull()
})

test("an IPv6 household is one network", () => {
  expect(prefix64("2001:db8:1:2:aaaa::1")).toBe("2001:db8:1:2")
  expect(prefix64("2001:0db8:0001:0002:0:0:0:1")).toBe("2001:db8:1:2")
  expect(prefix64("2001:db8::1")).toBe("2001:db8:0:0")
})

test("translates with the server's key and model, and counts the real usage", async () => {
  const token = await device()
  expect(await remaining(token)).toBe(1)
  const { status, body } = await finish(token)
  expect(status).toBe(200)
  expect(body).toContain("Xin chào")

  const [url, init] = upstream.mock.calls[0]
  const sent = JSON.parse(init!.body as string)
  expect(url).toBe("https://api.openai.com/v1/chat/completions")
  expect(new Headers(init!.headers).get("authorization")).toBe("Bearer upstream-key")
  expect(sent).toMatchObject({ model: "gpt-6-luna", reasoning_effort: "none", max_completion_tokens: 4096, stream: true })
  expect(await remaining(token)).toBeCloseTo(1 - 120 / 30000)
})

test("refuses unknown tokens and anything but one translation", async () => {
  expect((await finish("nope")).code).toBe("invalid_token")
  const token = await device()
  const user = { role: "user", content: "x" }
  const system = { role: "system", content: "x" }
  for (const messages of [undefined, [], [user], [system, user, user], [user, system], [system, { role: "user", content: [{}] }]]) {
    const { response } = await call("/v1/chat/completions", { method: "POST", token, json: { messages } })
    expect(response.status).toBe(400)
  }
  expect((await finish(token, "x".repeat(16001))).code).toBe("too_long")
  expect((await finish(token, "x".repeat(200000))).code).toBe("too_long")
  expect(upstream).not.toHaveBeenCalled()
})

test("stops a device at its quota, not the others", async () => {
  env = { ...env, DEVICE_TOKENS: 200 } as unknown as Env
  const [a, b] = [await device(), await device()]
  expect((await finish(a)).status).toBe(200)
  expect((await finish(a)).status).toBe(200) // 120 of 200 used: one more
  const { response } = await translate(a)
  expect(response.status).toBe(429)
  expect(Number(response.headers.get("retry-after"))).toBeGreaterThan(0)
  expect(((await response.json()) as any).error.code).toBe("quota_exceeded")
  expect(await remaining(a)).toBe(0)
  expect((await finish(b)).status).toBe(200)
})

test("new tokens do not get around the network's quota", async () => {
  env = { ...env, IP_TOKENS: 100, IP_NEW_DEVICES: 2 } as unknown as Env
  expect((await finish(await device())).status).toBe(200)
  const second = await device()
  expect((await finish(second)).code).toBe("quota_exceeded")
  expect((await finish(second, "Hello", "198.51.100.7")).status).toBe(200)
  const { response } = await call("/v1/devices", { method: "POST" })
  expect(response.status).toBe(429)
})

test("requests at the same time never pass the budget", async () => {
  // Room for three reservations: (105…110 × $0.1 + 4096 × $0.5) / 1M each.
  env = { ...env, BUDGET_USD: 0.0065 } as unknown as Env
  const tokens = await Promise.all([1, 2, 3, 4, 5, 6].map((n) => device(`192.0.2.${n}`)))
  const started = await Promise.all(tokens.map((t, n) => translate(t, "Hello", `192.0.2.${n + 1}`)))
  expect(started.map((s) => s.response.status).sort()).toEqual([200, 200, 200, 429, 429, 429])
  await Promise.all(started.map(async (s) => (await s.response.text(), await s.done())))
  // They cost far less than reserved: the rest is free again.
  expect((await finish(tokens[0], "Hello", "192.0.2.1")).status).toBe(200)
  env = { ...env, BUDGET_USD: 0.0001 } as unknown as Env
  expect((await finish(tokens[1], "Hello", "192.0.2.2")).code).toBe("budget_exceeded")
})

test("an upstream failure costs nothing and stays private", async () => {
  const token = await device()
  upstream.mockImplementation(async () => new Response("org-secret has no credit", { status: 429 }))
  const { status, body } = await finish(token)
  expect(status).toBe(502)
  expect(body).not.toContain("org-secret")
  upstream.mockRejectedValue(new Error("down"))
  expect((await finish(token)).status).toBe(502)
  expect(await remaining(token)).toBe(1)
})

test("a cancelled translation stops the upstream and is settled by estimate", async () => {
  const token = await device()
  let signal: AbortSignal | null | undefined
  upstream.mockImplementation(async (_, init) => {
    signal = init!.signal
    return new Response(
      new ReadableStream({
        async pull(controller) {
          await new Promise((r) => setTimeout(r, 5))
          controller.enqueue(encoder.encode(delta("abc")))
        },
      }),
    )
  })
  const { response, done } = await translate(token)
  const reader = response.body!.getReader()
  await reader.read()
  await reader.cancel()
  await done()
  expect(signal!.aborted).toBe(true)
  const left = await remaining(token)
  expect(left).toBeLessThan(1)
  expect(left).toBeGreaterThan(0.99) // not the 4096 reserved
})
