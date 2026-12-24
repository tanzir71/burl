# Settings

Press Ctrl comma or choose Settings at the bottom of the thread list. Press 1 to cycle between the system, dark and light appearances. Press 2 on Windows to switch daily update checks on or off. They start off. [How updates work](../signing/).

The four learning switches record preferences for future versions. They do not import shell history, Git history or other agents’ sessions. On first run, Esc dismisses setup with all learning and updates off. After that, Esc discards changes and Enter saves them.

## Shortcuts

Burl reads `~/.burl/settings.toml` at startup. Put overrides in a keys table. The left side is the original shortcut and the right side is its replacement.

```toml
[keys]
ctrl-shift-t = "ctrl-n"
ctrl-shift-p = "ctrl-k"
```

Restart Burl after editing. Use Ctrl or the platform modifier. Enter, Esc, Tab and Space are reserved. Shortcut labels show the defaults. See [terminal controls](../terminal/) and [slash commands](../commands/).
