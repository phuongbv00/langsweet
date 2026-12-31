# LangSweet Free

The proxy behind the app's "LangSweet Free" provider: a Cloudflare Worker that holds the real API key, so people can translate without one of their own. It uses Claude (`claude-haiku-5-5`); `UPSTREAM_API` in `wrangler.jsonc` switches it to OpenAI or any OpenAI-compatible service. The app is always answered in the OpenAI format.

- `POST /v1/devices` issues an anonymous, signed device token.
- `POST /v1/chat/completions` streams one translation (one system and one user message), the translation of the next lines of a live talk (the whole conversation so far), notes on its earlier part, or its minutes. The messages must be the app's own prompts, from [`prompts/`](../prompts/README.md), so the service cannot be used as a general chatbot; that does not stop instructions inside the text to translate. The model, the output limit and everything else in the request are set here.
- `GET /v1/quota` tells what is left of the device's quotas today: `remaining` and `live` from 0 to 1, `minutes` as a number.

Limits, per UTC day, are in `wrangler.jsonc`: tokens per device, tokens and new devices per network, and `BUDGET_USD` for everyone together. Live talks and minutes have limits of their own (`LIVE_…` in USD, `…_MINUTES` in requests), so they never use up the other translations. At their default an hour of steady speech is about $0.06 by estimate, with prompt caching; without it, several times that. Each request reserves the most it can cost before it is sent, so the budget holds however many arrive at once. It then settles on its real usage or, when it was cancelled and the usage is not known, on an upper estimate. The app is open source and needs no sign-in, so anyone can get a token: the budget is what protects the bill, not the token. Set a spending limit at the model provider too.

`RATE_LIMITER` also limits the requests per network and minute, before they reach the ledger or the model. Refused requests still count as requests to the Worker, so on Cloudflare's free plan (100,000 a day) a flood can still take the service down until midnight UTC. The answer is a 503, because the app takes every 429 for a daily limit.

The server cannot tell a real talk from one somebody made up in the same form, only cut off answers that are not numbered lines: here too, the budget is the protection.

Cloudflare's free plan allows 100,000 rows written a day, and each request writes about 10. Past that the whole service stops until midnight UTC, so raise `LIVE_BUDGET_USD` only on a paid plan.

Texts are never stored or logged. Networks are stored only as keyed hashes, for one day.

## Develop

```bash
npm ci
npm run check   # types
npm test
```

To run it, put `UPSTREAM_KEY` and `TOKEN_SECRET` in `.dev.vars` (not committed), run `npm run dev`, and start the app against it from `desktop/`:

```bash
LANGSWEET_FREE_URL=http://localhost:8787/v1 npm run tauri dev
```

or measure live translation with it:

```bash
LANGSWEET_FREE_URL=http://localhost:8787/v1 cargo run --release -p langsweet-bench -- --llm free --memory short
```

## Deploy

When the prompts or languages changed, deploy before the app that uses them is released, or LangSweet Free refuses it.

```bash
npx wrangler login
npx wrangler deploy --secrets-file <file>   # first time: a file with UPSTREAM_KEY=… (the Claude API key) and TOKEN_SECRET=…
```

`TOKEN_SECRET` is any long random string (`openssl rand -base64 32`). Changing it gives every device a new token, and with it a new quota.

Then put the Worker's address, with `/v1`, in `FREE_URL` (`desktop/src-tauri/src/app/llm.rs`). While that is empty, the app does not offer LangSweet Free.

When you change `UPSTREAM_MODEL`, change the `PRICE_…` values too: the budget is computed from them. When you change the service, change `UPSTREAM_API`, `UPSTREAM_URL`, `UPSTREAM_EXTRA` and the key with it, and `FREE_NOTE` (`desktop/src/windows/settings/profiles.tsx`), which tells users where their text goes.
