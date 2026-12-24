# Burl

A native terminal in Rust. Tabs behave like threads, and a harness turns plain requests into checked steps, with a small local model or none at all. This file is for the agent that builds it. It is the only file you must read in full before you start.

## Where things are

| Path | What it is |
|---|---|
| `ROADMAP.md` | Milestones and their checks. Also the progress record: read it first, update it last |
| `handover/` | One document per part. Read the one your milestone names, not all of them |
| `handover/design/` | Every screen as a picture, from Figma. The picture wins over prose on looks |
| `handover/spike/` | A small program that already runs: shell, grid, marks, input box |
| `assets/` | Tokens, fonts, icons, marks. The app and the site read the same `tokens.json` |
| `skills/`, `rules/`, `prompts/`, `schemas/`, `shell/` | Data the app ships with. Load it, do not copy it into code |
| `fixtures/` | Cases that `burl-core` must pass, one JSON object per line |
| `reference-py/` | The same rules in Python, all passing. Read it when a rule is unclear. Do not ship it |

## Commands

```
cargo run -p burl                 the app
cargo test -p burl-core           rules, phrases, risk, taste, answers. Fast. Run it after every change there
cargo xtask site                  write the site into docs/
cargo xtask release               build, package, checksum, upload
python reference-py/check.py      fixtures against the reference
python reference-py/lint_skills.py    after any change in skills/ or rules/
```

The Python files need 3.11 or later. Use the latest stable Rust. GPUI 0.3 does not build on 1.97. It builds on 1.100.1.

## Rules

1. **A model never decides that a step is safe or that a job is done.** Rules set the risk. A check in the skill decides the end.
2. **A model never writes quotes, joins commands or sees a secret.** The harness fills blanks, runs one process per step and masks text before it leaves.
3. **The keyboard never waits.** Nothing that reads a file, a process or the network runs on the UI thread.
4. **Refused stays refused.** For anything the harness runs, no mode, setting, habit or skill unlocks level X in `rules/risk.toml`.
5. **Nothing leaves the machine unasked.** No telemetry, no crash upload. The only addresses are ones the person set up, plus GitHub for updates and sync.
6. **Data stays data.** New phrases, commands and risk levels go into the TOML files with a fixture line, not into `match` arms.
7. **Draw from tokens.** No hex values in UI code. No italics. One accent button per view. Every button shows its key.

## How to work

- Public repo, straight to `main`. No branches and no pull requests of your own. No GitHub Actions or other CI.
- One milestone at a time, in the order of `ROADMAP.md`. Commit when a piece works. Push at the end of each milestone, when its checks pass.
- After each milestone, tick its boxes and write two or three lines under it: what works, what does not, what the next session needs to know.
- Test what you touched, lightly. The long test runs are a milestone of their own.
- Windows is the first platform. Keep macOS and Linux compiling. Do not polish them yet.
- Prefer the crates named in `handover/02-architecture.md`. Add another only if it saves real work, and check its licence.
- If a document and a fixture disagree, the fixture is right. If something here is impossible or clearly wrong, take the simplest thing that keeps the rules above, and note it in `ROADMAP.md`.
- Never commit keys, tokens or a real `.env`. Test values that look like secrets are stored in parts, as in `fixtures/mask.jsonl`, or GitHub blocks the push.

## Licences

Burl is Apache-2.0. You may use crates and code under MIT, Apache-2.0, BSD, ISC, Zlib, MPL-2.0 (as a dependency) and OFL (fonts). Do not copy from the Warp client, which is AGPL, or from Zed's own application crates, which are GPL. GPUI itself is Apache-2.0 and fine. Warp's name appears only on the comparison table and in "shortcuts you know from Warp".
