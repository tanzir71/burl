# What Burl is

A terminal for Windows, macOS and Linux that works as a normal terminal from the first second. On top of that, you can say what you want in plain words, and it runs tested steps for it.

A burl is the knot in a tree where the grain grows in rings. The rings are the idea: every request stops at the smallest ring that can settle it.

| Ring | Settles | Cost |
|---|---|---|
| Your shell | A command is a command | Nothing |
| Skills | Tested steps, matched by phrase or by error text | Nothing, under 100 ms |
| Local model | Picks a skill and fills its blanks, or writes one command | About 2 s |
| OpenRouter | One failed step, if you allow it | About $0.002 |

The small ring glyph next to each request shows which one did the work.

## Who it is for

One person who lives in a terminal, runs several projects at once, and has an ordinary laptop. They want to keep their shell and their shortcuts. They do not want an account, a relay server or a chat window.

## What makes it different

1. **Small models are enough.** A 4B model gets about 84% of single commands right, so five in a row work about half the time. Burl asks it for one small thing and lets code do the rest.
2. **Threads, not tabs.** They name themselves, rise when they need you and fold away when they do not.
3. **It learns habits in files you can read.** Change `npm` to `pnpm` a few times and it starts with `pnpm`. Every use says why.
4. **Taste and skills travel** through a private GitHub repo of your own.

## Not in version 1

A code editor, a file tree, SSH session management, cloud agents, team features, themes beyond light and dark, plugins, voice, and any server of our own.

## Words used everywhere

| Word | Means | Never say |
|---|---|---|
| thread | One tab with its panes, folder and history | session, workspace |
| block | One command and its output | cell |
| request | A line in plain words | prompt, query |
| skill | A tested set of steps | recipe, workflow, macro |
| habit, taste | Something it learned. Taste is all of them | preference profile |
| step | One command or built-in action | task, action item |
| put away | Close a thread and keep it | archive |
| changes files, hard to undo, leaves this machine | The three risk labels | dangerous, unsafe |

## Voice

Short, plain, calm. Say what happened and what the person can do. "Stopped with exit code 1 after 0.9 s", not "Oops". Buttons say what they do: "Free it and start again", "Put it back". No exclamation marks. No "AI" in the interface. Say "written by qwen3.5:4b" when a model wrote something, and "no model used" when none did.
