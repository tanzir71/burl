---
name: debug-container
description: Diagnose a crashing Docker container, review a single local fix and check that the Compose service stays up.
---

# Debug a crashing container

Open the trusted Compose project for a local Docker Engine. Use one replica of the service. The run sheet can diagnose a standalone container, but rebuilding and the one-minute check need Compose.

1. Select an exited or restarting container. Review the exit code, memory flag, restart count, error and the last 100 timestamped log lines. Known secrets are masked.
2. Optionally open a shell in a new, temporary container from the same local image. It has no network access or project mounts. Exit when finished.
3. Choose a project text file before editing it. Burl saves a backup. Make the fix in your editor, save the file and return to the sheet for a diff.
4. Approve a rebuild of the selected Compose service. Burl verifies its identity and checks that it stays running for a minute with the same start time and restart count.
5. Undo restores the edited file if it is unchanged, then rebuilds the service. It can bring back the original crash. No volumes are removed.

Only inspect trusted images. Review the proposed change carefully. Logs and file diffs can include private data even after automatic masking.
