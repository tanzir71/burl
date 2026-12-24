"""Reference runner for steps.toml. It shows the order of things, the quoting and the checks.

Built-in actions that need the app (project_info, use_runtime, measure, github_pages and so on) are not here.
"""
import base64, os, re, shlex, shutil, subprocess, tempfile, time, tomllib, urllib.request
from pathlib import Path
import burl_ref as b

# {name} or {name.field}. Not ${name}, @{name}, %{name} or {{.Name}}, not { with a space }.
HOLE = re.compile(r"(?<![@$%\w{])\{([a-z][a-z0-9_]*(?:\.[a-z_]+)?)\}")
BARE = re.compile(r"[A-Za-z0-9_./:=@%+,-]+")


class Stop(Exception):
    pass


def quote(value, shell):
    """The only place where quoting happens."""
    v = str(value)
    if "\0" in v or "\n" in v:
        raise Stop("a value may not hold a line break")
    if v and BARE.fullmatch(v) and not v.startswith(("-", "@")):
        return v
    if shell == "sh":
        return shlex.quote(v)
    return "'" + v.replace("'", "''") + "'"


def pwsh_argv(exe, cmd):
    """How a PowerShell step has to be started when its output is captured.
    - Without a console there is no width, so tables come out blank. Out-String gives them one.
    - A cmdlet that fails leaves the exit code at 0, so errors are turned into exit 1.
    - An encoded command needs no quoting on the command line."""
    script = f"""
$ErrorActionPreference = 'Stop'; $ProgressPreference = 'SilentlyContinue'
if ($PSStyle) {{ $PSStyle.OutputRendering = 'PlainText' }}
$global:LASTEXITCODE = 0
try {{ & {{ {cmd} }} | Out-String -Width 4096 -Stream }}
catch {{ [Console]::Error.WriteLine($_.Exception.Message); exit 1 }}
exit $LASTEXITCODE"""
    return [exe, "-NoLogo", "-NoProfile", "-NonInteractive", "-EncodedCommand",
            base64.b64encode(script.encode("utf-16-le")).decode()]


class Run:
    def __init__(self, path, slots, cwd, shell="sh", pwsh="pwsh", answer=lambda q: True, pick=None, env=None):
        self.d = tomllib.loads(Path(path).read_text(encoding="utf-8"))
        self.shell, self.pwsh, self.cwd, self.answer, self.pick_fn = shell, pwsh, str(cwd), answer, pick
        self.env = {**os.environ, **(env or {})}
        self.v = {k: s["default"] for k, s in self.d.get("slots", {}).items() if "default" in s}
        self.v.update(slots)
        self.v["temp"] = str(Path(tempfile.mkdtemp(prefix="burl-")) / "copy")
        self.item, self.attached, self.log, self.asked, self.children, self.outs = None, {}, [], [], [], []
        self.failed = None

    # ---- values
    def get(self, name, extra=None):
        extra = extra or {}
        head, _, field = name.partition(".")
        if head in extra:
            val = extra[head]
        elif head == "item":
            val = self.item
            if field in self.attached.get(val, {}):
                return self.attached[val][field]
        else:
            val = self.v.get(head, "")
        if not field:
            return val
        if isinstance(val, dict):
            return val.get(field, "")
        if field == "count":
            return len(val)
        if field == "rest":
            return len(val) - 1
        p = Path(str(val))
        return {"stem": p.stem, "name": p.name if "/" in str(val) or "\\" in str(val) else str(val), "ext": p.suffix[1:]}[field]

    def fill(self, text, extra=None, raw=False):
        def one(m):
            val = self.get(m.group(1), extra)
            if raw:
                return ", ".join(map(str, val)) if isinstance(val, list) else str(val)
            return quote(val, self.shell)
        return HOLE.sub(one, text)

    def test(self, cond):
        def one(part):
            m = re.fullmatch(r"([a-z_.]+) (is set|is empty|=|!=) ?(.*)", part.strip())
            val = self.get(m.group(1))
            if m.group(2) == "is set":
                return bool(val)
            if m.group(2) == "is empty":
                return not val
            return (str(val) == m.group(3)) == (m.group(2) == "=")
        return all(one(p) for p in cond.split(" and "))

    # ---- running
    def shell_run(self, step, extra=None):
        text = step.get("both") or step[self.shell]
        cmd = self.fill(text, extra)
        argv = ["bash", "-c", cmd] if self.shell == "sh" else pwsh_argv(self.pwsh, cmd)
        p = subprocess.run(argv, cwd=self.cwd, env=self.env, capture_output=True, text=True, stdin=subprocess.DEVNULL,
                           timeout=step.get("timeout_s", 60))
        self.log.append((step.get("id", ""), cmd, p.returncode))
        ok = p.returncode in step.get("ok_exits", [0])
        return ok, p.stdout.strip("\r\n"), p.stderr.strip()

    def items(self, spec):
        out = []
        for name in spec.split(" + "):
            out += self.v.get(name, []) or []
        return list(dict.fromkeys(out))

    def ask(self, step, extra=None):
        if "ask" not in step:
            return True
        q = self.fill(step["ask"], extra, raw=True)
        self.asked.append((step["risk"], q))
        return self.answer(q)

    def one(self, step, extra=None):
        do = step.get("do")
        if do is None:
            return self.shell_run(step, extra)
        return getattr(self, "do_" + do)(step, extra)

    def step(self, s):
        if "if" in s and not self.test(s["if"]):
            return
        if "repeat" in s:
            target = next(x for x in self.d["steps"] if x["id"] == s["repeat"])
            end = time.time() + s["max_s"]
            while True:
                self.step(target)
                if self.test(s["until"]):
                    return
                if time.time() > end:
                    if s.get("on_timeout") == "go_on":
                        return
                    raise Stop("timed out: " + s["title"])
                time.sleep(s["every_ms"] / 1000)
        if "each" in s:
            return self.each(s)
        extra = {k: self.fill(v, raw=True) for k, v in s.get("let", {}).items()}
        if not self.ask(s, extra):
            if s.get("optional"):
                return
            raise Stop("you said no")
        ok, out, err = self.one(s, extra)
        if not ok:
            raise Stop(f"{s['title']}: {err or out}")
        if "save" in s and s.get("do") not in ("process_info",):
            self.v[s["save"]] = self.lines(s, out) if s.get("lines") else out

    def lines(self, s, out):
        got = [l.strip() for l in out.splitlines() if l.strip()] if isinstance(out, str) else out
        if "keep" in s:
            ms = [re.search(s["keep"], l) for l in got]
            got = [(m.group(1) if m.groups() else l) for m, l in zip(ms, got) if m]
        drop = set()
        for d in s.get("drop", []):
            val = self.get(d.strip("{}"))
            drop |= set(val if isinstance(val, list) else [val])
        return [g for g in got if g not in drop]

    def each(self, s):
        todo, saved, asked = self.items(s["each"]), [], False
        for n, it in enumerate(todo):
            self.item = it
            extra = {k: self.fill(v, raw=True) for k, v in s.get("let", {}).items()}
            if not asked and (not s.get("try_first") or n == 1):
                asked = True
                if not self.ask(s, {**extra, "first": self.v.get("first", {})}):
                    raise Stop("you said no")
            ok, out, err = self.one(s, extra)
            if not ok:
                if s.get("on_error") in ("go_on", "drop_item"):
                    continue
                raise Stop(f"{s['title']}: {err or out}")
            if "out" in extra:
                self.outs.append(extra["out"])
                if n == 0:
                    size = lambda p: f"{(Path(self.cwd) / p).stat().st_size / 1000:.0f} KB"
                    self.v["first"] = {"before": size(it), "after": size(extra["out"])}
            if "attach" in s:
                self.attached.setdefault(it, {})[s["attach"]] = out
            if "keep_item_if" in s and out.strip() == s["keep_item_if"][2:]:
                saved.append(it)
        self.item = None
        if "save" in s and s.get("do") != "process_info":
            self.v[s["save"]] = saved

    # ---- built-in actions
    def do_stop(self, s, _):
        raise Stop(self.fill(s["text"], raw=True))

    def do_command(self, s, _):
        cmd = self.fill(s["command"], raw=True)  # a command slot is typed as it is, and shown before it runs
        p = subprocess.run(["bash", "-c", cmd], cwd=self.cwd, capture_output=True, text=True)
        return p.returncode == 0, p.stdout, p.stderr

    def do_new_tab(self, s, _):
        cmd = self.fill(s["command"], raw=True)
        cwd = self.fill(s.get("cwd", ""), raw=True) or self.cwd
        self.log.append(("new_tab", cmd, 0))
        self.children.append(subprocess.Popen(cmd, shell=True, cwd=cwd, stdout=subprocess.DEVNULL,
                                              stderr=subprocess.DEVNULL, start_new_session=True))
        return True, "", ""

    def do_process_info(self, s, _):
        pid = self.item
        args = Path(f"/proc/{pid}/cmdline").read_bytes().split(b"\0")[:-1]
        args = [a.decode() for a in args]
        self.v[s["save"]] = {"command": shlex.join(args), "cwd": os.readlink(f"/proc/{pid}/cwd"),
                             "label": f"{Path(args[0]).name} ({pid})"}
        return True, "", ""

    def do_list(self, s, _):
        glob = self.fill(s["glob"], raw=True).lower()
        return True, sorted(p.name for p in Path(self.cwd).iterdir() if p.is_file() and p.name.lower().endswith(glob[1:])), ""

    def do_pick(self, s, _):
        if not any(self.v.get(g["of"]) for g in s["groups"]):
            raise Stop(s["if_none"])
        for g in s["groups"]:
            self.v[g["of"]] = [x for x in self.v.get(g["of"]) or [] if (self.pick_fn or (lambda x: True))(x)]
        return True, "", ""

    def do_check_links(self, s, _):
        folder = Path(self.cwd) / self.v["folder"]
        if not (folder / "index.html").exists():
            return False, "", "no index.html"
        base = self.fill(s["base"], raw=True)
        wrong = [u for f in folder.rglob("*.html") for u in re.findall(r"(?:href|src)=\"(/[^\"]*)\"", f.read_text())
                 if not u.startswith((base, "//"))]
        return not wrong, "", f"starts outside {base}: {wrong}"

    def do_copy_tree(self, s, _):
        dst = Path(self.fill(s["target"], raw=True))
        shutil.copytree(Path(self.cwd) / self.v["folder"], dst, dirs_exist_ok=True)
        for x in s.get("also", []):
            (dst / x).touch()
        return True, "", ""

    def do_trash(self, s, _):
        shutil.move(str(Path(self.cwd) / s["target"]), tempfile.mkdtemp(prefix="trash-"))
        return True, "", ""

    # ---- the whole thing
    def run(self, skip=()):
        try:
            for s in self.d["steps"]:
                if s.get("always") or s["id"] in skip:
                    continue
                if s.get("do") and not hasattr(self, "do_" + s["do"]):
                    self.log.append((s["id"], "(needs the app)", None))
                    continue
                self.step(s)
        except Stop as e:
            self.failed = str(e)
        finally:
            for s in self.d["steps"]:
                if s.get("always"):
                    try:
                        self.step(s)
                    except Stop as e:
                        self.failed = self.failed or str(e)
        return self.failed is None and self.done()

    def done(self):
        if any(code is None for _, _, code in self.log):
            return None  # a step needed the app, so there is nothing to check here
        for c in self.d["done"]:
            if "if" in c and not self.test(c["if"]):
                continue
            return self.check(c)
        return False

    def check(self, c):
        if c["check"] == "http":
            end = time.time() + c["max_s"]
            while time.time() < end:
                try:
                    urllib.request.urlopen(self.fill(c["url"], raw=True), timeout=2)
                    return True
                except urllib.error.HTTPError:
                    return "status" not in c
                except OSError:
                    time.sleep(0.3)
            return False
        if c["check"] == "files_exist":
            want = len(self.v["files"])
            real = [o for o in self.outs if (Path(self.cwd) / o).is_file() and (Path(self.cwd) / o).stat().st_size]
            return want == len(real)
        if c["check"] == "command":
            _, out, _ = self.shell_run({"ok_exits": range(256), **c})
            e = c["expect"]
            if e == "empty":
                return out == ""
            if e.startswith("= "):
                return out == self.fill(e[2:], raw=True)
            if e.startswith("lacks "):
                gone = {x for n in HOLE.findall(e) for x in self.v.get(n, []) or []}
                return not gone & set(out.splitlines())
        raise Stop("unknown check " + c["check"])

    def undo(self):
        for u in self.d["undo"]:
            if "if" in u and not self.test(u["if"]):
                continue
            u = {"risk": "C", "title": u["text"], "id": "undo", **u}
            try:
                self.step({k: v for k, v in u.items() if k != "if"})
            except Stop as e:
                self.failed = str(e)
                return False
            return True
        return False
