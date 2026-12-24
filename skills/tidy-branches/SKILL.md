---
name: tidy-branches
description: Delete local git branches that are already merged, including squash merges. Use for clean up old branches or tidy my branches.
---

# Tidy merged branches

1. `git fetch --prune`, then list merged branches. Leave out the main branch and the one you are on.
2. Squash-merged branches do not show as merged. Look for branches whose remote is gone, and confirm each has a merged pull request with `gh`. Leave out any that cannot be confirmed.
3. Show both lists and let the person choose. The second starts unticked.
4. Note the commit each branch points at, then delete: `-d` for merged ones, `-D` for the confirmed squash merges.

Never delete a branch on the remote as part of this.

To bring one back, `git branch <name> <noted commit>`.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
