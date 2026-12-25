---
name: sync-fork
description: Bring the current branch of your fork up to date with the original repository. Use for update my fork or sync my fork.
---

# Sync a fork

Start at the root of a repository on the branch to update.

1. Check for local changes and unfinished operations. If upstream is missing, ask before looking up the fork's parent on GitHub, then ask before adding it.
2. Show the fetch destination. Fetch only the matching branch. Count local and incoming commits. Leave a branch with no incoming commits as it is.
3. If histories diverge, ask whether to save the current tip on a new branch or merge the histories. Never discard local commits silently.
4. If the branch needs updating and the worktree is dirty, ask before stashing tracked and untracked work. The stash stays available even after applying it.
5. Fast-forward a branch that is only behind. For diverged branches follow the approved choice. Check the new commit and the counts against the fetched upstream tip. A fast-forward or a backup and reset must leave zero commits on either side. A merge must retain both parents with nothing left to bring in.
6. Ask before an ordinary push to origin. Never force a push. Offer to reapply any saved edits. A conflict or rejected push stops the run with work preserved.

Undo is local and available before pushing on a clean, unchanged branch. It leaves upstream, any backup branch and any stash in place. Use the merge review skill for conflicts.

Burl runs `steps.toml` in this folder. This skill ships in source builds after Windows 0.2.0.
