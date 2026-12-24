---
name: free-port
description: Free a port that a dev server or other program is holding, then start the server again. Use when a port is taken, or output says EADDRINUSE or address already in use.
---

# Free a port and restart

1. Find what listens on the port. Only listeners count: without the LISTEN filter, `lsof` also returns clients such as the browser.
2. Show its name, folder and command, so the person can see what they are about to stop.
3. Ask, then stop it with a normal signal.
4. Check every half second for up to five seconds. If the port is still held, ask again before forcing it.
5. Start the server again in a new tab, if the start command is known.

Done when the port answers over HTTP, or is free if there was nothing to start.

To put it back, run the old command in its old folder. Note both before stopping it.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
