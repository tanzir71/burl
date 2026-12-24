# Privacy

The replays run in your browser. They do not execute shell commands or send anything to a model. The site loads its assets from the same host and sets no cookies. There are no analytics or usage reports.

GitHub Pages serves the files and receives normal web requests. Following a link to another site takes you to that site. Copy buttons write to your clipboard only when you use them.

## The application

Burl stores thread names, folders, commands, output and bookmarks in a local database. On Windows it lives in `%LOCALAPPDATA%\Burl`. Terminal output can include secrets. Putting a thread away keeps its history. Preferences are stored in `~/.burl/settings.toml`. The learning switches only record your choices in this version.

Burl sends no usage reports and uploads no crashes. Commands you run can use the network. Review destinations and the steps marked “Leaves this machine” before approving a skill.

Daily update checks are off initially. If you turn them on, Burl requests release metadata from GitHub and caches it locally. GitHub receives your IP address and ordinary request headers. Only choosing an update downloads its installer. No command history or project text is included. [Read about verification](../docs/signing/).

## Local models in the source build

The [source build](../docs/models/) checks local loopback ports for model servers. A selected server can receive masked requests, recent commands and output, earlier requests in the pane and project context. Use `/context` to inspect the text. Masking only catches recognized patterns. The local server controls its own logging and network access.

Burl keeps successful command plans and program help in its local history database. Choosing Download asks Ollama to fetch model files. The 0.1 installer has no model client.
