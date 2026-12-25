---
name: deploy-server
description: Build a Node app, upload a release to a Linux server and roll back if the health check fails.
---

# Deploy to a server over SSH

Use this in a trusted npm project with a build script. The server needs a known host key, batch SSH access, GNU tools, a releases directory and a current symlink to a directory immediately inside releases.

1. Review the build. Name its output folder, your SSH alias or user@host, the absolute app directory and your health URL. Enter a systemd user service to restart or `none` for static files.
2. Review read access. Check where current points and how much space is free. No passwords or private keys go in these answers.
3. Review the staged files. Confirm the upload into a new directory. Declining the next step leaves the uploaded release inactive.
4. Review the link change and its rollback together. Burl checks the old destination again, swaps a symlink, restarts the service if requested and requires three consecutive HTTP 200 responses within a minute. Redirects do not count.
5. If the check fails or you stop it, Burl tries to restore the old link and restart the service. Undo also checks the live target first. A disconnected server can prevent recovery. Check the link manually if Burl cannot verify it.

Use one deployer at a time. File checks exclude links and common secret files. Review the build output for other private content before uploading. No old releases are deleted.
