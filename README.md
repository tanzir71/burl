# Burl

A native terminal with threads, slash commands and a harness built for small models on your own machine. Type a command, or say what you want.

**Status** — In development. [Preview the design](https://tanzir71.github.io/burl/) or follow [the roadmap](ROADMAP.md). There is no installer yet.

## Build from source

Use the latest stable Rust and the Visual Studio C++ build tools on Windows. Run `cargo build --locked` to build the workspace and `cargo run -p burl` to start the terminal.

The current build supports threads, split panes, a multiline composer, saved command blocks and [guided requests](site/docs/skills.md) that work without a model. On Windows the guided steps use PowerShell 7. See the [terminal controls](site/docs/terminal.md) for history, completion, filtering, bookmarks and keyboard shortcuts. The design below also shows planned features.

Run `cargo xtask site` to generate the static site in `docs/`. Edit `site/`, the shared assets or the skill files and regenerate before committing.

## Design

![Burl setting up a cloned project](handover/design/app/05-run-sheet.png)

- **It stays a terminal.** A command is a command. Your shell, your aliases, your shortcuts.
- **Threads instead of tabs.** They name themselves, move up when they need you and fold away when they do not.
- **Tested steps for common jobs.** Free a port, undo a commit, set up a repo, convert a folder of videos. Each one shows its steps, asks at the risky ones and ends with a check.
- **Small local models are enough.** Ollama, LM Studio and llama.cpp, on localhost. A larger model through OpenRouter gets one failed step, if you allow it.
- **It learns how you work**, in text files you can read, edit and sync through your own GitHub.
- **No account and no usage reports.**

## Look around

| Folder | Holds |
|---|---|
| [`skills/`](skills) | The steps, as plain files. `SKILL.md` works in other agents too |
| [`rules/risk.toml`](rules/risk.toml) | What is allowed to run without asking |
| [`handover/`](handover) | Design and specification |
| [`AGENTS.md`](AGENTS.md) | For coding agents |

## Licence

Apache 2.0. Fonts and icons have their own, see [THIRD-PARTY.md](THIRD-PARTY.md).

A [tanziro.com](https://tanziro.com) project. Not connected to Warp.
