---
name: publish-pages
description: Publish a built static site to GitHub Pages from a gh-pages branch. Use for put this on GitHub Pages or publish this site.
---

# Publish to GitHub Pages

1. Build the site and check there is an `index.html`.
2. A project site lives under `/<repo>/`, so links that start with `/` break. Check them before publishing.
3. Check the destination and Pages settings. Stop if the site publishes from a different source. Commit the build in a temporary worktree outside the project. Start from the previous remote commit when available. Leave local branches alone.
4. Ask before pushing that commit to the remote `gh-pages` branch, because it goes public.
5. Remove the worktree, also when something failed or the person said no.
6. Turn on Pages if it is off, wait for the build, then open the live address.

Done when the live address answers with this version.

To go back, push the earlier commit to `gh-pages` with `--force-with-lease`.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
