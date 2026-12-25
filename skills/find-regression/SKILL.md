---
name: find-regression
description: Use Git bisect to find the first commit where a test started failing. Use for this used to work.
---

# Find what broke it

Open a Git project with a supported test suite. Only run tests on trusted history. The temporary clone protects the checkout from branch changes. Test code still runs with your account's permissions.

1. Note the current branch and commit. Ask before cloning committed history into a local temporary folder. Leave all edits and untracked files in the original checkout.
2. Confirm the tests fail at the current commit. Try older reachable tags until a suite passes. Stop without a result if none passes.
3. Run Git bisect with the same test command. Git can skip an exit of 125. Require a single remaining commit and reset the search even when stopped.
4. Run the tests on that commit and verify the original failure. Show the commit and its file summary.
5. Offer a revert in the copy. Only import a tested commit after approval. Give it a new branch without switching the original branch. Undo removes only that branch if it is unchanged.

Burl runs `steps.toml` in this folder. Dependencies must already be available in the local environment. A historical build that needs different setup may stop the search.
