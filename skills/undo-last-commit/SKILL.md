---
name: undo-last-commit
description: Undo the last git commit without losing the work. Use for undo my last commit, uncommit, or a commit made too early or on the wrong branch.
---

# Undo the last commit

1. Note the current commit, so it can come back.
2. Check whether it was pushed: `git rev-list --count '@{upstream}..HEAD'`. Zero means pushed. Exit code 128 means there is no upstream, so it was not.
3. Not pushed: `git reset --soft HEAD~1`. The work stays staged.
4. Pushed: ask, then `git revert --no-edit HEAD`, adding `-m 1` for a merge. Ask again before pushing.

Never force-push here. If it is the first commit in the repo, stop and say so.

To put it back, `git reset --soft` to the noted commit.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
