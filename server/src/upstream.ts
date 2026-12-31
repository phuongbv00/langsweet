// The model services the proxy can use. Whichever it is, the app gets the OpenAI format.

import Anthropic from "@anthropic-ai/sdk"

export type Message = { role: "system" | "user" | "assistant"; content: string }

export type Options = {
  maxTokens: number
  /** The next request of a talk repeats this one: worth caching. */
  cache: boolean
  signal: AbortSignal
}

/** The service refused the request; only its status is kept, its message may describe our account. */
export class UpstreamError extends Error {
  constructor(readonly status: number) {
    super(`upstream answered ${status}`)
  }
}

/** Starts one answer: an SSE stream of OpenAI chat completion chunks, the last with the usage. */
export function open(env: Env, messages: Message[], options: Options): Promise<AsyncIterable<Uint8Array>> {
  const api: string = env.UPSTREAM_API
  if (api === "anthropic") return openAnthropic(env, messages, options)
  if (api === "openai") return openOpenAI(env, messages, options)
  throw new Error(`unknown UPSTREAM_API ${api}`)
}

async function openOpenAI(env: Env, messages: Message[], { maxTokens, signal }: Options) {
  const response = await fetch(`${env.UPSTREAM_URL}/chat/completions`, {
    method: "POST",
    headers: { authorization: `Bearer ${env.UPSTREAM_KEY}`, "content-type": "application/json" },
    body: JSON.stringify({
      ...env.UPSTREAM_EXTRA,
      model: env.UPSTREAM_MODEL,
      messages,
      max_completion_tokens: maxTokens,
      stream: true,
      stream_options: { include_usage: true },
    }),
    signal,
  })
  if (!response.ok || !response.body) {
    await response.body?.cancel()
    throw new UpstreamError(response.status)
  }
  return response.body
}

async function openAnthropic(env: Env, [system, ...turns]: Message[], { maxTokens, cache, signal }: Options) {
  const client = new Anthropic({ apiKey: env.UPSTREAM_KEY, baseURL: env.UPSTREAM_URL, maxRetries: 1, logLevel: "off" })
  try {
    const events = await client.messages.create(
      {
        ...env.UPSTREAM_EXTRA,
        model: env.UPSTREAM_MODEL,
        max_tokens: maxTokens,
        system: system.content,
        messages: turns.map(({ role, content }) => ({ role: role === "assistant" ? role : "user", content })),
        ...(cache && { cache_control: { type: "ephemeral" } }),
        stream: true,
      },
      { signal },
    )
    return toOpenAI(events)
  } catch (error) {
    throw error instanceof Anthropic.APIError && error.status ? new UpstreamError(error.status) : error
  }
}

async function* toOpenAI(events: AsyncIterable<Anthropic.RawMessageStreamEvent>): AsyncGenerator<Uint8Array> {
  const encoder = new TextEncoder()
  const chunk = (value: unknown) => encoder.encode(`data: ${JSON.stringify(value)}\n\n`)
  let usage = {}
  for await (const event of events) {
    if (event.type === "message_start") {
      // Anthropic counts cached tokens apart, OpenAI among the others.
      const { input_tokens, cache_read_input_tokens, cache_creation_input_tokens } = event.message.usage
      const [read, write] = [cache_read_input_tokens ?? 0, cache_creation_input_tokens ?? 0]
      usage = {
        prompt_tokens: input_tokens + read + write,
        prompt_tokens_details: { cached_tokens: read, cache_write_tokens: write },
      }
    } else if (event.type === "content_block_delta" && event.delta.type === "text_delta") {
      yield chunk({ choices: [{ index: 0, delta: { content: event.delta.text } }] })
    } else if (event.type === "message_delta") {
      yield chunk({ choices: [], usage: { ...usage, completion_tokens: event.usage.output_tokens } })
      if (event.delta.stop_reason === "refusal") yield chunk({ error: { message: "The model declined to translate this text." } })
    }
  }
  yield encoder.encode("data: [DONE]\n\n")
}
