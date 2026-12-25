"""Check the skill files against each other and against the risk rules. `python reference-py/lint_skills.py [pwsh]`"""
import re, subprocess, sys, tempfile, tomllib
from pathlib import Path
import burl_ref as b
from run_skill import HOLE, quote

COND = re.compile(r"[a-z_]+(\.[a-z_]+)? (is set|is empty|(=|!=) \S+)")
SLOT_TYPES = set(b.TYPES) | {"choice", "command", "version", "repo"}
SAMPLE = {"port": 3000, "pids": 18244, "item": "old", "temp": "/tmp/burl-x/copy", "url": "https://example.com", "key": "/home/me/.ssh/k",
          "lease": "--force-with-lease=gh-pages:abc", "file": "./build.sh", "tool": "git", "width": 100}
ACTIONS = """command new_tab stop list pick trash copy_new copy_tree check_links process_info project_info use_runtime free_space
measure clear github_pages github_pages_wait start_docker find_program merge fork release bisect deploy rotate migrate container none""".split()
CHECKS = "http command files_exist last_step_ok free_space_up".split()
bad, lines = [], []
gate = b.Gate()


def commands(x):
    return [(sh, x[k]) for k in ("both", "sh", "pwsh") if k in x for sh in (("sh", "pwsh") if k == "both" else (k,))]


def check_step(where, x, known):
    if "do" in x and x["do"] not in ACTIONS:
        bad.append(f"{where}: unknown action {x['do']}")
    if "do" not in x and "repeat" not in x and not commands(x) and "skill" not in x and "command" not in x:
        bad.append(f"{where}: nothing to run")
    if ("sh" in x) != ("pwsh" in x) and "os" not in x and not where.startswith("errors"):
        bad.append(f"{where}: only one shell")
    names = known | set(x.get("let", {}))
    for part in x.get("if", "").split(" and "):
        if part and not COND.fullmatch(part):
            bad.append(f"{where}: cannot read `{part}`")
        elif part and part.split()[0].split(".")[0] not in names:
            bad.append(f"{where}: `{part}` uses a name nobody set")
    texts = [str(v) for k, v in x.items() if k in ("both", "sh", "pwsh", "ask", "command", "url", "text", "target", "source", "title", "glob", "makes", "undo", "expect")]
    texts += list(x.get("let", {}).values()) + x.get("drop", [])
    for t in texts:
        for n in HOLE.findall(t):
            if n.split(".")[0] not in names:
                bad.append(f"{where}: {{{n}}} is not set anywhere")
    for shell, text in commands(x):
        cmd = HOLE.sub(lambda m: quote(SAMPLE.get(m.group(1).split(".")[0], "name"), shell), text)
        lines.append((where, shell, cmd))
        level, add = gate.level(cmd, shell)
        said, flags = x.get("risk"), set(x.get("flags", []))
        own_folder = "{temp}" in text
        if said is None or (b.ORDER.index(level) > b.ORDER.index(said) and not own_folder):
            bad.append(f"{where} ({shell}): file says {said}, rules say {level}: {cmd}")
        if not set(add) <= flags:
            bad.append(f"{where} ({shell}): rules add {add}, file has {sorted(flags)}: {cmd}")
    if x.get("risk") == "H" and "ask" not in x:
        bad.append(f"{where}: hard to undo without a question")


ids = set()
for f in sorted((b.ROOT / "skills").glob("*/steps.toml")):
    d = tomllib.loads(f.read_text(encoding="utf-8"))
    ids.add(d["id"])
    if d["id"] != f.parent.name:
        bad.append(f"{f}: id and folder differ")
    if not (f.parent / "SKILL.md").exists():
        bad.append(f"{f.parent.name}: no SKILL.md")
    slots = d.get("slots", {})
    bad += [f"{d['id']}: slot {k} has unknown type {s['type']}" for k, s in slots.items() if s["type"] not in SLOT_TYPES]
    known = set(slots) | {"item", "temp", "picked", "first", "files", "pages", "downloads", "trash_name", "count"}
    for s in d["steps"]:
        known.add(s.get("save", "item"))
        check_step(f"{d['id']}/{s['id']}", s, known)
        if "repeat" in s and s["repeat"] not in [x["id"] for x in d["steps"]]:
            bad.append(f"{d['id']}/{s['id']}: repeats a step that is not there")
        if "through" in s and s["through"] not in [x["id"] for x in d["steps"]]:
            bad.append(f"{d['id']}/{s['id']}: missing end of repeat")
    for i, x in enumerate(d["done"]):
        if x["check"] not in CHECKS:
            bad.append(f"{d['id']}: unknown check {x['check']}")
        check_step(f"{d['id']}/done{i}", {"risk": "R", "do": "none", **x}, known)
    for i, x in enumerate(d["undo"]):
        check_step(f"{d['id']}/undo{i}", {"risk": "C", **x}, known)
        if "then" in x:
            check_step(f"{d['id']}/undo{i}/then", x["then"], known)
for c in b.load("skills/everyday.toml")["command"]:
    if c["id"] in ids:
        bad.append(f"{c['id']}: used twice")
    ids.add(c["id"])
    known = set(c.get("slots", {}))
    check_step(f"everyday/{c['id']}", c, known)
    if "prefer" in c:
        check_step(f"everyday/{c['id']}/prefer", {"risk": c["risk"], **{k: v for k, v in c["prefer"].items() if k != "program"}}, known)
    if c["risk"] == "C" and "undo" not in c and "makes" not in c and "do" not in c and c["id"] != "cancel-merge":
        bad.append(f"{c['id']}: changes something and says nothing about the way back")
for e in b.load("skills/errors.toml")["error"]:
    if e.get("skill", e.get("command", "free-port")) not in ids:
        bad.append(f"errors/{e['id']}: points at nothing")
    if "skill" not in e and "command" not in e:
        check_step(f"errors/{e['id']}", e, set(re.compile(e["pattern"]).groupindex))

if len(sys.argv) > 1:  # let PowerShell read every line without running it
    script = "$n = 0\n"
    for where, shell, cmd in lines:
        if shell == "pwsh":
            text = cmd.replace("'", "''")
            script += f"$e = $null; [void][System.Management.Automation.Language.Parser]::ParseInput('{text}', [ref]$null, [ref]$e); $n++; if ($e) {{ '{where}: ' + $e[0].Message }}\n"
    p = Path(tempfile.mkdtemp()) / "parse.ps1"
    p.write_text(script + '"$n PowerShell lines read"', encoding="utf-8")
    print(subprocess.run([sys.argv[1], "-NoProfile", "-File", p], capture_output=True, text=True).stdout.strip())
print("\n".join(bad) or f"{len(ids)} skills and commands, {len(lines)} lines, no problems")
sys.exit(1 if bad else 0)
