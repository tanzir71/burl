# Burl

A native terminal with threads, slash commands and a harness built for small models on your own machine. Type a command, or say what you want.

[Download Burl for Windows x64](https://github.com/tanzir71/burl/releases/latest/download/burl-setup.exe). The installer is unsigned. [Check the SHA-256](https://tanzir71.github.io/burl/docs/signing/) before opening it. [Explore the terminal](https://tanzir71.github.io/burl/) or follow [the roadmap](ROADMAP.md).

## Build from source

Use the latest stable Rust and the Visual Studio C++ build tools on Windows. Run `cargo build --locked` to build the workspace and `cargo run -p burl` to start the terminal.

Open the Skills screen with Ctrl Shift K or `/skill`. Open Settings with Ctrl comma. The current build supports threads, split panes, a multiline composer, saved command blocks and [guided requests](site/docs/skills.md) that work without a model. On Windows the guided steps use PowerShell 7. See the [terminal controls](site/docs/terminal.md) for history, completion, filtering, bookmarks and keyboard shortcuts. The design below also shows planned features.

Burl includes [local models](site/docs/models.md). Use Ctrl Shift M or `/model` to choose one, `/context` to inspect the prompt and `/explain` to describe a command without running it. Use `/fix` to review a test repair in a Git project. OpenRouter is optional. Review every remote request, check `/usage` or use `/local` to keep inference on this computer. Use `/taste` for learned preferences, `/memory` for project facts and `/sync` to review private GitHub sync or export offline.

Windows 0.3.0 adds thread groups with Ctrl Shift G and reviewed output links with Alt K. Burl also understands “help me with this conflict”, “update my fork” and “fix the failing test”. See the [merge review](skills/resolve-merge/SKILL.md) and [fork sync](skills/sync-fork/SKILL.md) guides for the checks and undo options.

Run `cargo xtask site` to generate the static site in `docs/`. Edit `site/`, the shared assets or the skill files and regenerate before committing.

## Package a Windows release

Use Windows x64, the latest stable Rust, [cargo-packager](https://crates.io/crates/cargo-packager) 0.11.8 and the GitHub CLI. Set the workspace version and the first changelog heading to the same version, regenerate the site and commit. Run `cargo xtask package 0.3.0` to produce the installer, SHA256SUMS and latest.json under `dist/0.3.0`. Test that installer on a clean machine.

Packaging checks the Windows product name and both file and product versions of the app and installer against the workspace release. These fields identify the build. The files remain unsigned. See the [Code signing policy](https://tanzir71.github.io/burl/docs/signing/).

On the same commit, `cargo xtask release 0.3.0` verifies the prepared files, pushes the tag and creates the GitHub release. Without an existing package it builds one first. Verify the public files, copy the published latest.json to `site/windows.json` and regenerate the site to enable Windows downloads.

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
