"""Run the chains for real, in throwaway folders. Linux with git, lsof, ffmpeg and node.
`python reference-py/try_skills.py sh` or `... pwsh /path/to/pwsh`"""
import os, subprocess, sys, tempfile, time
from pathlib import Path
import burl_ref as b
from run_skill import Run

SHELL = sys.argv[1] if len(sys.argv) > 1 else "sh"
PWSH = sys.argv[2] if len(sys.argv) > 2 else "pwsh"
results = []


def sh(cmd, cwd):
    p = subprocess.run(["bash", "-c", cmd], cwd=cwd, capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(cmd + "\n" + p.stderr)
    return p.stdout.strip()


def skill(name, slots, cwd, **kw):
    return Run(b.ROOT / "skills" / name / "steps.toml", slots, cwd, SHELL, PWSH, **kw)


def ok(what, value, run=None):
    results.append(bool(value))
    print(("ok    " if value else "FAIL  ") + what)
    if not value and run:
        print("      ", run.failed, *run.log, sep="\n      ")


def repo(commits=2, remote=True):
    d = Path(tempfile.mkdtemp(prefix="t-"))
    sh("git init -q -b main site && cd site && git config user.email a@b.c && git config user.name T", d)
    w = d / "site"
    for i in range(commits):
        (w / f"f{i}.txt").write_text(str(i))
        sh(f"git add -A && git commit -qm 'Commit {i}'", w)
    if remote:
        sh("git init -q --bare ../hub.git && git remote add origin ../hub.git && git push -qu origin main", w)
    return w


def undo_commit():
    w = repo()
    (w / "new.txt").write_text("x")
    sh("git add -A && git commit -qm 'Not pushed'", w)
    was = sh("git rev-parse HEAD", w)
    r = skill("undo-last-commit", {}, w)
    ok("undo: not pushed, goes back and keeps the work staged", r.run() and "new.txt" in sh("git diff --cached --name-only", w), r)
    ok("undo: no question for a local commit", r.asked == [], r)
    ok("undo: put back", r.undo() and sh("git rev-parse HEAD", w) == was, r)
    w = repo()
    r = skill("undo-last-commit", {}, w)
    ok("undo: pushed, adds a reversal and pushes it", r.run() and sh("git log -1 --format=%s", w).startswith("Revert") and sh("git status -sb", w) == "## main...origin/main", r)
    ok("undo: pushed, asked twice", len(r.asked) == 2, r)
    w = repo(1, remote=False)
    r = skill("undo-last-commit", {}, w)
    ok("undo: first commit stops with a reason", not r.run() and "first commit" in r.failed, r)
    w = repo(2, remote=False)
    r = skill("undo-last-commit", {}, w)
    ok("undo: no upstream counts as not pushed", r.run() and r.asked == [], r)
    w = repo()
    sh("git switch -qc side && echo s > s.txt && git add -A && git commit -qm side && git switch -q main && git merge -q --no-ff -m 'Merge side' side && git push -q", w)
    r = skill("undo-last-commit", {}, w)
    ok("undo: pushed merge is reversed", r.run() and not (w / "s.txt").exists(), r)


def tidy():
    w = repo()
    sh("""git switch -qc done/one && echo 1 > a && git add -A && git commit -qm one && git push -qu origin done/one &&
          git switch -q main && git merge -q --no-ff -m m1 done/one && git push -q &&
          git switch -qc squashed && echo 2 > b && git add -A && git commit -qm two && git push -qu origin squashed &&
          git switch -q main && git merge -q --squash squashed && git commit -qm 'two (#2)' && git push -q && git push -q origin --delete squashed &&
          git switch -qc busy && echo 3 > c && git add -A && git commit -qm three && git switch -q main""", w)
    fake = Path(tempfile.mkdtemp()) / "gh"
    fake.write_text("#!/bin/sh\necho 1\n")
    fake.chmod(0o755)
    path = {"PATH": f"{fake.parent}:{os.environ['PATH']}"}
    r = skill("tidy-branches", {}, w, env=path)
    fine = r.run()
    left = sh("git for-each-ref --format='%(refname:short)' refs/heads", w).split()
    ok("tidy: deletes the merged and the squashed, keeps the busy one", fine and left == ["busy", "main"], r)
    ok("tidy: the squash delete is asked as hard to undo", [x[0] for x in r.asked] == ["C", "H"], r)
    ok("tidy: brings them back", r.undo() and len(sh("git branch", w).splitlines()) == 4, r)
    fake.write_text("#!/bin/sh\nexit 4\n")
    r = skill("tidy-branches", {}, w, env=path)
    ok("tidy: without gh the squashed one is left alone", r.run() and "squashed" in sh("git branch", w) and "done/one" not in sh("git branch", w), r)


def pages():
    w = repo()
    (w / "dist").mkdir()
    (w / "dist" / "index.html").write_text('<a href="/site/a.html">a</a><p>one</p>')
    slots = {"folder": "dist", "repo": {"name": "site"}, "message": "Publish site, it's ready"}
    live = lambda: sh("git --git-dir=../hub.git show gh-pages:index.html", w)
    r = skill("publish-pages", slots, w)
    ok("pages: first publish", r.run() is None and "one" in live() and ".nojekyll" in sh("git --git-dir=../hub.git ls-tree --name-only gh-pages", w), r)
    ok("pages: the copy is gone and main is untouched", len(sh("git worktree list", w).splitlines()) == 1 and sh("git branch --show-current", w) == "main", r)
    (w / "dist" / "index.html").write_text('<p>two</p>')
    r = skill("publish-pages", slots, w)
    r.run()
    ok("pages: second publish replaces it", "two" in live(), r)
    ok("pages: earlier version comes back", r.undo() and "one" in live(), r)
    r = skill("publish-pages", slots, w, answer=lambda q: False)
    ok("pages: saying no pushes nothing and still cleans up", not r.run() and "one" in live() and len(sh("git worktree list", w).splitlines()) == 1, r)
    r = skill("publish-pages", slots, w)
    r.run()
    ok("pages: works after a cancelled run", "two" in live(), r)
    w2 = repo()
    (w2 / "dist").mkdir()
    (w2 / "dist" / "index.html").write_text("<p>one</p>")
    skill("publish-pages", slots, w2, answer=lambda q: False).run()
    r = skill("publish-pages", slots, w2)
    r.run()
    ok("pages: works after the very first try was cancelled", r.failed is None, r)
    (w / "dist" / "index.html").write_text('<a href="/a.html">a</a>')
    r = skill("publish-pages", slots, w)
    ok("pages: a link outside the subfolder stops it", not r.run() and "outside /site/" in r.failed, r)


def media():
    d = Path(tempfile.mkdtemp(prefix="t-"))
    for n, size in (("a.mov", "160x120"), ("it's b.mov", "161x121"), ("c d.MOV", "160x120")):
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", f"testsrc=s={size}:d=1", "-pix_fmt", "yuv444p", "-c:v", "libx264", str(d / n)], check=True)
    r = skill("batch-convert", {"from": "mov", "to": "mp4"}, d)
    ok("media: three videos with awkward names and an odd size", r.run() and len(list((d / "converted").iterdir())) == 3, r)
    ok("media: one question, after the first file", len(r.asked) == 1 and "the other 2" in r.asked[0][1], r)
    ok("media: undo leaves the originals", r.undo() and len(list(d.iterdir())) == 3, r)
    r = skill("batch-convert", {"from": "png", "to": "webp"}, d)
    ok("media: nothing to convert says so", not r.run() and "no .png files" in r.failed, r)
    for i in range(2):
        subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=s=60x40:d=1", "-frames:v", "1", str(d / f"p{i}.png")], check=True)
    r = skill("batch-convert", {"from": "png", "to": "webp"}, d)
    ok("media: images to webp", r.run() and (d / "converted/p1.webp").stat().st_size > 0, r)


def port():
    d = Path(tempfile.mkdtemp(prefix="t-"))
    server = "const h=require('http').createServer((q,r)=>r.end('ok'));process.on('SIGTERM',()=>{%s});h.listen(3987)"
    for label, js, asks in (("a normal server", server % "process.exit()", 1), ("one that ignores the first request", server % "", 2)):
        (d / "s.js").write_text(js)
        p = subprocess.Popen(["node", "s.js"], cwd=d, start_new_session=True)
        time.sleep(1)
        r = skill("free-port", {"port": 3987, "start_cmd": "node s.js"}, d)
        fine = r.run()
        new = sh("lsof -nP -t -iTCP:3987 -sTCP:LISTEN", d)
        ok(f"port: {label} is stopped and started again", fine and new != str(p.pid) and len(r.asked) == asks, r)
        for c in new.split():
            sh(f"kill -9 {c}", d)
        time.sleep(0.3)
    p = subprocess.Popen(["node", "s.js"], cwd=d, start_new_session=True)
    time.sleep(1)
    r = skill("free-port", {"port": 3987}, d, answer=lambda q: False)
    ok("port: saying no leaves it running", not r.run() and p.poll() is None, r)
    p.kill()
    time.sleep(0.3)
    r = skill("free-port", {"port": 3987}, d)
    ok("port: nothing there and no start command is already done", r.run() and r.asked == [], r)


def everyday():
    """Each line in everyday.toml marked as run in this shell, on a small folder with awkward names."""
    w = repo()
    (w / "it's here").mkdir()
    (w / "it's here" / "big one.txt").write_text("needle $HOME `x`\n" * 50)
    (w / "app.log").write_text("fine\nERROR one\nfatal two\n")
    subprocess.run(["ffmpeg", "-nostdin", "-v", "error", "-f", "lavfi", "-i", "testsrc=s=161x121:d=1", str(w / "my clip.mp4")], check=True)
    values = {
        "find-file": ({"name": "big one"}, "big one.txt"), "big-folders": ({}, "it's here"),
        "find-text": ({"text": "needle $HOME `x`"}, "big one.txt"), "what-changed": ({}, "##"),
        "unstage": ({"path": "app.log"}, ""), "discard-edits": ({"path": "f1.txt"}, ""),
        "switch-branch": ({"branch": "other"}, ""), "new-branch": ({"name": "fix/a-b"}, ""), "cancel-merge": ({}, ""),
        "port-owner": ({"port": 3987}, ""), "top-memory": ({}, ""), "top-cpu": ({}, ""),
        "is-it-up": ({"url": "http://localhost:3988/"}, "200"), "log-errors": ({"file": "app.log"}, "fatal two"),
        "video-mp4": ({"in": "it's here/clip two.mov"}, ""), "video-gif": ({"in": "my clip.mp4"}, ""),
        "zip-folder": ({"folder": "it's here"}, ""), "unpack": ({"file": "it's here.zip"}, ""),
        "free-space": ({}, ""), "which-version": ({"tool": "git"}, "git"), "follow-log": None,
    }
    before = {
        "unstage": "git add app.log", "discard-edits": "git add -A && git commit -qm all && echo more >> f1.txt",
        "switch-branch": "git branch other", "video-mp4": "cp 'my clip.mp4' \"it's here/clip two.mov\"",
        "cancel-merge": "git switch -q main && git add -A && git commit -qm x; git switch -qc l && echo l > f0.txt && git commit -qam l && git switch -q main && echo r > f0.txt && git commit -qam r && ! git merge l",
    }
    web = subprocess.Popen([sys.executable, "-m", "http.server", "3988"], cwd=w, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(0.7)
    for c in b.load("skills/everyday.toml")["command"]:
        if SHELL not in c["ran"] or values.get(c["id"]) is None:
            continue
        slots, want = values[c["id"]]
        if c["id"] in before:
            sh(before[c["id"]], w)
        r = skill("batch-convert", slots, w)
        extra = {k: r.fill(v, raw=True) for k, v in c.get("let", {}).items()}
        good, out, err = r.shell_run(c, extra)
        made = "makes" not in c or (w / r.fill(c["makes"], extra, raw=True)).exists()
        ok(f"everyday: {c['id']}", good and made and want in out, r)
        if not good:
            print("      ", err)
        if good and "undo" in c:
            r.shell_run({"both": c["undo"]}, extra)
    web.kill()


def shells():
    """The start-up rules above, and quoting of hostile values."""
    d = Path(tempfile.mkdtemp(prefix="t-"))
    r = skill("batch-convert", {}, d)
    for v in ("plain", "two words", "it's", 'a "b" c', "$HOME", "$(touch bad)", "`touch bad`", "a;touch bad", "a|b&c", "-rf", "@x", "%PATH%", "naïve ü", "*"):
        r.v["x"] = v
        good, out, _ = r.shell_run({"sh": "printf %s {x}", "pwsh": "Write-Output {x}"})
        ok(f"quoting: {v}", good and out == v, r)
    ok("quoting: nothing ran", not (d / "bad").exists(), r)
    good, _, err = r.shell_run({"sh": "false", "pwsh": "Get-Item nosuchthing"})
    ok("a failing step is seen as failing", not good, r)


shells()
undo_commit()
everyday()
tidy()
pages()
media()
if SHELL == "sh":
    port()  # the PowerShell port cmdlets exist only on Windows
print(f"{sum(results)} of {len(results)} pass in {SHELL}")
sys.exit(0 if all(results) else 1)
