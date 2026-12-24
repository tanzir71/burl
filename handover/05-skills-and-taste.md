# Skills, taste and memory

Boards: `design/harness/h05` to `h07`. Screens 08, 11, 12 and 14.

## A skill is a folder

```
skills/free-port/
  SKILL.md      name, when to use it, what it does. Other agents can follow this
  steps.toml    the steps Burl runs
```

If `steps.toml` is missing, the skill is text for a model and every step asks. Built-in skills ship inside the app from `skills/`. The person's own live in `~/.burl/skills` or `<project>/.burl/skills`. The nearest one wins, and the list shows which one is used.

`skills/everyday.toml` holds 24 single commands in a shorter form. `skills/errors.toml` holds the known errors.

## steps.toml

`schemas/skill.schema.json` is the exact shape. `reference-py/run_skill.py` is a working runner of about 300 lines. Read it once before writing the Rust one.

Steps run from top to bottom. There are no jumps. Five conditions exist and no others:

| Condition | Written as | Means |
|---|---|---|
| ok | nothing | The step before went well. `ok_exits` lists codes that count as well |
| match | `if = "pids is set"` | Skip this step otherwise. `is set`, `is empty`, `= x`, `!= x`, joined by `and` |
| wait | `repeat`, `until`, `every_ms`, `max_s` | Run another step again until it holds |
| ask | `ask = "Stop {procs.label}?"` | Needs a yes. With `optional = true` a no skips the step and the run goes on |
| always | `always = true` | Runs even after a failure or a no |

| Field | Means |
|---|---|
| `both`, `sh`, `pwsh` | The command. `both` when it is the same in every shell |
| `do` | A built-in action instead of a command |
| `save`, `lines` | Keep the output under a name, as text or as a list |
| `keep`, `drop` | For lists: a pattern lines must match (its first group is the value), and values to leave out |
| `each`, `let` | Once for each value, as `{item}`. `let` builds a value from others, such as an output name |
| `try_first` | Do one, then ask about the rest |
| `attach`, `keep_item_if` | Keep the output with its item, as `{item.sha}`. Keep only items whose output fits |
| `hidden` | Runs, and shows only under "Show every step" |

**Blanks.** `{name}`, or `{name.field}` with `stem`, `name`, `ext`, `count`, `rest`. Not a blank: `${x}`, `@{x}`, `%{x}`, `{{.x}}`, or a brace followed by a space. A blank is always quoted by one function, and never by whoever writes the file. Numbers and plain words go in bare. A name nobody set is an error when the file loads, not when it runs.

**Slot types.** port, int, ext, path, branch, new_branch, ref, program, url, text, choice, command, version, repo. A `command` slot is typed as it is, so it may only come from the project, from history or from the person. Never from a model and never from program output.

**Where a value comes from**, in order: `from` lists request, error, failed_command, project, history, taste, output, ask.

### Built-in actions

| Action | Does |
|---|---|
| `command` | Run a command slot |
| `new_tab` | Start it in a new thread, in the Running fold |
| `process_info` | Name, command, folder, start time and parent of a process, noted before anything stops it |
| `project_info` | Read the project, table below |
| `use_runtime` | Find the wanted version through fnm, nvm, mise, volta or uv, and put it first in `PATH` |
| `list`, `pick` | Files that match, with sizes. A list with ticks |
| `copy_new`, `copy_tree`, `trash` | Copy if the target does not exist, copy a folder, move to the trash |
| `free_space`, `measure`, `clear` | For `clean-disk`, from its `candidates` |
| `check_links` | Links in a built site against its subfolder |
| `github_pages`, `github_pages_wait` | Through `gh api`. Sets `{pages.url}` |
| `start_docker`, `find_program` | From the error list |
| `stop`, `none` | End with a sentence. Nothing to run |

### What `project_info` reads

| Found | Manager, install | Start |
|---|---|---|
| `pnpm-lock.yaml` | `pnpm install --frozen-lockfile` | `dev`, `start` or `serve` in `package.json` |
| `package-lock.json` | `npm ci` | same |
| `yarn.lock` | `yarn install --immutable`, or `--frozen-lockfile` for version 1 | same |
| `bun.lock`, `bun.lockb` | `bun install --frozen-lockfile` | same |
| `package.json` alone | `npm install`, or what taste says | same |
| `uv.lock` | `uv sync` | `[project.scripts]`, else ask |
| `poetry.lock` | `poetry install` | same |
| `requirements.txt` | `python -m venv .venv`, then `.venv`'s own Python with `-m pip install -r requirements.txt` | ask |
| `Cargo.toml` | `cargo build` | `cargo run` |
| `go.mod` | `go mod download` | `go run .` |

Runtime: `.nvmrc`, `.node-version`, `engines.node`, `.python-version`, `rust-toolchain.toml`. Port: the start script's `--port`, the framework's default, then the first `localhost:<port>` the server prints, which wins. Names missing from `.env`: compare with `.env.example`. Read names only.

### Adding a skill

Someone who runs the same three commands or more, in the same order, five times in one project sees "Save as skill". Burl writes `steps.toml` from the history, turns values that changed into slots, and gives each step the level from the rules. The person sees the file before it is saved. A skill that arrives by sync, or a project's skill in a folder that was just cloned, asks before its first run on this computer.

## Taste

A habit is a choice between commands that do the same job. It never answers a question for the person, never relaxes a risk level and never adds a step.

In order of authority: risk rules, the request, written rules (`AGENTS.md`, `CLAUDE.md`), project taste, taste used everywhere.

```md
## packages
- Use pnpm, not npm, where a pnpm lockfile exists.
  <!-- id=pkg-01 scope=project status=active score=0.83 for=4 against=0 last=2026-12-20 source=learned swap="npm install>pnpm install" -->
```

People read and edit the line. Burl keeps the comment. One file per topic: `packages.md`, `git.md`, `files.md`, `servers.md`, `other.md`. If someone deletes a line, note its `id` in `forgotten.md` and do not learn it again.

**How one is learned**

1. **Log** what was offered, what ran in the end, the exit code and the folder. Mask first.
2. **Compare** both commands with the parser, not as text. Name the difference: other program, flag added, flag removed, path style, message style. A command that did something else teaches nothing.
3. **Count.** Edited and it worked: one for the new way. Offered again and accepted: one for it. Edited back: one against. A failed command counts for neither.
4. **Score** `(for + 1) / (for + against + 2)`. Each event halves in weight every 180 days.
5. **Status**, from the weighted counts: a hint at 2, in use at 4 with 0.80 or more, a question when both sides have 2.
6. **Word it** with `prompts/word-a-habit.md`, or a template: "Use {new}, not {old}".
7. **Apply in code first.** A `swap` changes a skill's default or the command before it is shown. Only habits that code cannot apply go into the prompt, eight at most, those that fit the folder first.

A new habit belongs to its project. After it shows up in three projects, offer to use it everywhere. "Use it everywhere" and "You said so" set it to in use at once.

Every use says why, under the command: "pnpm, not npm because of this repo." The first time a habit comes into use, show the card from screen 08 once.

Three more sources, each its own switch and each off at first: shell history, git history (branch names and commit wording), sessions of other agents. Show how many items would be read before turning one on.

The number that shows whether this works: edits per offered command, by week, on the Taste screen. It stays on the computer.

## Memory

Facts about a project, in `.burl/memory.md`, one line each: "Dev server is pnpm dev on port 3000", "Tests run with cargo test, about 9 s", "Releases need the signing key on the USB stick". Burl adds what it has seen work three times. `/memory` shows and edits them. A line the person wrote is never changed. Facts fill slots, so most of them never reach a model.
