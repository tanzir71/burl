# How it is built

## Crates in this repo

| Crate | Holds | May not |
|---|---|---|
| `crates/burl-core` | Classify, phrases, errors, risk, answers, taste, masks, skill files, building steps | Touch the UI, the network or a process |
| `crates/burl-term` | PTY, terminal engine behind a trait, marks, blocks | Know about models or skills |
| `crates/burl-harness` | Running steps, checks, undo, models, caches, history, sync | Know about GPUI |
| `crates/burl` | The window. Also the command line: `burl sync`, `burl export` | Decide a risk level or parse model text |
| `xtask` | Site, packages, release | Ship in the app |

`burl-core` is plain functions on plain data, so every fixture runs in a second.

The harness has one way in and one way out: a channel of `Command` values and a channel of `Event` values. It runs on background threads. (The research report proposed a separate process. Threads are simpler, and the channel keeps that door open.)

## Dependencies that were tried

| Crate | Version | For | Tried |
|---|---|---|---|
| gpui, gpui_platform | =0.3.0 | Window, text, layout | Linux run, Windows type-check |
| gpui-base | =1.1.0 | Text input, popovers, virtual lists, focus. Unstyled, so the look stays ours | Linux run, Windows type-check |
| alacritty_terminal | =0.26.0 | Terminal engine | Linux run, Windows type-check |
| portable-pty | =0.9.0 | PTY, ConPTY on Windows | Linux run, Windows type-check |
| tree-sitter 0.27, tree-sitter-bash 0.25, tree-sitter-powershell 0.26 | | Reading commands. Both find every command inside pipes, `$( )` and script blocks, and both notice a line that does not parse | Linux run |
| sysinfo 0.40 | | Name, command and folder of a process | Linux run. Folder on Windows not tried |
| rusqlite 0.44, `bundled` | | History, evidence, caches | Linux run |
| toml 1, notify 9, trash 5, keyring 4 | | Files, watching, trash, OS keychain | Linux build |

Pin the first four exactly. GPUI is before 1.0 and changes between versions: `cx.open_window` now returns a task, for instance. Read the source in `~/.cargo/registry` before guessing an API. Do not use `gpui-component`: it brings its own look. If `gpui-base` lacks something, write it.

For HTTP use one blocking client with streaming on a background thread (`ureq` 3 is enough). No async runtime is needed.

## From key to screen

```
composer ── text + Enter ──► PTY ──► shell
                                       │
        ┌──────── bytes ◄──────────────┘
        ▼
  reader thread ─► marks scanner ─► split at each mark
        ├─ before C: the echo of the command, thrown away
        ├─ C to D: the live grid
        └─ D: freeze the grid's rows into a block, clear the grid
        ▼
  wake channel, capacity 1 ─► cx.notify() ─► draw the visible rows only
```

- **One live grid for each pane.** A finished block is compact rows (text plus style runs), not a grid. Old blocks move to SQLite and load when scrolled to.
- **The scripts in `shell/` clear the screen before every prompt.** A block is then what is on the live screen when D arrives, scrollback included. On Windows this also keeps ConPTY, which draws from its own screen, on the same row as Burl. Prove this on real Windows at the start of M2. If it fails, keep one long grid and treat blocks as row ranges in it.
- **Marks carry a random nonce.** `cat` of a hostile file can print a mark. Without the nonce the scanner drops it.
- **A shell without the scripts still works** as a plain terminal with one endless block.
- **Only visible rows are shaped.** Coalesce bursts: many reads, one redraw per frame. Nothing redraws when nothing changed, except a caret blink of at most two frames a second.

## Who has the keyboard

| State | Keys go to | The composer shows |
|---|---|---|
| Shell is waiting | The composer | "Type a command, or say what you want" |
| A program runs | The program, once you click it or start typing with an empty composer | "Keys go to `node`" and Ctrl . to get back |
| The program took the whole screen (vim, htop) | The program. The grid fills the pane, header and composer hide | |
| A step waits for an answer | The run sheet's own keys. Typing text goes to the composer | "Waiting for you above" |

Ctrl C with a selection copies, without one it goes to the program. Ctrl V pastes. If the paste has a line break and the shell is waiting, it lands in the composer and does not run.

## Starting a shell

| Shell | Start | Tested |
|---|---|---|
| PowerShell 7 | `pwsh -NoLogo -NoExit -Command ". '<shell>/burl.ps1'"` | Linux |
| Windows PowerShell 5.1 | Same, with `powershell.exe -ExecutionPolicy Bypass`, for that process only | No |
| bash, Git Bash | `bash --rcfile <shell>/burl.bash -i` | Linux |
| WSL | `wsl.exe -d <name> --cd <folder> -- bash --rcfile <path under /mnt/c> -i`, passing `BURL_NONCE` through `WSLENV` | No |
| zsh, fish | See the header of each script | No |
| cmd | No marks. Plain terminal | No |

Set `BURL_NONCE` from the system's random source, `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=burl` and `BURL_LINE_FILE`, a private temporary file. A one-line command is typed and followed by Enter. Several lines go in as a bracketed paste on bash, zsh and fish, or through the line file and Alt F12 on PowerShell. Both were tested.

## Steps do not run in your shell

Each harness step is a process of its own: `bash -c` or an encoded PowerShell command, in the thread's folder with the thread's environment. This gives a real exit code and something to kill. Three things follow.

- **PowerShell needs the wrapper in `reference-py/run_skill.py` (`pwsh_argv`).** Captured output has no width, so tables come out blank without `Out-String -Width`. A failing cmdlet leaves the exit code at 0 unless errors are turned into exit 1.
- **A change to the environment does not carry over.** `fnm use 22` in one step does nothing for the next. The `use_runtime` action finds the version's folder and puts it first in `PATH` for later steps, then types the change into the thread's shell at the end.
- **A `cd` is remembered by the harness** and typed into the shell at the end, if the skill asks for it.

Steps that show progress run in a small PTY. Steps whose output is saved run on pipes. To stop one, kill the whole tree: a job object on Windows, a process group elsewhere.

## Where things live

| Place | Holds |
|---|---|
| `<project>/.burl/` | `taste/*.md`, `memory.md`, `skills/`. Meant to be committed |
| `~/.burl/` | `taste/*.md`, `skills/`, `settings.toml`, `sync/` |
| `%LOCALAPPDATA%\Burl`, `~/Library/Application Support/Burl`, `~/.local/share/burl` | `burl.db`, scrollback, long outputs, logs |
| OS keychain | The OpenRouter key |

Tables in `burl.db`: `threads`, `panes`, `blocks`, `runs`, `steps`, `events` (taste evidence), `recall` (request to command), `help` (flags by program and version), `usage` (tokens and cost). Use WAL and one writer thread. Keep a schema number and migrate forward.

## Speed targets

| What | Target |
|---|---|
| Key press to screen, 80 by 50, 120 Hz Windows | 40 ms or less |
| `cat` of a 100 MB file | The window answers throughout |
| Redraws when idle | None, caret aside |
| Memory with one thread, model server not counted | 120 MB or less |
| Start to a working prompt | 400 ms plus the shell's own start |

Hidden threads keep reading their PTY and do not shape or draw anything.

## Windows details

Use `#![windows_subsystem = "windows"]` and attach to the parent console for `burl sync` and `burl export`. The title bar is ours: keep snap layouts by answering `HTMAXBUTTON` in the hit test. GPUI draws with DirectX 11. Save window size and position per monitor.
