# Privacy

The replays run in your browser. They do not execute shell commands or send anything to a model. The site loads its assets from the same host and sets no cookies. There are no analytics or usage reports.

GitHub Pages serves the files and receives normal web requests. Following a link to another site takes you to that site. Copy buttons write to your clipboard only when you use them.

## The application

Burl stores thread names, folders, commands, output and bookmarks in a local database. On Windows it lives in `%LOCALAPPDATA%\Burl`. Terminal output can include secrets. Putting a thread away keeps its history. Preferences are stored in `~/.burl/settings.toml`.

Burl sends no usage reports and uploads no crashes. Commands you run can use the network. Review destinations and the steps marked “Leaves this machine” before approving a skill.

Daily update checks are off initially. If you turn them on, Burl requests release metadata from GitHub and caches it locally. GitHub receives your IP address and ordinary request headers. Only choosing an update downloads its installer. No command history or project text is included. [Read about verification](../docs/signing/).

## Output links

In source builds, Alt K prepares an output link locally. Review the text before copying it. Burl masks recognized secrets, but it can miss sensitive details. The link includes the preview as readable data after the #. This part stays out of the request for the page. The reader displays it as plain text in your browser.

The link is unencrypted and cannot be revoked. Anyone who sees it can read and forward the output. Clipboard tools, chat services and browser history may keep copies.

## Learning and sync

When learning is enabled, Burl keeps recent masked offers, commands and exits in the local database. Project habits and facts live inside the project under `.burl/taste` and `.burl/memory.md`. Check these files before committing a project. Global habits and personal skills live under `~/.burl`.

Optional sources provide local suggestions when you open Taste. The preview counts entries in supported shell histories, up to 200 Git commits and 100 local branches, or up to 32 small Codex and Claude session files. Only recognized command fields in agent sessions contribute suggestions. These sources never count as successful runs.

[Sync](../docs/settings/) requires a private GitHub repo you choose. The file list includes global preferences and vote counts, markers for forgotten preferences, computer names and personal skill files. History, project files, settings, models and credentials stay local. Recognized secrets and home paths are masked before the preview. Check your files for sensitive details the rules might miss. Git keeps the previous revisions even after you forget a preference.

## Local models

Burl checks local loopback ports for model servers. A selected server can receive masked requests, recent commands and output, earlier requests in the pane and project context. Use `/context` to inspect the text. Masking only catches recognized patterns. The local server controls its own logging and network access.

Burl keeps successful command plans and program help in its local history database. Choosing Download asks Ollama to fetch model files.

## OpenRouter

Burl contacts OpenRouter only after you choose a connection or a remote request. The browser handles sign-in. The OS keychain holds the key. Checking the balance and catalogue does not send project text. Stay on this machine disables the OpenRouter connection.

Before each remote request, Burl displays the masked messages and a cost estimate. A test repair can include a goal, step, command, exit code, up to 40 error lines and the selected function. A remote explanation sends a command. Requests also include a thread identifier, model and routing settings. Burl requests providers that reject data collection and enables response caching only for explanations. Check the text for secrets the masker might miss.

Local usage records include time, model, token counts and reported cost. Disconnect removes the local key. It does not revoke the key at OpenRouter or delete usage history.
