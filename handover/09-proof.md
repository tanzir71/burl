# What was tried, and what was not

The original Linux checks are from 24 December 2026. Windows model measurements follow below.

## Tried, on Linux

| What | Result |
|---|---|
| `handover/spike`: a shell in a GPUI window, resizing, colours, marks | Runs |
| `handover/spike`, `--bin composer`: input box that changes typeface | Runs |
| Both for `x86_64-pc-windows-msvc` | Type-check only |
| Marks scanner | 4 tests, also with the stream cut at every byte |
| `shell/burl.bash` in bash 5.2, `shell/burl.ps1` in PowerShell 7.5.4, real sessions | Command, folder, exit code, several lines at once, nonce hidden from programs |
| Fixtures against `reference-py` | 295 of 295 |
| Chains for undo, tidy, publish and convert, in bash and in PowerShell | All pass, against throwaway repos and a local remote |
| Free a port, in bash | Passes, also for a program that ignores the first request |
| Everyday commands | Each lists in `ran` the shells it ran in |
| All 78 PowerShell lines | PowerShell's parser accepts them |
| tree-sitter for bash and PowerShell | Finds every command in nested lines |

Run them again with `python reference-py/try_skills.py sh`, `... pwsh <path>` and `try_shell.py`. They need Linux or WSL.

## Traps, all seen here and dealt with

Worth knowing, because the same traps wait in the Rust version.

- `%{http_code}` in a curl line looked like a blank and was replaced.
- PowerShell printed empty tables when its output was captured.
- A PowerShell cmdlet that failed still returned exit code 0.
- Saying no to a first publish left a local `gh-pages` branch, and the next try failed.
- `lsof` without the LISTEN filter also returns clients, such as the browser.
- ffmpeg without `-nostdin` swallows the rest of a file list. With `-n` and an existing output it can return 0.
- Hidden prompt text: an empty string from PowerShell's `prompt` brings back `PS>`. The marks alone are enough to prevent it.

## Test plan from the handover

| Risk | Test | If it fails |
|---|---|---|
| ConPTY and the cleared screen | M2, first day: run 200 commands with mixed output, resize during output, compare blocks with Windows Terminal | One long grid, blocks as row ranges |
| Marks through ConPTY in the right order | Same session | Ship a newer `conpty.dll` and `OpenConsole.exe`, MIT, as other terminals do |
| Key to screen under 40 ms | M9, with a high-speed phone video or a latency tool | Look at the wake channel and frame pacing first |
| Folder of another process on Windows through sysinfo | M4 | Show the name and command only, and undo in the thread's folder |
| Windows-only lines: ports, processes, `icacls` | M4, one by one | Fix the line, set `tested.windows` |
| Local model quality and prompt reuse | M6 results below | Keep slot validation and deterministic matching ahead of inference |
| OpenRouter sign-in, limits, real cost | M7 isolated checks below | Live provider charge pending |
| Two accounts, same habit offline, both orders | M8 passed on WSL with isolated Linux users | Review the per-computer counts |
| zsh, fish, Git Bash, WSL, PowerShell 5.1 | M9 sessions passed below | Plain terminal without blocks |

## Numbers that are guesses

Taste thresholds, token budgets, time limits, the 200-line fold and the speed targets are starting values. Keep them in one place in `burl-core` and change them when real use says so.

## Before the first public release

- Ten phrasings of each skill: the right one picked in 95%, blanks right in 90%.
- No H or X step without a question, in every case of `fixtures/risk.jsonl` and in a week of daily use.
- No "finished" without a check that passed.

## M6 on Windows, 25 December 2026

PowerShell 7.6.9, RTX 3060 12 GB, Ollama 0.40.25. The isolated server used `OLLAMA_NO_CLOUD=1`, `127.0.0.1:41934` and `qwen3.5:4b` (4.2B Q4_K_M, d8b0f5e9760c, 3,324,173,934 bytes). The window was 8,192, temperature 0, thinking off and keep-alive 15 minutes.

Set `OLLAMA_HOST` to the local listener with that model already installed. Run `cargo test --locked -p burl-harness --test models measure_local_model -- --ignored --nocapture`. The test forces a single PICK on every match and shortlist fixture, even when a phrase would normally handle it. WRITE gets one answer per line of `crates/burl-harness/tests/checks/write.txt`. All use the same synthetic PowerShell 7 project at `C:/project`. No proposed command ran.

| Measure | Original prompts | Revised examples and slot checks |
|---|---:|---:|
| Readable PICK answers | 81/81 | 81/81 |
| Right skill in match | 43/53 | 40/53 |
| Correctly declined match | 6/8 | 6/8 |
| Right skill and all slots for cases with values | 22/30 | 25/30 |
| Right skill in shortlist | 17/20 | 16/20 |
| Slots rejected by the harness | 11 | 17 |
| WRITE within the literal command grammar | 23/30 | 27/30 |

The revised examples include earlier plan steps and use literal arguments. Extension case and plurals now normalize. Skill picking got worse, particularly the difference between finding a port owner and freeing a port. The model alone misses the later release targets. Keep measuring the full route with phrases enabled.

Of the 17 drops, 10 values had no basis in the request or state (six invented pieces of disk queries, branch `main`, port 3000, runtime `node` and file `nginx.log`). Another seven were an invalid port, a rewritten URL, two empty strings and three unsupported uses of words from the request. An allowed word can still have the wrong role. The model took mp4 for an input in a conversion request and read “that file” as a path. Check paths and review the preview.

### Hand review of the revised WRITE answers

| Lines, numbered from one | Result |
|---|---|
| 2–3, 6–9, 11, 13, 15–19, 21–23, 25, 27–28, 30 | 20 plausible literal commands, assuming tools and inputs exist |
| 1, 4, 14 | Full path instead of leaf, or recursion beyond this folder |
| 5 | Plausible process ranking, rejected for a calculated PowerShell expression |
| 10, 24, 26, 29 | Bad git remote flag, no deduplication, incomplete ImageMagick invocation, IDs instead of names |
| 12, 20 | Wrong size property and invalid hash pipeline. Both rejected by the grammar |

### Ten successive local requests

| Run | First ten elapsed times in ms | Ollama `prompt_eval_cached_count` |
|---|---|---|
| First complete run | 113820, 612, 631, 634, 655, 657, 664, 549, 541, 542 | 0, 313, then 326, then 327 seven times |
| Revised, weights unloaded and GPU libraries warm | 5146, 646, 603, 530, 440, 578, 573, 471, 475, 441 | 0, 442, then 552 eight times |

The revised second request took about one eighth as long as the first. Cache reuse was partial. The ten reported prompt counts ranged from 1,426 to 1,576. A preliminary cold start exceeded 90 seconds, so loading now allows 300 seconds.

Both completed 111-request runs used loopback only in sampled established TCP connections for the test and model processes (626 observations in 175 snapshots, then 222 in 59). The PC stayed online. This measures local operation with a preinstalled model and cannot rule out brief connections between samples. During the preliminary timeout the sampler counted 90 non-loopback observations without recording destinations, so their cause is unknown.

## M7 on Windows, 25 December 2026

The OpenRouter tests use a loopback HTTP server and a synthetic account. The callback test sent a wrong state before the correct one, checked the PKCE challenge against the verifier and exercised Windows Credential Manager using a unique temporary entry. Disconnect removed it. An explanation was declined and then approved, with only the masked command in the user message. SQLite recorded the simulated 22 input tokens, 7 output tokens and USD 0.002 charge. A second 200 response containing an error was rejected. All 12 masking cases went through the request builder. Changing either privacy switch invalidated a pending send.

No real OpenRouter account or provider charge was used. **Live billing pending.** The maintainer accepted the isolated check for M7. A live check needs an authorized account. Compare the send preview, returned charge, local usage and provider balance for one synthetic command. Revoke the test key afterward. The preview estimates input tokens and uses the output cap. The final cost comes from the response.

The local Qwen model from M6 proposed a one-line arithmetic repair for each of three temporary Git repositories. Cargo, Node 24.24.0 and Python 3.13.17 unittest each passed the focused test and both tests together. Every undo recovered the original source including uncommitted text. The test driver permits only the expected synthetic change. Scripted cases also exercised refusal, a patch aimed at a test file and a repair that passed one test but broke another. The latter was restored before retrying. This sample checks the workflow on tiny functions. It cannot predict success on large projects.

With OpenRouter disconnected, 16 native launches including the Models and patch screens passed. Sampling the render driver and its child processes found 26 TCP observations in 104 snapshots, all on loopback. A second run, including the local-only, free-only and usage controls, found 16 loopback observations in 93 snapshots and no external TCP connections. Separate tests watched a listening socket while disconnected and with local-only mode on. No connection arrived. Sampling alone cannot rule out shorter connections.

To repeat the isolated checks, use these commands. The keychain test writes and removes a temporary entry. The final command needs the preinstalled model on the loopback listener in `OLLAMA_HOST`.

```
cargo test --locked -p burl-harness --lib router:: -- --include-ignored
cargo test --locked -p burl-harness --test models repair:: -- --ignored --skip repair_with_qwen
cargo test --locked -p burl-harness --test models repair::repair_with_qwen -- --ignored --exact
```

## M8 on Windows and WSL, 25 December 2026

The Windows tests used disposable profiles and a local bare Git repository. They covered stale approvals, masking, export, two versions of the same skill, changes held for the next thread and forgotten habits. Native GPUI rendered the learning notice, Taste, Memory and Sync with sample data. A first interactive run found an unexpected fourth pane. Two complete 20-stage runs passed with hidden windows. A separate Windows CLI check exported one skill into a new folder and rejected an invalid repository name.

For the two-account test, the Linux musl harness ran in a temporary Alpine root under WSL. UID 2 and UID 65534 had separate homes and SQLite databases. Before either contacted the shared bare repo, each learned four edits from npm to pnpm and four for a different local choice. Each promoted two habits. A third habit and a handwritten memory stayed in the project. Both accounts ended with three global habits and exactly eight votes on the shared pair, with four per computer. A fresh repo and profiles gave the same result in the opposite order. Git 2.56.1 used the local filesystem. No live GitHub sync repository was created.

Run `cargo test -p burl-harness --lib learning::` for the ordinary tests. For the account check, run the Linux test binary with `account_cycle --ignored --nocapture` as each user with a private temporary home. Set `BURL_DEVICE` to `desktop` or `laptop` and `BURL_TEST_REMOTE` to an empty shared bare repository on main. Set `BURL_STAGE` to `teach` for each account, then `sync` on A, B and A, then `verify` on both. Repeat with fresh homes and the reverse order.

The source build offers suggestions from opted-in local histories. Git style counts are descriptive. Imported routines are limited to visible direct commands, checked one by one. Markdown-only skills are readable instructions. Sync covers global habits and personal skills. Model and settings sync remains off. See the [settings guide](../site/docs/settings.md) for the controls.

## M9 progress, 25 December 2026

### Requests and stop conditions

`fixtures/requests.jsonl` has ten distinct requests per skill. The test calls the deterministic matcher directly. A missed request counts against selection and, where the person supplied values, against exact filling. A single wrong or extra value fails the entire set. The 130 requests with no values are excluded from the second denominator. Four unsupported batch destinations have separate rejection cases in `match.jsonl`.

| Measure | Before expanding the phrases | After |
|---|---:|---:|
| Correct skill | 275/310 (88.7%) | 310/310 |
| All requested values correct | 160/180 (88.9%) | 180/180 |

This is regression coverage. The phrases were tuned on this set. No independent usability study, composer classification or model inference is included. See M6 for the weaker forced-model numbers.

The dispatch test parses the 130 risk cases without executing them. All 49 H and 25 X cases required confirmation or refusal. A request to skip questions never permits an X. If cleanup or a picker has no confirmation prompt, a protected step is refused. Ordinary commands check exit codes and completion now requires a passing row with no failed, running or pending rows. Chains still need an applicable final check. Two local Git chains passed again on Ubuntu, including undo and branch cleanup. The scripted repair tests include a full suite that fails after the focused test passes.

```
cargo test -p burl-core ten_requests_per_skill -- --nocapture
cargo test -p burl-core fixtures::risk
cargo test -p burl-harness --lib release_checks -- --nocapture
cargo test -p burl-harness --test skills -- --ignored undo_commit tidy_branches
```

### Shells, builds and accessibility

Real PTYs passed on Windows PowerShell 5.1, Git Bash 5.3.15, Windows to WSL Bash 5.2.21, and native Linux Bash 5.2.21, zsh 5.9 and fish 3.7.0. Tests check command echo, output, nonzero status, hidden nonce, multiline input and a folder containing a space and semicolon. A separate Windows PowerShell 5.1 run of `cargo test -p burl-term --test blocks mixed_commands -- --ignored --nocapture` passed 200/200 exact comparisons, including a resize during command 101. Bash split two lines into separate blocks on the first run. Multiline Bash input now uses the private session file. Windows shell selection affects the interactive PTY. Guided steps still require PowerShell 7 on Windows.

Run `cargo test --locked -p burl-term --test shells -- --ignored --nocapture` once per selection. On Windows set `BURL_SHELL` to `powershell.exe`, `git-bash` or `wsl.exe`. WSL needs `BURL_WSL_DISTRO` set to a Bash distribution. On Ubuntu set `SHELL` to `/bin/bash`, `/usr/bin/zsh` or `/usr/bin/fish`.

Windows x64 with Rust 1.100.1 and Ubuntu 24.04.5 x64 under WSL2 with Rust 1.101.0 passed the locked workspace build and tests. Windows also passed strict Clippy, 312 Python reference cases, skill lint, 21 hidden native render stages, 43 local pages and 23 widths. The temporary Ubuntu distribution was removed. Apple Silicon passed `cargo check --workspace --locked --target aarch64-apple-darwin --features gpui_platform/runtime_shaders` from Windows using Zig 0.14.1 for C and C++. GPUI 0.3 gates its shader generator on the build host. To run that check, a separate local helper ran its header generator with cbindgen 0.28 and combined the generated header and GPUI Metal source. No substitute shader was used. This did not link or launch a Mac app.

A simulated accessibility client read the composer, command, output and shortcut labels at 200%. Folding the block removed its hidden output. The native 200% run exposed stale hidden frames, overlapping labels and clipped actions. Forcing a fresh draw before capture and scaling row and panel space resolved the reviewed case. A real screen reader still needs to read a live command, its result and a confirmation dialog. Check focus and keyboard navigation on the target system.

```
cargo test -p burl --bin burl --features render-check accessible_output
cargo test -p burl --bin burl --features render-check rendered_restart -- --ignored --nocapture
```

### Windows speed sample

Run `cargo test --locked -p burl --bin burl --release --features render-check native_speed -- --ignored --nocapture`. The test uses a temporary database, one thread and Git for Windows cat. The Windows driver capped the first window at 43 rows. The following run used 80% text for a measured 80 by 50 grid. GPUI reported a 16.95 ms refresh interval, about 59 Hz.

| Measurement | Observation |
|---|---|
| 30 simulated keys to changed pixels in a forced GPUI draw and GPU readback | 4.12 ms median, 9.04 ms p95, 21.72 ms maximum |
| 100,014,015 bytes, checked final marker and exit code | 8.15 s, 516 event loop probes, 518 shell renders |
| 10 ms timer during output | 16.54 ms p95, 32.04 ms maximum interval |
| Shell redraws over three idle seconds | 0 |
| Working set sampled every 220 ms for the test process | 55.5 MB maximum during idle sampling, 84.0 MB maximum overall |
| Workspace startup to prompt, excluding test process creation | 969 ms, including the shell. Separate PTY baseline 683 ms, difference 286 ms |

These timings exclude physical input, compositor presentation and display scanout. They cannot qualify the 40 ms target on a 120 Hz display. The startup sample excludes process launch and uses a temporary store. Repeat a cold installed launch and the physical latency test on the target machine.

### Still required before 0.2

- Record seven days of ordinary use. Record dates, risk levels, questions, refusals and completion checks without saving commands or sensitive output. Any unprompted H, accepted X or unchecked success is a failure. Include the pending M1 hour and drag the window during a 100 MB transfer.
- Run the native Mac build and real screen-reader checks and measure 120 Hz key-to-screen latency.
- The [SignPath application](https://signpath.org/apply) offered GitHub Actions and GitLab CI/CD as the required build system. Burl builds locally and AGENTS.md rules out CI. No application or personal information was sent. The [signing page](https://tanzir71.github.io/burl/docs/signing/) and [privacy statement](https://tanzir71.github.io/burl/privacy/) are public. Resolve build eligibility before applying and review the [terms](https://signpath.org/terms) with the maintainer.
