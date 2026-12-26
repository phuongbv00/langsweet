// The model services the proxy can use. Whichever it is, the app gets the OpenAI format.

import Anthropic from "@anthropic-ai/sdk"

export type Message = { role: "system" | "user"; content: string }

/** The service refused the request; only its status is kept, its message may describe our account. */
export class UpstreamError extends Error {
  constructor(readonly status: number) {
    super(`upstream answered ${status}`)
  }
}

/** Starts one translation: an SSE stream of OpenAI chat completion chunks, the last with the usage. */
export function open(env: Env, messages: Message[], signal: AbortSignal): Promise<AsyncIterable<Uint8Array>> {
  const api: string = env.UPSTREAM_API
  if (api === "anthropic") return openAnthropic(env, messages, signal)
  if (api === "openai") return openOpenAI(env, messages, signal)
  throw new Error(`unknown UPSTREAM_API ${api}`)
}

async function openOpenAI(env: Env, messages: Message[], signal: AbortSignal) {
  const response = await fetch(`${env.UPSTREAM_URL}/chat/completions`, {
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
    signal,
  })
  if (!response.ok || !response.body) {
    await response.body?.cancel()
    throw new UpstreamError(response.status)
  }
  return response.body
}

async function openAnthropic(env: Env, [system, user]: Message[], signal: AbortSignal) {
  const client = new Anthropic({ apiKey: env.UPSTREAM_KEY, baseURL: env.UPSTREAM_URL, maxRetries: 1, logLevel: "off" })
  try {
    const events = await client.messages.create(
      {
        ...env.UPSTREAM_EXTRA,
        model: env.UPSTREAM_MODEL,
        max_tokens: env.MAX_OUTPUT_TOKENS,
        system: system.content,
        messages: [{ role: "user", content: user.content }],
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
  let input = 0
  for await (const event of events) {
    if (event.type === "message_start") {
      input = event.message.usage.input_tokens
    } else if (event.type === "content_block_delta" && event.delta.type === "text_delta") {
      yield chunk({ choices: [{ index: 0, delta: { content: event.delta.text } }] })
    } else if (event.type === "message_delta") {
      yield chunk({ choices: [], usage: { prompt_tokens: input, completion_tokens: event.usage.output_tokens } })
      if (event.delta.stop_reason === "refusal") yield chunk({ error: { message: "The model declined to translate this text." } })
    }
  }
  yield encoder.encode("data: [DONE]\n\n")
}
