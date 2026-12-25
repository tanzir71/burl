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

The same requests also passed through the harness in request mode with no model or saved history. The worker prepared the expected skill in all 310 cases without another question. All 180 sets of supplied values survived validation and binding. The test stops before execution.

This is regression coverage. The phrases were tuned on this set. No independent usability study, composer classification or model inference is included. See M6 for the weaker forced-model numbers.

The dispatch test parses the 131 risk cases without executing them. The worker received the parsed risk and display text for the 74 H or X cases. For 48 H cases the sheet showed the expected risk and target. The worker ignored ordinary approval and accepted No. It refused the malformed H case (an unclosed quote on line 69) and all 25 X cases without displaying a question. The dispatch policy also refused all 74 cases in unattended mode. These tests exercise the question and refusal paths in isolation. Daily use is still pending.

Ordinary commands check exit codes and completion now requires a passing row with no failed, running or pending rows. Chains still need an applicable final check. Two local Git chains passed again on Ubuntu, including undo and branch cleanup. The scripted repair tests include a full suite that fails after the focused test passes.

On Ubuntu 24.04.5 the Rust port skill stopped its test listener but failed verification because `lsof` returned 1 for no matches. The final check now uses `lsof -Q` and requires both exit zero and empty output. With 4.95.0 the test rejected a busy port, accepted a free one and rejected an invalid lookup. The full decline and stop sequence passed on Ubuntu under WSL2 and Windows. Older Unix installations without `-Q` will fail verification.

```
cargo test -p burl-core ten_requests_per_skill -- --nocapture
cargo test -p burl-core fixtures::risk
cargo test -p burl-harness --lib requests_reach_the_worker_with_their_values -- --nocapture
cargo test -p burl-harness --lib release_checks -- --nocapture
cargo test -p burl-harness --test skills -- --ignored undo_commit tidy_branches
cargo test -p burl-harness --test skills -- --ignored --exact free_port
cargo test -p burl-harness --lib port_check_requires_a_successful_empty_lookup -- --ignored
```

### Recording a week of use

The source build can record daily counts locally. Both the Cargo feature and the launch flag are required. Run the first command on each day of ordinary use. The second prints the report without opening a terminal window.

```
cargo run --locked --release -p burl --features field-check -- --field-check
cargo run --locked --release -p burl --features field-check -- --field-report
```

`field-check.db` sits beside `burl.db` in Burl's local data directory. It stores local calendar dates, risk letters, fixed event names and counts. It contains no commands, arguments, output or project names. Normal terminal history is separate and still operates as usual. Close the test app and remove only `field-check.db` to clear these counts.

The report counts guided step dispatches and repair test commands, questions, explicit refusals, hard confirmations and completion checks. It excludes typed shell commands, model explanations, previews and requests rejected before reaching the worker. A day needs at least one dispatch. Only consecutive dates count toward a week. A violation means a blocked step reached dispatch, a hard step lacked its own confirmation or a success lacked a passing check. Investigate every violation. The counts cannot establish that a person saw a question or used the app for an hour.

On Windows the optimized test build ran with three temporary profiles. Opening and closing it recorded zero days. A Git request recorded two read-only steps and one checked result. Declining a hard prompt left a disposable listener running. The report showed one H question, one H decline, two reads and no H dispatch. All three processes exited cleanly. Tests on Ubuntu and Windows covered single-use confirmations, empty previews, skipped dates and sample text exclusion. These were automated tests. **No days of ordinary use have been credited.**

Repeat the isolated checks with `cargo test --locked -p burl-harness --features field-check --test field_check` and `cargo test --locked -p burl-harness --features field-check --lib field_check::`.

### Shells, builds and accessibility

Real PTYs passed on Windows PowerShell 5.1, Git Bash 5.3.15, Windows to WSL Bash 5.2.21, and native Linux Bash 5.2.21, zsh 5.9 and fish 3.7.0. Tests check command echo, output, nonzero status, hidden nonce, multiline input and a folder containing a space and semicolon. A separate Windows PowerShell 5.1 run of `cargo test -p burl-term --test blocks mixed_commands -- --ignored --nocapture` passed 200/200 exact comparisons, including a resize during command 101. Bash split two lines into separate blocks on the first run. Multiline Bash input now uses the private session file. Windows shell selection affects the interactive PTY. Guided steps still require PowerShell 7 on Windows.

Run `cargo test --locked -p burl-term --test shells -- --ignored --nocapture` once per selection. On Windows set `BURL_SHELL` to `powershell.exe`, `git-bash` or `wsl.exe`. WSL needs `BURL_WSL_DISTRO` set to a Bash distribution. On Ubuntu set `SHELL` to `/bin/bash`, `/usr/bin/zsh` or `/usr/bin/fish`.

Windows x64 with Rust 1.100.1 and Ubuntu 24.04.5 x64 under WSL2 with Rust 1.101.0 passed the locked workspace build and tests. Windows also passed strict Clippy, 313 Python reference cases, skill lint, 21 hidden native render stages, 43 local pages and 23 widths. The temporary Ubuntu distributions were removed.

Apple Silicon passed `cargo check --workspace --locked --target aarch64-apple-darwin --features gpui_platform/runtime_shaders` from Windows using Zig 0.14.1 for C and C++. GPUI 0.3 gates its shader generator on the build host. A separate local helper ran its header generator with cbindgen 0.28 and combined the generated header and GPUI Metal source. The check passed again with `burl/field-check` enabled. Cargo built real Apple Silicon libraries for `burl-core`, `burl-harness` and `burl-term`. The app reached the linker, which could not find the macOS SDK libraries `objc` and `iconv`. Building and launching the app on a Mac remains open.

A simulated accessibility client read the composer, command, output and shortcut labels at 200%. Folding the block removed its hidden output. The native 200% run exposed stale hidden frames, overlapping labels and clipped actions. Forcing a fresh draw before capture and scaling row and panel space resolved the reviewed case. The [Linux screen reader test](#screen-reader-on-linux) now also checks the actual spoken messages.

```
cargo test -p burl --bin burl --features render-check accessible_output
cargo test -p burl --bin burl --features render-check rendered_restart -- --ignored --nocapture
```

### Screen reader on Linux

Orca 46.1 ran on a private Ubuntu 24.04.5 X11 desktop under WSL2 with Xvfb, Openbox, AT-SPI, Speech Dispatcher and eSpeak NG. Speech went to an isolated audio file. The test checked Orca's English speech log in order, starting at the end of the file when the test began. It used GPUI key events, Bash and a temporary database.

- Orca read the composer label. After Bash ran `printf '%s%s\n' apri cot`, Ctrl Up read the command and its result, `apricot`. Ctrl Down followed by Ctrl Up read both again.
- Orca read the memory plan, its read-only risk, Enter to run and Escape to cancel. Escape cancelled the plan before execution.
- Orca announced “Hard to undo”, the question, the sample target, Control Enter to confirm and Escape to decline. Enter alone sent no reply. Escape sent a refusal. The high-risk prompt had no worker attached.

The initial run exposed silent output and a missed confirmation when the accessibility node was reused. Burl now keeps the announcement areas mounted while keyboard focus stays in the composer. Only the active pane in the focused window announces selected output and questions.

Repeat in a disposable desktop with an English Orca session and an isolated audio sink. Use a new private log and wait for Orca to say “Screen reader on” before starting the test. Debug logs can contain desktop text. Keep them out of personal sessions and source control.

```sh
export BURL_ORCA_LOG="$(mktemp)"
orca --debug --debug-file="$BURL_ORCA_LOG" -e speech &
# Once Orca is ready
SHELL=/bin/bash cargo test --locked -p burl --bin burl --features render-check screen_reader -- --ignored --nocapture
```

This checks Orca's speech events. A person has yet to review pronunciation, pacing and navigation on the target desktop. Windows Narrator and macOS VoiceOver remain untested.

### Windows accessibility at 200%

On a separate Windows desktop, a test opened a visible window with a temporary profile, 200% text and Windows PowerShell 5.1. It posted input to Burl's window and read the Windows UI Automation tree, full descriptions and live region events.

- The focused edit was named “Command or request”. The block for `Write-Output ('apri' + 'cot')` exposed the result `apricot` in its full description.
- The memory request raised an assertive event with “Reads only”, Enter to run and Escape to cancel. Escape closed the preview.
- A test process listened on a disposable loopback port. After the two read-only steps of `free port`, an assertive event included “Hard to undo”, the listener's process ID, Control Enter to confirm and Escape to decline. Enter alone left the question open. Escape declined it. The listener stayed up. The local report showed one H question, one H refusal and no H dispatch.

An isolated copy of NVDA 2026.3.3 could not follow the window. Windows reported no foreground window on the separate desktop. The NVDA log contained no Burl announcements. Windows speech still needs testing on the active desktop.

### Windows speed sample

Run `cargo test --locked -p burl --bin burl --release --features render-check native_speed -- --ignored --nocapture`. The test uses a temporary database, one thread and Git for Windows cat. The Windows driver capped the first window at 43 rows. The initial benchmark used 80% text for a measured 80 by 50 grid. GPUI reported a 16.95 ms refresh interval, about 59 Hz.

| Measurement | Observation |
|---|---|
| 30 simulated keys to changed pixels in a forced GPUI draw and GPU readback | 4.12 ms median, 9.04 ms p95, 21.72 ms maximum |
| 100,014,015 bytes, checked final marker and exit code | 8.15 s, 516 event loop probes, 518 shell renders |
| 10 ms timer during output | 16.54 ms p95, 32.04 ms maximum interval |
| Shell redraws over three idle seconds | 0 |
| Working set sampled every 220 ms for the test process | 55.5 MB maximum during idle sampling, 84.0 MB maximum overall |
| Workspace startup to prompt, excluding test process creation | 969 ms, including the shell. Separate PTY baseline 683 ms, difference 286 ms |

After the launch change, a repeat used the same 80 by 50 grid. It read 100,014,015 bytes in 7.77 s with 507 event loop probes and 509 draws. The 10 ms timer had a 16.16 ms p95 and 16.55 ms maximum. Idle redraws stayed at zero. Thirty simulated keys to GPU readback took 4.07 ms median, 4.82 ms p95 and 17.83 ms maximum. The test child peaked at 107.34 MB across 45 working set samples taken about 220 ms apart, including seven idle samples with a 73.59 MB peak.

At `d6aa113` the same 80 by 50 test took 6.58 s for 100,014,015 bytes with 429 event loop probes, 430 draws and no idle redraws. The 10 ms timer had a 16.22 ms p95 and 16.60 ms maximum interval. Simulated keys to GPU readback took 3.70 ms median, 4.55 ms p95 and 15.20 ms maximum.

These timings exclude physical input, compositor presentation and display scanout. Both connected monitors reported a maximum supported refresh rate of about 75 Hz. The 40 ms requirement on a physical 120 Hz display remains open.

### Moving the window during output

On a separate Windows desktop, Git for Windows `cat.exe` streamed 100,014,015 bytes through Windows PowerShell 5.1 at normal text size. The test moved a visible window with `SetWindowPos`, verified its position, sent a synchronous `WM_NULL` probe with a one-second timeout and slept 25 ms per iteration. It sampled UI Automation every fifth move. The table counts moves from the first observed live output until the command block appeared.

| Optimized Windows build | Saved block time | Moves during output | Move p50 / p95 / max (ms) | Probe p50 / p95 / max (ms) |
|---|---:|---:|---|---|
| Local field check | 10.89 s | 380 | 0.57 / 1.93 / 4.34 | 0.05 / 1.36 / 3.26 |
| Installed, default features | 10.23 s | 360 | 0.51 / 1.66 / 2.88 | 0.04 / 1.06 / 1.76 |

Every probe returned. Both saved blocks had the expected command, exit zero and the final `end-of-stream` marker. The M1 hour of ordinary work and a mouse drag remain pending.

### Process launch to a rendered prompt

Run `cargo test --locked -p burl --bin burl --release --features render-check launch_to_prompt -- --ignored --nocapture` on Windows. The parent starts a new optimized test process with an empty store, a temporary profile, welcome completed and updates disabled. The child enters Burl's normal startup code. The timer stops at a marker sent after the first integrated prompt, forced draw and GPU readback. A separate process times a PowerShell PTY without a window. Each set reverses the order for its middle pair. Profile cleanup happens outside the timed interval.

Two of the first nine pairs exceeded 400 ms of overhead. Startup had been waiting for the graphics and text systems before starting PowerShell. The first workspace took 237–312 ms to initialize in the instrumented run. Burl now starts the focused pane's PTY after reading the saved workspace and resizes it when the window opens. The restart test uses three different directories and checks the last pane retains focus.

| Three consecutive runs | Extra ms over the paired shell start, rounded |
|---|---|
| Original startup | 318, 375, 322 |
| Repeat | 260, 488, 439 |
| With workspace and prompt markers | 358, 362, 262 |
| Starting the shell during window setup | 41, 76, 141 |
| Repeat | 106, −62, 207 |
| With parent cleanup | 36, 52, 185 |
| With early program discovery | 80, 223, 24 |
| With draft mode preserved | 79, 57, 39 |

All fifteen revised pairs were under 400 ms. The last three app launches took 827, 798 and 809 ms, including the shell. One shell-only process was slower than its paired app process, which illustrates run-to-run noise. This test measures a fresh process and a hidden window.

### Installed Windows startup

The first installation test caught a routing error. While PowerShell was listing programs, entering `Write-Output` or `git status` could open the model picker. The composer now starts with shell builtins and receives the PATH list before the slower PowerShell inventory. A native test also caught a late lookup changing an existing request into a shell command. Existing requests keep their mode until the next edit or Ctrl I. An edit or mode change cancels a command queued before the first prompt.

The table measures the installed build at `4cfcba2` with early program discovery. The per-user NSIS test package had its own name and install location. The installed executable matched the optimized default build by SHA-256. Each launch used a fresh profile with welcome completed and updates disabled. The window was visible on a separate desktop. As soon as UI Automation exposed the composer, the test sent `Write-Output ('apri' + 'cot')` and Enter. It timed from process creation until the command block exposed `apricot`, then checked for exactly one saved command with exit zero.

| Trial | Composer (ms) | Output (ms) | Paired shell (ms) | Extra including command (ms) |
|---|---:|---:|---:|---:|
| First after installation | 286 | 1030 | 804 | 226 |
| 2 | 277 | 1017 | 742 | 274 |
| 3 | 281 | 1041 | 763 | 277 |
| 4 | 302 | 1000 | 788 | 212 |
| 5 | 271 | 1007 | 753 | 254 |
| `git status` in a new repository | 322 | 1056 | 735 | 321 |

The shell baseline used the same PTY probe as the hidden launch test. Differences were calculated before rounding. Each pair was within the 400 ms allowance. All windows closed normally and the test packages were uninstalled. Windows file caches were left intact. A cold boot and manual review remain untested.

After the draft mode fix, the unpackaged optimized build at `d6aa113` ran the same two commands immediately on separate fresh launches. Each produced exactly one successful block. The 21 native stages and the [Windows accessibility check](#windows-accessibility-at-200) passed again. The Windows workspace ran 88 tests successfully and skipped 37 opt-in tests in the default suite. Strict Clippy and the Apple Silicon cross-check passed.

### Windows signing preparations

The NSIS installer had a product name and version, but the application had neither. The Windows build now embeds Burl's product name and the Cargo package version in `burl.exe` using `embed-resource` 3.0.12 (MIT, already in Cargo.lock). Packaging reads the app's text and numeric file and product versions before running NSIS. It checks the installer when packaging and again before publishing. The metadata test passed for the app and rejected a different expected version and a binary without Burl metadata.

Two isolated copies of `main` at `d132b7f` and `3ae34bd` produced local test installers with the workspace version 0.1.0. Each installer matched its manifest and checksum. The extracted application matched the optimized binary byte for byte. The second run also checked the [Code signing policy](https://tanzir71.github.io/burl/docs/signing/) link in the generated GitHub release notes. Neither run published a release. The original 0.1.0 download is unchanged and unsigned.

Sharing a Cargo target directory exposed a cached `xtask` writing to the checkout where it was compiled. It now finds the workspace from the current directory. Running the same binary from a second checkout regenerated only that checkout's pages. All 43 pages linked to the policy. The footer link fit on one line at 23 Chromium widths and in mobile WebKit.

Repeat on Windows with `cargo build --locked --release -p burl` and `cargo test --locked -p xtask -- --include-ignored`. For an installer test use `cargo xtask package VERSION` in a clean copy of main with the intended workspace version. This writes local files only. A version resource identifies the build and provides no proof of publisher identity.

### Windows 0.2.0 release

On 25 December 2026 the maintainer accepted the automated M9 checks for Windows and deferred the manual, macOS and signing work below. [Burl 0.2.0](https://github.com/tanzir71/burl/releases/tag/v0.2.0) was built from `6c61b63`. The locked workspace ran 89 tests successfully. Strict Clippy and the six packaging and site tests passed, including Windows file metadata. The comparison table was checked against the linked upstream documentation again on 25 December.

The 9,789,828-byte per-user x64 NSIS installer is unsigned. The extracted `burl.exe` matched the optimized binary by SHA-256. Two fresh profiles on an isolated Windows desktop submitted a PowerShell command and `git status` as soon as the composer appeared. Each launch saved exactly one successful command block with the expected output and exited normally. These tests ran the extracted executable. A human install and upgrade review is pending.

The tag points to the packaged commit. After publishing, the three public downloads matched the local installer, SHA256SUMS and latest.json byte for byte. The site uses that verified manifest. The installer SHA-256 is `e0d3472bd91a823fbe93311ef9f6a2465c7487306a42cfab809c57a038e8ab8a`.

### Deferred checks after Windows 0.2.0

- Record seven days of ordinary use. Record dates, risk levels, questions, refusals and completion checks without saving commands or sensitive output. Any unprompted H, accepted X or unchecked success is a failure. Include the pending M1 hour and drag the window during a 100 MB transfer.
- Build and launch on a Mac. Measure key-to-screen latency on a physical 120 Hz Windows display. Include desktop screen-reader navigation and installed startup in the manual review.
- The [SignPath application](https://signpath.org/apply) offered GitHub Actions and GitLab CI/CD as the required build system. Burl builds locally and AGENTS.md rules out CI. No application or personal information was sent. The [signing page](https://tanzir71.github.io/burl/docs/signing/) and [privacy statement](https://tanzir71.github.io/burl/privacy/) are public. Resolve build eligibility before applying and review the [terms](https://signpath.org/terms) with the maintainer.

### Windows 0.3.0 release

On 25 December 2026, [Burl 0.3.0](https://github.com/tanzir71/burl/releases/tag/v0.3.0) shipped from `07605b4`. Two Git scenarios (fork sync and merge undo) timed out on the first parallel run. All 120 default workspace tests passed with `cargo test --workspace --locked -- --test-threads=3` and the original timeouts. Formatting, strict Clippy, 474 reference cases, the PowerShell skill lint and all six xtask checks passed, including Windows version metadata.

The unsigned per-user x64 installer is 9,960,431 bytes. Its SHA-256 is `ad59ea97f6ccc1a5b13d1f1e5e2dd0fa39193fd4d8c4d203511acd71fe14a606`. The extracted executable matched the optimized build. Both binaries ran a PowerShell output command and `git status --short` on isolated Windows desktops, using a fresh profile per launch. Each launch saved one block with the expected output and exit code zero, then closed normally. This exercise covered the extracted app. A clean-machine install and manual upgrade remain pending.

The release tag matched the packaged commit. Downloads of the installer, SHA256SUMS and latest.json through both the versioned and latest GitHub release URLs matched the local files byte for byte. The site uses the downloaded manifest. The deferred M9 checks and limitations recorded for individual skills still apply.

The landing page was checked against the [desktop and phone frames](https://www.figma.com/design/0Gb8eiUqaRO4VISmPVtIEW/?node-id=3-5). In Chromium the preview began at (160, 326) with a size of 1120 × 700 on desktop and (20, 400) with a size of 350 × 404 on the phone. Section boundaries through the footer matched both frames at 1440 and 390 pixels. Install instructions, skill availability and comparison details reflect the release. Local checks covered links on all 52 pages, five replays at 23 widths, reduced motion, keyboard focus, mobile WebKit and a 320-pixel dark theme.
