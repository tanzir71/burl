# Run a skill

Burl recognizes requests using local phrase rules. Try `free port 3000`, `undo my last commit`, or `get this project running`. Use Ctrl I to treat a line as a request when it starts with a program name. Review the [run sheet](../terminal/) before pressing Enter. An unmatched request stops. Select Browse skills to see what this build can do or try different words. Use `/skill` to pick a skill without guessing its phrase.

## New in 0.3

- Review a [merge conflict](../../skills/resolve-merge/), [sync a fork](../../skills/sync-fork/), [find a regression](../../skills/find-regression/) or [prepare a release](../../skills/ship-release/).
- Type “fix the failing test” for a [reviewed test repair](../models/#fix-one-failing-test).
- [Deploy over SSH](../../skills/deploy-server/), [rotate an SSH key](../../skills/rotate-ssh-key/), [rehearse a PostgreSQL migration](../../skills/migrate-postgres/) or [debug a container](../../skills/debug-container/).

Read the test notes for each skill before using it on a live system. Several checks used simulated services. Work in a disposable project first and keep independent backups.

## What runs

Each chain has a human-readable `SKILL.md` and a `steps.toml` file. Everyday commands share `everyday.toml`. You can browse [the catalogue](../../skills/) or inspect [the source files](https://github.com/tanzir71/burl/tree/main/skills).

The shell switch in the catalogue shows templates. Burl fills their blanks and checks the resulting commands. A step can become riskier after the values are filled in. Some steps use built-in actions, such as reading project files or checking a server response.

The count excludes hidden helpers and fallback steps. Expand the run sheet for details. The final check comes from the skill. A command can exit successfully and still fail that check.

## Undo and backups

Some skills save a commit, stash or file to support undo. Packages can remain installed after undoing a project setup. Only approve an install if you trust the project and its scripts. Declining a later step can leave earlier work in place, such as the first converted file.

On Windows, files marked for backup are copied under `%LOCALAPPDATA%\Burl\backups` for the life of the run sheet. If a backup would exceed 500 MB, Burl warns you and requires Ctrl Enter.

## Test coverage

The catalogue records where the commands ran. The Windows checks use PowerShell 7 and disposable projects. The Linux checks used the reference scripts. The test notes identify simulated services and pending live checks. No installation or background service is required to browse the catalogue.

## Save a personal skill

Run the same sequence of three to eight commands successfully five times in a project. Open `/taste`, then press K. Review the proposed files, including the blanks for changing arguments and each step’s risk. Press S to save to `~/.burl/skills`.

A project’s `.burl/skills` takes precedence over your global copy with the same name. Open the personal list with K in Taste, select a saved routine and press Enter to review. Each command asks before it runs. Imported routines support visible, direct commands with a successful exit check. Built-in actions and hidden steps are reserved for the shipped catalogue. A Markdown-only skill is readable as instructions.
