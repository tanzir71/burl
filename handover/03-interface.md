# The interface

Pictures: `design/app`, numbered as below. Parts: `design/components.png`. Values: `assets/tokens.json`. Figma: https://www.figma.com/design/0Gb8eiUqaRO4VISmPVtIEW

Sample data in the pictures is made up. Step counts, sizes and times come from real data in the app.

## Looks

- Flat surfaces, hairlines, no shadows except under menus and hover cards. No gradients. No italics.
- One filled accent button per view. Amber fill only for an answer on a thread row. Red is an outline and never a fill.
- **The typeface tells you the mode.** Lilex is a command or its output. SUSE is a request, a label or anything Burl says. The composer changes face while you type.
- Text on `bg/hover` uses `text/muted` where it would be `text/faint`, which is a little under 4.5 to 1 there.
- Ligatures are off in the grid and in the composer.
- Every button shows its key, in Lilex, in `text/faint`.
- Light and dark follow the system, with a setting. Nothing else is themed in version 1. Program colours map to the tokens: red to `risk/hard`, green to `accent/glass`, yellow to `risk/changes`, blue to `risk/leaves`. The 256-colour table and true colour pass through.

## Frame, 1280 by 800

```
┌ 248 ─────────┬ top bar 44: project / title ········ split  ···  –  □  × ┐
│ mark     hide│                                                          │
│ search      +│  blocks, padded 24 at the sides and 11 above and below    │
│ needs you    │                                                          │
│ stopped      │                                                          │
│ open threads │                                                          │
│              │                                                          │
│ Running 2  › │                                                          │
│ Done 43    › │  composer: margin 16, radius 10                          │
│ Taste Skills │  folder, branch                              ring, model │
└ Models Sync ─┴──────────────────────────────────────────────────────────┘
```

Below 760 px wide, the list hides and opens over the content. The smallest window is 480 by 320.

## Thread rows

232 wide, 8 from each edge, padding 7, 10, 8, 10, radius 6. Two lines, 13/20 and 12/16.

| State | First line, right | Second line |
|---|---|---|
| Open | Time since used | project, branch |
| This one | Same, title in 600, `bg/hover` | Same |
| Needs you | Amber dot, "asks you" | The question, then its two buttons |
| Stopped | Red square, "stopped" | Why, in a few words |
| Running, in the fold | Accent ring | Port, or how far it is |

Order, titles, putting away, snoozing and hover cards: `reference/threads-and-sync.md`, section 1. Rows move only when you are not pointing at the list, and slide for 120 ms. With reduced motion they jump.

## Blocks

Command in Lilex 600, its time at the right in 12. Output in `text/muted`, 13/21. A failed block has `bg/danger`, a 3 px bar in `risk/hard` on its left edge and "Stopped with exit code 1 after 0.9 s". The header sticks while its output scrolls. Hover shows copy, run again, filter and bookmark. A long output folds after 200 lines with "Show 1,400 more".

Above a request there is no block header. There is the ring, the request in SUSE 600, and at the right what settled it: "Undo the last commit, no model used" or "Written by qwen3.5:4b in 1.4 s".

## Composer

Radius 10, `bg/raised`. Grows from one to eight lines. Below the text: folder, branch and changes at the left, ring and model at the right. The hint at the right changes:

| When | Hint |
|---|---|
| Empty | Slash for commands `/` |
| Reads as a request | Reads as a request. Ctrl I runs it as typed `Enter` |
| A real command that reads like prose | Runs as a command. Ctrl I asks instead `Enter` |
| Shift Enter used | 3 lines `Enter` |

Up and down walk through history when the caret is on the first or last line. Tab completes paths and commands. Ghost text from history, right arrow takes it.

## Shortcuts, Windows and Linux

| Keys | Do |
|---|---|
| Ctrl Shift T, Ctrl Shift W, Ctrl Alt T | New thread, put away, bring back |
| Ctrl 1 to 8, Ctrl PgUp, Ctrl PgDn | Go to a thread |
| Ctrl Shift D, Ctrl Shift E, Ctrl Alt arrows | Split right, split down, move between panes |
| Ctrl Shift P | Command palette |
| Ctrl I | Command or request |
| Ctrl ↑, Ctrl ↓ | Step through blocks |
| Ctrl . | Take over from the harness, or hand back |
| Ctrl B | Hide the list |
| Ctrl F | Find in this thread |

On macOS, Cmd replaces Ctrl, and Cmd without Shift where the system has it so (Cmd T, Cmd W, Cmd D). All of them can be changed in `settings.toml`.

## Slash commands

A menu above the composer, two columns, filtered as you type. `/usr/bin` and other real paths still run.

| Command | Does |
|---|---|
| `/fix` | Work on the last error: known error first, then a model |
| `/skill` | Pick a skill. Typing its name after the slash works too |
| `/undo` | Put back what the last run changed |
| `/explain` | Say what a command does, without running it |
| `/taste`, `/learn`, `/forget`, `/memory` | See, teach, remove, project facts |
| `/sync` | Taste and skills, through your GitHub |
| `/split`, `/resume`, `/context`, `/compact` | Panes, past threads, what a model would get, shorten old output |
| `/model`, `/local`, `/usage` | Switch model, stay on this machine, tokens and spend |
| `/trust` | What runs without asking in this folder |
| `/redact` | Hide a value from every model |

## The screens

1. **First run.** A working prompt is already there. The card lists what was found and four switches, only the first of them on. Esc closes it for good.
2. **Blocks and a known error.** The offer sits inside the failed block. Tab takes it.
3. **Slash menu.**
4. **A request, and a written command.** The command is shown with what it will do and three facts that were checked. "Try one file first" appears when it touches several files.
5. **Run sheet.** All steps before anything runs. Risk label per step, "asks first" where it stops. Below: how it will know it is finished.
6. **A failing test, through OpenRouter.** The local model failed twice. The row says what leaves, how much, and what was removed. The change is shown as a diff.
7. **Hard to undo.** The main button is a red outline and needs Ctrl Enter. Plain Enter does nothing.
8. **Finished, and something learned.** One line with the check that passed, "Show steps" and "Put it back". What it learned appears once, with three answers.
9. **Panes.** Each has a header with its state. One composer, for the pane that has focus.
10. **New thread and the hover card.** The card opens after 350 ms and never takes focus.
11. **Taste.** Bars: one is a hint, three is in use, four is settled. The side panel shows the evidence and the file.
12. **Context and memory.**
13. **Models.**
14. **Skills.** It offers to save a run of commands you repeat.
15. **Light.**
16. **Sync.**

Empty, loading and failed states follow the same voice: "No habits yet. Change a command it offers and it takes note." "Looking for Ollama on port 11434." "LM Studio stopped answering. The shell and skills still work."

## Access

Everything works from the keyboard. Focus is a 2 px `accent/glass` outline. Colour never carries meaning alone: every risk and state has a word or an icon. Give rows, blocks and buttons their roles and names through GPUI's accessibility API. Ctrl plus and minus scale all text from 80% to 200%.
