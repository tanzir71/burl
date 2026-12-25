# Changelog

## 0.3.0

- Group threads with Ctrl Shift G. New threads inherit the current group. Search, fold or rename a group without hiding questions and failures.
- Select terminal output and press Alt K to review a masked preview. Enter copies a link that contains the text. Anyone with the link can read it, so check for sensitive details first.
- Ask Burl to resolve a merge conflict, sync a fork, find a regression with Git bisect or prepare a GitHub release. Publishing an npm package requires separate confirmation.
- Type “fix the failing test” for a reviewed repair. Repeated identical failures stop the retry loop and restore the file.
- Review an SSH deployment with a health check and rollback, rotate an SSH key, rehearse a PostgreSQL migration on a restored backup or diagnose a crashing Docker Compose service. Review the requirements and recovery steps in each skill before using it on live systems.
- Windows x64. Guided steps require PowerShell 7. The per-user installer is unsigned. Verify its SHA-256 against SHA256SUMS before running it.

## 0.2.0

- Connect a local model with `/model`, inspect its input with `/context` and ask about output with `/explain`. The shell and built-in skills work without a model. Model weights are a separate download.
- Review a one-function test repair with `/fix` in a Rust, JavaScript or Python project. Burl checks the focused test and the full suite.
- OpenRouter is optional. Review the masked request and estimated cost before sending it. Use `/usage` to see spending or `/local` to disconnect. Live billing verification is pending.
- Teach a preference with `/learn`, review it with `/taste` and keep project facts in `/memory`. Save a reviewed routine, export it offline or sync through a private GitHub repository.
- Choose Git Bash, WSL Bash or Windows PowerShell 5.1 for the terminal. Guided requests on Windows still require PowerShell 7.
- Improved startup, command routing, confirmation prompts, screen-reader labels and 200% text.
- Windows x64 only. The per-user installer is unsigned. Verify its SHA-256 against SHA256SUMS before opening it.

## 0.1.0

- Open Skills with `/skill` or Ctrl Shift K. Pick a skill to see the steps and checks. Requests that need a model stop without running a command.
- Choose the system, light or dark appearance. First run and Settings let you opt into daily update checks.
- The Windows x64 installer runs for the current user. It is unsigned. Check the SHA-256 before running it.

- Added local run sheets for seven workflows and 24 everyday commands. Review the steps, see which ones ask first, and undo supported changes. Failed commands can offer a matching fix inside the block.
- Added searchable threads, split panes, a command palette and local history. Reopening Burl restores the layout and completed commands without restarting programs.
- Added command blocks with timing, exit status, filtering, bookmarks and rerun. The composer supports multiline commands, history suggestions and path completion.
- Added a single-window terminal with scrollback, mouse reporting and per-monitor window placement. It starts PowerShell 7 and falls back to Windows PowerShell.
- Added the Rust workspace, design replays and a searchable catalogue built from the skill files.
