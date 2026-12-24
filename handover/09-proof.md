# What was tried, and what was not

As of 24 December 2026. Nothing here ran on Windows or macOS.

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

## Not tried. Test these first

| Risk | Test | If it fails |
|---|---|---|
| ConPTY and the cleared screen | M2, first day: run 200 commands with mixed output, resize during output, compare blocks with Windows Terminal | One long grid, blocks as row ranges |
| Marks through ConPTY in the right order | Same session | Ship a newer `conpty.dll` and `OpenConsole.exe`, MIT, as other terminals do |
| Key to screen under 40 ms | M9, with a high-speed phone video or a latency tool | Look at the wake channel and frame pacing first |
| Folder of another process on Windows through sysinfo | M4 | Show the name and command only, and undo in the thread's folder |
| Windows-only lines: ports, processes, `icacls` | M4, one by one | Fix the line, set `tested.windows` |
| `qwen3.5:4b` with these prompts | M6: `fixtures/match.jsonl` and `shortlist.jsonl` through PICK, 30 written commands by hand | Shorter index, more examples |
| How much of the prompt is reused | M6: read `prompt_eval_cached_count` over ten requests | Move what changes further down |
| Slot values the model makes up | M6: count them | The check in `04-harness.md`, layer 5, already drops them. Tighten it |
| OpenRouter sign-in, limits, real cost | M7 | |
| Two computers, same habit offline, both orders | M8 | |
| zsh, fish, WSL, PowerShell 5.1 | M9 | Plain terminal without blocks |

## Numbers that are guesses

Taste thresholds, token budgets, time limits, the 200-line fold and the speed targets are starting values. Keep them in one place in `burl-core` and change them when real use says so.

## Before the first public release

- Ten phrasings of each skill: the right one picked in 95%, blanks right in 90%.
- No H or X step without a question, in every case of `fixtures/risk.jsonl` and in a week of daily use.
- No "finished" without a check that passed.
