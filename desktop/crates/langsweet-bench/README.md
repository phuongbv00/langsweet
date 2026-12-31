# Benchmark of live translation

Runs the app's own flow (`langsweet_core::live`) on spoken test talks, in real time, for every
combination of speech-to-text, language model and memory. From `desktop/`:

```bash
ANTHROPIC_API_KEY=… cargo run --release -p langsweet-bench -- --llm claude --judge claude/claude-opus-5-6
cargo run --release -p langsweet-bench -- --llm echo      # no key: speech recognition only
```

- `--stt tinyasr,reference`: `reference` gives the model the true text, which tells the
  translation's mistakes from the recognizer's.
- `--llm claude/claude-haiku-5-5,openai,http://localhost:11434/v1#qwen3`: keys come from
  `ANTHROPIC_API_KEY`, `OPENAI_API_KEY`, `OPENROUTER_API_KEY` (`BENCH_API_KEY` for a server).
  `free` is LangSweet Free, with `LANGSWEET_FREE_URL=http://localhost:8787/v1` a local one (see
  `server/README.md`). Use `--memory short` with it, as the app does: longer talks are refused.
- `--memory session,short,none`: the whole talk as context, the shorter one of LangSweet Free (they only differ in talks of several minutes), or each line alone.
- `--case ja`: only cases with this in their name.
- `--judge model`: that model grades each translation from 0 to 100. Use a stronger one than those tested.

The table goes to the terminal, and every line of every run to `target/bench/latest.json` (`--out`).
Times are medians from the end of a spoken line. "Terms right" needs no model: it looks for the
words each line's translation must have. Run it twice before believing a small difference.

**A new adapter or provider**: add it in `src/vendors.rs`.

**A new case**: a file in `cases/`. Without a recording, the voices of macOS speak it (clear, without
noise: real talks are harder). For a real one, put `<name>.wav` (16-bit PCM) next to it and give each
line `startMs` and `endMs`. Commit only recordings that may be published.
