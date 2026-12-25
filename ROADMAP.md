# Roadmap and progress

Work from top to bottom. Tick a box when its check passes. After each milestone, add a dated note under it: what works, what does not, what the next session needs to know.

**Now** — [Burl 0.3.0](https://github.com/tanzir71/burl/releases/tag/v0.3.0) is the unsigned Windows x64 release. It includes 39 skills, plain-language test repair, thread groups and output links. Alacritty remains the default after the [Windows engine trial](handover/vt-trial.md). See M9 for pending manual checks, macOS and signing.

## M0. Repo and landing page

Read: `handover/08-site-and-releases.md`, `design/site`, `assets/`.

- [x] Public repo `burl`, everything in this folder pushed to `main`, Pages on from `/docs`
- [x] Workspace with the crates from `02-architecture.md`. `cargo build` passes on Windows with the latest stable Rust
- [x] `cargo xtask site` writes the home page, one page per skill, and `skills.json`
- [x] Home matches `home-1440.png` and `home-390.png`. Sections for things that do not work yet are left out, and the install rows say "Build from source"
- [x] The five replays play when picked

Check: open the live address on a phone and a computer. No sideways scroll, no request to another host, under 1 MB.

**2026-12-24** — [Pages](https://tanzir71.github.io/burl/) serves 31 skill pages and five scripted design previews. The workspace builds on Windows with stable Rust 1.100.1. There is no installer yet.  
Checked the live page in desktop Chromium, mobile WebKit and a Pixel 8 emulator. The home page loaded 128 KB from one host, with no page overflow down to 320 px. No physical phone was available.  
Edit `site/` and run `cargo xtask site` to refresh `docs/`. Start M1 from `handover/spike`.

## M1. A terminal in a window

Read: `02-architecture.md`, `handover/spike`.

- [x] Start from the spike. PowerShell 7 starts, with Windows PowerShell as the fallback
- [x] Full colour, wide characters, emoji, box drawing, underline, strikethrough, cursor shapes
- [x] Selection, copy, paste, scrollback, mouse reporting, links
- [x] Own title bar with snap layouts, saved size and place
- [x] `vim`, `htop` in WSL, `lazygit` and a dev server all behave

Check: use it for an hour of real work. `cat` a 100 MB file while dragging the window.

**2026-12-24** — Accepted on automated Windows checks. Both PowerShell versions, the GPUI render and placement check, Vim, WSL htop, lazygit and a local dev server passed.
ConPTY streamed 100 MiB in 12.6 seconds through 49 resizes. **Manual check pending** — use Burl for an hour of real work and drag the window during a 100 MB `cat`.
Start M2 by checking the shell marks on real ConPTY as described in `handover/09-proof.md`.

## M2. Blocks and the composer

Read: `02-architecture.md` again, `03-interface.md`, screens 02 and 04. **First day: the ConPTY test in `09-proof.md`.**

- [x] `shell/` scripts load, the nonce holds, a block has command, time and exit code
- [x] The composer from the spike sends commands, one line or many. The typeface follows the mode
- [x] The keyboard table in `02-architecture.md` holds, vim and password prompts included
- [x] Failed block, sticky header, fold, copy, run again, filter, bookmark
- [x] History, path completion, ghost text

Check: 200 mixed commands with a resize in the middle. Every block has the right output and exit code.

**2026-12-24** — PowerShell 7 and Windows PowerShell each passed 200/200 exact output and exit checks through ConPTY, resizing during command 101. Clear the echo on both sides before mark C to prevent it reappearing on resize.
Vim and masked input passed. GPUI renders cover blocks and the composer. The test compares against expected text. A side-by-side Windows Terminal check is still pending.
History and bookmarks are in memory. M3 adds persistence and panes. Requests stay in the composer until the harness is available.

## M3. Threads and panes

Read: `reference/threads-and-sync.md` section 1, screens 01, 02, 09 and 10.

- [x] The list with its order, titles, folds, hover card and search
- [x] All shortcuts from `03-interface.md`
- [x] Panes, with one composer
- [x] Restart brings back the list, the layout and the scrollback
- [x] Forty threads, three of them printing, stay smooth

Check: quit and start again with eight threads open.

**2026-12-24** — Two GPUI launches restored eight threads, a three-pane layout, one focused composer and distinct saved output. Reopening starts fresh shells on demand. Programs do not resume.
Forty live ConPTY sessions with three printing passed 424/424 frame reads. Switching, sorting and reading a frame took 1.34 ms at p99, excluding GPU presentation.
The list supports search, pinning, one-hour snooze and archiving. M4 supplies real questions and row answers. Shortcut settings belong to M5.

## M4. The harness, without a model

Read: `04-harness.md`, the skill parts of `05-skills-and-taste.md`, screens 05, 07 and 08.

- [x] `burl-core` passes every file in `fixtures/`
- [x] The run sheet, questions, risk labels, "Put it back"
- [x] The runner with all conditions and built-in actions
- [x] The error router, with the offer inside the failed block
- [x] Skills in this order: free a port, undo the last commit, batch convert, tidy branches, set up a repo, publish to Pages, clean up disk space
- [x] Every line for Windows was run on Windows, and `tested.windows` and `ran` say so

Check: each skill once for real, then once with a no at every question. Nothing is left behind.

**2026-12-24** — All 319 Rust fixture cases passed. Windows checks covered 24 commands, seven workflows, refusals, undo, native renders, real squash-merge detection and cleanup of disposable Docker, npm and Recycle Bin data.
Pages checked the live build and HTTP 200. Local publishing, rollback and refusals preserved an edited gh-pages checkout. Burl stops before pushing if the destination changes or Pages uses a different source such as main /docs.
The user accepted three isolated checks. First-time Pages activation used the GitHub CLI against a loopback server, Docker Desktop startup used a stand-in and the CurrentUser policy command ran with WhatIf.

## M5. First release, 0.1

Read: `03-interface.md`, screens 01, 03, 14 and 15, `08-site-and-releases.md`.

- [x] Slash menu, palette, first run, settings, light mode, the Skills screen
- [x] A request that needs a model says so, with one button
- [x] Installer, checksums, `latest.json`, update notice
- [x] The site shows what works, and the Windows button downloads the file

Check: install it on a computer that never had it. Publish 0.1.

**2026-12-24** — The workspace, Clippy and 11 native render checks passed. The learning switches only save preferences. The homepage now shows threads and skills, with counts from the catalogue.
The first per-user installation on this development PC passed checksum, registration, fresh profile, PowerShell launch, normal exit and uninstall checks. The user accepted this isolated test in place of a separate Windows machine. This PC had run development builds.
Published the unsigned per-user installer, SHA256SUMS and latest.json. All three public downloads matched the tested files. The hero, layers, threads and chains align with the desktop and phone Figma frames. Model, taste and sync sections await those features.

## M6. Local models

Read: `06-models-and-context.md`, screens 04, 12 and 13.

- [x] Finds Ollama, LM Studio and llama.cpp. Offers the download if there is none
- [x] PICK and WRITE, lenient reading, the slot check, one second try
- [x] The checks from `04-harness.md`, layer 7
- [x] `/context`, `/model`, `/explain`, recall, the `--help` table
- [x] Results of the model tests in `09-proof.md`, written down there

Check: ten requests in a row without a connection. The second is clearly faster than the first.

**2026-12-25** — Local discovery, contextual prompts, plan checks, explanations and recall passed workspace, Clippy and 15 native render checks. Local models require a source build.
Two 111-request runs used preinstalled Qwen on loopback. The first two of ten consecutive calls took 5,146 ms and 646 ms on the rerun. No external TCP connections were observed in either completed run. The PC stayed online.
[Measurements and limits](handover/09-proof.md) include a preliminary cold timeout, partial cache reuse and 20/30 plausible literal commands. Forced model selection alone falls below the M9 targets. Keep the deterministic route first.

## M7. OpenRouter and fixing a test

Read: the OpenRouter part of `06-models-and-context.md`, `/fix` in `04-harness.md`, screen 06.

- [x] Sign-in, limit, key in the keychain, disconnect
- [x] The exact text and cost before the first send. Masking with every case in `mask.jsonl`
- [x] `/fix` in a Rust, a JavaScript and a Python project
- [x] `/usage`, "Stay on this machine", "Keep it free"

Check: watch the network. With nothing connected, nothing leaves.

**2026-12-25** — Local Qwen repaired temporary Cargo, Node and Python unittest projects twice. Focused checks, full counts, undo, refusals and failed-patch rollback passed. Repairs are limited to one named function in a tracked file.
Two runs of 16 native launches showed only loopback TCP connections. A local provider tested PKCE, a temporary Windows keychain entry, all 12 masking cases, approval, usage, limits and disconnect.
**Live sign-in and billing pending.** The maintainer accepted the isolated test with a simulated charge for M7. No real account or credits were used. See [the checks and limitations](handover/09-proof.md). Windows 0.1 still predates model support.

## M8. Taste, memory and sync

Read: the rest of `05-skills-and-taste.md`, `07-sync.md`, screens 08, 11 and 16.

- [x] Habits are learned from edits, applied in code, explained at each use
- [x] The Taste screen, conflicts, forgetting for good
- [x] Project memory fills slots
- [x] "Save as skill"
- [x] Sync, `burl sync`, `burl export`

Check: two computers, or two user accounts. Teach each one something while offline, then sync in both orders.

**2026-12-25** — The source build learns checked edits, explains substitutions and supports project memory, reviewed routines, Taste, Sync and both CLI commands. The landing page now includes both M8 sections. Windows 0.1 predates them.
Two isolated Linux accounts learned offline and synchronized in both orders through local Git. Each ended with three shared habits and eight votes on the common choice. Windows workspace tests, Clippy, 20 native render stages and 23 site widths passed.
[Evidence and limits](handover/09-proof.md) cover the local Git transport and supported skill subset. No live private GitHub repo was created. Git style hints are descriptive. M9 still needs real-world testing.

## M9. The long tests, then 0.2

- [x] Automated release conditions in `09-proof.md`, accepted for Windows
- [x] zsh, fish, Git Bash, WSL, PowerShell 5.1
- [x] Automated speed measurements recorded
- [x] Windows and Linux builds, Orca speech, Windows UI Automation and 200% text
- [x] Publish and verify Windows 0.2.0

**2026-12-25** — The maintainer accepted the automated checks and approved [Windows 0.2.0](handover/09-proof.md#windows-020-release). The unsigned installer, checksums and update manifest matched all three public downloads. The harness prepared 310/310 tuned requests and preserved 180/180 value sets.
**Manual checks pending** — [Seven days of real use](handover/09-proof.md#recording-a-week-of-use), the M1 hour and mouse drag during 100 MB of output, physical 120 Hz latency, desktop screen-reader navigation and a manual install, upgrade and cold launch. M7 live OpenRouter billing remains pending.
**macOS and SignPath pending** — Apple Silicon libraries built. The full app still needs a Mac build and launch. The [SignPath form](https://signpath.org/apply) requires CI, which AGENTS.md excludes. No application was sent. See [deferred checks](handover/09-proof.md#deferred-checks-after-windows-020).

## Later

Read [tasks and chains](handover/reference/tasks-and-chains.md), starting with chains 16 and 4.

- [x] Resolve a merge conflict

**2026-12-25** — The [source skill](skills/resolve-merge/SKILL.md) reviews each file, checks and stages approved resolutions, runs the full detected test suite and asks before committing. Windows 0.2.0 predates this addition.
Windows disposable Git tests covered real conflict output, both sides, manual edits, cancellation, abort, stale files and index, failed tests, both commit parents and local undo. Workspace tests, strict Clippy and all 331 reference cases passed.
Limited to regular UTF-8 text in two-parent merges. Rebase and binary conflicts need manual resolution. Undo requires the same clean branch with no remotes or ignored files. A live local Qwen suggestion followed by refusal left the file unchanged.

- [x] Sync a fork

**2026-12-25** — The [source skill](skills/sync-fork/SKILL.md) updates the checked-out branch. It compares before asking to stash so a current branch keeps its edits. A fast-forward or backup and reset must match upstream exactly. An approved merge retains both parents and reports the remaining local commits.
Seven Windows scenarios passed against disposable Git repositories, including an ordinary push, a rejected push, destination changes, stash and reapply, divergence and undo. Parent discovery used a simulated GitHub CLI. Live GitHub fork sync remains untested.
Workspace tests, strict Clippy, 351 reference cases and the 45-page site passed. Windows 0.2.0 predates the new Git skills. The seven remaining chains are listed below in reference order.

- [x] Fix a failing test in a loop (2)

**2026-12-25** — Source builds route “fix the failing test” directly to the [reviewed repair flow](site/docs/models.md#fix-one-failing-test). It stops retrying the same model after two matching failures. Windows 0.2.0 uses the original `/fix` command.
Local Qwen repaired temporary Cargo, Node and Python unittest projects from the plain request. Each passed both tests and undo restored the original. Scripted checks covered approval, rollback, repeated failures and an already passing suite without a model.
All 361 reference cases, the core tests, model and picker checks, strict Clippy and four native previews passed. Repairs remain limited to one tracked function. No live OpenRouter credits were used.

- [x] Ship a release (5)

**2026-12-25** — The [source skill](skills/ship-release/SKILL.md) checks the GitHub default branch, tests and builds, pushes only the approved branch and tag, shows the draft and verifies publication. Eligible npm packages have a separate file preview and irreversible publish confirmation.
Seven Windows cases used disposable Git remotes, real Cargo and npm builds and simulated GitHub and npm publication. They covered failed builds, a moved tag, changed notes and archive, publication and undo. No public release or package was created in these tests.
105 default workspace tests, strict Clippy, 381 reference cases and 46 site pages passed. This supports one locked Cargo project or a single npm package with test and build scripts. Live publishing with this skill is untested.

- [x] Find what broke it with Git bisect (8)

**2026-12-25** — The [source skill](skills/find-regression/SKILL.md) tests committed history in a temporary local clone, leaving uncommitted work in place without stashing. It verifies the original failure and offers a tested revert on a new branch. Dependencies must already be available.
Five disposable Windows histories covered older tags, the planted regression, revert and undo, declining, cancellation, an ambiguous skip and exit 130. Interrupted searches reset and gave no verdict. Windows 0.2.0 predates this skill.
All 107 default workspace checks, strict Clippy, 399 reference cases, the port repeat check and 47 site pages passed. Next is a reviewed deployment with automatic rollback.

- [x] Deploy to a server over SSH with rollback (9)

**2026-12-25** — The [source skill](skills/deploy-server/SKILL.md) builds npm projects for a Linux server with an existing release link. It reviews a local snapshot, asks separately before upload and switch, and checks for three consecutive HTTP 200 responses within a minute. An optional systemd user service restarts on switch and rollback.
Nine Windows scenarios used real npm and loopback HTTP with simulated SSH and SCP. They covered refusal, disk space, changed targets, undo, service failure, cancellation and the full health timeout. A separate GNU mv test swapped and restored real symlinks. Live SSH remains untested.
All 421 reference cases, 24 core tests, 15 runner tests, strict workspace Clippy and 48 site pages passed. Use one deployer at a time. A lost connection can prevent rollback. Windows 0.2.0 predates this skill.

- [x] Rotate an SSH key (10)

**2026-12-25** — The [source skill](skills/rotate-ssh-key/SKILL.md) uses interactive OpenSSH tabs for key generation and agent loading. It verifies a backup, holds an SFTP session for recovery, tests each identity separately and requires a public-key rejection before updating local config.
Windows tests used a local OpenSSH SFTP subsystem with scripted login results for replacement, keeping both keys, failed access, disconnection and concurrent edits. Undo restored the original files. A separate, isolated agent verified two disposable Ed25519 keys. Live rotation and interactive passphrase entry remain untested.
All 438 reference cases, 24 core tests, 19 runner tests, strict Clippy and 49 site pages passed. This supports direct port 22 hosts, an unrestricted old key and simple SSH config. Windows 0.2.0 predates this skill.

- [x] Back up and migrate a PostgreSQL database (11)

**2026-12-25** — The [source skill](skills/migrate-postgres/SKILL.md) saves a timestamped backup, compares schema and row counts on a restored copy, rehearses additive SQL, asks before applying and checks app health. Undo restores separately and swaps database names in one transaction. A stopped check after commit still offers undo.
Seven Windows cases ran on disposable PostgreSQL 16.16 with loopback HTTP. They covered transaction failure, decline, changes to the SQL, backup or rows, stopping after commit, migration and undo. The restored database had two rows and the renamed copy kept all three.
456 reference cases, 24 core tests, 21 runner tests, strict Clippy and 50 site pages passed. Use a trusted single-owner database, paused writes and simple CREATE TABLE, ADD COLUMN or CREATE INDEX statements. Remote TLS and production apps remain untested. Windows 0.2.0 predates this skill.

- [x] Debug a crashing container (14)

**2026-12-25** — The [source skill](skills/debug-container/SKILL.md) diagnoses exited and restarting containers, masks logs and offers a temporary shell. It backs up one file before a manual edit, reviews the diff and rebuilds only the selected Compose service. Undo restores that file and rebuilds.
Five Windows scenarios covered a full stable minute, undo, a restart, a changed engine or file and a declined rebuild. The installed Docker and Compose clients read a loopback test API. Build and lifecycle changes were simulated. Live workloads remain untested.
All 116 default workspace checks, 474 reference cases, strict Clippy and 51 site pages passed. This requires a local engine and a single Compose replica for repair. Windows 0.2.0 predates these chains. Tab groups are next.

- [x] Tab groups

**2026-12-25** — In source builds, Ctrl Shift G groups a thread. New threads inherit the current group. Search finds groups and the palette renames, folds or leaves them. The sidebar follows the existing Running and Done style, with failures and questions above the groups.
Five thread tests, an eight-thread restart across processes, eight app tests, strict Clippy and 51 site pages passed. Native Windows previews checked the sidebar and group picker with Ctrl Shift G and Enter.
Groups stay local and support names up to 48 characters. Older saved sessions open ungrouped. [Controls](site/docs/terminal.md#thread-groups-in-03) describe the source feature. Windows 0.2.0 predates it.

- [x] Snippets of output as links

**2026-12-25** — [Alt K](site/docs/terminal.md#output-links-in-03) previews masked output from a selection or filtered block. Enter copies the reviewed text in a URL fragment. Esc clears the preview. Link creation requires a source build.
The Windows preview, workspace tests, strict Clippy, 474 reference cases and 52 site pages passed. Chromium and WebKit checks covered plain text, invalid links, clipboard actions and requests at 1440, 390 and 320 pixels.
Links hold up to 4 KiB. The [reader](https://tanzir71.github.io/burl/snippet/) needs JavaScript. Anyone with the link can read it, so check for secrets that masking might miss.

- [x] Test `libghostty-vt` as the engine

**2026-12-25** — The [opt-in Windows trial](handover/vt-trial.md) ran the same recorder and ConPTY tests with Alacritty 0.26.0 and Ghostty 1.1.0. Both passed 200/200 commands, masked input and Vim. Seven comparison checks and strict Clippy passed.
Ghostty parsed the sample stream faster. Its per-cell adapter took longer to build frames and freeze history. The two engines displayed different rows after reflow and saved the same text. Keep Alacritty as the default.
The normal terminal crate also compiled for Apple Silicon, Linux x64 and Windows ARM64. Bulk row conversion, full selection and two days of real use remain open before any engine switch. The trial ships no DLL.

## Windows 0.3.0

- [x] Publish the Windows x64 installer and update the landing page

**2026-12-25** — [Windows 0.3.0](https://github.com/tanzir71/burl/releases/tag/v0.3.0) ships eight new guided workflows, reviewed test repair from a plain request, thread groups and masked output links. The installer, checksums and update manifest matched the [tested package](handover/09-proof.md#windows-030-release) through both public download paths.
All 120 default workspace tests passed with three test threads after two Git timeouts. The extracted app passed two fresh-profile launches. The [landing page](https://tanzir71.github.io/burl/) matches the desktop and phone Figma section positions. All five replays fit at 23 widths and local links passed across 52 pages.
The installer is unsigned. A clean-machine install and manual upgrade, the remaining M9 checks, live OpenRouter billing, macOS and SignPath are pending. Individual skill notes above distinguish live and simulated checks.
