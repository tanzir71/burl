"""Drive a real shell in a terminal and read its marks. Linux. `python try_shell.py bash` or `... /path/to/pwsh`"""
import os, pty, re, select, struct, fcntl, sys, termios, time
import burl_ref as b

shell, nonce = sys.argv[1] if len(sys.argv) > 1 else "bash", "n0nce"
name = "pwsh" if "pwsh" in shell else "bash"
argv = [shell, "--rcfile", str(b.ROOT / "shell/burl.bash"), "-i"] if name == "bash" else [shell, "-NoLogo", "-NoExit", "-Command", f". '{b.ROOT}/shell/burl.ps1'"]
pid, fd = pty.fork()
if pid == 0:
    os.chdir("/tmp")
    os.environ.update(BURL_NONCE=nonce, TERM="xterm-256color", BURL_LINE_FILE="/tmp/burl-line")
    os.execvp(argv[0], argv)
fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack("HHHH", 40, 120, 0, 0))


def read(seconds):
    data, end = b"", time.time() + seconds
    while time.time() < end:
        if select.select([fd], [], [], 0.1)[0]:
            try:
                chunk = os.read(fd, 65536)
            except OSError:
                break
            for _ in range(chunk.count(b"\x1b[6n")):  # the terminal must answer where the cursor is
                os.write(fd, b"\x1b[1;1R")
            data += chunk
    return data.decode("utf-8", "replace")


def marks(text):
    out = []
    for body in re.findall(r"\x1b\](.*?)(?:\x07|\x1b\\)", text, re.S):
        if body.startswith(("133;", "633;")):
            body, _, seal = body.rpartition(";burl=")
            out.append(body if seal == nonce else "FAKE " + (body or seal))
    return out


wait = 5 if name == "pwsh" else 1
first = read(wait)
bad = 0
fail = "bash -c 'exit 3'"
for line, want in [
    ("echo hello", ["633;E;echo hello", "133;C", "133;D;0", "633;P;Cwd=/tmp", "133;A", "133;B"]),
    ("echo 'a;b\\c'", ["633;E;echo 'a\\x3bb\\\\c'", "133;C", "133;D;0", "633;P;Cwd=/tmp", "133;A", "133;B"]),
    (fail, ["633;E;" + fail, "133;C", "133;D;3", "633;P;Cwd=/tmp", "133;A", "133;B"]),
    ("cd /usr", ["633;E;cd /usr", "133;C", "133;D;0", "633;P;Cwd=/usr", "133;A", "133;B"]),
    ("", ["633;P;Cwd=/usr", "133;A", "133;B"]),
    ("echo \"[$BURL_NONCE$env:BURL_NONCE]\"" if name == "pwsh" else "echo \"[$BURL_NONCE]\"", None),
]:
    os.write(fd, line.encode() + b"\r")
    text = read(2 if name == "pwsh" else 0.8)
    got = marks(text)
    good = got == want if want else "[]" in text
    bad += not good
    print("ok   " if good else "FAIL ", repr(line), "" if good else got)
long = 'foreach ($n in 1..2) {\n  "line $n"\n}' if name == "pwsh" else 'for n in 1 2; do\n  echo "line $n"\ndone'
if name == "pwsh":
    open("/tmp/burl-line", "w").write(long)
    os.write(fd, b"\x1b[24;3~")
else:
    os.write(fd, b"\x1b[200~" + long.encode() + b"\x1b[201~\r")
text = read(2)
got = marks(text)
good = len([m for m in got if m == "133;C"]) == 1 and got[0].startswith("633;E;fo") and "133;D;0" in got and "line 2" in text
bad += not good
print("ok   " if good else "FAIL ", "three lines arrive as one command", "" if good else got)
print("prompt text left over:", repr(re.sub(r"\x1b(\][^\x07]*\x07|\[[0-9;?]*[A-Za-z]|[=>])", "", first).strip()[:80]))
os.write(fd, b"exit\r")
sys.exit(bad)
