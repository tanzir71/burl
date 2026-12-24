---
name: clean-disk
description: Free up disk space by clearing caches, old packages and large files. Use for out of space, disk is full, or no space left on device.
---

# Clean up disk space

1. Read free space.
2. Measure what can go, in two groups. Things that rebuild themselves: packages in projects untouched for 90 days, the Docker build cache, the npm cache. Your own files: large downloads, the trash, Docker volumes.
3. Tick the first group. Never tick anything in the second.
4. Ask, showing the total and every path. Volumes and the trash each get their own question, because they cannot be brought back.
5. Clear, then compare free space with the estimate.

Files go to the trash and not straight to deletion.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
