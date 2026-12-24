"""Run every fixture against the reference. `python reference-py/check.py`"""
import json, sys
import burl_ref as b

F = b.ROOT / "fixtures"
PROGRAMS = set("git ls cd pnpm npm node cargo docker find kill make sort who echo cat grep du df python3 rm ffmpeg magick".split())


def rows(name):
    for i, line in enumerate((F / name).read_text(encoding="utf-8").splitlines(), 1):
        if line.strip():
            yield i, json.loads(line)


def main():
    lib, gate, routes = b.library(), b.Gate(), b.load("skills/errors.toml")["error"]
    phrases = [p for s in lib for p in s["phrases"] if "{" not in p]
    bad, total = 0, 0

    def test(name, i, what, got, want):
        nonlocal bad, total
        total += 1
        if got != want:
            bad += 1
            print(f"{name}:{i}  {what!r}\n    want {want}\n    got  {got}")

    for i, r in rows("classify.jsonl"):
        test("classify", i, r["line"], b.classify(r["line"], PROGRAMS, phrases), r["expect"])
    for i, r in rows("match.jsonl"):
        test("match", i, r["say"], b.match(r["say"], lib), r["expect"])
    for i, r in rows("shortlist.jsonl"):
        got = b.shortlist(r["say"], lib)
        test("shortlist", i, r["say"], r["want"] in got or got, True)
    for i, r in rows("errors.jsonl"):
        test("errors", i, r["out"][:60], b.route_error(r["out"], r["exit"], r.get("os", "linux"), routes), r["expect"])
    for i, r in rows("answers.jsonl"):
        test("answers", i, r["said"][:60], b.read_answer(r["said"]), r["expect"])
    for i, r in rows("risk.jsonl"):
        win = r.get("shell") == "pwsh"
        home = "C:\\Users\\me" if win else "/home/me"
        cwd = r.get("cwd", home + ("\\code\\site" if win else "/code/site"))
        got = gate.level(r["run"], r.get("shell", "sh"), cwd, home, r.get("env"), r.get("exists", ()))
        test("risk", i, r["run"], got, (r["expect"], r.get("add", "")))
    for i, r in rows("taste.jsonl"):
        ev = [{"side": s, "day": -age} for s in ("for", "against") for age in r[s]]
        test("taste", i, r["name"], b.taste(ev, 0), r["expect"])
    for i, r in rows("mask.jsonl"):
        test("mask", i, r["expect"], b.mask("".join(r["parts"]), r.get("home", "/home/nobody"))[0], r["expect"])
    print(f"{total - bad} of {total} pass")
    return bad


sys.exit(1 if main() else 0)
