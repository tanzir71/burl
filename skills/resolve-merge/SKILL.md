---
name: resolve-merge
description: Review both sides of a text conflict, run the project tests and finish a local merge. Use when Git reports a conflict during a merge.
---

# Resolve a merge conflict

Open the repository root during a two-parent Git merge. Check the branch, both parents and index. Stop on a rebase or an unsupported conflict.

1. List conflicted paths and ask whether to resolve them or abort the merge. Esc leaves the merge alone. Aborting needs a separate confirmation.
2. Show each file's conflicting blocks. Choose `mine` for this branch, `theirs` for the incoming branch or `both` for that order. To combine them by hand, save the file in your editor and answer `edited`. A suggestion from a local model is optional.
3. Confirm all choices before Burl writes. Check for conflict markers and whitespace errors, then stage only the reviewed paths. Check the staged changes and confirm the unmerged list is empty.
4. Ask before running the project's full tests. Require a positive pass count, zero failures and a successful exit.
5. Show all staged paths. Ask before committing, then check both parents and the resulting tree. A decline or failed test leaves the resolutions available for inspection.

Before committing, use the cancel-merge skill to abort. After committing, Burl can undo a clean local merge with no configured remotes if the branch and commit are unchanged.

Burl runs `steps.toml` in this folder. This skill ships in source builds after Windows 0.2.0.
