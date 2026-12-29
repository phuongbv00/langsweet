# Prompts

The translation prompts, shared by the app and by the LangSweet Free server. Both build them in; neither loads them while running.

- The **app** (`desktop/crates/langsweet-core/src/translate/prompt.rs`) fills them in and sends them, to LangSweet Free and to the user's own provider alike.
- The **server** (`server/src/prompts.ts`) sends on only requests that match them. `live.txt` is not accepted yet: no feature uses it.

`{…}` are placeholders; line ends at the end of a file are ignored. `languages.json` has the names that can stand in a prompt, and `v1/examples.json` finished prompts that the tests of both sides check. Both are written by a test, from `desktop/`:

```bash
UPDATE_PROMPT_EXAMPLES=1 cargo test -p langsweet-core current
```

## Changing a prompt

Installed apps keep sending the prompts they were built with, so never edit a version that was released: the server would refuse those apps.

1. Copy `v1/` to `v2/`, edit it there, and point `prompt.rs` (the templates and the examples test) at it.
2. Add `v2` to `VERSIONS` in `server/src/prompts.ts`, keep `v1`, and check the examples of both in the server's tests.
3. **Deploy the server before the app is released.**
4. Drop `v1` once hardly anyone uses an app that sends it.

A new language only needs `languages.json` written again and, here too, the server deployed first. Do not remove names from it.
