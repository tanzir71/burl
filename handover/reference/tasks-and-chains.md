# Common terminal tasks and multi-step chains (as of December 2026)

> Research notes, kept as they were. "Recipe" here means skill. The seven chains and 24 commands in `skills/` were rewritten from these notes and tested again, also in PowerShell 7.5 on Linux, so use those. The other nine chains here are the plan for later.

**How to read this file**
- "Measured" = a number from a study, survey or public API, with a URL. "Judgement" = mine, and it sits under Inferences.
- Verification tags on commands:
  - **[T]** I ran it on Linux on 2026-12-24 (git 2.43, bash, ffmpeg 6.1, PostgreSQL 16.16, Python 3.13, npm 10.9, lsof, jq).
  - **[D]** I checked the flags against the installed tool's own help (gh 2.89.0, Docker 29.10.2, Compose 5.8.1) but did not run it. No Docker daemon was available.
  - **[K]** Written from knowledge. Not run and not checked against a page.
- **No PowerShell was available in the workspace. No `pwsh:` line below has been executed.** Three points were checked on Microsoft Learn (chain operators, byte-stream piping, `Get-NetTCPConnection` parameters). Every other `pwsh:` line that uses a cmdlet is [K]. Run them all on Windows before shipping. macOS and zsh were not tested either.
- Web budget: all 20 calls used (6 searches, 12 page fetches, 2 Stack Exchange API requests).

## 1. What do people actually do in terminals, and which errors do they hit?

### Takeaway
Git dominates every source, followed by moving around, listing and searching files. The most-read help questions are about undoing git work, deleting branches, finding text and freeing a port. These sources measure aliases, help-seeking and self-report; none is a clean count of commands typed.

### Cited Findings

**Shell customisation (academic, 2.2M aliases)**
- Schröder and Cito analysed 2,204,199 alias definitions from GitHub, collected December 2019 to January 2020. Commands by share of alias definitions: git 12.93%, ls 10.27%, cd 6.58%, grep 3.54%, vim 1.84% — [arXiv 2012.10206](https://ar5iv.labs.arxiv.org/html/2012.10206)
- Top git subcommands by the same measure: status 5.85%, checkout 3.20%, push 3.18%, diff 3.16%, pull 2.86%, branch 2.78%, add 2.71%, commit 2.00% — [arXiv 2012.10206](https://ar5iv.labs.arxiv.org/html/2012.10206)
- 9.26% of aliases hold more than one command. Within those, a pipe appears in 39.66%, `;` in 29.61%, `&&` in 26.88% — [arXiv 2012.10206](https://ar5iv.labs.arxiv.org/html/2012.10206)
- Location bookmarks (14.59%) and changed defaults (14.48%) are the two largest customisation habits. sudo prefixes 4.25%. Misspelling fixes are 0.42% — [arXiv 2012.10206](https://ar5iv.labs.arxiv.org/html/2012.10206)

**Real shell sessions (site reliability engineers, one company)**
- The SHREC paper used 29,859 shell sessions from 607 users over one month, averaging 8.30 commands and about 3 minutes each — [arXiv 2408.05592](https://arxiv.org/html/2408.05592v1)
- One mined sequence: check a config file, stop a service, start it, read its log. It appeared in 8 sessions by 2 users — [arXiv 2408.05592](https://arxiv.org/html/2408.05592v1)
- Recurring waste: typos, wrong options, long paths and redundant `cd` chains. One kill-by-name pipeline was retyped about 12 times over 3 minutes — [arXiv 2408.05592](https://arxiv.org/html/2408.05592v1)
- The authors estimate that recommended sequences would cut command lines by 57% — [arXiv 2408.05592](https://arxiv.org/html/2408.05592v1)

**NL2Bash (the standard text-to-command dataset)**
- 9,305 text-command pairs after filtering, covering 102 utilities and 206 flags — [arXiv 1802.08979](https://arxiv.org/pdf/1802.08979)
- `find` appears 6,268 times and `xargs` 1,047; the 52 rarest utilities total 984. The authors say `find` is over-represented because of how they collected data — [arXiv 1802.08979](https://arxiv.org/pdf/1802.08979)
- It leaves out redirection, variable assignment, loops, functions and embedded awk/sed/python — [arXiv 1802.08979](https://arxiv.org/pdf/1802.08979)
- Best 2018 model: 36% top-1 on the full command, 49% on command structure — [arXiv 1802.08979](https://arxiv.org/pdf/1802.08979)

**Developer surveys**
- Stack Overflow 2026, used in the past year: Bash/Shell 51.3%, PowerShell 24.6% (n = 14,099); Docker 59.1%, npm 54.6%, pip 42.1%, Homebrew 27.3%, Kubernetes 26.0%, Chocolatey 9.7% (n = 10,889); PostgreSQL 57.9%, SQLite 42.1% (n = 12,061) — [Stack Overflow 2026 technology data](https://survey.stackoverflow.co/2026/technology/data)
- Warp's 2023 CLI survey (1,520 developers, mostly Warp's own community, 81% on macOS): 70.41% struggle to remember commands and syntax, 37.56% with environment variables and configuration, 34.37% with accuracy and typos — [Warp State of the CLI 2023](https://www.warp.dev/state-of-the-cli-2023)
- Top uses in that survey: compiling and running code, version control, navigating files, managing packages, remote servers. No percentages are given — [Warp State of the CLI 2023](https://www.warp.dev/state-of-the-cli-2023)

**Most-viewed Stack Overflow questions (pulled live 2026-12-24)**

Method: top 60 by score for the tag `git`, and top 100 by score across 13 tags (bash, shell, powershell, command-line, npm, docker, ssh, terminal, linux, windows, macos, pip, curl). Views are lifetime totals. Sources: [git query](https://api.stackexchange.com/2.3/questions?order=desc&sort=votes&tagged=git&site=stackoverflow&pagesize=60), [multi-tag query](https://api.stackexchange.com/2.3/search?order=desc&sort=votes&tagged=bash;shell;powershell;command-line;npm;docker;ssh;terminal;linux;windows;macos;pip;curl&site=stackoverflow&pagesize=100).

| Views | Question |
|---|---|
| 16.8M | [Undo the most recent local commits](https://stackoverflow.com/questions/927358) |
| 13.6M | [Delete a git branch locally and remotely](https://stackoverflow.com/questions/2003505) |
| 13.0M | [Revert a repo to a previous commit](https://stackoverflow.com/questions/4114095) |
| 12.3M | [Find all files containing a text](https://stackoverflow.com/questions/16956810) |
| 9.7M | [Check out a remote branch](https://stackoverflow.com/questions/1783405) |
| 9.7M | [Force git pull to overwrite local files](https://stackoverflow.com/questions/1125968) |
| 6.5M | [Undo git add](https://stackoverflow.com/questions/348170) |
| 6.4M | [Which process listens on a port, Windows](https://stackoverflow.com/questions/48198) |
| 5.6M | [Change permissions for a folder tree](https://stackoverflow.com/questions/3740152) |
| 5.4M | [Import an SQL file, MySQL](https://stackoverflow.com/questions/17666249) |
| 5.4M | [PowerShell: running scripts is disabled](https://stackoverflow.com/questions/4037939) |
| 5.2M | [Find and kill what is on port 3000, Mac](https://stackoverflow.com/questions/3855127) |
| 5.2M | [Find files by wildcard](https://stackoverflow.com/questions/5905054) |
| 5.2M | [src refspec master does not match any](https://stackoverflow.com/questions/4181861) |
| 4.9M | [POST JSON with cURL](https://stackoverflow.com/questions/7172784) |
| 4.7M | [Discard unstaged changes](https://stackoverflow.com/questions/52704) |
| 4.0M | [Copy a folder from remote with scp](https://stackoverflow.com/questions/11304895) |
| 3.9M | [Get a shell in a container](https://stackoverflow.com/questions/30172605) |
| 3.9M | [pip install from requirements.txt](https://stackoverflow.com/questions/7225900) |
| 3.8M | [Resolve merge conflicts](https://stackoverflow.com/questions/161813) |
| 3.1M | [ssh "permissions are too open"](https://stackoverflow.com/questions/9270734) |

### Inferences
- My own grouping of the 60 git questions (236.6M views in total): 16 are about undoing, resetting or discarding (91.2M, about 39%) and 11 are about branches (61.0M, about 26%). Recovery deserves more design effort than committing.
- Four "what is on this port" questions total 16.9M views, about the same as the single most-viewed git question. This supports making "free a port" the flagship chain.
- NL2Bash is a poor guide to what people do. Its scope and its `find` skew come from collection, so use it to test parsing, not to choose recipes.
- Forgetting syntax was the top complaint and full-command generation scored low. Both support "pick a recipe, fill the slots" over free generation. The accuracy figure is from 2018 models, so treat it as background only.

### Gaps
- No public aggregate from Atuin turned up in one search. A user thread of self-posted stats exists but I did not open it ([forum.atuin.sh](https://forum.atuin.sh/t/share-your-stats/12)).
- I did not search for tldr-pages view counts.
- The Stack Overflow 2026 technology page has no operating-system or terminal data, so I found no current Windows/macOS/Linux split.
- The alias study is from 2019-2020. The SHREC data covers one company's operations staff.
- Views measure confusion, not frequency. Old questions have had longer to collect them, and ranking by score first can miss widely read, low-score questions.

## 2. What do people ask AI terminal tools for?

### Takeaway
Fixing and writing code are about half of agent sessions. Operating software (deploying, configuring, monitoring) is the part that grew, from 14% to 21% in seven months. I found no published request breakdown for Warp, Copilot CLI or Gemini CLI.

### Cited Findings
- Anthropic studied about 400,000 interactive Claude Code sessions from about 235,000 people, October 2025 to April 2026: fixing 26%, building 25%, operating software 17%, planning or exploring 14%, analysis or prose 13%, testing and orchestrating 5% — [Anthropic](https://anthropic.com/research/claude-code-expertise)
- Over those months fixing fell from 33% to 19% of sessions while operating rose from 14% to 21% — [Anthropic](https://anthropic.com/research/claude-code-expertise)
- A typical session has about 4 user turns, and each prompt triggers about 10 actions. Users made about 70% of planning decisions and about 20% of execution decisions — [Anthropic](https://anthropic.com/research/claude-code-expertise)
- In troubled sessions, novices gave up 19% of the time against 5-7% for others — [Anthropic](https://anthropic.com/research/claude-code-expertise)
- Limits: categories and success come from a classifier reading transcripts, and headless and third-party use is excluded — [Anthropic](https://anthropic.com/research/claude-code-expertise)
- Stack Overflow 2026 (over 30,000 responses): AI is used mainly to generate code in familiar areas (67%) and to debug (61%); only 20% use it to deploy, operate or troubleshoot production — [Stack Overflow blog](https://stackoverflow.blog/2026/10/06/the-results-of-the-2026-developer-survey-are-here/)
- 48.0% trust AI output only when they can easily check it — [Stack Overflow 2026 survey](https://survey.stackoverflow.co/2026/)
- Among AI users in Warp's 2023 survey: command suggestions 51.56%, command generation 45.95%, explaining commands 26.71%, debugging 22.35%, repetitive tasks 17.28% — [Warp State of the CLI 2023](https://www.warp.dev/state-of-the-cli-2023)
- Warp's 2025 recap reports lines edited and codebases indexed but no command ranking or request breakdown — [Warp 2025 in review](https://www.warp.dev/blog/2025-in-review)

### Inferences
- Nearly half of developers trust output they can check easily. Every recipe should therefore end in a visible success check, not just "done".
- Operating tasks are growing for agents but few developers use AI in production. Deploy, database and SSH chains should default to asking.

### Gaps
- Copilot CLI and Gemini CLI: my one broad agent-usage search returned nothing on either, and I ran no search naming them.
- The Anthropic study gives no separate git share.

## 3. Catalogue of 44 single-step tasks

### Takeaway
44 tasks in 13 groups, each with an ask, slots, two command forms and a risk level. Git, SSH, Docker, ffmpeg and `gh` lines are the same in both shells, which removes a lot of per-shell work.

### Cited Findings
- `&&` and `||` exist only from PowerShell 7, and they judge success from `$?` and `$LASTEXITCODE` — [Microsoft Learn](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.core/about/about_pipeline_chain_operators)
- PowerShell 7.4 began keeping raw bytes intact when a native command's output is piped to another native command or redirected to a file — [Microsoft Learn](https://learn.microsoft.com/en-us/powershell/scripting/whats-new/what-s-new-in-powershell-74)
- `Get-NetTCPConnection` accepts `-LocalPort`, `-State Listen` and `-OwningProcess`. The page does not list output properties, so `.OwningProcess` as a property is [K] — [Microsoft Learn](https://learn.microsoft.com/en-us/powershell/module/nettcpip/get-nettcpconnection)

### Inferences

**Risk levels:** R = reads only. C = changes files or local state, easy to reverse. H = hard to undo. N = leaves the machine. "SO" = views of the matching question in section 1's API pull; "none" = no match in that sample, so inclusion is my judgement.

**Rules that make these safe for a small model (judgement, with test evidence)**
1. Run each step as its own process and read its exit code. Do not join steps with `&&`; Windows PowerShell 5.1 lacks it.
2. The harness quotes every slot value; the model never writes quotes. Pass values as arguments or environment variables where possible.
3. In PowerShell use `curl.exe`, since `curl` is an alias in 5.1 [K]. Quote `'@{u}'` and `'stash@{0}'` [K].
4. Prefer `-f file` or `-o file` over `>` for binary output, because of the pre-7.4 behaviour above.
5. Never use `$pid` as a variable in PowerShell; it is reserved [K].

#### Files
- **F1 Find a file by name** — "find the file called invoice" · `name` · **R** · SO 5.2M
  - sh [T]: `find . -type f -iname '*{name}*' -not -path '*/node_modules/*'`
  - pwsh: `Get-ChildItem -Recurse -File -Filter '*{name}*' | Where-Object FullName -notmatch '[\\/]node_modules[\\/]' | Select-Object -ExpandProperty FullName`
- **F2 Biggest folders here** — "what is taking up space" · `path` · **R** · none
  - sh [T]: `du -h -d 1 {path} 2>/dev/null | sort -rh | head -20`
  - pwsh: `Get-ChildItem -LiteralPath {path} -Directory -Force | ForEach-Object { [pscustomobject]@{ Folder = $_.Name; MB = [math]::Round((Get-ChildItem -LiteralPath $_.FullName -Recurse -File -Force -ErrorAction SilentlyContinue | Measure-Object Length -Sum).Sum / 1MB) } } | Sort-Object MB -Descending | Select-Object -First 20`
- **F3 Copy a folder** — "copy src to backup" · `src`, `dest` · **C** · SO 3.1M
  - sh [T]: `cp -R {src} {dest}`
  - pwsh: `Copy-Item -LiteralPath {src} -Destination {dest} -Recurse`
  - If `dest` exists, both copy *into* it. Check first.
- **F4 Change extension in bulk** — "rename all jpeg to jpg" · `old`, `new` · **C** · none
  - sh [T]: `for f in ./*.{old}; do mv -n -- "$f" "${f%.{old}}.{new}"; done`
  - pwsh: `Get-ChildItem -File | Where-Object Extension -eq '.{old}' | Rename-Item -NewName { $_.BaseName + '.{new}' }` (preview by adding `-WhatIf`)
- **F5 Delete a folder** — "delete the old build" · `path` · **H** · none
  - Default to the trash: macOS `trash {path}` on recent versions, Linux `gio trash {path}` [K]
  - Permanent, sh [K]: `rm -rf -- {path}` · pwsh: `Remove-Item -LiteralPath {path} -Recurse -Force`
  - Refuse if the resolved path is home, a drive root, or a parent of the working folder.
- **F6 Fix folder permissions** — "permission denied on this folder" · `path` · **C** · SO 5.6M
  - sh [T]: `chmod -R u=rwX,go=rX {path}` (gave 755 folders, 644 files; never offer 777)
  - pwsh: `icacls {path} /grant "$($env:USERNAME):(OI)(CI)F" /T`

#### Search
- **S1 Find text in files** — "where do we use apiKey" · `text`, `path` · **R** · SO 12.3M
  - sh [T]: `grep -rnIF --exclude-dir=node_modules --exclude-dir=.git -- {text} {path}`
  - both, if ripgrep is installed [T]: `rg -nF -g '!node_modules' -- {text} {path}`
  - pwsh: `Get-ChildItem -LiteralPath {path} -Recurse -File | Where-Object FullName -notmatch '[\\/](node_modules|\.git)[\\/]' | Select-String -SimpleMatch -Pattern {text}`
  - In my test, `rg` without the `-g` filter searched node_modules because no `.gitignore` existed.
- **S2 Replace text across files** — "rename foo to bar everywhere" · `old`, `new`, `ext` · **C** · none
  - sh [T], with OLD and NEW set as environment variables: `grep -rlIFZ --exclude-dir=node_modules --exclude-dir=.git -- "$OLD" . | xargs -0 perl -pi -e 's/\Q$ENV{OLD}\E/$ENV{NEW}/g'`
  - pwsh 7 only: `Get-ChildItem -Recurse -File -Filter '*.{ext}' | Where-Object FullName -notmatch '[\\/](node_modules|\.git)[\\/]' | ForEach-Object { $t = Get-Content -LiteralPath $_.FullName -Raw; if ($t -and $t.Contains($env:OLD)) { Set-Content -LiteralPath $_.FullName -Value ($t.Replace($env:OLD, $env:NEW)) -NoNewline } }`
  - Perl avoids the GNU/BSD `sed -i` difference [K]. Windows PowerShell 5.1 would change the encoding [K]. Require a clean git tree first.

#### Git (same command in both shells)
- **G1 What changed** — "what have I changed" · none · **R** · none — `git status -sb` then `git diff --stat` [T]
- **G2 Undo last commit, keep the work** · none · **C** · SO 16.8M — `git reset --soft HEAD~1` [T] (use chain 3; it checks for a push first)
- **G3 Unstage a file** · `path` · **C** · SO 6.5M — `git restore --staged -- {path}` [T]
- **G4 Discard edits to a file** · `path` · **H** · SO 4.7M — `git restore -- {path}` [T]. Safer default: `git stash push -m "discarded by harness" -- {path}` [T]
- **G5 Switch to a branch, or make one** · `branch` · **C** · SO 9.7M — `git switch {branch}` [K for a remote-only branch] or `git switch -c {branch}` [T]
- **G6 Delete a branch** · `branch` · **C** local, **N + H** remote · SO 13.6M — `git branch -d {branch}` [T]; remote is a separate approval: `git push origin --delete {branch}` [T]
- **G7 Reword the last commit** · `message` · **C** · SO 4.4M — `git commit --amend -m {message}` [T]. Unpushed commits only.
- **G8 Cancel a merge** · none · **C** · SO 2.9M — `git merge --abort` [T]

#### Processes and ports
- **P1 What is on this port** — "what is using 3000" · `port` · **R** · SO 6.4M (Windows), 2.0M (macOS)
  - sh [T]: `lsof -nP -iTCP:{port} -sTCP:LISTEN`
  - pwsh: `Get-NetTCPConnection -LocalPort {port} -State Listen -ErrorAction SilentlyContinue | Select-Object -ExpandProperty OwningProcess -Unique | ForEach-Object { Get-Process -Id $_ }`
  - **Tested trap:** `lsof -ti tcp:3999` without the LISTEN filter returned the server *and* a client connected to it. Killing that list would close the user's browser.
- **P2 Stop a process** · `procId` · **H** · SO 5.2M and 3.3M
  - sh [T]: `kill {procId}`; escalate to `kill -9 {procId}` only after a wait and a second yes
  - pwsh: `Stop-Process -Id {procId}`
- **P3 What is using my CPU and memory** · none · **R** · none
  - sh [T]: `ps -Ao pid,pcpu,pmem,comm | sort -k2 -nr | head -10`
  - pwsh: `Get-Process | Sort-Object WorkingSet64 -Descending | Select-Object -First 10 Id, ProcessName, CPU, @{n='MB';e={[int]($_.WorkingSet64/1MB)}}` (`CPU` is total seconds, not percent)

#### Network
- **N1 Is this URL up** · `url` · **N** · none
  - sh [T]: `curl -sS -o /dev/null -w '%{http_code} %{time_total}s\n' {url}`
  - pwsh: `curl.exe -sS -o NUL -w '%{http_code} %{time_total}s\n' {url}`
- **N2 Send JSON to an API** · `url`, `json_file` · **N** · SO 4.9M
  - sh [K]: `curl -sS -X POST {url} -H 'Content-Type: application/json' --data-binary @{json_file}`
  - pwsh: `Invoke-RestMethod -Method Post -Uri {url} -ContentType 'application/json' -InFile {json_file}`
  - A file slot avoids quoting JSON in either shell.
- **N3 Can I reach that server's port** · `host`, `port` · **N** · none
  - sh [K]: `nc -vz -w 3 {host} {port}` · pwsh: `Test-NetConnection -ComputerName {host} -Port {port}`

#### Packages
- **K1 Install this project's dependencies** · detected `manager` · **C + N** · none — both [K]: `npm ci`, `pnpm install --frozen-lockfile`, `bun install --frozen-lockfile`, `uv sync`, `poetry install`, chosen by lockfile (chain 7). `npm ci` fails without a lockfile [T]; fall back to `npm install`.
- **K2 Python environment plus requirements** · none · **C + N** · SO 3.9M
  - sh [T for the environment, K for the install]: `python3 -m venv .venv` then `.venv/bin/python -m pip install -r requirements.txt`
  - pwsh: `py -m venv .venv` then `.\.venv\Scripts\python.exe -m pip install -r requirements.txt`
  - Calling the environment's own Python avoids activation, which does not carry across separate processes.
- **K3 Install a command-line tool** · `package` · **C + N** · none — [K] macOS `brew install {package}`; Debian/Ubuntu `sudo apt-get install {package}`; Windows `winget install --id {package} --exact`

#### Containers (same in both shells)
- **C1 List containers** · none · **R** · none — `docker ps -a --format 'table {{.Names}}\t{{.Status}}\t{{.Ports}}'` [D]
- **C2 Shell into a container** · `container` · **C** · SO 3.9M — `docker exec -it {container} sh` [D]
- **C3 Container logs** · `container` · **R** · none — `docker logs --tail 100 -f {container}` [D]
- **C4 Start the stack and wait** · none · **C** (may pull images: **N**) · none — `docker compose up -d --wait` [D]

#### Logs
- **L1 Follow a log** · `file` · **R** · none — sh [K]: `tail -n 100 -F {file}` · pwsh: `Get-Content -LiteralPath {file} -Tail 100 -Wait`
- **L2 Last errors in a log** · `file` · **R** · none — sh [T]: `grep -inE 'error|fatal|exception' {file} | tail -n 20` · pwsh: `Select-String -LiteralPath {file} -Pattern 'error|fatal|exception' | Select-Object -Last 20`

#### Media (same in both shells)
- **M1 Make a web-ready MP4** · `in`, `out` · **C** · none — `ffmpeg -nostdin -n -i {in} -c:v libx264 -crf 23 -preset medium -pix_fmt yuv420p -c:a aac -movflags +faststart {out}` [T; the sandbox substituted a faster preset and CRF 20]
- **M2 Resize an image** · `in`, `width`, `out` · **C** · none — `magick {in} -resize {width}x {out}` [T with ImageMagick 6's `convert`]. Always call `magick`; on Windows `convert` is a disk tool [K].
- **M3 Video to GIF** · `in`, `out`, `width` · **C** · none — `ffmpeg -nostdin -n -i {in} -vf "fps=12,scale={width}:-1:flags=lanczos,split[a][b];[a]palettegen[p];[b][p]paletteuse" {out}` [T]

#### Archives
- **A1 Zip a folder** · `folder`, `out` · **C** · none — sh [T]: `zip -r {out} {folder}` · pwsh: `Compress-Archive -Path {folder} -DestinationPath {out}` (skips hidden files and has a 2 GB limit [K])
- **A2 Extract an archive** · `file`, `dest` · **C** · none — zip, sh [T]: `unzip {file} -d {dest}` · pwsh: `Expand-Archive -LiteralPath {file} -DestinationPath {dest}` · tar.gz, both [T on Linux]: `tar -xzf {file} -C {dest}`

#### System
- **Y1 Free disk space** · none · **R** · none — sh [T]: `df -h` · pwsh: `Get-PSDrive -PSProvider FileSystem | Select-Object Name, @{n='FreeGB';e={[math]::Round($_.Free/1GB,1)}}, @{n='UsedGB';e={[math]::Round($_.Used/1GB,1)}}`
- **Y2 Which version, and from where** · `tool` · **R** · SO 1.0M — sh [T]: `type -a {tool}` then `{tool} --version` · pwsh: `Get-Command {tool} -All | Select-Object Source, Version`

#### SSH and deploy
- **H1 Connect to a server** · `target` · **N** · none — both [K]: `ssh {target}`
- **H2 Copy a folder to or from a server** · `src`, `dest` · **N** · SO 4.0M — both [K]: `scp -r {src} {target}:{dest}`; on macOS/Linux prefer `rsync -az --dry-run {src}/ {target}:{dest}/` first
- **H3 Make an SSH key** · `name`, `label` · **C** · none — both [K]: `ssh-keygen -t ed25519 -f {home}/.ssh/{name} -C {label}`. The user types the passphrase.

#### Data
- **D1 Pretty-print JSON** · `file` · **R** · SO 2.0M — sh [T]: `jq . {file}` · pwsh: `Get-Content -LiteralPath {file} -Raw | ConvertFrom-Json | ConvertTo-Json -Depth 100`
- **D2 Back up a Postgres database** · `db`, `file` · **C** · none — both [T on Linux]: `pg_dump -Fc -f {file} {db}`
- **D3 Load an SQL file** · `db`, `file` · **H** · SO 5.4M (MySQL) — Postgres, both [T on Linux]: `psql -v ON_ERROR_STOP=1 --single-transaction -d {db} -f {file}` · MySQL, both [K]: `mysql -u {user} -p {db} -e "source {file}"`
  - **Tested trap:** without `ON_ERROR_STOP=1`, `psql -f` on a failing file returned exit code 0. With it, the code was 3.

#### Error router: match the message, then pick a recipe
The harness can do this with patterns alone, before any model runs. Messages marked [T] are ones I reproduced.

| Pattern in output | First move | SO views |
|---|---|---|
| `EADDRINUSE`, `address already in use` [T] | Chain 1 | 16.9M across four questions |
| Exit 127, `command not found` [T]; `is not recognized as` [K] | Y2, then offer K3 | not in sample |
| Exit 126, `Permission denied` on a script [T] | `chmod +x {file}` | 5.6M (folder permissions) |
| `running scripts is disabled on this system` | Explain, then ask: `Set-ExecutionPolicy -Scope CurrentUser RemoteSigned`. This is a security setting. | [5.4M](https://stackoverflow.com/questions/4037939) |
| `Cannot find module`, `ModuleNotFoundError` [T] | K1 or K2 | not in sample |
| `CONFLICT (`, exit 1 from merge [T] | Chain 16 | [3.8M](https://stackoverflow.com/questions/161813) |
| `src refspec X does not match any` [T] | Compare the branch name, then ask: `git push -u origin HEAD` | [5.2M](https://stackoverflow.com/questions/4181861) |
| `refusing to merge unrelated histories` | Stop and ask; usually the wrong remote | [3.5M](https://stackoverflow.com/questions/37937984) |
| `permissions are too open` | `chmod 600 {key}`; Windows `icacls {key} /inheritance:r /grant:r "$($env:USERNAME):(R)"` | [3.1M](https://stackoverflow.com/questions/9270734) |
| `Could not open a connection to your authentication agent` | Start ssh-agent, then `ssh-add {key}` | [2.6M](https://stackoverflow.com/questions/17846529) |
| `Filename too long` (Windows git) | Ask: `git config --global core.longpaths true` | [1.7M](https://stackoverflow.com/questions/22575662) |
| `invalid active developer path` (macOS) | Ask: `xcode-select --install` | [1.5M](https://stackoverflow.com/questions/52522565) |
| npm `EACCES` without sudo | Move the npm prefix; never add sudo | [0.7M](https://stackoverflow.com/questions/16151018) |
| `No space left on device` [T], `ENOSPC` | Chain 6 (on Linux `ENOSPC` can also mean the file-watcher limit [K]) | not in sample |
| `EBADENGINE`, `Unsupported engine` | Read `.nvmrc` or `engines`, then ask to switch Node version | not in sample |
| `Missing script:` [T] | Run `npm run` and offer the closest name | not in sample |
| `git symbolic-ref -q HEAD` exits 1 = detached HEAD [T] | Offer `git switch -c {name}` before anything else | not in sample |
| `failed to connect to the docker API` (seen on Docker 29) [T], `Cannot connect to the Docker daemon` (older) | Offer to start Docker | not in sample |

### Gaps
- PowerShell, macOS and zsh are untested. The highest-risk `pwsh` lines are S2 (rewrites files), F5 (deletes), F6 and the key-permission `icacls` line.
- I matched demand only where the API sample had a question. Media, archive and log tasks have no usage evidence here.

## 4. Sixteen multi-step chains

### Takeaway
Each chain is a fixed list of steps with typed conditions. The model picks the chain and fills slots; the harness does the checking, waiting, branching and undo. Only chains 2 and 16 need the model to write code.

### Cited Findings
- `gh repo sync` updates a fork by fast-forward unless `--force` is passed, which hard-resets the branch — [GitHub CLI manual](https://cli.github.com/manual) (read from `gh repo sync --help`, 2.89.0)
- `gh release create --verify-tag` aborts if the tag is missing. With immutable releases on, a published release's tag and assets cannot be changed — [GitHub CLI manual](https://cli.github.com/manual) (read from `gh release create --help`)
- `gh run watch --exit-status` returns non-zero when a run fails, but does not work with fine-grained tokens — [GitHub CLI manual](https://cli.github.com/manual) (read from `gh run watch --help`)
- `docker volume prune` removes only anonymous volumes unless `-a` is given (read from `docker volume prune --help`, 29.10.2; no page fetched)

### Inferences

**Step conditions, a closed set:** `ok` (previous exit code 0) · `match` (branch on output or exit code) · `wait` (poll until true, with a timeout) · `ask` (needs a yes) · `always` (runs even after failure).

**Shape of one recipe** (the model returns only `id` and `slots`):
```json
{ "id": "free_port", "slots": { "port": 3000 },
  "steps": [
    { "do": "P1", "save": "procId", "if_empty": "goto:start" },
    { "do": "P2", "risk": "H", "ask": "Stop {procName} ({procId})?" },
    { "wait": "P1 is empty", "every_ms": 500, "max_s": 5, "on_timeout": "ask:force" },
    { "id": "start", "do": "run_in_new_tab", "cmd": "{startCmd}" },
    { "wait": "http_code != 000", "max_s": 30 } ],
  "success": "new listener on {port} and an HTTP reply" }
```

#### 1. Free a port and restart the dev server
- **Trigger:** "port 3000 is taken", or `EADDRINUSE` in output
- **Carries:** port, procId, process command and folder, start command
- **Steps**
  1. P1 → empty: go to 5
  2. Show name and command: `ps -o pid=,user=,args= -p {procId}` [T] · pwsh `Get-CimInstance Win32_Process -Filter "ProcessId={procId}" | Select-Object ProcessId, Name, CommandLine` → match a Docker process: offer `docker stop` for the container instead
  3. **ask** → P2
  4. **wait** until P1 is empty, 5 s limit → timeout: **ask** to force
  5. Start `{startCmd}` in a new tab (from `package.json` scripts or this folder's history)
  6. **wait** for any HTTP code except 000, 30 s limit
- **Stops:** 3, and force at 4 · **Undo:** rerun the saved command in its folder · **Success:** a new process owns the port and answers
- Steps 1-4 and 6 tested on Linux. After a stop, `curl` returns 000 and exit 7.

#### 2. Fix a failing test, in a loop
- **Trigger:** "fix the failing test" · **Carries:** test command, failing test, error signature, snapshot, attempt count
- **Steps**
  1. Snapshot without touching files: `git stash create harness`, then `git update-ref refs/harness/{id} {sha}` [T; untracked files are not included, and it prints nothing if the tree is clean, so save HEAD instead]
  2. Run `{testCmd}` → exit 0: stop, nothing to fix
  3. Save the first failing test, its file and line, and a normalised error
  4. Model proposes a patch → **ask** with the diff
  5. Run only that test → pass: run the full suite; same signature: restore and try again
  6. Stop after 3 attempts, or the same signature twice; then offer a larger model
- **Stops:** each patch, or one approval for the loop limited to named files · **Undo:** `git restore --source=refs/harness/{id} --worktree -- {files}` [T] · **Success:** full suite passes, with no fewer tests than before and no test file edited without approval

#### 3. Undo the last commit safely
- **Trigger:** "undo my last commit" · **Carries:** sha, pushed or not
- **Steps**
  1. Save `git rev-parse HEAD`; show `git log -1 --format='%h %s'`
  2. `git rev-parse --abbrev-ref '@{u}'` → non-zero (128 in my test): no upstream, treat as not pushed
  3. `git rev-list --count '@{u}..HEAD'` → 1 or more: step 4a; 0: step 4b
  4. a. `git reset --soft HEAD~1` · b. **ask** → `git revert --no-edit HEAD` (merge commits need `-m 1`)
  5. If 4b: **ask** → `git push`
- **Stops:** 4b, 5 · **Undo:** 4a `git reset --soft {sha}`; 4b revert the revert · **Success:** HEAD is the parent and `git diff --cached --stat` lists the work (4a), or a revert commit exists (4b)
- Steps 1-4 tested. Never force-push here.

#### 4. Sync a fork
- **Trigger:** "update my fork" · **Carries:** branch, old sha, ahead and behind counts
- **Steps**
  1. `git status --porcelain` → not empty: **ask** to stash
  2. `git remote get-url upstream` → missing: `gh repo view --json parent` [D], then **ask** → `git remote add upstream {url}`
  3. `git fetch upstream`
  4. `git rev-list --left-right --count {branch}...upstream/{branch}` prints ahead, then behind → behind 0: done; ahead above 0: **ask** (keep commits on a new branch, or merge)
  5. `git switch {branch}`, then `git merge --ff-only upstream/{branch}` → fails if diverged (exit 128 in my test)
  6. **ask** → `git push origin {branch}`
- **Stops:** 1, 2, 4, 6 · **Undo:** `git reset --keep {oldSha}` before pushing · **Success:** step 4 prints `0 0`
- Never add `--force` to `gh repo sync` automatically.

#### 5. Ship a release
- **Trigger:** "release a new version" · **Carries:** last tag, commits since, new version
- **Steps**
  1. Preflight: default branch, clean tree, level with remote, `gh auth status`
  2. `git describe --tags --abbrev=0`, then `git log --oneline {last}..HEAD` → empty: stop
  3. **ask** patch, minor or major
  4. Tests and build → must be `ok`
  5. `npm version {bump}` [T with `--no-git-tag-version`], or `git tag -a v{version} -m v{version}` [T]
  6. **ask** → `git push origin {branch} --follow-tags` [K]
  7. `gh release create v{version} --verify-tag --generate-notes --draft` [D]
  8. **ask** after showing the notes → `gh release edit v{version} --draft=false` [D]
  9. Optional **ask** → `npm publish`
- **Stops:** 3, 6, 8, 9 · **Undo:** before 6, delete the tag and undo the version commit; after 8, `gh release delete v{version} --cleanup-tag` [D] unless immutable; an npm version number cannot be reused [K] · **Success:** `gh release view v{version}` works and `git ls-remote --tags origin v{version}` returns the tag

#### 6. Clean up disk space
- **Trigger:** "I'm out of space", or `No space left on device` · **Carries:** free space before, candidates with sizes
- **Steps**
  1. Y1
  2. Measure: `docker system df` [D], the npm cache folder, `find {root} -type d -name node_modules -prune -exec du -sk {} +` [T], trash, F2 on Downloads
  3. Show a list by size, split into "rebuilds itself" and "your files". Preselect nothing in the second.
  4. **ask** which to clear
  5. For each: `npm cache clean --force` [K], `docker builder prune -f` [D], `docker image prune -f` [D], or move old `node_modules` to trash
  6. Y1 again
- **Stops:** 4; a separate yes for volumes or emptying trash · **Undo:** caches rebuild, dependencies reinstall, trash restores; volumes cannot be recovered · **Success:** freed space roughly matches the estimate
- Never include volumes by default.

#### 7. Set up a cloned repo
- **Trigger:** "get this project running" · **Carries:** folder, manager, runtime version, missing variables, port
- **Steps**
  1. `git clone {url} {dir}` if needed
  2. Detect by file: `package-lock.json` npm · `pnpm-lock.yaml` pnpm · `yarn.lock` Yarn · `bun.lock` Bun · `uv.lock` uv · `poetry.lock` Poetry · `requirements.txt` K2 · `go.mod` Go · `Cargo.toml` Cargo · `compose.yaml` Docker
  3. Compare the runtime with `.nvmrc`, `engines` or `.python-version` → mismatch: **ask** to switch
  4. **ask** → install (install scripts run other people's code)
  5. `.env.example` exists and `.env` does not → copy it, then list blank names for the user to fill. Values never go to the model.
  6. Compose file → **ask** → C4
  7. Chain 1, steps 5-6
- **Stops:** 3, 4, 5, 6 · **Undo:** `docker compose down`, then move the folder to trash · **Success:** the server answers, or tests pass
- Missing variable names, bash [T]: `comm -23 <(grep -oE '^[A-Za-z_][A-Za-z0-9_]*' .env.example | sort -u) <(grep -oE '^[A-Za-z_][A-Za-z0-9_]*' .env | sort -u)`

#### 8. Find what broke it (git bisect)
- **Trigger:** "this used to work" · **Carries:** good ref, bad ref, test command, culprit
- **Steps**
  1. Clean tree, or **ask** to stash; save the current branch
  2. Confirm `{testCmd}` fails now
  3. Try the last tag as "good": `git switch --detach {good}`, run the test → fails: go to an older tag
  4. `git bisect start {bad} {good}`
  5. `git bisect run sh -c '{prepare} || exit 125; {testCmd}'`
  6. Save `git rev-parse refs/bisect/bad`
  7. **always** `git bisect reset`
  8. Show the culprit with `git show --stat {culprit}` → **ask** to revert it on a new branch
- **Stops:** 1, 8 · **Undo:** step 7 · **Success:** a first bad commit is named and the original branch is back
- Tested: it found the planted commit; exit 125 skipped a commit; exit 130 aborted the run.

#### 9. Deploy to a server over SSH, with rollback
- **Trigger:** "deploy to my server" · **Carries:** target, app path, previous release, new release, health URL
- **Steps**
  1. Build → output folder is not empty
  2. `ssh -o BatchMode=yes -o ConnectTimeout=5 {target} 'readlink -f {app}/current; df -Pk {app}'` → save previous; fail: stop
  3. **ask** → upload to `{app}/releases/{release}/` (`rsync -az` or `scp -r`)
  4. **ask** ("switch, and roll back by itself if the check fails?") → `ln -sfn {app}/releases/{release} {app}/current.new && mv -Tf {app}/current.new {app}/current`
  5. Run `{restartCmd}` if set
  6. **wait** for 200 three times, 60 s limit → fail: repeat 4 with the previous release
- **Stops:** 3, 4 · **Undo:** point `current` at the previous release · **Success:** health URL returns 200 and `current` is the new release
- The link swap and rollback were tested locally with GNU `mv`; SSH steps are [K]. `mv -T` needs a Linux server.

#### 10. Rotate an SSH key
- **Trigger:** "replace my server key" · **Carries:** target, old public key, new key path
- **Steps**
  1. H3 with a new name; add it to the agent
  2. **ask** → append the public key. sh: `ssh-copy-id -i {newKey}.pub {target}` · pwsh: `$k = (Get-Content "{newKey}.pub" -Raw).Trim(); ssh {target} "umask 077; mkdir -p ~/.ssh; echo '$k' >> ~/.ssh/authorized_keys"`
  3. `ssh -i {newKey} -o IdentitiesOnly=yes -o BatchMode=yes {target} true` → must be `ok`, or stop
  4. **ask**, with a second session held open → back up `authorized_keys`, then remove the old line
  5. Repeat 3; confirm the old key is refused
  6. Update `~/.ssh/config`
- **Stops:** 2, 4 · **Undo:** restore the backup through the open session · **Success:** new key works, old one fails
- All [K]. The private key and passphrase must never reach the model.

#### 11. Back up and migrate a database (Postgres)
- **Trigger:** "run the migration" · **Carries:** database, backup file, row counts, migration command
- **Steps**
  1. D2 to a timestamped file
  2. `pg_restore --list {file}` → must list tables
  3. `createdb {db}_check`, then `pg_restore --no-owner --exit-on-error -d {db}_check {file}` → row counts match
  4. Run the migration on `{db}_check` → fail: stop, the real database is untouched
  5. **ask**, naming host and database → run it on `{db}`
  6. Check the schema and app health
- **Stops:** 5; undo also needs a yes · **Undo:** restore to `{db}_restored`, then rename the two databases. Rows written after the backup are lost, so say so. · **Success:** migration exits 0 and row counts are as expected
- All steps, including the rename, tested on PostgreSQL 16.16.

#### 12. Publish to GitHub Pages
- **Trigger:** "put this site on GitHub Pages" · **Carries:** build folder, repo, live URL, previous sha
- **Steps**
  1. Build → `index.html` exists. A project site lives under `/{repo}/`, so check the base path [K].
  2. `git ls-remote --exit-code --heads origin gh-pages` → exit 2 means there is no branch yet
  3. `git worktree add -B gh-pages {tmp} origin/gh-pages`, or first time `git worktree add --orphan -b gh-pages {tmp}`
  4. Clear it with `git -C {tmp} rm -rfq --ignore-unmatch .`, copy the build in, add `.nojekyll`, then `git -C {tmp} add -A` and commit
  5. **ask** (this makes it public) → `git -C {tmp} push origin gh-pages`
  6. **always** `git worktree remove --force {tmp}`
  7. First time: `gh api "repos/{owner}/{repo}/pages"` → 404: **ask** → `gh api --method POST "repos/{owner}/{repo}/pages" -f 'source[branch]=gh-pages' -f 'source[path]=/'`
  8. **wait** for `gh api "repos/{owner}/{repo}/pages/builds/latest" --jq .status` to be `built`, then N1
- **Stops:** 5, 7 · **Undo:** push the earlier commit back with `--force-with-lease` · **Success:** the live URL returns 200 with the new content
- Steps 2-6 and the undo tested against a local bare remote. The API calls in 7-8 are [K].

#### 13. Batch convert images or video
- **Trigger:** "convert all these MOVs to MP4" · **Carries:** file list, format, output folder, failures
- **Steps**
  1. List matches with count and total size → none: stop
  2. Convert one file and show old and new size
  3. **ask** to do the rest
  4. For each file, M1 or `ffmpeg -nostdin -n -i {in} -c:v libwebp -quality 80 {out}` into a new `converted` folder. Log failures and continue.
  5. Compare counts; check each video with `ffprobe -v error -show_entries format=duration -of csv=p=0 {out}`
- **Stops:** 3 · **Undo:** trash the `converted` folder; originals are untouched · **Success:** output count equals input count and durations match
- **Tested trap:** in a piped `while read` loop without `-nostdin`, only 2 of 3 videos converted.
- **Tested trap:** with `-n` and an existing output, ffmpeg returned exit code 0 here, so check the file and not the code.
- pwsh loop: `Get-ChildItem *.mov | ForEach-Object { ffmpeg -nostdin -n -i $_.FullName ... (Join-Path converted ($_.BaseName + '.mp4')) }`

#### 14. Debug a crashing container
- **Trigger:** "my container keeps restarting" · **Carries:** container, image, exit code, last log lines
- **Steps**
  1. C1 → pick the one marked Exited or Restarting
  2. `docker inspect -f '{{.State.ExitCode}} {{.State.OOMKilled}} {{.RestartCount}} {{.State.Error}}' {container}` [D for `-f`, K for the fields]
  3. `docker logs --tail 100 -t {container}`
  4. **match** [K]: 137 with OOM true = memory · 127 = command not in the image · 126 = not executable · 0 = main process finished · 1 = app error, read the logs
  5. **ask** → `docker run --rm -it --entrypoint sh {image}` to look inside
  6. Apply the fix → **ask** → `docker compose up -d --build --wait {service}` [D]
- **Stops:** 5, 6 · **Undo:** restore the changed file and rebuild; volumes untouched · **Success:** running for 60 s with the restart count unchanged

#### 15. Tidy merged branches
- **Trigger:** "clean up old branches" · **Carries:** branch names with their shas
- **Steps**
  1. `git fetch -p`
  2. Merged: `git branch --merged {main} --format='%(refname:short)'`, minus the main and current branches
  3. Squash-merged: `git for-each-ref --format='%(refname:short) %(upstream:track)' refs/heads`, keep lines ending `[gone]`
  4. For each `[gone]` branch: `gh pr list --state merged --head {branch}` → no result: leave it out
  5. Show the list with last commit dates → **ask**
  6. Save each sha; `git branch -d` for merged, `git branch -D` for confirmed squash merges
- **Stops:** 5; remote deletion is a separate yes · **Undo:** `git branch {name} {sha}` · **Success:** only the approved branches are gone
- Tested: a squash-merged branch did not appear in `--merged` and `-d` refused it. Undo worked.

#### 16. Resolve a merge conflict
- **Trigger:** "help me with this conflict", or `CONFLICT (` · **Carries:** conflicted files, both sides
- **Steps**
  1. `git diff --name-only --diff-filter=U`
  2. **ask**: work through it, or cancel with G8
  3. For each file show both sides with plain labels; model proposes → **ask** (mine, theirs, both, edited)
  4. `git diff --check` → must be clean, then `git add {file}`
  5. Step 1 returns nothing → run tests
  6. **ask** → `git commit --no-edit`
- **Stops:** 2, each file, 6 · **Undo:** G8 before the commit; `git reset --hard ORIG_HEAD` after, only with a clean tree and before a push · **Success:** no conflicted files, tests pass
- Tested end to end except the test run. In a rebase, "ours" and "theirs" are swapped [K].

**Suggested first six (judgement):** chains 1, 3, 7, 13, 15 and 12. Chains 1, 3 and 15 match the heaviest help-seeking. Chains 7, 12 and 13 suit design engineers, but I have no usage data for them.

### Gaps
- Chain order and contents are my design. The only mined sequence I found is SHREC's config, stop, start, log.
- Not run: everything over SSH, Docker, the Pages API, `gh` release and pull-request commands, and all PowerShell.
- Only Postgres was tested for chain 11. MySQL and SQLite need their own versions.
