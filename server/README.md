# LangSweet Free

The proxy behind the app's "LangSweet Free" provider: a Cloudflare Worker that holds the real API key, so people can translate without one of their own. It uses Claude (`claude-haiku-5-5`); `UPSTREAM_API` in `wrangler.jsonc` switches it to OpenAI or any OpenAI-compatible service. The app is always answered in the OpenAI format.

- `POST /v1/devices` issues an anonymous, signed device token.
- `POST /v1/chat/completions` streams one translation (one system and one user message). The model, the output limit and everything else in the request are set here.
- `GET /v1/quota` tells what is left of the device's quota today.

Limits, per UTC day, are in `wrangler.jsonc`: tokens per device, tokens and new devices per network, and `BUDGET_USD` for everyone together. Each request reserves the most it can cost before it is sent, so the budget holds however many arrive at once. The app is open source and needs no sign-in, so anyone can get a token: the budget is what protects the bill, not the token. Set a spending limit at the model provider too.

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

## Deploy

```bash
npx wrangler login
npx wrangler deploy --secrets-file <file>   # first time: a file with UPSTREAM_KEY=… (the Claude API key) and TOKEN_SECRET=…
```

`TOKEN_SECRET` is any long random string (`openssl rand -base64 32`). Changing it gives every device a new token, and with it a new quota.

Then put the Worker's address, with `/v1`, in `FREE_URL` (`desktop/src-tauri/src/app/llm.rs`). While that is empty, the app does not offer LangSweet Free.

When you change `UPSTREAM_MODEL`, change `PRICE_INPUT` and `PRICE_OUTPUT` too: the budget is computed from them. When you change the service, change `UPSTREAM_API`, `UPSTREAM_URL`, `UPSTREAM_EXTRA` and the key with it, and `FREE_NOTE` (`desktop/src/windows/settings/profiles.tsx`), which tells users where their text goes.
