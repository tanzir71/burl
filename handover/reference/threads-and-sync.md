# Threads and sync

The rules for the thread list and for syncing taste and skills. These are design decisions. None of it has been built. Pictures: `design/app` 02, 10 and 16, `design/harness` h10 and h11.

## 1. Threads

A thread is a tab: one or more panes, their scrollback, a folder, and the requests made in it. The list sits on the left, 248 px wide, and can be hidden.

| Place in the list | A thread is here when | It leaves when |
|---|---|---|
| Needs you, at the top | A step waits for a yes | You answer, on the row or inside |
| Stopped | Something failed and you have not looked | You open it |
| Open and idle | You opened it, newest first | You put it away, or 7 idle days pass |
| Running, folded | A server, test run or long chain works by itself | It ends, fails or asks |
| Done, folded | You put it away | Only if you delete it |

Rules

- **Title:** taken from the first request, or the first command that is not `cd` or `ls`. Double-click renames it, and a name you typed is never replaced.
- **Second line:** project and branch. For a thread that needs you, the question itself.
- **Answers on the row:** only for steps marked "changes files" or "leaves this machine". A "hard to undo" step must be opened, because its real targets have to be seen first.
- **Hover card:** full folder, branch and diff size, panes, last command. Opening it does not move focus.
- **Put away** keeps scrollback and layout, and stops idle shells after a warning if anything is still running. **Snooze** hides a thread until a time, or until it needs you.
- **New thread** opens in the current folder and is ready to type in at once. Folder chips are optional.
- **Restart:** list, layout and scrollback come back. Running programs do not.

Shortcuts follow Warp's Windows defaults, so habits carry over.

| Action | Keys |
|---|---|
| New thread | Ctrl Shift T |
| Put away | Ctrl Shift W |
| Bring back the last one | Ctrl Alt T |
| Go to thread 1 to 8 | Ctrl 1 to 8 |
| Next, previous | Ctrl PgDn, Ctrl PgUp |
| Split right, split down | Ctrl Shift D, Ctrl Shift E |
| Move between panes | Ctrl Alt arrows |
| Command palette | Ctrl Shift P |
| Command or request | Ctrl I |

Typeface shows the mode: a command is set in Lilex, a request in SUSE. The input switches face as soon as the line reads as a request, before Enter.

## 2. Skills

A skill is a folder. Other agents can read the first file, and Burl runs the second.

```
skills/ship-ingle/
  SKILL.md      name, when to use it, what it does, in words
  steps.toml    the steps Burl runs, see `05-skills-and-taste.md`
```

`SKILL.md` starts with `name` and `description` front matter. If `steps.toml` is missing, Burl treats the skill as instructions for a model and asks before every step.

## 3. Sync through GitHub

One private repo in the user's own account. Burl has no server and no account.

```
burl-sync/
  taste/packages.md
  taste/git.md
  skills/ship-ingle/SKILL.md
  skills/ship-ingle/steps.toml
  computers.md
```

| Goes | Stays |
|---|---|
| Habits marked "everywhere", with counts per computer | Project habits, which live in `.burl/` in that project's repo |
| Skills the user made or saved | Built-in skills |
| Models and settings, only if switched on | Keys, `.env` values, OpenRouter sign-in |
| Computer names | Commands that were run, and the evidence behind each habit |

Taste line with counts per computer:

```md
- Use pnpm, not npm, where a pnpm lockfile exists.
  <!-- id=pkg-01 scope=global status=active score=0.89 pc=4/0 macbook=3/0 last=2026-12-24 -->
```

Score is (for + 1) / (for + against + 2), using the sum over all computers: (7 + 1) / (7 + 0 + 2) = 0.89.

Steps

1. **Collect** global habits and user skills into a local clone at `~/.burl/sync`.
2. **Mask** anything that looks like a secret, a home path or an email address, then scan the result again. If the second scan finds something, stop and show it.
3. **Show** the exact changes. Always before the first push, on `/sync`, and whenever a new file would be added.
4. **Pull, merge, push** with the git sign-in already on the machine. Never force-push.
5. **Apply** new taste from the next thread, so the prompt cache survives in open ones.

Merging

- Each computer only writes its own count, so the same evidence is never added twice.
- Two opposite habits with at least 2 events each become one question: this one, that one, or each computer its own.
- A deleted habit leaves a line in `taste/forgotten.md`, so another computer does not teach it back.
- A skill changed in two places is an ordinary git conflict, shown side by side.
- A skill that arrives or changes through sync asks once before its first run on that computer, because it can run commands.
- If the repo is public, sync stops and says so.

Commands

| Command | Does |
|---|---|
| `/sync` | Shows changes, then syncs |
| `burl sync owner/repo` | Sets up a computer |
| `burl export <skill>` | Copies one skill folder, ready for a public repo or a pull request |
| Export a copy | Saves taste and skills as a folder, with no GitHub |

## 4. To test first

- Titles from a 4B model against titles from a plain rule. Ship the rule if it is close.
- Secret masking on real history before any push is allowed by default.
- Two computers editing the same habit offline, then syncing in both orders.
- The list with 40 open threads, and key-to-screen time while three of them print output.
