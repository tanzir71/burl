# Terminal controls

On Windows, Burl starts PowerShell 7 and falls back to Windows PowerShell if it cannot start PowerShell 7. Exit a shell to close its pane. Exiting the last shell in the last open thread closes the window.

## Choose an interactive shell

On Windows, start Burl with `BURL_SHELL` set to `powershell.exe`, `git-bash` or `wsl.exe`. For WSL also set `BURL_WSL_DISTRO` to the exact name reported by `wsl.exe --list --quiet`. Choose a distribution with Bash and the usual drive mounts under `/mnt`. Git Bash uses a standard Git for Windows installation. Clear the variables to go back to the default.

On Linux, Burl recognizes Bash, zsh and fish through `SHELL`. Each session loads the hooks from a private temporary folder. Your shell startup files stay in place.

This choice applies to typed commands. Guided steps still run in separate processes using PowerShell 7 on Windows or Bash on Linux. For a WSL project, open a shared drive folder that the Windows tools can access.

## Threads and panes

Ctrl Shift T opens a thread in the current folder. The first command other than `cd` or `ls` names it. Double-click the title to rename it. Search the list by title, folder, branch or last command. Hover over a row for details, pinning and a one-hour snooze.

- Ctrl 1 through Ctrl 8 select a thread. Ctrl Page Up and Ctrl Page Down cycle through open threads.
- Ctrl Shift D splits to the right. Ctrl Shift E splits down. Ctrl Alt and an arrow key move between panes. The composer follows the selected pane and keeps each draft separate.
- Ctrl Shift W puts a thread away. Burl asks before stopping a running program. Ctrl Alt T brings back the last thread you put away. Open Done to find older threads.
- Ctrl B toggles the list. Ctrl F finds commands and output in the current thread. Full-screen programs receive these two shortcuts directly.
- Ctrl Shift P opens the command palette. Ctrl plus and Ctrl minus change text size.

Burl saves thread titles, folders, layout, completed command blocks and bookmarks locally in `%LOCALAPPDATA%\Burl\burl.db` on Windows. Commands and output can contain sensitive text. Putting a thread away keeps its history. Reopening a thread starts a fresh shell without rerunning its commands.

### Thread groups in source builds

Press **Ctrl Shift G** to group the current thread. Type a name and press Enter to create a group, or use the arrow keys to choose an existing one. New threads opened with Ctrl Shift T inherit the current group.

Click a group heading to fold or expand its open threads. Use Ctrl Shift P to rename, fold or leave the current group. Search by group name to find a thread again. Opening a thread expands its group.

Group names and folds stay on this computer across restarts. Questions and failures stay visible above the groups. Running and Done keep their usual places. Windows 0.2.0 predates this feature.

## Write a command

Enter runs a command. Shift Enter adds a line. Pasting into the composer leaves the text there for review, including line breaks. The folder, Git branch and active shell appear below your text.

Commands use a monospaced font. When a line reads as a request, the typeface changes and a hint appears. Recognized requests open a [run sheet](../skills/). Ctrl I switches modes. Only switch a request to a command if you want the shell to run the exact text.

Up and Down recall commands from this pane when the caret is on the first or last line. Right accepts a history suggestion at the end of the line. Tab completes a program or path. Press Tab again to cycle through matches.

## Review a request

Try `what have I changed` in a Git repository. The preview shows the steps, risk labels and completion check. Enter starts the run. Press S to approve each step separately. Press E to add individual stops with the arrow keys and Space. Required stops stay on.

- Enter accepts a question and Esc declines it. Hard-to-undo steps require Ctrl Enter in the thread after you review the targets.
- In a branch list, use the arrow keys and Space to choose items. Enter submits the selection for review.
- In disk cleanup, use the arrow keys and X to choose items. Space shows full paths. Ctrl Enter opens the target list for review. Press Ctrl Enter again to confirm. Volumes and the Recycle Bin require separate confirmations before any cleanup starts.
- Ctrl C stops a running step. Typing pauses the run before the next step. Ctrl . hands control back.
- Alt V shows details. Alt U or `/undo` offers to put a supported change back while its result is open.
- Alt A opens an offered fix in the selected failed block. `/fix` opens the latest block’s offer.

## Work with blocks

Each command has a header with its elapsed time. A failed command also shows the exit code. Use Ctrl Up or Ctrl Down to choose a block. Hover over a block for its controls. Keyboard shortcuts act on the selected block or the newest block if none is selected.

- Alt C copies output. If the block has no output, it copies the command.
- Alt R runs the command again in the current folder.
- Alt F filters output by text. Enter keeps the filter and restores your draft. Open the filter and press Esc to clear it.
- Alt B toggles a bookmark. Ctrl Shift Up and Ctrl Shift Down visit bookmarks.
- Alt L folds or unfolds a block. Long output initially shows 200 lines. Alt M shows the rest or collapses it again.

## Inside a program

Programs take the keyboard while running. Ctrl . switches between the running program and your draft. Full-screen programs such as Vim use the whole pane. When shell integration is unavailable, Burl works as a plain terminal.

## Select and copy

Drag across text to select it. Double-click to select a word or triple-click to select a line. Hold Shift while dragging if the program uses the mouse.

Press Ctrl C to copy a selection. With no selection, Ctrl C interrupts the running program. Ctrl Shift C only copies.

### Output links in source builds

Select part of a completed block and press **Alt K**. With no selection, Alt K uses the chosen block’s output. A filter limits the excerpt to matching rows. Commands and folder metadata stay out of the link.

Check the masked preview for anything private. Press Enter to copy the link or Esc to cancel. A link holds up to 4 KiB of text. Select fewer lines if your chat app cuts off long links. Anyone with the link can read it. [How the link works](../../privacy/).

Opening a link needs only a browser with JavaScript. Alt C copies the plain text from the page. Creating links requires a source build newer than Windows 0.2.0.

## Paste

Press Ctrl V. Outside the composer, some programs treat pasted line breaks as Enter. In that case Burl asks before sending a multiline paste. Press Ctrl Enter to send it or Esc to cancel.

## Scroll and follow links

Use the wheel or Shift Page Up and Shift Page Down for scrollback. Typing returns to the live prompt. Ctrl-click an HTTP or HTTPS link to open it in your default browser.
