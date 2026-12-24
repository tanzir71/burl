# Text of the home page

In the order of `home-1440.png`. The phone page uses shorter versions, given after the slash where they differ.

**Bar:** Burl, Skills, Docs, Changelog, Source, Download

**Top.** Type a command, or say what you want
A native terminal with threads, slash commands and a harness built for small models on your own machine.
Download for Windows. macOS and Linux. Free, open source, no account. / See how to install
Chips: get this project running, port 3000 is taken, undo my last commit, I'm out of space, fix the failing test. Pick one to replay it.

**Facts.** Runs on: Windows, macOS, Linux. Shells: PowerShell, bash, zsh, fish. Local models: Ollama, LM Studio, llama.cpp. Bigger models: Any on OpenRouter. Licence: Apache 2.0.

**It tries the smallest thing first.** Each request stops at the first ring that can settle it. Most of the work happens before any model is asked.

| Layer | Example | What it does | Target |
|---|---|---|---|
| OpenRouter | fix the failing test | One failed step, if you allow it | about $0.002 |
| Local model | half-size every png here | Fills in blanks, or writes one command | about 2 s |
| Skills | port 3000 is taken | Tested steps, matched by phrase or error | under 100 ms |
| Your shell | git status | A command is a command | as typed |

**Tabs that behave like threads.** They name themselves, move up when they need you and fold away when they do not. The shortcuts are the ones you know from Warp.
- It names itself. After the first thing you run or ask.
- Answer from the row. What waits for you goes to the top, with the question on it.
- Hover for the rest. Folder, branch, panes and the last command.
- Running folds up. Servers and long tests carry on without taking space.
- Nothing is lost. Put a thread away and it stays searchable. It opens where it was.

**Chains that know when to stop.** Each skill shows its steps, asks at the risky ones and ends with a check. You can change any step before it runs.

**It learns how you work, and shows you why.** Change npm to pnpm a few times and it starts with pnpm. A habit lists the commands that taught it, and never skips a question.

**The same taste on every computer.** Taste and skills go to a private GitHub repo you own. No account with us and no server in between. You see each change before it leaves.
Under the file list: Plain files. Other agents can read the skills too.

**Your machine first.** Finds Ollama, LM Studio and llama.cpp by itself and talks to them directly. OpenRouter is for the odd step that needs more.
Card: Everything OpenRouter would get for one failed step. 2.1k tokens, about $0.002.
- Suits ordinary laptops. The default model is a 4 GB download.
- Works with no connection. Shell, skills and local models carry on.
- A spend limit from day one. $10 to start. Each step shows its cost.

**Where it differs from Warp.** Checked against Warp's documentation on 24 December 2026. Burl is independent and not connected to Warp.

| | Burl | Warp |
|---|---|---|
| Local models | Direct, on localhost | Need a public address, such as a tunnel |
| Without a connection | Shell, skills and local model | Terminal only, no agent |
| Learned habits | In files you can read and edit | Written rules. Learned memory is an Enterprise preview |
| Usage reports | None | On unless you turn them off |
| Licence | Apache 2.0, all of it | AGPL v3, for the app but not the server |

**Get Burl.** Installers and checksums come from GitHub Releases. They are not signed yet, so Windows will ask once.
Windows 10 and 11: `winget install burl`. macOS 14 or later: `brew install --cask burl`. Linux x86_64 and arm64: `burl_amd64.deb`. / Send this page to your computer. Copy link.

**Foot.** Privacy: Sends nothing unless you connect a model provider or a sync repo. No usage reports. About the installers: Not signed yet, so Windows will ask once. Each release lists a checksum for every file, and the source is public. Links: Skills, Docs, Changelog, Source, Report a problem, Licence. A tanziro.com project.
