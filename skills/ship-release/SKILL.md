---
name: ship-release
description: Test a project, prepare a version tag and review a GitHub release before publishing. Use to release a new version.
---

# Ship a release

Start on the clean default branch of an existing GitHub project with a stable version tag. Local HEAD must match the remote.

1. Verify GitHub access, compare commits and show the changes since the last version tag. Ask for patch, minor or major.
2. Run the full tests and build with approval. A failed command or changed working tree stops the release.
3. For a Cargo project, tag the tested commit without editing manifests. For a single npm package, check the old version, let npm commit the new version and check the resulting tag and changes.
4. Offer to push only the reviewed branch and annotated tag together, without force. Verify the remote tag before asking to create a GitHub draft.
5. Show the generated notes. Publish only on explicit confirmation and verify the result. Declining publication leaves a draft.
6. For an eligible npm package, build a temporary archive offline with scripts disabled. Show its files, ask separately, then confirm the archive hash before publishing that exact file. Never reuse a published version number.

Before pushing, undo removes the local tag and asks separately about reversing an npm version commit. After a push, deletion requires another review and is unavailable for immutable releases or after npm publication. It does not rewind remote branch history.

This flow supports one Cargo project with a lockfile or one npm package with test and build scripts. The npm publish option targets the public registry and skips private packages and packages with publishConfig. Review releases with attached assets on GitHub.

Burl runs `steps.toml` in this folder. Use Burl's own packaging instructions in the repository README to ship a Burl installer.
