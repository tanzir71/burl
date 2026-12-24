---
name: batch-convert
description: Convert every image or video of one kind in a folder, such as MOV to MP4 or PNG to WebP. Originals stay where they are.
---

# Batch convert media

1. List the matching files and their size. Stop if there are none.
2. Convert one, and show its size before and after.
3. Ask, then convert the rest into a folder called `converted`. Carry on if one fails, and name it at the end.

Done when every original has a file in `converted` that is not empty. Check the files and not the exit code.

Always pass `-nostdin` to ffmpeg. In a loop it otherwise swallows the file list and skips files. H.264 needs even sizes, so round them down.

Burl runs `steps.toml` in this folder. Other agents can follow the steps above.
