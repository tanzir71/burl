# Settings

Press Ctrl comma or choose Settings at the bottom of the thread list. Press 1 to cycle between the system, dark and light appearances. Press 2 on Windows to switch daily update checks on or off. They start off. [How updates work](../signing/).

On first run, Esc dismisses setup with all learning and updates off. After that, Esc discards changes and Enter saves them. Windows 0.1 only stores your selections. The features below need a [source build](../install/).

## Taste and memory

Press Ctrl Shift L or type `/taste`. After four successful choices and a score of at least 0.80, Burl can start with the command you prefer. A failed command adds no vote. Each vote loses half its weight in 180 days. The list shows recent examples from this project and your weekly edit rate.

- Use Up and Down to select a habit. G applies it everywhere. Tab rewords the explanation. F forgets the choice permanently.
- Type `/learn`, then enter a pair such as `npm install > pnpm install`. Your explicit request, project instructions and lockfiles take priority. Risk checks and approval prompts still apply.
- If two computers disagree, choose a direction with 1 or 2, or press 3 to let each follow its own history.
- Press P to pause learning from Burl commands. Shell history, Git history and agent sessions start off. In Settings press 4, 5 or 6 once to count and again to enable that source. Open Taste to review the patterns. Historical commands alone never activate a habit.
- Type `/memory` to see project facts. Tab edits, Shift Enter adds a line and Enter saves. For example, `Dev server is pnpm dev on port 3000` can fill in missing project details. Burl can append supported facts after three successful runs.
- Press K in Taste to review [personal skills](../skills/).

## Private sync

Run `burl sync owner/burl-sync` in a terminal or open `/sync` and enter your private GitHub repository. Sign in through Git and GitHub CLI. When GitHub CLI is missing you must confirm privacy yourself. Automatic sync needs GitHub CLI.

Review each file with the arrow keys. For a conflicting skill choose the version on this computer with 1 or the remote version with 2. After approval Burl checks at startup and hourly. A new file requires review. Open a new thread for synced preferences. D disconnects and leaves the local clone in place.

To work without GitHub, press X in Sync and enter a new folder. Run `burl export my-skill` to copy a single personal skill into the current folder. Use `--to` to choose a new destination. [What leaves your computer](../../privacy/).

## Shortcuts

Burl reads `~/.burl/settings.toml` at startup. Put overrides in a keys table. The left side is the original shortcut and the right side is its replacement.

```toml
[keys]
ctrl-shift-t = "ctrl-n"
ctrl-shift-p = "ctrl-k"
```

Restart Burl after editing. Use Ctrl or the platform modifier. Enter, Esc, Tab and Space are reserved. Shortcut labels show the defaults. See [terminal controls](../terminal/) and [slash commands](../commands/).
