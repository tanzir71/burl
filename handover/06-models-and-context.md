# Models and context

Boards: `design/harness/h08`, `h09`. Screens 12 and 13.

## Finding local models

On start and on "Look again", with GET only and 300 ms each:

| Server | Address | How to tell |
|---|---|---|
| Ollama | `OLLAMA_HOST`, else `127.0.0.1:11434` | `/api/version`, then `/api/tags` |
| LM Studio | `localhost:1234` | `/api/v0/models` |
| llama.cpp | `127.0.0.1:9931`, then `8080` | `/props` |
| Another | What the person types | `/v1/models` |

**Ollama:** use `/api/chat`, not the OpenAI-style address, because only that one can set the window. Send `num_ctx: 8192`, `keep_alive: "15m"`, `temperature: 0`, `think: false` and, for PICK, the JSON schema as `format`. Machines with under 24 GB of video memory otherwise get a 4k window without a word. Show the window in use beside the model's maximum.

**LM Studio and llama.cpp:** the OpenAI-style address. Show the window they loaded. If it is under 8192, say so and offer how to change it.

The default is `qwen3.5:4b`, 4 GB, Apache-2.0. Do not ship a model. If none is there, offer that one download through Ollama, with its size. If the computer has more memory, offer larger ones as in section 9 of `reference/research-report.md`.

Warm the model up when the composer first gets a character that is not a command, not at start. Until it is ready, the shell and skills work as always.

## What is sent, 8,192 tokens

| # | Part | Tokens | Changes | From |
|---|---|---|---|---|
| 1 | Rules | 500 | With a release | `prompts/rules.md`, about 320 today |
| 2 | Skill index, one line each | 600 | With a release | id, title and blanks |
| 3 | 25 worked examples for this shell | 1,000 | With a release | `prompts/examples-*.jsonl`, about 520 today |
| 4 | This computer | 100 | With a session | `prompts/computer.md` |
| 5 | Taste, eight habits at most | 250 | With a session | Taste files |
| 6 | Conversation | 1,700 | Only grows | Last requests and what ran |
| 7 | Right now | 2,250 | Every time | `prompts/request.md` |
| 8 | Room to answer | 1,792 | | |

What never changes goes first, what changes goes last. The 4B models that fit here reuse a prompt only up to the first changed token, and often only from a saved point, so one early change makes them read everything again. New taste and new skills therefore wait for the next session. PICK and WRITE share all of parts 1 to 6 and differ in the last word.

**Making it fit.** Program output: first 10 lines, last 20, and lines with error, fatal, failed, exception or panic with two lines around each. The full text stays on disk and `/context` links to it. When the conversation is over 1,700 tokens, drop the outputs of the oldest requests first and keep the commands. Summarise only if that is not enough, and only when nobody is waiting.

`/context` shows exactly these parts and their sizes. "Read it exactly" shows the text itself, byte for byte.

**Four caches:** the start of the prompt, held by the model server; past request to command; `--help` text by program version; OpenRouter's response cache, for `/explain` only. Read how much was reused from `prompt_eval_cached_count` (Ollama), `cache_n` (llama.cpp) or `cached_tokens` (OpenRouter).

## OpenRouter

Off until connected. Sign in with OAuth PKCE and a callback on localhost, with the paste-a-code way as a second route. Ask for a key with a $10 limit that ends after 90 days. Keep it in the OS keychain, never in a file.

| Send | Why |
|---|---|
| `provider.require_parameters: true` | Not every provider honours a schema |
| `provider.data_collection: "deny"` | The default allows keeping prompts |
| `session_id`, one per thread | Stays with one provider, so its cache works |
| `max_tokens` | A cap on each step |

Start with `z-ai/glm-5.2`. The list comes from `/api/v1/models`, with price. Read the balance from `/api/v1/key`. An error can arrive inside a 200 answer: look for `error` in the body. Free models stop at 20 requests a minute. "Keep it free" must remove every paid fallback, not only pick a free model first.

**What leaves for one failed step:** the goal, the step, its command, the exit code, at most 40 error lines, and for `/fix` the function around the line. Never the conversation, never the scrollback, never a whole file. Mask it (`burl_ref.mask`, `fixtures/mask.jsonl`), then scan the result again. Show the exact text and the cost before the first send to a host. The row on the run sheet then says "2.1k tokens sent, 2 secrets removed, $0.002".

"Stay on this machine" turns the whole column off and wins over everything, `/model` included.

## When things go wrong

| Case | Do |
|---|---|
| No model at all | Shell, errors, phrases and recall still work. A request that needs one says "This needs a model" with one button |
| The server stops during an answer | Try once more after a second, then say so |
| Slower than 10 s | Show the time and "Stop". Offer a smaller model after the third time |
| The answer cannot be read twice | "Could not work this out", never a guess |
| No connection | Take the OpenRouter column away quietly. Do not retry in the background |
