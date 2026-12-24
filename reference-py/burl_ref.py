"""Reference for the parts of Burl that need no model. Python 3.11 or later, standard library only.

It shows what the rules mean and lets the fixtures prove they agree with each other. It is not a base to port
line by line: the app parses shell with tree-sitter-bash and with PowerShell's own parser, not with the small
splitter here.
"""
import json, math, re, tomllib
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parent.parent


def load(path):
    return tomllib.loads((ROOT / path).read_text(encoding="utf-8"))


# ---------------------------------------------------------------- 1. Command or request

PROSE = set("the a an my me this that these those is are was all every each please what which who where why how "
            "to in on of for from with it its something anything everything into and because whatever called named".split())
SLASH = ("fix skill undo explain taste learn forget memory sync split resume context compact model local usage trust "
         "redact").split()


def classify(line, programs, phrases=(), own_slash=()):
    """command, hint (a command that reads like a request), request, slash or empty."""
    line = line.strip()
    if not line:
        return "empty"
    words = line.split()
    first = words[0]
    if first.startswith("/") and first[1:] in (*SLASH, *own_slash):
        return "slash"
    rest = words
    while rest and re.match(r"^[A-Za-z_]\w*=", rest[0]):
        rest = rest[1:]
    if not rest:
        return "command"
    first = rest[0]
    shellish = bool(re.search(r"(^|\s)--?[A-Za-z]|[|<>;`]|&&|\$[\w({]|\*\.|(^|\s)\.{0,2}/|=\S", line))
    prose = not shellish and len(rest) >= 3 and any(w.lower().strip("?.,!") in PROSE for w in rest[1:])
    if first in programs:
        return "hint" if prose else "command"
    if re.search(r"[/\\]", first) or re.search(r"\.(exe|ps1|cmd|bat|sh)$", first, re.I) or first.startswith(("$", "&", "(", ".")):
        return "command"
    if any(match_phrase(p, line) is not None for p in phrases):
        return "request"
    if shellish or len(rest) == 1:
        return "command"
    if len(rest) == 2 and any(near(first, p) for p in programs):
        return "command"
    return "request"


def near(a, b):
    """One typing slip apart: a swap, or one letter added, lost or changed."""
    if a == b or min(len(a), len(b)) < 3:
        return False
    if len(a) == len(b):
        d = [i for i in range(len(a)) if a[i] != b[i]]
        return len(d) == 1 or (len(d) == 2 and d[1] == d[0] + 1 and a[d[0]] == b[d[1]] and a[d[1]] == b[d[0]])
    if abs(len(a) - len(b)) != 1:
        return False
    s, l = sorted((a, b), key=len)
    return any(l[:i] + l[i + 1:] == s for i in range(len(l)))


# ---------------------------------------------------------------- 2. Phrases

EXTS = "mov|mp4|m4v|avi|mkv|webm|png|jpg|jpeg|gif|webp|avif|heic|bmp|tiff|svg|wav|mp3|flac|m4a|ogg|pdf"
WORD = r"\"[^\"]+\"|'[^']+'|\S+"
TYPES = {
    "port": r"\d{2,5}", "int": r"\d{1,6}", "ext": EXTS, "path": WORD, "branch": r"[^\s\"']+",
    "new_branch": r"[^\s\"']+", "ref": r"[^\s\"']+", "program": r"[A-Za-z][\w.+-]*",
    "url": r"https?://\S+|localhost(?::\d+)?(?:/\S*)?|(?:[\w-]+\.)+[a-z]{2,}(?::\d+)?(?:/\S*)?",
    "text": r"\"[^\"]+\"|'[^']+'|.+",
}
LEAD = re.compile(r"^(?:(?:please|hey|hi|ok|okay|burl|just|now)[, ]+|(?:can|could|would|will) you (?:please )?|"
                  r"(?:i want to|i need to|i'd like to|help me|let's) )+", re.I)
TAIL = re.compile(r"(?:[ ,]+(?:please|for me|thanks|thank you|now|again))*[ .!?]*$", re.I)


def compile_phrase(phrase, slots):
    """(a|b) one of these, an empty side is allowed. [x] may be left out. {slot} takes a value of the slot's type.
    Every word brings the space before it along, so parts that are left out leave no gap."""
    toks = re.findall(r"\{[a-z_]+\}|[\[\]()|]|\s+|[^\s\[\](){}|]+", phrase)

    def seq(i, close, gap):
        """gap: whether the first word of this part needs a space before it"""
        sides, out, space = [], "", gap
        while i < len(toks):
            t = toks[i]
            i += 1
            if t in ("]", ")") and t == close:
                break
            if t == "|":
                sides.append(out)
                out, space = "", gap
            elif t.isspace():
                space = True
            elif t in "([":
                body, i = seq(i, ")" if t == "(" else "]", space)
                out += f"(?:{body})" + ("?" if t == "[" else "")
                space = False
            else:
                if t.startswith("{"):
                    name = t[1:-1]
                    s = slots.get(name, {"type": "text"})
                    body = "|".join(map(re.escape, s["choices"])) if s["type"] == "choice" else TYPES[s["type"]]
                    t = f"(?P<{name}>{body})"
                else:
                    t = re.escape(t)
                out += (" " if space else "") + t
                space = False
        sides.append(out)
        return "|".join(sides), i

    return re.compile("^" + seq(0, None, True)[0] + "$", re.I)


_cache = {}


def match_phrase(phrase, line, slots=None):
    slots = slots or {}
    key = (phrase, json.dumps(slots, sort_keys=True))
    rx = _cache.get(key) or _cache.setdefault(key, compile_phrase(phrase, slots))
    line = TAIL.sub("", LEAD.sub("", re.sub(r",(?= )", "", " ".join(line.split()))))
    m = rx.match(" " + line)
    if not m:
        return None
    got = {}
    for name, value in m.groupdict().items():
        if value is None:
            continue
        kind = slots.get(name, {}).get("type", "text")
        quoted = value[:1] in "\"'" and value[-1:] == value[:1]
        value = value[1:-1] if quoted else value
        if kind == "port" and not 1 <= int(value) <= 65535:
            return None
        if kind == "text" and not quoted and re.match(r"(?i)(the|my|all|every|this|that|a|an|some)\b", value):
            return None  # too vague to be a literal value, leave it to the model
        if kind == "path" and not quoted and value.lower() in PROSE:
            return None
        got[name] = int(value) if kind in ("port", "int") else value.lower() if kind in ("ext", "choice") else value
    return got


def library():
    out = []
    for f in sorted((ROOT / "skills").glob("*/steps.toml")):
        d = tomllib.loads(f.read_text(encoding="utf-8"))
        out.append({"id": d["id"], "title": d["title"], "phrases": d["phrases"], "slots": d.get("slots", {})})
    for c in load("skills/everyday.toml")["command"]:
        out.append({"id": c["id"], "title": c["title"], "phrases": c["phrases"], "slots": c.get("slots", {})})
    return out


def literal_words(phrase):
    return len(re.sub(r"\{[a-z_]+\}", " ", re.sub(r"\[[^\]]*\]", " ", phrase)).replace("|", " ").split())


def match(line, lib):
    """The skill whose phrase covers the whole line. Most fixed words wins. A tie goes to the model."""
    found = []
    for s in lib:
        best = None
        for p in s["phrases"]:
            got = match_phrase(p, line, s["slots"])
            if got is not None:
                score = (-sum(len(str(v)) for v in got.values()), literal_words(p))
                best = max(best, (score, got), key=lambda x: x[0]) if best else (score, got)
        if best:
            found.append((best[0], s["id"], best[1]))
    if not found:
        return None
    found.sort(key=lambda x: x[0], reverse=True)
    if len(found) > 1 and found[0][0] == found[1][0]:
        return None
    return {"skill": found[0][1], "slots": found[0][2]}


STOP = set("the a an my me this that is are to in on of for from with it i you please can could".split())


def words(text):
    return [re.sub(r"(ing|ed|es|s)$", "", w) or w for w in re.findall(r"[a-z0-9]+", text.lower()) if w not in STOP]


def shortlist(line, lib, n=5):
    """Skills to show the model when no phrase fits: shared words, rare words count for more."""
    docs = {s["id"]: set(words(s["title"] + " " + " ".join(s["phrases"]))) for s in lib}
    df = {}
    for d in docs.values():
        for w in d:
            df[w] = df.get(w, 0) + 1
    q = set(words(line))
    score = {k: sum(math.log(1 + len(docs) / df[w]) for w in q & d) for k, d in docs.items()}
    return [k for k in sorted(score, key=lambda k: (-score[k], k)) if score[k] > 0][:n]


# ---------------------------------------------------------------- 3. Known errors

def route_error(output, exit_code, os, routes):
    tail = "\n".join(output.splitlines()[-200:])
    for r in routes:
        if r.get("os") not in (None, os) or r.get("exit") not in (None, exit_code):
            continue
        m = re.search(r["pattern"], tail, re.I)
        if m:
            return {"id": r["id"], "slots": {k: v for k, v in m.groupdict().items() if v}}
    return None


# ---------------------------------------------------------------- 4. Reading what a small model wrote

def read_answer(text):
    """{'skill','slots'}, {'command'}, {'none': True}, {'done': True} or {'error'}."""
    text = re.sub(r"<think>.*?(</think>|$)", "", text, flags=re.S).strip()
    if not text:
        return {"error": "empty"}
    if text.strip("`. \n") == "DONE":
        return {"done": True}
    start = text.find("{")
    if start >= 0 and re.search(r"['\"]?skill['\"]?\s*:", text):
        obj = loose_json(text[start:])
        if isinstance(obj, dict) and "skill" in obj:
            name = obj["skill"]
            if name in (None, "none", "None", "null", ""):
                return {"none": True}
            slots = obj.get("slots")
            return {"skill": str(name).replace("_", "-"), "slots": slots if isinstance(slots, dict) else {}}
        return {"error": "bad json"}
    fences = re.findall(r"```[\w-]*\n(.*?)(?:```|$)", text, flags=re.S)
    if len(fences) > 1:
        return {"error": "more than one command"}
    body = fences[0] if fences else text
    lines = [re.sub(r"^(\$|PS[^>]*>|>)\s+", "", l).rstrip() for l in body.strip().splitlines()]
    lines = [l for l in lines if l.strip() and not l.lstrip().startswith("#")]
    if not fences:
        lines = [l.strip("`") for l in lines]
        if len(lines) > 1:
            return {"error": "no fence"}
    joined, keep = [], ""
    for l in lines:
        if l.endswith(("\\", "`", "|")):
            keep += l[:-1].rstrip() + (" | " if l.endswith("|") else " ")
        else:
            joined.append((keep + l.strip()) if keep else l.strip())
            keep = ""
    if keep:
        joined.append(keep.strip())
    if len(joined) != 1:
        return {"error": "more than one command" if joined else "empty"}
    return {"command": joined[0]}


def loose_json(s):
    depth, end, quote, prev = 0, None, None, ""
    for i, ch in enumerate(s):
        if quote:
            if ch == quote and prev != "\\":
                quote = None
        elif ch in "\"'":
            quote = ch
        elif ch == "{":
            depth += 1
        elif ch == "}":
            depth -= 1
            if depth == 0:
                end = i + 1
                break
        prev = ch
    s = s[:end] if end else s.rstrip().rstrip("`").rstrip() + "}" * depth
    for fix in (lambda x: x,
                lambda x: re.sub(r",\s*([}\]])", r"\1", x),
                lambda x: re.sub(r"\bNone\b", "null", re.sub(r"\bTrue\b", "true", re.sub(r"\bFalse\b", "false", x))),
                lambda x: re.sub(r"([{,]\s*)([A-Za-z_]\w*)\s*:", r'\1"\2":', x),
                lambda x: re.sub(r"'([^'\"]*)'", r'"\1"', x),
                lambda x: re.sub(r'(["\d}])\s+(")', r"\1, \2", x)):
        s = fix(s)
        try:
            return json.loads(s)
        except ValueError:
            pass
    return None


# ---------------------------------------------------------------- 5. Risk

ORDER = "RCHX"
UNKNOWN = "\x01"  # stands for a value that is only known once the line runs


class Gate:
    def __init__(self, rules=None):
        self.r = rules or load("rules/risk.toml")

    def level(self, command, shell="sh", cwd="/home/me/code/site", home="/home/me", env=None, exists=()):
        self.shell, self.cwd, self.home = shell, cwd, home
        self.env = {"HOME": home, "USERPROFILE": home, **(env or {})}
        self.exists = set(exists)
        try:
            level, add = self.line(command)
        except ValueError:
            level, add = "H", set()
        return level, "".join(sorted(add))

    def line(self, text):
        level, add, net = "R", set(), False
        for cmd, op in split_commands(text, self.shell):
            l, a = self.simple(cmd)
            name = self.name(cmd["words"][0]) if cmd["words"] else ""
            if op == "|" and net and name in self.r["interpreters"]:
                l, a = "H", a | {"N"}
            net = (net if op == "|" else False) or "N" in a
            level, add = max(level, l, key=ORDER.index), add | a
        return level, add

    def name(self, word):
        w = word if self.shell == "sh" else word.lower()
        w = re.split(r"[/\\]", w)[-1] if re.search(r"[/\\]", w) and not w.startswith(("./", "../", ".\\", "..\\")) else w
        if self.shell == "pwsh":
            w = self.r["aliases"].get(w, w)
            w = w[:-4] if w.endswith(".exe") and w != "curl.exe" else w
        return w

    def simple(self, cmd):
        level, add = "R", set()
        for inner in cmd["inner"]:
            l, a = self.line(inner)
            level, add = max(level, l, key=ORDER.index), add | a
        for kind, target in cmd["redirects"]:
            if target in ("/dev/null", "$null", "NUL"):
                continue
            l = "C" if kind == ">>" or target not in self.exists else "H"
            level = max(level, l, key=ORDER.index)
        ws = cmd["words"]
        while ws and re.match(r"^[A-Za-z_]\w*=", ws[0]):
            ws = ws[1:]
        if not ws:
            return level, add
        if ws[0] == "&":
            ws = ws[1:]
            if not ws or UNKNOWN in ws[0] or ws[0].startswith("$"):
                return "H", add
        if UNKNOWN in ws[0]:  # PowerShell starts a line with a value, such as (Get-Process).Count. In sh it names a program
            return (level if self.shell == "pwsh" else "H"), add
        name, args = self.name(ws[0]), ws[1:]
        if name in self.r["wrappers"]:
            if name in self.r["admin_wrappers"]:
                add |= {"P"}
            while args and (args[0].startswith("-") or re.match(r"^[A-Za-z_]\w*=", args[0]) or
                            (name in ("timeout", "nice") and re.match(r"^\d+\w?$", args[0]))):
                takes = args[0] in ("-u", "-I", "-n", "-P", "-g") and len(args) > 1
                args = args[2 if takes else 1:]
            if not args:
                return max(level, "C" if "P" in add else "R", key=ORDER.index), add
            l, a = self.simple({"words": args, "inner": [], "redirects": []})
            if name == "xargs" and l == "R" and self.name(args[0]) not in self.r["interpreters"]:
                l = "R"
            return max(level, l, key=ORDER.index), add | a
        if len(args) == 1 and args[0] in ("--version", "--help", "-h", "-V"):
            return level, add
        if name in ("bash", "sh", "zsh", "dash", "pwsh", "powershell", "cmd"):
            for i, x in enumerate(args[:-1]):
                if x.lower() in ("-c", "-lc", "-command", "/c"):
                    l, a = self.line(args[i + 1])
                    return max(level, l, key=ORDER.index), add | a
        rule = self.best(name, args)
        l = rule["level"] if rule else "H"
        add |= set(rule.get("add", [])) if rule else set()
        for up in self.r["raise"]:
            if self.hits(up["program"], name) and self.sub(up, args) is not None and self.raised(up, name, args):
                l = max(l, up["level"], key=ORDER.index)
                add |= set(up.get("add", []))
        recursive = any(self.has(name, args, f) for f in ("-R", "-r", "--recursive", "-recurse"))
        if rule and rule.get("targets") and (l == "H" or recursive or name in ("mv", "move-item", "trash", "rmdir", "gio")):
            if self.refused(name, args):
                l = "X"
        return max(level, l, key=ORDER.index), add

    @staticmethod
    def hits(names, name):
        return name in names or any(n.endswith("*") and name.startswith(n[:-1]) for n in names)

    def plain(self, args):
        out, skip = [], False
        for a in args:
            if skip:
                skip = False
            elif a in ("-C", "-c", "--git-dir", "--work-tree", "--context", "-R", "--repo") and not out:
                skip = True
            elif not a.startswith("-") or a == "--":
                out.append(a)
        return out

    def sub(self, rule, args):
        if "sub" not in rule:
            return 0
        raw, plain = " ".join(args), " ".join(self.plain(args))
        best = None
        for s in rule["sub"]:
            hay = raw if s.startswith("-") else plain
            if " -" in s:  # such as `restore --staged`
                a, b = s.split(" ", 1)
                ok = plain.split(" ")[0] == a and any(x == b or (b in ("-d", "-m", "-a") and x == b) for x in args)
            else:
                ok = hay == s or hay.startswith(s + " ")
            if ok:
                best = max(best or 0, len(s.split()) * 10 + (5 if " -" in s else 0))
        return best

    def best(self, name, args):
        top = None
        for i, r in enumerate(self.r["rule"]):
            if not self.hits(r["program"], name):
                continue
            s = self.sub(r, args)
            if s is None:
                continue
            if "if_flags" in r:
                if not any(self.has(name, args, f) for f in r["if_flags"]):
                    continue
                s += 3
            if r.get("bare"):
                if len(self.plain(args)) != 1:
                    continue
                s += 3
            key = (s, name in r["program"], -i)
            if top is None or key > top[0]:
                top = (key, r)
        return top[1] if top else None

    def has(self, name, args, flag):
        return self.at(name, args, flag) is not None

    def at(self, name, args, flag):
        for i, a in enumerate(args):
            if self.shell == "pwsh" and "-" in name[1:]:
                if a.startswith("-") and len(a) > 1 and (flag.lower().startswith(a.lower().split(":")[0])):
                    return i
            elif a == flag or (flag.startswith("--") and a.startswith(flag + "=")):
                return i
            elif (re.fullmatch(r"-[A-Za-z]", flag) and re.fullmatch(r"-[A-Za-z]{2,}", a)
                  and name not in self.r["long_dash"] and flag[1] in a):
                return i
        if name == "tar" and args and flag == "-t" and re.fullmatch(r"[a-zA-Z]+", args[0]) and "t" in args[0]:
            return 0
        return None

    def raised(self, up, name, args):
        low = [a.lower() for a in args]
        if any(u in args or u.lower() in low for u in up.get("unless", [])):
            return False
        for f in up["flags"]:
            if f == "*":
                return True
            i = self.at(name, args, f)
            if i is None:
                continue
            value = args[i + 1] if i + 1 < len(args) else ""
            if value in up.get("unless_value", []):
                continue
            if "values" in up and value.lower() not in [v.lower() for v in up["values"]]:
                continue
            return True
        return False

    def refused(self, name, args):
        flags_with_value = ("-filter", "-include", "-exclude", "-destination", "-erroraction")
        targets, skip = [], False
        for a in args:
            if skip:
                skip = False
            elif a.lower() in flags_with_value:
                skip = True
            elif a.startswith("-") and len(a) > 1:
                continue
            else:
                targets.append(a)
        if name in ("chmod",):
            targets = targets[1:]
        if name == "gio":
            targets = targets[1:]
        if name in ("mv", "move-item"):
            targets = targets[:-1] or targets
        return any(self.bad_target(t) for t in targets)

    def bad_target(self, t):
        def var(m):
            return self.env.get(m.group(1) or m.group(2) or m.group(3), "")
        t = re.sub(r"\$env:(\w+)|\$\{(\w+)[^}]*\}|\$(\w+)", var, t)
        if t.strip() == "" or UNKNOWN in t:
            return True
        win = bool(re.match(r"^[A-Za-z]:", self.cwd))
        fold = (lambda p: p.replace("\\", "/").lower()) if win else (lambda p: p)
        t, cwd, home = fold(t), fold(self.cwd), fold(self.home)
        t = home + t[1:] if t == "~" or t.startswith("~/") else t
        star = bool(re.search(r"(^|/)(\*|\.\*|\{\*,\.\*\})$", t))
        t = re.sub(r"(^|/)(\*|\.\*|\{\*,\.\*\})$", r"\1", t) or "."
        drive = cwd[:2] if win else ""
        full = t if re.match(r"^[a-z]:", t) and win else (drive + t if t.startswith("/") else cwd + "/" + t)
        parts = []
        for p in full[2:].split("/") if win else full.split("/"):
            if p == "..":
                parts = parts[:-1]
            elif p not in ("", "."):
                parts.append(p)
        path = (full[:2] if win else "") + "/" + "/".join(parts)
        if not parts or path == home:
            return True
        if any(path == fold(s) or (path.startswith(fold(s) + "/") and fold(s) not in ("/opt", "/var", "c:/users"))
               for s in self.r["refuse"]["system"]):
            return not path.startswith(("/var/folders", "/usr/local/")) and not path.startswith(home + "/")
        if cwd == path:
            return not star
        return cwd.startswith(path + "/")


def split_commands(text, shell):
    """[(command, operator before it)]. Good enough for the fixtures, not for real use."""
    out, words, cur, inner, redirects = [], [], None, [], []
    op, i, n = "", 0, len(text)

    def flush():
        nonlocal words, inner, redirects
        if words or inner or redirects:
            out.append(({"words": words, "inner": inner, "redirects": redirects}, op))
        words, inner, redirects = [], [], []

    def end_word():
        nonlocal cur
        if cur is not None:
            if redirects and redirects[-1][1] is None:
                redirects[-1] = (redirects[-1][0], cur)
            else:
                words.append(cur)
        cur = None

    def block(i, a, b):
        depth, j = 1, i
        while j < n and depth:
            if text[j] in "\"'":
                q = text[j]
                j += 1
                while j < n and text[j] != q:
                    j += 1
            depth += (text[j:j + 1] == a) - (text[j:j + 1] == b)
            j += 1
        if depth:
            raise ValueError("unclosed")
        return text[i:j - 1], j

    esc = "\\" if shell == "sh" else "`"
    while i < n:
        ch = text[i]
        if ch in "\"'":
            j, buf = i + 1, ""
            while True:
                if j >= n:
                    raise ValueError("unclosed quote")
                if text[j] == ch:
                    if shell == "pwsh" and text[j + 1:j + 2] == ch:
                        buf += ch
                        j += 2
                        continue
                    break
                if ch == '"' and text[j] == esc and j + 1 < n:
                    buf += text[j + 1]
                    j += 2
                    continue
                if ch == '"' and text.startswith("$(", j):
                    body, j = block(j + 2, "(", ")")
                    if not re.fullmatch(r"\s*\$[\w:.]+\s*", body):
                        inner.append(body)
                    buf += UNKNOWN
                    continue
                buf += text[j]
                j += 1
            cur = (cur or "") + buf
            i = j + 1
        elif ch == esc and i + 1 < n:
            cur = (cur or "") + text[i + 1]
            i += 2
        elif text.startswith("$(", i) or text.startswith("@(", i) or (ch == "(" and shell == "pwsh"):
            skip = 1 if ch == "(" else 2
            body, i = block(i + skip, "(", ")")
            if not re.fullmatch(r"\s*\$[\w:.]+\s*|\s*['\"\d].*", body, re.S):
                inner.append(body)
            cur = (cur or "") + UNKNOWN
        elif ch == "`" and shell == "sh":
            j = text.index("`", i + 1)
            inner.append(text[i + 1:j])
            cur = (cur or "") + UNKNOWN
            i = j + 1
        elif ch == "{" and shell == "pwsh" and text[i - 1:i] != "$":
            body, i = block(i + 1, "{", "}")
            if text[max(0, i - len(body) - 3):i].startswith("@") or re.match(r"^\s*[\[$]", body):
                # a value, not commands. Only calls in brackets inside it can run something
                inner += [m for m in re.findall(r"\(([A-Za-z]+-[A-Za-z]+ [^()]*)\)", body)]
            else:
                inner.append(body)
            cur = UNKNOWN
        elif ch in " \t":
            end_word()
            i += 1
        elif ch in "|&;\n":
            two = text[i:i + 2]
            if shell == "pwsh" and ch == "&" and two != "&&" and not words and cur is None:
                words.append("&")  # the call operator
                i += 1
                continue
            end_word()
            flush()
            op = "|" if two not in ("||",) and ch == "|" else ";"
            i += 2 if two in ("&&", "||") else 1
        elif ch in "<>" or (ch.isdigit() and cur is None and text[i + 1:i + 2] == ">"):
            m = re.match(r"\d?(>>|>|<<<|<<|<)(&\d)?", text[i:])
            end_word()
            if m.group(1).startswith(">") and not m.group(2) and not text[i:].startswith("2>"):
                redirects.append((m.group(1), None))
            elif not m.group(2):
                j = i + len(m.group(0))
                m2 = re.match(r"\s*\S+", text[j:])
                i = j + (len(m2.group(0)) if m2 else 0)
                continue
            i += len(m.group(0))
        elif ch == "#" and cur is None:
            break
        else:
            cur = (cur or "") + ch
            i += 1
    end_word()
    flush()
    return out


# ---------------------------------------------------------------- 6. Taste

HALF_LIFE = 180


def taste(events, today):
    """events: [{'side': 'for' or 'against', 'day': n, 'computer': name}]. Days are plain numbers here."""
    w = {"for": 0.0, "against": 0.0}
    raw = {"for": 0, "against": 0}
    for e in events:
        w[e["side"]] += 0.5 ** ((today - e["day"]) / HALF_LIFE)
        raw[e["side"]] += 1
    score = (w["for"] + 1) / (w["for"] + w["against"] + 2)
    f, a = round(w["for"], 6), round(w["against"], 6)
    if min(f, a) >= 2:
        status = "conflict"
    elif f >= 4 and round(score, 4) >= 0.80:
        status = "active"
    elif f >= 2 and score > 0.5:
        status = "hint"
    else:
        status = "none"
    return {"score": round(score, 2), "status": status}


# ---------------------------------------------------------------- 7. Hiding secrets

MASKS = [
    ("a private key", r"-----BEGIN [A-Z ]*PRIVATE KEY-----.*?(?:-----END [A-Z ]*PRIVATE KEY-----|$)"),
    ("a value", r"(?i)\b(?:[A-Z0-9_]*(?:SECRET|TOKEN|PASSWORD|PASSWD|API_?KEY|PRIVATE_KEY|ACCESS_KEY)[A-Z0-9_]*)\s*[=:]\s*(\"[^\"]*\"|'[^']*'|[^\s\"']+)"),
    ("a token", r"\b(?:gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|sk-(?:or-v1-|ant-|proj-)?[A-Za-z0-9_-]{16,}|"
                r"xox[abpr]-[\w-]{10,}|AKIA[0-9A-Z]{16}|AIza[\w-]{30,}|npm_[A-Za-z0-9]{30,}|hf_[A-Za-z0-9]{20,}|"
                r"eyJ[\w-]{8,}\.[\w-]{8,}\.[\w-]{8,})"),
    ("a password", r"(?<=://)[^\s:/@]+:[^\s@/]+(?=@)"),
    ("a password", r"(?i)(?<=bearer )[\w.~+/-]{12,}=*"),
    ("an email", r"\b[\w.+-]+@[\w-]+(?:\.[\w-]+)+\b"),
]


def mask(text, home):
    hidden = []
    for what, rx in MASKS:
        def sub(m):
            hidden.append(what)
            if m.lastindex:
                return m.group(0)[:m.start(1) - m.start(0)] + f"[{what}]"
            return f"[{what}]"
        text = re.sub(rx, sub, text, flags=re.S if "PRIVATE KEY" in rx else 0)
    for h in {home, home.replace("\\", "/"), home.replace("\\", "\\\\")}:
        if h and h.lower() in text.lower():
            hidden.append("a home folder")
            text = re.sub(re.escape(h), "~", text, flags=re.I)
    return text, hidden
