---
name: rotate-ssh-key
description: Replace the SSH login key for a server you administer, with a verified backup and a recovery session.
---

# Rotate an SSH key

Use a known `user@hostname` on port 22, a running OpenSSH agent with your old key already loaded and a server with OpenSSH SFTP access. Direct checks use the system's known hosts and explicitly select one public identity. This flow supports an ordinary, unrestricted old entry in `~/.ssh/authorized_keys` and a simple client configuration.

1. Enter the host and two key filenames, without the .pub suffix. The new name must be unused. Burl never reads a private key.
2. Open the new terminal tab. Type your passphrase at the OpenSSH prompt only. Return to the run sheet after ssh-keygen finishes, start ssh-add and finish that prompt too.
3. Approve connection and backup. Burl checks the agent, tests the existing login and keeps an SFTP session open. It saves and checks a copy of authorized_keys before adding the new public key. Both identities must work independently.
4. Review removal. Declining keeps both entries. Approving removes only the old entry. A fresh login must work with the new key and an attempt with the old key must return a public-key rejection. Burl then updates the local SSH config.
5. Keep the sheet open for undo. It checks for later edits before restoring the original list and configuration. The local keys stay on disk. If the recovery connection is lost, use an existing login or your server console and the named remote backup.

Avoid concurrent edits during rotation. The backup contains public keys. Keep it until you have confirmed your normal login.
