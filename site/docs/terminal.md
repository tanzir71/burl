# Terminal controls

On Windows, Burl starts PowerShell 7 and falls back to Windows PowerShell if it cannot start PowerShell 7. Exit the shell to close the window.

## Write a command

Enter runs a command. Shift Enter adds a line. Pasting into the composer leaves the text there for review, including line breaks. The folder, Git branch and active shell appear below your text.

Commands use a monospaced font. When a line reads as a request, the typeface changes and a hint appears. Request handling is still in development. Ctrl I switches modes. Only switch a request to a command if you want the shell to run the exact text.

Up and Down recall commands from this session when the caret is on the first or last line. Right accepts a history suggestion at the end of the line. Tab completes a program or path. Press Tab again to cycle through matches.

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

## Paste

Press Ctrl V. Outside the composer, some programs treat pasted line breaks as Enter. In that case Burl asks before sending a multiline paste. Press Ctrl Enter to send it or Esc to cancel.

## Scroll and follow links

Use the wheel or Shift Page Up and Shift Page Down for scrollback. Typing returns to the live prompt. Ctrl-click an HTTP or HTTPS link to open it in your default browser.
