# Slash commands

Type `/` in the composer. Keep typing to narrow the list. Use Up and Down to choose a row, Tab to complete the name, Enter to open and Esc to close. Paths like `/usr/bin` still go to the shell.

- `/skill` opens the catalogue. You can also press Ctrl Shift K. Try `/skill port` or `/free-port`. Review the commands, risk labels and completion checks. Page Up and Page Down scroll the details. Alt C copies the skill as TOML.
- `/fix` accepts the offer on the last failed block if there is one.
- `/undo` offers to reverse a supported change while its result is open.
- `/split` adds a pane to the right.
- `/resume` searches saved threads.
- `/trust` shows the default review policy.

Choosing Run opens the [run sheet](../skills/). Some skills ask for missing details first. The final commands depend on the values you provide.

The Windows 0.1 installer runs without a model. The [current source build](../models/) adds `/model`, `/context`, `/compact` and `/explain` for local models. In the source build, `/fix` can also propose and check a one-function repair. Use `/usage` for OpenRouter totals or `/local` to disable OpenRouter. The menu marks unavailable commands.

The [source build](../settings/) also has `/taste` for preferences, `/learn` to teach a choice, `/forget` to select a habit for removal, `/memory` for project facts and `/sync` for private GitHub sync or offline export.
