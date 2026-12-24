# Burl

A native terminal with threads, slash commands and a harness built for small models on your own machine. Type a command, or say what you want.

**Status:** designed and specified, not built yet. There is nothing to download. Progress is in [ROADMAP.md](ROADMAP.md).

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
