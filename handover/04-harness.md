# The harness

Boards: `design/harness/h01` to `h04`. A request goes down this list until something settles it.

| # | Layer | Does | Model | Where the rule is |
|---|---|---|---|---|
| 1 | Classify | Command or request | No | `burl_ref.classify` |
| 2 | Catch errors | Known error text goes to a skill or a command | No | `skills/errors.toml` |
| 3 | Recall | The same words, in the same project, with the same tool versions, that ended well | No | `recall` table |
| 4 | Match | A phrase in a skill covers the whole line | No | `phrases` in the skill files |
| 5 | Fill | Pick from a shortlist of five and fill blanks | Small | `prompts/rules.md`, PICK |
| 6 | Write | Nothing fits: one command | Small | `prompts/rules.md`, WRITE |
| 7 | Check | It parses, the program exists, the flags exist, the paths resolve | No | Below |
| 8 | Gate | Risk, preview, question | No | `rules/risk.toml` |
| 9 | Run | One process per step | No | `02-architecture.md` |
| 10 | Verify | The skill's own check | No | `done` in the skill file |
| 11 | Escalate | One failed step to a larger model | Large | `06-models-and-context.md` |
| 12 | Record | Outcome into history, recall, taste | No | `05-skills-and-taste.md` |

## 1. Command or request

Decide on every key press, in under a millisecond, so the typeface can follow. Nothing ever switches silently: Enter always does what the hint says.

1. A slash and a known command name: slash command. Any other path stays a command.
2. First word is a program, alias, function or builtin: command. If the line also reads like prose (three words or more, with small words such as `the` or `my`, and no flags or operators), it is still a command, and the hint offers Ctrl I.
3. A path, a script file or `$`: command.
4. The line matches a skill's phrase: request.
5. Flags, pipes or a single unknown word: command, so that a typo gets the shell's own answer.
6. Two words, the first one slip away from a program (`gti status`): command.
7. Anything else: request.

Ask the shell for its programs, aliases and functions once at the start of a thread, then after each command that may have changed them (an install, a `source`, a profile edit). Never look through `PATH` on a key press.

If a command from rule 2 with a hint fails, the block offers "Ask instead".

## 3. Recall

Key: the request in lower case, the project, the shell and the versions of the programs in the command. Use it only if the last run passed its check and nobody undid it. It still goes through layers 7 to 10. Never recall something that reports live state as if it were an answer: recall the command, not its output.

## 4. Phrases

`(a|b)` is one of these, `[x]` may be left out, `{slot}` takes a value. The phrase must cover the whole line, after polite words are removed at both ends. The most fixed words win. A tie goes to the model with both on the shortlist. A blank that needs a literal value refuses "the thing I wrote yesterday", so that goes to the model as well.

## 5 and 6. What the model says

Two calls at most. The first gets the shortlist and answers `{"skill":"free-port","slots":{"port":3000}}` or `{"skill":"none"}`. Only on `none` does the second one ask for a command, in a fenced block. Nobody has to escape shell inside JSON.

**When one command is not enough**, ask WRITE again before anything is shown, with the commands so far on the line "Planned so far". The model writes the next one or says DONE. Three commands at most. They appear together in one card, as in screen 04, and run as separate steps, each with its own risk level. If the third is not the last, treat it as layer 11 says.

Read both answers leniently (`burl_ref.read_answer`, `fixtures/answers.jsonl`). If reading fails, ask once more with one line added: "Answer with the JSON object only." Then stop and show the request with "Could not work this out. Try other words, or `/skill`."

Check every slot the model filled: the value must appear in the request, in the state that was sent, or be a listed choice. If not, drop it and ask the person. A model that makes up a port is the likeliest way to stop the wrong process.

## 7. Checks before anything is shown

| Check | How |
|---|---|
| It parses | tree-sitter for the shell. An error node means no |
| The program exists | The thread's list. If not, offer the nearest name or an install |
| The flags exist | `--help` once for each program and version, kept in the `help` table. If help cannot be read, skip this check and say nothing |
| Paths resolve | Inputs exist, outputs do not. A glob is expanded, and the count goes in the preview |
| Nothing is hidden | No `2>/dev/null` or `SilentlyContinue` on a step at H |
| Nothing new from output | A host, address or path that appears only in program output needs its own question |

A failed check goes back to the model once, as one line: "`--resize-all` is not a flag of magick 7." After that the person sees the command with the problem named, and can edit it.

## 8. Risk

`rules/risk.toml` is the whole rule. Its header says how to apply it. `fixtures/risk.jsonl` has 119 cases.

| Level | Label | Normal | Trusted folder | Full auto |
|---|---|---|---|---|
| R | Reads only | Runs | Runs | Runs |
| C | Changes files | Asks | Runs, way back saved | Runs, way back saved |
| H | Hard to undo | Asks, real targets shown | Asks | Asks |
| +N | Leaves this machine | Asks once per host. Every time for push, publish, deploy | Same | Allowed hosts only |
| +P | Needs admin | Always asks | Always asks | Always asks |
| X | Never runs | Refused | Refused | Refused |

- The level of a step is the highest of: the rules, the skill file, the model's own opinion.
- A chain that is approved as a whole runs its C steps. It still stops at every `ask`, every H and every push.
- A question shows real targets: "Stop node (18244), started from ~/code/brew", never "Stop process {pid}".
- A command that you type yourself runs, as in any terminal. The one exception is X with a recursive delete, which asks: "This would delete your home folder. Type `delete` to go on." That can be turned off.
- `{temp}` is a folder the harness made, so changing it is C.
- Full auto is a switch per folder, off by default, with its state always visible in the composer.

## 9. Before, during, after

**Before** a C or H step, save the way back. Copy files that will change to `backups/<run>/` in the app data folder, not into git, because git ignores ignored files. If the copy would exceed 500 MB, say that there is no way back and treat the step as H. Deletes go to the trash.

**During**, the run sheet shows the state of each step. Any key press in the program's pane pauses the harness ("You took over. Ctrl . to hand back"). Ctrl C stops the step and everything it started, then runs the steps marked `always`.

**After**, run the first `done` entry whose `if` holds. Passed: one line with a tick and the check's own words. Failed: "Steps ran, but localhost:5173 does not answer", and never "Done".

"Put it back" runs the first `undo` entry whose `if` holds, or restores the backup. It is itself a step with a risk level.

## 11. When to go up a ring

- A check failed twice, or the same command or the same error came up twice.
- A job needs more than three commands and no skill covers it.
- The person asks.

Then offer a larger model for that one step. Ask first, unless this host is allowed. See `06-models-and-context.md` for what is sent.

## `/fix` for a failing test

The only flow in version 1 where a model writes code. It is Rust code in `burl-harness`, not a skill file.

1. Save a restore point: `git stash create`, then `git update-ref refs/burl/<id> <sha>`. If the tree is clean, note HEAD.
2. Run the test command from `memory.md`, or find it in the project file. Exit 0 means there is nothing to fix.
3. Take the first failing test, its file and line, and the error with paths and numbers removed.
4. Ask for a diff with `prompts/fix.md`: the test, the function around the line, the error. Two tries on the local model, then offer the larger one.
5. Show the diff. On yes, apply it and run that one test. On the same error, restore and try again.
6. When it passes, run everything. Finished only if all pass, there are no fewer tests than before, and no test file changed without a separate yes.
7. Three tries at most. Then stop and show what was tried.

Every "Put it back" restores the files from the saved ref.
