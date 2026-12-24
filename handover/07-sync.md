# Sync

Everything about it is in `reference/threads-and-sync.md`, section 3. Board: `design/harness/h11`. Screen 16. This page is the order to build it in.

1. **Folder.** `~/.burl/sync` is a normal git clone of `burl-sync`, a private repo in the person's own account. Use the `git` that is installed, with its own sign-in. Never ask for a GitHub password or token.
2. **Set up.** `burl sync owner/repo`, or the Sync screen. If the repo does not exist, offer `gh repo create burl-sync --private`. Refuse a public repo: `gh api repos/{owner}/{repo} --jq .private`. If `gh` is missing, ask the person to confirm that it is private.
3. **Collect.** Habits with `scope=global` and the skills in `~/.burl/skills`. Nothing from a project folder.
4. **Mask, then scan the result again.** A hit in the second scan stops the sync and shows the line.
5. **Show the changes** before the first push, on `/sync`, and whenever a file is new. After that, sync runs at start and once an hour, quietly, if nothing is new.
6. **Pull with rebase, merge by the rules, commit, push.** Never force. If a push is refused, pull again, three times at most.
7. **Apply from the next thread on.**

**Merging taste is code, not git.** Read both sides into habits by `id`. Each computer has its own count (`pc=4/0 macbook=3/0`) and writes only that one, so a union of counts is the answer and there is never a conflict. Add up all computers, then score. The same habit learned apart has two ids: join them when their `swap` is equal, and keep the older id.

**Two opposite habits**, each with two events or more, become one question with three answers: this, that, each computer its own.

**Skills are files**, so a change on both sides is a git conflict. Show both versions side by side. A skill that arrived or changed through sync asks before its first run here: it can run commands.

**Names of computers** come from the system, can be changed, and are the only thing about a computer that leaves it.

**Export.** `burl export <skill>` copies one folder. "Export a copy" writes taste and skills to a folder or a zip, for people without GitHub.
