---
name: set-up-repo
description: Get a freshly cloned project running. Use for get this project running, set this up, or how do I start this repo.
---

# Set up a cloned repo

1. Read what it needs from its files: lockfile, runtime version file, `.env.example`, start script, port.
2. If the installed runtime is the wrong version, ask, then use the wanted one for the steps that follow.
3. Ask, then install with the manager the lockfile belongs to. Install scripts run other people's code.
4. Copy `.env.example` to `.env` if there is none. List the names that are blank. Never read values out loud or send them to a model.
5. Start the dev server in a new tab.

Done when the port answers, or the packages are in if there is no server.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
