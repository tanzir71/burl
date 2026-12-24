# Let recipes lead, small models follow

> Research report from 24 December 2026, kept as it was. It came before the name Burl and before "recipe" became "skill". Where it differs from the documents in `handover/`, those are right. Three differences matter: the harness runs on threads and not in a second process, `steps.toml` has no jumps between steps, and nothing uses GitHub Actions.

Build a native terminal whose harness does the thinking and whose small model does as little as possible. A 4B local model now gets about **84 to 88%** of single shell commands right on NVIDIA's test, but five such commands in a row would all succeed only about half the time. Common jobs should therefore run from tested recipes: the model picks a recipe and fills in blanks, while code handles quoting, risk, waiting, checking and undo. Free-form generation is the fallback, one command at a time, with OpenRouter or a bigger local model as the step above it. The market opening is clear, because Warp's client is open source yet still refuses `localhost` models and sends AI traffic through its own servers. Taste learning is worth copying from Command Code as plain, editable files, with scores computed from counted events and not by a model. The landing page and docs fit on GitHub Pages with installers on GitHub Releases, and code signing is the only part of shipping that costs money or needs outside approval. The full pipeline below has not been tested end to end, and section 12 of the specification lists what still needs proof.

**How to read this.** "Measured" sections report studies, documentation and tests, with links. Any advice inside them is marked "Design consequence". "Judgement" and "Specification" are design decisions, and every threshold or budget there is a starting value to test. Status is as of 24 December 2026.

## Measured: a 4B model lands single commands, not chains

| Evidence | Result |
|---|---|
| Qwen3.5-4B, 299 single-command tasks | 84.3% unaided, 86.3% with per-command grammar and retry ([NVIDIA](https://developer.nvidia.com/blog/?p=116680)) |
| Nemotron-3-Nano-4B, same tasks | 80.9%, then 88.3% (NVIDIA wrote the test and makes this model) |
| Qwen3-0.6B, same tasks | 16.7%, then 59.2% |
| Qwen3.5-9B, Terminal-Bench 2.1 (long agent jobs) | 21.6%, against 87.4% for the best frontier entry ([arXiv 2610.39006](https://arxiv.org/pdf/2610.39006)) |
| 1.5B model, scripted multi-step tasks | 70.5% of actions right, 48.0% of whole tasks ([arXiv 2610.07816](https://arxiv.org/pdf/2610.07816)) |

**Errors compound.** At 86.3% per command, five independent steps all succeed about 48% of the time (my arithmetic). Design consequence: fixed recipes for common chains.

**The harness matters most for weak models.** Swapping only the harness moved Qwen3.5-9B from **25.0 to 43.1** on a 100-task benchmark, a relative gain of 72%. The much stronger GLM-5.2 ranged from 72.8 to 84.2, and its best harness was not the 9B's best ([arXiv 2610.39006](https://arxiv.org/pdf/2610.39006)). Design consequence: tune local and cloud modes separately.

**Grammars are a tiny-model fix.** They added 42.5 points at 0.6B but **only 2.0 for Qwen3.5-4B**, and slightly hurt loops, heredocs and chained commands ([NVIDIA](https://developer.nvidia.com/blog/?p=116680)). An older study saw constrained output collapse Qwen2.5-Coder-7B from 0.61 to 0.08, while forgiving parsing and 25 worked examples gave the smallest models their largest gains ([arXiv 2502.06858](https://arxiv.org/html/2502.06858v1)). Design consequence: skip shell grammars in version 1.

**Escalating single steps works, and clever gating is unproven.** Sending 30% of steps to a larger model lifted whole-task success from 48% to 69%. Escalating the same share at random still reached 60%, and the authors do not claim a significant lead over it ([arXiv 2610.07816](https://arxiv.org/pdf/2610.07816)). Design consequence: start with simple rules.

## Measured: self-reports, scrollback and early edits cause trouble

**Small models misjudge their own success.** Qwen3.5-9B overrated its own success by about 38 points. Repeating steps, ignoring the specification and weak checking were among the commonest failures at every model size ([arXiv 2610.39006](https://arxiv.org/pdf/2610.39006)). Design consequence: code decides when a job is done.

**Hiding old output works as well as summarising it.** It roughly halved cost in one coding-agent study and solved as many tasks as LLM summaries did ([arXiv 2508.21433](https://arxiv.org/abs/2508.21433)).

**Both leading 4B models make prompt caching fussier.** Qwen3.5-4B uses linear attention in 24 of its 32 layers ([config](https://huggingface.co/Qwen/Qwen3.5-4B/raw/main/config.json)), and Nemotron-3-Nano-4B is mostly Mamba-2 ([model card](https://huggingface.co/nvidia/NVIDIA-Nemotron-3-Nano-4B-GGUF)). For such hybrids, llama.cpp can reuse a prompt that changed before its end only from a saved checkpoint ([server README](https://github.com/ggml-org/llama.cpp/blob/master/tools/server/README.md)). One patched-build report shows the stakes: 38,500 tokens took 40.8 s cold and 0.3 s or less after a restore ([Schmalbach](https://www.vincentschmalbach.com/why-llamacpp-reprocesses-the-whole-prompt-after-every-tool-call-and-how-to-keep-the-kv-cache-warm/)). Design consequence: changing text goes at the very end.

**Ollama can quietly shrink the window.** Machines with under 24 GiB of VRAM default to a **4k context** ([Ollama](https://docs.ollama.com/context-length)), and only the native API can raise it, not the OpenAI-style one ([Ollama](https://docs.ollama.com/api/openai-compatibility)).

**Deletions come from bad targets, not bad intent.** A review traced ten agent deletions to their commands. Seven were on Windows, and many involved a path or variable that resolved to the wrong place ([Kang](https://dev.to/dooly6276/ten-coding-agent-deletions-traced-to-the-shell-command-that-ran-25jf)). Design consequence: approval prompts show resolved paths.

## Measured: what people do, and where Warp leaves room

**Undoing git work tops the help-seeking.** Git leads 2.2 million public shell aliases at 12.9% of definitions ([arXiv 2012.10206](https://ar5iv.labs.arxiv.org/html/2012.10206)). Undoing the last commit is the most-viewed question in a Stack Overflow sample pulled for this report, at [16.8M views](https://stackoverflow.com/questions/927358), and four questions about busy ports add up to about the same. Views show confusion, not frequency.

**People want results they can check.** In the 2026 Stack Overflow survey, 48% trusted AI output only when it was easy to verify ([survey](https://survey.stackoverflow.co/2026/)). Design consequence: every recipe ends in a visible check.

| Warp today | Opening |
|---|---|
| [Rejects `localhost` and private addresses](https://docs.warp.dev/agents/inference/custom-inference-endpoint/); prompts and keys pass through its servers | Connect straight to local runtimes |
| [Agents, rules and MCP unavailable offline](https://docs.warp.dev/support-and-community/troubleshooting-and-support/using-warp-offline/) | Full harness offline |
| [Secret redaction off by default](https://docs.warp.dev/support-and-community/privacy-and-security/secret-redaction/), [telemetry on](https://docs.warp.dev/terminal/settings/all-settings/) | Reverse both defaults |
| Full-auto mode [skips the user's deny list by default](https://docs.warp.dev/agents/capabilities/agent-profiles-permissions/) | Deny rules always win |
| Language detection [ships off](https://docs.warp.dev/agents/local-agents/interacting-with-agents/terminal-and-agent-modes/) | Show the guess, never act on it silently |

Wave is the closest open rival with local models, but it runs on Electron ([Wave](https://docs.waveterm.dev/releasenotes)). OpenRouter also ships its own terminal agent, Ori Code ([OpenRouter](https://openrouter.ai/docs/guides/ori/overview)).

## Measured: taste files are a sound format with unproven payoff

Command Code stores taste as markdown bullets with a 0 to 1 score, split by category and by project or user. It learns from accepts, rejects, edits, commits and prompts ([docs](https://commandcode.ai/docs/taste)). Its headline improvement figures come without a method ([blog](https://commandcode.ai/blog/taste-skills-rules)). An outside teardown says the special "taste-1" model is an ordinary LLM prompt and that git history is uploaded without the secret filter. The founder denies both ([gist](https://gist.github.com/safzanpirani/26170636512c0b50494d6a70acfece8d)).

The better evidence is academic. Learning a readable preference from a user's edits, then retrieving it in similar contexts, cut editing effort in writing tasks with a simulated user ([arXiv 2404.15269](https://arxiv.org/abs/2404.15269)). Short tool facts also change behaviour: agents used `uv` about 1.6 times per task when a context file named it and almost never otherwise. Machine-written context files raised cost by 20% or more with no significant gain ([arXiv 2602.11988](https://arxiv.org/html/2602.11988)). Design consequence: keep entries few, short and about commands.

## Measured: the stack and hosting are ready, signing is not

**Engine and interface.** GPUI is Apache-2.0 and runs natively on Windows, macOS and Linux, but it is pre-1.0 with breaking changes ([README](https://github.com/zed-industries/gpui)). Zed pairs it with its own fork of `alacritty_terminal` ([Cargo.toml](https://github.com/zed-industries/zed/blob/main/Cargo.toml)). The newer option, `libghostty-vt` 1.x, is MIT with a versioned ABI and ready-made Windows builds ([packaging guide](https://github.com/ghostty-org/ghostty/blob/main/PACKAGING-LIBGHOSTTY.md)). Warp's client is AGPL apart from two MIT interface crates ([README](https://github.com/warpdotdev/warp/blob/HEAD/README.md)), which rules out copying from it into a permissively licensed project.

**Speed.** The only Windows key-to-pixel test found is from February 2024: 33.3 ms for the old console host, 62.5 to 66.7 ms for GPU terminals ([Austin](https://chadaustin.me/2024/02/windows-terminal-latency/)).

**Hosting.** GitHub Pages allows a 1 GB site and a soft 100 GB of traffic a month. It bars hosting a commercial SaaS, and GitHub points heavy downloads to Releases ([GitHub](https://docs.github.com/en/pages/getting-started-with-github-pages/github-pages-limits)).

**Signing.** Apple notarisation needs the $99 a year programme ([Tauri](https://v2.tauri.app/distribute/sign/macos/)). Microsoft's signing service accepts individuals only in the US and Canada ([Microsoft](https://learn.microsoft.com/en-us/azure/artifact-signing/quickstart)). SignPath Foundation signs open source projects free, but it wants an existing release plus code-signing and privacy statements on the home page ([SignPath](https://signpath.org/terms)).

## Judgement: a quiet shell with an Ask layer on top

**The input is a shell until the user says otherwise.** `⌘Enter` / `Ctrl+Enter` sends the line as an Ask. If the first word is not a program, alias, builtin or path, the input shows an "Ask" label before Enter. If it is a real program but reads like prose ("find the file called invoice"), it stays a shell line with a small hint. Nothing switches silently.

| Take | From | Change |
|---|---|---|
| Command blocks, sticky header, filter in place | [Warp](https://docs.warp.dev/terminal/blocks/block-basics/) | Built on open OSC 133 marks; bookmarks survive restart |
| Tab badges: running, done, failed, waiting | [Warp](https://docs.warp.dev/terminal/windows/vertical-tabs/) | Panes can be renamed too |
| Take over and hand back | [Warp](https://docs.warp.dev/agents/capabilities/full-terminal-use/) | Any keystroke pauses the harness |
| Named workspaces, tab search | [Windows Terminal preview](https://github.com/microsoft/terminal/releases) | Saved as a readable file |
| Hidden tabs free GPU memory | [Ghostty 1.4](https://ghostty.org/docs/install/release-notes/1-4-0) | Same |
| Resume an agent conversation after restart | [iTerm2](https://releasebot.io/updates/categories/terminal-emulators) | Restores the chat and layout, not running processes |

**Slash commands: 20, against [Warp's 48](https://docs.warp.dev/agents/capabilities/slash-commands/).**

| Group | Commands |
|---|---|
| Work | `/fix` `/explain` `/plan` `/recipes` `/undo` |
| Session | `/new` `/resume` `/rename` `/clear` |
| Context | `/add` `/context` `/compact` |
| Learning | `/taste` `/learn` `/forget` `/rules` |
| Setup | `/model` `/permissions` `/ai` (on or off) `/settings` |

Saved recipes also appear in the menu by name. Tabs, panes and themes belong in the command palette, not here.

**Performance targets.** Key to pixel at or under 40 ms at 80×50 on a 120 Hz Windows machine, no redraw when idle, and about 120 MB or less with one tab (model server excluded). The harness runs in a worker process, so streamed tokens never delay a keystroke.

# Specification

## 1. Stack

Rust, GPUI and `alacritty_terminal` for version 1, because Zed already ships that pairing. Hide the engine behind a small `TerminalCore` trait and run a two-day trial of `libghostty-vt` before freezing it. Read shell marks from the byte stream ahead of the engine, so blocks work with either. Emit OSC 133, accept OSC 633, and require a nonce on the command line, since program output can forge marks. Give each command its own output grid. Use SQLite for history, evidence and caches. Licence the app Apache-2.0.

## 2. Harness layers

| # | Layer | Job | Model? |
|---|---|---|---|
| 1 | Classify | Shell line or Ask | No |
| 2 | Error router | Match known errors (`EADDRINUSE`, `CONFLICT (`) to a recipe | No |
| 3 | Recall | Exact past request in the same project and tool state | No |
| 4 | Match | Request to recipe by phrases | No |
| 5 | Fill | Choose a recipe from a shortlist and fill slots, JSON schema enforced | Small |
| 6 | Write | No recipe fits: one command, plain text, leniently parsed | Small |
| 7 | Check | Bash parses with tree-sitter, PowerShell with its own parser; program and flags exist; paths resolve | No |
| 8 | Gate | Set risk, preview, ask | No |
| 9 | Run | One process per step, real exit code, timeout, kill the whole process tree | No |
| 10 | Verify | Run the success check | No |
| 11 | Escalate | Retry once, then offer a larger model | Large |
| 12 | Record | Log the outcome for taste, cache and stats | No |

**Escalate when** a check fails twice, a command or normalised error repeats, or a job needs more than three written (non-recipe) steps. Send a redacted packet: goal, current step, last command, exit code, up to 40 error lines. Never send full scrollback. Ask first unless the user has allowed it.

**Time targets:** recipe match 100 ms, first visible response 300 ms, one written command 2 s on a warm 4B model.

## 3. Step contract

The model never writes this object. It returns either a recipe with slots or one command, and the harness builds the rest.

```json
{
  "id": "stop",
  "source": "recipe:free_port@1",
  "goal": "Stop the process holding port 3000",
  "shell": "sh",
  "command": "kill 5324",
  "cwd": "/home/me/site",
  "risk": { "level": "H", "flags": [], "set_by": "rules" },
  "preview": { "targets": ["node server.js (5324)"], "count": 1, "bytes": null },
  "ask": "Stop node server.js (5324)?",
  "timeout_s": 10,
  "expect": { "check": "port_free", "port": 3000, "max_s": 5 },
  "on_fail": "force",
  "undo": { "command": "node server.js", "cwd": "/home/me/site" },
  "taste_used": []
}
```

The first model call returns `{"recipe":"free_port","slots":{"port":3000}}` or `{"recipe":"none"}`. Only on "none" does a second call ask for one fenced command, which avoids escaping shell inside JSON. Parse both leniently: LM Studio warns that models under 7B [often fail at schema output](https://lmstudio.ai/docs/developer/openai-compat/structured-output).

Rules: one command per step, no `&&` between steps (Windows PowerShell 5.1 lacks it), the harness quotes every slot, and no nested shells on Windows.

## 4. Risk levels

Classify by effect with a fixed rule table. A model may raise a level but never lower it. Unknown programs count as H.

| Level | Meaning | Default | Trusted folder | Full auto |
|---|---|---|---|---|
| R | Reads local state | Runs | Runs | Runs |
| C | Reversible change | Asks | Runs, undo saved | Runs, undo saved |
| H | Hard to undo | Asks, resolved targets shown | Asks | Asks |
| +N | Leaves the machine | Asks per host; every time for push, publish, deploy | Same | Allowed hosts only |
| +P | Admin rights or security setting | Always asks | Always asks | Always asks |
| X | Empty variable in a target, drive root, home, parent of the working folder | Refused | Refused | Refused |

Deny rules win in every mode. Deletes go to the trash by default. Copies of changed files live outside the project, because git does not protect ignored files or a deleted `.git`. Hidden errors (`2>/dev/null`, `SilentlyContinue`) are not allowed on destructive steps. Command output is untrusted data: a new URL, host or path that appears only in output needs fresh approval.

## 5. Recipe format

One TOML file per recipe, used for the app, the docs page and the tests. Allowed conditions are a closed set: `ok`, `match`, `wait`, `ask`, `always`. The `sh` find, show and stop commands and the HTTP check ran correctly on Linux for this report. The `pwsh` lines have not been run.

```toml
id = "free_port"
version = 1
title = "Free a port and restart the dev server"
phrases = ["port {port} is taken", "kill whatever is on {port}"]
errors = ["EADDRINUSE", "address already in use"]
tested = { linux = "2026-12-24", macos = "", windows = "" }

[slots]
port = { type = "port", from = ["request", "error", "ask"] }
start_cmd = { type = "command", from = ["package.json", "history"], optional = true }

[[steps]]
id = "find"
risk = "R"
sh = "lsof -nP -t -iTCP:{port} -sTCP:LISTEN"
pwsh = "Get-NetTCPConnection -LocalPort {port} -State Listen -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique"
save = "pid"
if_empty = "start"

[[steps]]
id = "show"
risk = "R"
sh = "ps -o pid=,user=,args= -p {pid}"
pwsh = "Get-CimInstance Win32_Process -Filter 'ProcessId={pid}' | Select-Object ProcessId, Name, CommandLine"
save = "proc"

[[steps]]
id = "stop"
risk = "H"
ask = "Stop {proc}?"
sh = "kill {pid}"
pwsh = "Stop-Process -Id {pid}"
wait = { until = "find is empty", every_ms = 500, max_s = 5, on_timeout = "force", then = "start" }

[[steps]]
id = "force"
risk = "H"
ask = "Still running. Force it to stop?"
sh = "kill -9 {pid}"
pwsh = "Stop-Process -Id {pid} -Force"

[[steps]]
id = "start"
risk = "C"
do = "new_tab"
run = "{start_cmd}"
skip_if_unset = "start_cmd"

[done]
with_start = { check = "http", url = "http://localhost:{port}/", expect = "any_status", max_s = 30 }
without_start = { check = "find is empty" }

[undo]
run = "{proc.command}"
cwd = "{proc.cwd}"
```

Keep the `LISTEN` filter. In testing, `lsof` without it also returned a client connected to the port, which could be the user's browser.

## 6. Taste

**Four stores, in order of authority:** safety rules, the current request, written rules (`AGENTS.md`), then taste (project before global). Taste never relaxes an approval.

```md
## packages
- Use pnpm, not npm, where a pnpm lockfile exists.
  <!-- id=pkg-01 scope=project status=active score=0.83 for=4 against=0 last=2026-12-20 source=learned swap="npm install>pnpm install" -->
```

People read and commit the markdown in `taste/<category>.md`. The evidence stays in local SQLite.

**Learning loop**

1. **Log** the request, suggested command, final command, outcome, exit code and folder. Mask secrets before writing.
2. **Compare** suggested and final commands in code and name the difference: tool swap, added flag, path style.
3. **Score** as (for + 1) / (for + against + 2), with evidence halving in weight every 180 days.
4. **Promote:** hint at 2 matching events, active at 4 with a score of 0.80 or more, conflict when both sides have at least 2. A conflict asks the user.
5. **Word it** with the small model, or a template if that fails.
6. **Apply** in code first: taste sets slot defaults and swaps equivalent commands. Only what code cannot apply goes into the prompt.
7. **Correct:** a user's edit or delete wins and blocks relearning.

A failed command counts against the suggestion, not the preference. New entries start in one project and are offered globally after appearing in three. Shell history, git history and other agents' sessions are three separate opt-ins, each listing what will be read. Every use shows a "why this command" line, and every save shows an undo.

**Headline metric:** edits per suggested command, shown to the user over time. It also produces the evidence Command Code has not published.

## 7. Prompt layout and context budget

Most stable first, append only. Budget for an 8,192-token window:

| # | Block | Tokens | Changes |
|---|---|---|---|
| 1 | Rules and output contract | 500 | Per release |
| 2 | Recipe index, one line each | 600 | Per release |
| 3 | 25 worked examples for this shell | 1,000 | Per release |
| 4 | Machine profile | 100 | Per session |
| 5 | Taste snapshot, up to 8 entries | 250 | Per session |
| 6 | Conversation | 1,700 | Appended |
| 7 | Last message: folder, git state, exit code, similar past commands, trimmed output | 2,250 | Every turn |
| 8 | Room for the answer | 1,792 | |

Trim output to its head, tail and error lines, and keep the full text on disk under an ID. Hide old output first and summarise last. New taste applies from the next session. Show a cache-hit figure from `cache_n` (llama.cpp), `prompt_eval_cached_count` (Ollama) or `cached_tokens` (OpenRouter).

**Four caches:** prompt prefix; past request to command, keyed by project and tool versions; `--help` text by program version; and OpenRouter's response cache for `/explain` only. Never cache anything that reports live state.

## 8. Providers

**Local.** Probe Ollama (11434), LM Studio (1234) and llama.cpp (**9931, plus 8080 for older setups**) with GET requests only, and identify each by its reply. Read `OLLAMA_HOST` first. Use Ollama's native `/api/chat` with `num_ctx` and `keep_alive` set. Show loaded context beside the model's maximum.

**OpenRouter.** Sign in with [OAuth PKCE](https://openrouter.ai/docs/guides/overview/auth/oauth) on a localhost callback, with the paste-a-code flow for SSH. Prefill a $10 limit and 90-day expiry, because keys otherwise have neither, and store the key in the OS keychain.

| Setting | Value | Why |
|---|---|---|
| `require_parameters` | `true` | [Schema support varies by endpoint](https://openrouter.ai/docs/guides/features/structured-outputs) |
| `data_collection` | `deny` | [The default allows it](https://openrouter.ai/docs/guides/routing/provider-selection) |
| `session_id` | Per tab | [Keeps one provider, so the cache survives](https://openrouter.ai/docs/guides/best-practices/prompt-caching) |
| "Keep it free" | Strips paid fallbacks | [A free model can fall through to a paid one](https://openrouter.ai/docs/guides/routing/model-variants/free) |

Read the balance from `/key`, since `/credits` [refuses many keys](https://openrouter.ai/docs/api_reference/limits). Treat an error inside an HTTP 200 [as an error](https://openrouter.ai/docs/api_reference/errors-and-debugging). Free models stop at [20 requests a minute](https://openrouter.ai/docs/api_reference/limits).

## 9. Model defaults by machine

Download sizes are from [locul.ai](https://locul.ai/blog/best-local-llm), which ranked by popularity and fit, not tests.

| Machine | Commands | Larger model |
|---|---|---|
| 8 GB | `qwen3.5:4b` (4.0 GB) | OpenRouter |
| 16 GB | `qwen3.5:4b` | OpenRouter, or `qwen3.5:9b` (7.6 GB) for short fixes |
| 24 GB VRAM or 32 GB Mac | `qwen3.5:4b` | `qwen3.6:27b` or `gemma4:26b` (19 GB each), loaded on demand |
| 48 GB VRAM or 64 GB Mac | `qwen3.5:4b` | `qwen4:35b-a3b` (37 GB) |
| No local model | OpenRouter for both | Same |

Qwen3.5-4B is the default because it had the best unaided score of the 13 small models NVIDIA tested and is [Apache-2.0](https://huggingface.co/Qwen/Qwen3.5-4B). Turn thinking off for commands and on for plans. For OpenRouter, start with `z-ai/glm-5.2`, the strongest of the three models in the harness study above. Newer GLM versions are listed but have no harness data here. GLM-5.2 was listed at $0.62 in and $2.42 out per million tokens [when checked](https://openrouter.ai/api/v1/models), so a 2,000-token escalation with a short reply costs about $0.002. Do not bundle a model. Detect what is installed and offer one download.

## 10. First recipes

| Order | Recipe | Why | Linux test |
|---|---|---|---|
| 1 | Free a port and restart | High demand, flagship demo | Tested, except the restart |
| 2 | Undo the last commit safely (checks for a push first) | Highest demand | Tested, except the push |
| 3 | Set up a cloned repo | Uses package-manager taste | Partly tested |
| 4 | Batch convert images or video | Suits design work | Main steps tested |
| 5 | Tidy merged branches | High demand, easy undo | Tested, except the PR check |
| 6 | Publish to GitHub Pages | Ships this project's own site | Git steps tested, API steps not |

Ship the error router and about 20 single-step tasks alongside them (find, search, port, disk, git status, unstage, logs, zip, resize). Next in line: resolve a merge conflict, sync a fork, clean up disk space, back up and migrate Postgres. Leave SSH deploy and key rotation until tested against a real server.

Two traps to encode. `ffmpeg` needs `-nostdin` inside loops, or files get skipped. `psql -f` returned success on a failing file until `ON_ERROR_STOP=1` was set.

## 11. Landing page and docs

Everything is static and lives in the app's repository, deployed by GitHub Actions. Sign-in goes from the desktop app straight to OpenRouter, so no server is needed.

- **Pages:** home, download, docs, recipes (generated from the TOML files), privacy, code signing policy, changelog.
- **Home:** one-line promise, one real product screen, Ask to approve to check as a single flow, the local and offline story, taste you can read and edit, recipes, download.
- **Weight:** 1 MB or less a page, which allows about 100,000 loads a month. Use relative paths, since project sites live under `/<repo>/`.
- **Downloads:** fixed file names under `releases/latest/download/`, with checksums, plus a signed `latest.json` for updates.
- **Claims the design supports, once built and tested:** works with `localhost` models, works offline, no account, no telemetry, secrets masked before leaving the machine.
- **Claims to avoid:** fastest terminal, fully autonomous on small models, safe by design, or any percentage improvement before the app has its own data.

Release order: unsigned build with checksums and a plain SmartScreen note, then the SignPath application. Pay for Apple's programme before promoting the Mac build.

**Ship gate.** Run each task with ten phrasings on each shell and model. Aim for 95% correct recipe choice, 90% correct slots, zero destructive steps without approval, and zero successes reported without a passing check.

## 12. What stays unverified

| Area | Open point |
|---|---|
| Pipeline | No study was found that measured recipe matching, taste-driven defaults or this layer order. The ship gate in section 11 is the first real test. |
| Shells | Every PowerShell line, plus macOS and zsh, is unrun. SSH, Docker, Pages API and `gh` release steps are unrun too. |
| Speed | No reliable laptop tokens-per-second figure and no 2026 Windows latency figure were found. |
| Caching | Prefix reuse on hybrid 4B models at 8k needs a local test. llama.cpp's default checkpoint spacing is 8,192 tokens, so try `--checkpoint-min-step` lower. |
| Numbers | All taste thresholds, token budgets, time targets and ship gates are proposals. |
| Licences | Terms for Nemotron, Gemma 4, Qwen3.6 and LFM2.5 were not reviewed. |
| OpenRouter | No signed-in calls were made. Docs disagree on whether provider pinning lasts 10 or 60 minutes, so assume 10. |
| Signing | SignPath's terms do not mention apps that run AI-suggested commands. Ask early. |
| Safety | No measured rates were found for prompt injection through command output or for secret-masking accuracy. |
| Rivals | Kitty, WezTerm, Zellij, tmux, Tabby and Rio were not researched. vLLM defaults were not checked. |
| Sources | Many pages were read as extracts of stored copies. Recheck any figure before quoting it publicly. |
