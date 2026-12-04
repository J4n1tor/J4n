#!/usr/bin/env python3
"""Record one live take of J4n in the desktop app, on a headless output of the desktop, and keep it whatever happens.

    take.py home                         make (or refresh) the demo home
    take.py run SPEC [--ocr] [--rehearse|--dry]  one take of a demo's spec (takes/*.toml); run it under a memory cap:
                                         CAPPED_MEM=2G capped python3 scripts/brand/demo/take.py run takes/x1-gate.toml
    take.py prepare SPEC                 for a spec with `[project] trusted = true` (X7): an empty folder `takes/<demo>-p<k>`
                                         and the one command the operator types to trust it; `run` takes the oldest one
                                         not used yet and refuses unless its trust mark holds (`j4n trust-folder --status`)
    take.py ocr MP4                      the frame check of a kept take (every 10th frame read by tesseract)

A take is the real app (`j4n-app`) attached to a real `j4n serve` in a fresh project of the demo home, with the real doers
the spec names. The script types the spec's lines with `wtype` into the app (after checking the app has the keys), presses a
card only when it is the card the spec names (Tab first, then its key), and watches J4n's Log and open questions as a client of
the data socket, read only. A beat not seen in its time fails the take. Every take is kept, failed ones included:
`<takes>/<folder>/<n>.mkv` (the raw capture), `<n>-<ok|fail>.mp4` (1x, with the capture's clock in a corner), `<n>-<ok|fail>.md`
(the note), a row in `<takes>/INDEX.md` and one in `<takes>/SPEND.tsv`. A dry spec's take is named `dry-<n>`.

It never answers J4n's questions through the socket, never presses a card the spec does not name, and never presses a trust
card: a take that meets one stops and says so. It never runs a command through the compositor; it creates and removes the
headless output, moves, focuses and fullscreens the app's window, parks the pointer in a corner of that output, and
gives the operator's focus and pointer back at the end.

Environment (nothing personal is written in this file):
  J4N_DEMO_HOME        the demo home, HOME and J4N_HOME of the take (default /var/tmp/j4n-demo)
  J4N_DEMO_TAKES       the takes folder (default ~/Videos/j4n-demo-takes)
  J4N_DEMO_CLAUDE_TOKEN_FILE   a file holding a `claude setup-token`; read into `j4n serve`'s environment only, as
                       CLAUDE_CODE_OAUTH_TOKEN, and only for a spec whose doers include claude
  J4N_DEMO_TYPESAFE_KEY_FILE   optional: a file holding the TypeSafe key, read into `j4n serve`'s environment only
  J4N_DEMO_USAGE_CMD   a command that prints `5h <fraction> 7d <fraction>` for the claude account
  J4N_DEMO_DENY        optional: a file of terms (one a line) the frame check looks for
  J4N_DEMO_PI_AUTH     for a spec with `pi_login = true`: pi's own sign-in file (its `auth.json`), read only; a copy of it alone (0600)
                       is put in the demo home's `.pi/agent/` for the take and removed at the end. pi's folder is
                       `$HOME/.pi/agent` unless PI_CODING_AGENT_DIR names another; J4n's pi row passes no such variable, so pi
                       under the demo HOME looks in that demo-only folder, and the real `~/.pi` is never written
  J4N_DEMO_BAR_TOGGLE  the desktop's switch for its bar (`<cmd> on` hides it, `<cmd> off` shows it), run around the take
  J4N_DEMO_BAR_FLAG    the file that exists while that bar is hidden (a bar hidden already is left so)
  J4N_DEMO_JEV_KEY_FROM  the TypeSafe key J4n keeps for the operator (default ~/.j4n/keys/typesafe): `take.py home` copies it, never
                       printed, into the demo home's key store as J4n keeps keys (`.j4n/keys/<connector>`, 0600 in a 0700 folder),
                       under `typesafe` and `jev` as the operator's own store holds it, so Jev is the demo home's Decider
Needs: hyprctl (a Lua config), wf-recorder, wtype, grim, ffmpeg, ffprobe, git, python3 >= 3.11; tesseract for `ocr`.
"""

from __future__ import annotations

import argparse
import difflib
import datetime as dt
import json
import os
import re
import shlex
import shutil
import signal
import socket
import subprocess
import sys
import threading
import time
import tomllib
from pathlib import Path

HERE = Path(__file__).resolve().parent
DEMO_HOME = Path(os.environ.get("J4N_DEMO_HOME", "/var/tmp/j4n-demo"))
TAKES = Path(os.environ.get("J4N_DEMO_TAKES", "~/Videos/j4n-demo-takes")).expanduser()
WHO = ["-c", "user.name=demo", "-c", "user.email=demo@example.com"]
JEV_USD_PER_TOKEN = 0.042 / 1e6  # J4n's assumed TypeSafe price
JEV_STOP_USD = 0.50  # a take stops past this much Jev spend (no cap in the core yet)
MIN_MEM_MB = 2500  # the memory gate before a take
# The app's GPU allocations (the Vulkan swapchain, its first textures) fail with ERROR_OUT_OF_DEVICE_MEMORY when the
# machine's *free* memory is low, whatever the take's cap: the starts that died had MemFree at 236 and 580 MB with 3 GB available,
# and none of them came near the scope's MemoryMax (memory.events `max 0`). So before each start the page cache is made to give
# back room: a child touches a balloon of memory and exits, and the start finds that much free.
FREE_MB = 1200
BALLOON_MAX_MB = 1500
BALLOON = "import sys; b = bytearray(int(sys.argv[1]) << 20)\nfor i in range(0, len(b), 4096): b[i] = 1"
# The desktop's bar is a top-layer surface on every output, the take's headless one too; it fades under a fullscreen
# window only when the shell sees the fullscreen, and once (dry take 19) it covered the app's header. The take hides it with
# the desktop's own switch and gives it back at the end.
# The switch and its flag are named by the desktop, not here: J4N_DEMO_BAR_TOGGLE (a command taking `on` and `off`, `on` hiding
# the bar) and J4N_DEMO_BAR_FLAG (the file that exists while the bar is hidden); unset, the bar is left alone and only checked.
BAR_TOGGLE = os.environ.get("J4N_DEMO_BAR_TOGGLE", "")
BAR_FLAG = Path(os.environ.get("J4N_DEMO_BAR_FLAG", "/nonexistent")).expanduser()
MAX_5H, MAX_WEEK = 0.85, 0.90
CARD_GRACE = 2.0  # seconds an ask no step names may stay open before it fails the take (a rule's answer takes ms)

# The demo home's settings: the data socket on, no setup card, the Gate's yes to edits and tests inside the project, the jev
# pack on (its connectors are made only once a key is given). A spec's `[settings]` go in `take.toml` beside them; an id set twice
# in one layer is refused by the core, so the home's file leaves out, for the take, the ids the spec sets.
HOME_SETTINGS = {"wire.on": True, "setup.card": False, "approval.inside": "on"}
HOME_ENABLE = """[[enable]]
id = "jev"
on = true
"""
# pi in the demo home: the take's thinking level (pi's row passes none), the provider of its sign-in
PI_SETTINGS = {"defaultProvider": "openrouter", "defaultThinkingLevel": "low"}


def settings_toml(values: dict, enable: str = "") -> str:
    return "api = 1\n" + "".join(f'[[setting]]\nid = "{k}"\nvalue = {json.dumps(v)}\n' for k, v in values.items()) + enable
GITCONFIG = "[user]\n\tname = demo\n\temail = demo@example.com\n[init]\n\tdefaultBranch = main\n"


def say(msg: str) -> None:
    print(f"[take {time.strftime('%H:%M:%S')}] {msg}", flush=True)


def run(*cmd: str, check: bool = False, **kw) -> subprocess.CompletedProcess:
    return subprocess.run(list(cmd), capture_output=True, text=True, check=check, **kw)


# ---------------------------------------------------------------- the demo home


def make_home() -> None:
    """The demo home: HOME and J4N_HOME of every take, under a neutral path, readable by the operator alone."""
    DEMO_HOME.mkdir(parents=True, exist_ok=True)
    DEMO_HOME.chmod(0o700)
    for d in (DEMO_HOME / ".j4n" / "settings", DEMO_HOME / "takes"):
        d.mkdir(parents=True, exist_ok=True)
    (DEMO_HOME / ".gitconfig").write_text(GITCONFIG)
    # Claude Code's own state, empty: the box binds a program's login folders (`~/.claude`, `~/.claude.json`) writable only
    # when they exist. GUESS that claude needs them: dry take 3 still hung with them made (the cause was the wrapper, below), and dry take 8
    # ran with them. No sign-in is kept there; the token comes in the environment
    (DEMO_HOME / ".claude").mkdir(exist_ok=True)
    if not (DEMO_HOME / ".claude.json").exists():
        (DEMO_HOME / ".claude.json").write_text("{}\n")
    (DEMO_HOME / ".j4n" / "settings" / "demo.toml").write_text(settings_toml(HOME_SETTINGS, HOME_ENABLE))
    say(f"jev key: {copy_jev_key()}")
    say(f"demo home ready: {DEMO_HOME}")


def write_secret(path: Path, value: str) -> None:
    """`value` into `path` as J4n keeps a key: the folder 0700, a file 0600 beside it renamed over it."""
    path.parent.mkdir(parents=True, exist_ok=True)
    path.parent.chmod(0o700)
    tmp = path.parent / f".{path.name}.{os.getpid()}.new"
    fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
    with os.fdopen(fd, "w") as f:
        f.write(value)
    tmp.replace(path)


def copy_jev_key() -> str:
    """The operator's TypeSafe key, kept by J4n in their own home, copied into the demo home's key store; what is said
    is where it went, never the key."""
    src = Path(os.environ.get("J4N_DEMO_JEV_KEY_FROM", "~/.j4n/keys/typesafe")).expanduser()
    if not src.is_file():
        return f"none at {src}: the demo home has no Decider"
    if src.stat().st_mode & 0o077:
        raise SystemExit(f"{src} is readable by others: not copied")
    value = src.read_text().strip()
    keys = DEMO_HOME / ".j4n" / "keys"
    for name in ("typesafe", "jev"):
        write_secret(keys / name, value)
    return f"copied into {keys} as typesafe and jev (0600)"


# ---------------------------------------------------------------- the data socket (read only)


class Watch(threading.Thread):
    """A client of the served project's data socket: the Log's events and the open questions, nothing sent but watches."""

    def __init__(self, stem: str, topics: list[str] | None = None) -> None:
        super().__init__(daemon=True)
        self.events: list[dict] = []
        self.asks: list[dict] = []
        self.topics: list[dict] = []  # every message of the other watched topics (`chats`, `tasks`, `usage`, `busy`), as it came
        self.hello: dict = {}
        self.lock = threading.Lock()
        self.closed = False
        key = Path(stem + ".key").read_text().strip()
        self.sock = socket.socket(socket.AF_UNIX)
        self.sock.connect(stem + ".sock")
        self.r, self.w = self.sock.makefile("r"), self.sock.makefile("w")
        self.send({"t": "hello", "api": 1, "client": "take.py", "key": key})
        self.hello = json.loads(self.r.readline())
        if self.hello.get("t") != "hello":
            raise SystemExit(f"the data socket refused the hello: {self.hello.get('why', self.hello.get('t'))}")
        self.send({"t": "watch", "id": 1, "topic": "log", "from": 0})
        self.send({"t": "watch", "id": 2, "topic": "asks"})
        for i, topic in enumerate(topics or [], 3):
            self.send({"t": "watch", "id": i, "topic": topic})

    def send(self, msg: dict) -> None:
        self.w.write(json.dumps(msg) + "\n")
        self.w.flush()

    def run(self) -> None:
        for line in self.r:
            try:
                m = json.loads(line)
            except ValueError:
                continue
            with self.lock:
                if m.get("t") == "events":
                    self.events += m.get("events", [])
                elif m.get("t") == "asks":
                    self.asks = m.get("open", [])
                else:
                    self.topics.append({"at": round(time.time(), 2), **m})
        self.closed = True

    def snapshot(self) -> tuple[list[dict], list[dict]]:
        with self.lock:
            return list(self.events), list(self.asks)


def effect_of(ask: dict) -> str:
    v = ask.get("view", {})
    return v.get("effect") or v.get("question", "")


def is_trust(ask: dict) -> bool:
    v = ask.get("view", {})
    return "trust" in (v.get("effect", "") + " " + v.get("question", "")).lower()


def matches(event: dict, kind: str, where: dict) -> bool:
    if not re.search(kind, event.get("kind", "")):
        return False
    data = event.get("data") or {}
    return all(re.search(str(rx), str(data.get(k, event.get(k, "")))) for k, rx in where.items())


def jev_usd(events: list[dict]) -> tuple[int, float]:
    tokens = 0
    for e in events:
        d = e.get("data") or {}
        who = f"{d.get('answerer', '')} {d.get('by', '')} {e.get('by', '')}"
        if "jev" in who:
            tokens += int(d.get("tokens_in") or 0) + int(d.get("tokens_out") or 0)
    return tokens, tokens * JEV_USD_PER_TOKEN


def doer_usd(events: list[dict]) -> dict[str, float]:
    """The $ each doer reported for its turns (`run.metrics`), by the doer its task started on."""
    doer_of = {e.get("task"): (e.get("data") or {}).get("doer", "") for e in events if e.get("kind") == "task.started"}
    out: dict[str, float] = {}
    for e in events:
        if e.get("kind") == "run.metrics":
            usd = (e.get("data") or {}).get("usd")
            if isinstance(usd, (int, float)):
                d = doer_of.get(e.get("task"), "?")
                out[d] = out.get(d, 0.0) + float(usd)
    return out


# ---------------------------------------------------------------- the desktop


def hypr_json(what: str):
    return json.loads(run("hyprctl", what, "-j").stdout or "null")


def dispatch(lua: str) -> str:
    """A Lua dispatch (a Lua config refuses the classic words); its reply is kept."""
    return (run("hyprctl", "dispatch", lua).stdout or "").strip()


def window_of(pid: int) -> dict | None:
    return next((c for c in hypr_json("clients") or [] if c.get("pid") == pid), None)


class Desktop:
    """The headless output the take is recorded on, and the operator's focus, given back at the end."""

    def __init__(self) -> None:
        self.output = ""
        focused = next((m for m in hypr_json("monitors") or [] if m.get("focused")), {})
        self.mon, self.ws = focused.get("name", ""), str(focused.get("activeWorkspace", {}).get("id", ""))
        self.win = (hypr_json("activewindow") or {}).get("address")
        self.cursor = run("hyprctl", "cursorpos").stdout.replace(" ", "").strip()
        self.log: list[str] = []
        self.bar_hidden = False

    def hide_bar(self) -> None:
        """The desktop's bar off for the take, by its own switch; left alone when it is off already."""
        if not BAR_TOGGLE or not shutil.which(BAR_TOGGLE):
            self.log.append("bar: no switch named (J4N_DEMO_BAR_TOGGLE), only checked")
            return
        if BAR_FLAG.exists():
            self.log.append("bar: already off")
            return
        run(BAR_TOGGLE, "on")
        self.bar_hidden = True
        self.log.append(f"bar: hidden for the take ({BAR_TOGGLE} on)")

    def bar_shown(self) -> list[str]:
        """The bar surfaces that reach into the take's output (a hidden bar is parked above it)."""
        mon = next((m for m in hypr_json("monitors") or [] if m["name"] == self.output), None)
        if not mon:
            return []
        mx, my = mon["x"], mon["y"]
        mw, mh = mon["width"] / mon["scale"], mon["height"] / mon["scale"]
        out = []
        for level, ls in ((hypr_json("layers") or {}).get(self.output, {}).get("levels", {})).items():
            for l in ls:
                if "bar" not in l.get("namespace", ""):
                    continue
                if l["x"] < mx + mw and l["x"] + l["w"] > mx and l["y"] < my + mh and l["y"] + l["h"] > my:
                    out.append(f"{l['namespace']} at {l['x']},{l['y']} {l['w']}x{l['h']} (level {level})")
        return out

    def create(self, mode: str, scale: float) -> dict:
        before = {m["name"] for m in hypr_json("monitors all") or []}
        run("hyprctl", "output", "create", "headless", check=True)
        time.sleep(0.4)
        new = sorted({m["name"] for m in hypr_json("monitors all") or []} - before)
        if not new:
            raise Failed("no headless output appeared")
        self.output = new[0]
        r = run("hyprctl", "eval", f"hl.monitor({{ output = '{self.output}', mode = '{mode}', position = 'auto', scale = {scale} }})")
        self.log.append(f"monitor rule: {(r.stdout + r.stderr).strip() or 'ok'}")
        time.sleep(0.6)
        self.log.append(f"focus monitor: {dispatch(f'hl.dsp.focus({{ monitor = \"{self.output}\" }})') or 'ok'}")
        mon = next((m for m in hypr_json("monitors") or [] if m["name"] == self.output), None)
        if not mon:
            raise Failed(f"the output {self.output} is not listed after its rule")
        return mon

    def restore(self) -> None:
        if self.bar_hidden:
            run(BAR_TOGGLE, "off")
            self.log.append(f"bar: given back ({BAR_TOGGLE} off)")
            self.bar_hidden = False
        if self.output:
            run("hyprctl", "output", "remove", self.output)
            self.log.append(f"removed {self.output}")
        if self.mon:
            dispatch(f'hl.dsp.focus({{ monitor = "{self.mon}" }})')
        if self.ws:
            dispatch(f'hl.dsp.focus({{ workspace = "{self.ws}" }})')
        if self.win:
            dispatch(f'hl.dsp.focus({{ window = "address:{self.win}" }})')
        if re.fullmatch(r"-?\d+,-?\d+", self.cursor):
            x, y = self.cursor.split(",")
            dispatch(f"hl.dsp.cursor.move({{ x = {x}, y = {y} }})")

    def park_cursor(self, mon: dict) -> None:
        """The pointer out of the frame: focusing the output put it in its middle, so it goes to the bottom right corner,
        where the arrow is drawn off the output."""
        x = int(mon["x"] + mon["width"] / mon["scale"]) - 1
        y = int(mon["y"] + mon["height"] / mon["scale"]) - 1
        self.log.append(f"cursor parked: {dispatch(f'hl.dsp.cursor.move({{ x = {x}, y = {y} }})') or 'ok'} at {run('hyprctl', 'cursorpos').stdout.strip()}")


def locked() -> bool:
    return run("pgrep", "-x", "hyprlock").returncode == 0


# ---------------------------------------------------------------- the take


class Failed(Exception):
    """The take failed: the reason goes into its note."""

    @staticmethod
    def at(why: str) -> str:
        raise Failed(why)


def mem_available_mb() -> int:
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemAvailable:"):
            return int(line.split()[1]) // 1024
    return 0


def mem_free_mb() -> int:
    for line in Path("/proc/meminfo").read_text().splitlines():
        if line.startswith("MemFree:"):
            return int(line.split()[1]) // 1024
    return 0


def make_room(need_mb: int = FREE_MB) -> str:
    """Free memory for the app's GPU surface: a balloon touched and let go when less than `need_mb` is free."""
    free = mem_free_mb()
    if free >= need_mb:
        return f"free {free} MB"
    # once the balloon is let go the cache refills at once, so one balloon may leave less than `need_mb` free (take x1-1: 1171 MB
    # after a 1205 MB balloon, and that start died): a second, larger one is blown then
    said = []
    for extra in (300, 700):
        size = min(BALLOON_MAX_MB, need_mb - free + extra)
        run(sys.executable, "-I", "-c", BALLOON, str(size))
        said.append(f"{mem_free_mb()} MB after a {size} MB balloon")
        if mem_free_mb() >= need_mb:
            break
    return f"free {free} MB, " + ", then ".join(said)


def usage() -> tuple[float, float] | None:
    cmd = os.environ.get("J4N_DEMO_USAGE_CMD")
    if not cmd:
        return None
    out = run(*shlex.split(cmd)).stdout
    m = re.search(r"5h\s+([0-9.]+)\s+7d\s+([0-9.]+)", out)
    return (float(m.group(1)), float(m.group(2))) if m else None


def vmhwm_kb(pid: int | None) -> int:
    try:
        for line in Path(f"/proc/{pid}/status").read_text().splitlines():
            if line.startswith("VmHWM:"):
                return int(line.split()[1])
    except (OSError, TypeError):
        pass
    return 0


def tree_pids(pid: int) -> list[int]:
    out, todo = [], [pid]
    while todo:
        p = todo.pop()
        out.append(p)
        try:
            kids = Path(f"/proc/{p}/task/{p}/children").read_text().split()
        except OSError:
            kids = []
        todo += [int(k) for k in kids]
    return out


def next_number(folder: Path, dry: bool) -> int:
    pat = re.compile(r"^(?:dry-)?(\d+)[-.]" if dry else r"^(\d+)[-.]")
    seen = [int(m.group(1)) for f in folder.glob("*") if (m := pat.match(f.name))]
    return max(seen, default=-1) + 1 if dry else max(seen, default=0) + 1


# claude adds a `Co-Authored-By` line with an e-mail to a commit of its own; the project tells it not to (a CLAUDE.md is read
# whatever J4n's `--setting-sources` leaves out), so no address is drawn on a card
CLAUDE_MD = "# Notes for Claude\n\nCommit messages: the summary line and a body only. Add no `Co-Authored-By` line and no other trailer.\n"


def copy_project(spec: dict, root: Path) -> Path:
    """A kept take's project folder copied whole (its project, its local `origin`, and the project's own `.j4n`: its Log,
    chats and memory), so a demo opens a project with a past (X3 opens X1's last ok take). The kept folder is only read, so
    every take of the demo starts from the same project."""
    p = spec["project"]
    src = DEMO_HOME / "takes" / p["copy"]
    if not (src / p.get("name", "project") / ".j4n").is_dir():
        raise Failed(f"no kept project with a J4n past at {src.name}/{p.get('name', 'project')}")
    shutil.copytree(src, root, symlinks=True)
    proj = root / p.get("name", "project")
    for lock in (proj / ".j4n").rglob("*.lock"):
        if lock.is_file():
            lock.unlink()  # the kept core's own lock, released when it stopped
    if (root / "origin.git").is_dir():
        run("git", "-C", str(proj), "remote", "set-url", "origin", str(root / "origin.git"))  # the copy's own origin
    return proj


def stem_of(spec: dict, dry: bool) -> str:
    """The name the prepared folders of a demo start with: a dry take's are apart (`<demo>-dry`), so a folder trusted for a dry take is
    never the one a real take finds."""
    return f"{spec['demo']}-dry" if dry else spec["demo"]


def prepared(spec: dict, dry: bool) -> list[Path]:
    """The folders `take.py prepare` made for a trusted demo (X7), oldest first, that no take has used yet (no `.j4n`)."""
    stem = stem_of(spec, dry)
    pat = re.compile(rf"^{re.escape(stem)}-p(\d+)$")
    found = [(int(m.group(1)), f) for f in (DEMO_HOME / "takes").glob(f"{stem}-p*") if (m := pat.match(f.name))]
    return [f for _, f in sorted(found) if not (f / ".j4n").exists()]


def trust_command(core: str, folder: Path) -> str:
    """The one command the operator types to trust `folder` (DEMO-GAME DG2b, P6): J4n's own `trust-folder`, in that folder, on
    the demo home. The take script never runs it."""
    return f"cd {folder} && J4N_HOME={DEMO_HOME / '.j4n'} {core} trust-folder"


def trusted(core: str, folder: Path) -> tuple[bool, str]:
    """Whether the operator's trust mark for `folder` holds, read by `trust-folder --status` (it changes nothing)."""
    env = {"PATH": tool_path(), "HOME": str(DEMO_HOME), "J4N_HOME": str(DEMO_HOME / ".j4n"), "LANG": "C.UTF-8"}
    r = run(core, "trust-folder", "--status", cwd=folder, env=env)
    return r.returncode == 0, (r.stdout + r.stderr).strip()


def prepare(spec: dict, dry: bool) -> Path:
    """An empty project folder for a trusted demo: `takes/<demo>-p<k>`, with only `.git` (the demo identity, no commit), so trust is
    offered on it. Its trust is the operator's to give, beforehand; this prints the command."""
    stem = stem_of(spec, dry)
    k = max((int(m.group(1)) for f in (DEMO_HOME / "takes").glob(f"{stem}-p*") if (m := re.match(rf"^{re.escape(stem)}-p(\d+)$", f.name))), default=0) + 1
    proj = DEMO_HOME / "takes" / f"{stem}-p{k}"
    proj.mkdir(parents=True)
    for args in (("init", "-q", "-b", "main"), ("config", "user.name", "demo"), ("config", "user.email", "demo@example.com")):
        run("git", *args, cwd=proj, check=True)
    return proj


def make_project(spec: dict, root: Path) -> Path:
    p = spec.get("project", {})
    if p.get("copy"):
        return copy_project(spec, root)
    proj = root / p.get("name", "project")
    proj.mkdir(parents=True)
    files = dict(p.get("files", {}))
    if "claude" in spec.get("doers", [spec.get("doer", "test")]) and "CLAUDE.md" not in files:
        files["CLAUDE.md"] = CLAUDE_MD
    for rel, text in files.items():
        (proj / rel).parent.mkdir(parents=True, exist_ok=True)
        (proj / rel).write_text(text)
    git = lambda *a, cwd=proj: run("git", *a, cwd=cwd, check=True)  # noqa: E731
    git("init", "-q", "-b", "main")
    git("config", "user.name", "demo")
    git("config", "user.email", "demo@example.com")
    git("add", "-A")
    git(*WHO, "commit", "-q", "--allow-empty", "-m", p.get("commit", p.get("name", "project")))
    if p.get("origin"):
        bare = root / "origin.git"
        run("git", "init", "-q", "--bare", "-b", "main", str(bare), check=True)
        git("remote", "add", "origin", str(bare))
        git("push", "-q", "origin", "main")
    return proj


def real_program(tool: str) -> str | None:
    """Where a program really is. A version manager's wrapper (a link to `mise`) installs the tool on its first run in the
    home it is given: in the demo home, behind the box's read-only walls, it hangs, and the doer "said nothing for 30 seconds"
    (dry takes 2 and 3); so the folder of the installed program is given, never the wrapper's."""
    w = shutil.which(tool)
    if not w:
        return None
    if Path(w).resolve().name == "mise":
        r = run("mise", "which", tool)
        return r.stdout.strip() if r.returncode == 0 and r.stdout.strip() else None
    return w


def tool_path() -> str:
    """PATH for the core: where git, python3 and the doers' programs are, and the system's folders."""
    dirs: list[str] = []
    for tool in ("claude", "pi", "git", "python3", "bwrap"):
        w = real_program(tool)
        if w and str(Path(w).parent) not in dirs:
            dirs.append(str(Path(w).parent))
    for d in ("/usr/local/bin", "/usr/bin", "/bin"):
        if d not in dirs:
            dirs.append(d)
    return ":".join(dirs)


def read_secret(var: str) -> str | None:
    f = os.environ.get(var)
    if not f:
        return None
    path = Path(f).expanduser()
    if path.stat().st_mode & 0o077:
        raise SystemExit(f"{var} names a file others can read: make it 0600 first")
    return path.read_text().strip() or None


def core_env(spec: dict) -> dict[str, str]:
    env = {
        "PATH": tool_path(), "HOME": str(DEMO_HOME), "J4N_HOME": str(DEMO_HOME / ".j4n"), "LANG": "C.UTF-8",
        "TERM": "xterm-256color", "TZ": "UTC",
    }
    # no TMPDIR: a folder of the demo home is read-only behind the box (claude: "EROFS … mkdir …/tmp/claude-1000", dry take 5);
    # the box gives every task a private /tmp of its own
    for k in ("http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY", "no_proxy", "NO_PROXY"):
        if os.environ.get(k):
            env[k] = os.environ[k]
    if "sealed" in spec.get("place", "") or spec.get("project", {}).get("trusted") or "drive" in spec.get("enable", []):
        # the sealed box and the pack drive's programs start in a scope of their own: `systemd-run --user` alone is handed the two names
        # that reach the user's manager; without them nothing starts there
        for k in ("XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"):
            if os.environ.get(k):
                env[k] = os.environ[k]
    doers = set(spec.get("doers", [spec.get("doer", "test")]))
    if "claude" in doers:
        token = read_secret("J4N_DEMO_CLAUDE_TOKEN_FILE")
        if not token:
            raise SystemExit("a claude take needs J4N_DEMO_CLAUDE_TOKEN_FILE (a `claude setup-token` in a 0600 file)")
        env["CLAUDE_CODE_OAUTH_TOKEN"] = token
    typesafe = read_secret("J4N_DEMO_TYPESAFE_KEY_FILE")
    if typesafe:
        env["TYPESAFE_API_KEY"] = typesafe
    return env


def app_env(state: Path | None = None) -> dict[str, str]:
    """The app's environment. `state`: the take's own XDG_STATE_HOME, where the app keeps its layout."""
    env = {"PATH": "/usr/local/bin:/usr/bin:/bin", "HOME": str(DEMO_HOME), "J4N_HOME": str(DEMO_HOME / ".j4n"), "LANG": "C.UTF-8", "TZ": "UTC"}
    if state:
        env["XDG_STATE_HOME"] = str(state)
    for k in ("XDG_RUNTIME_DIR", "WAYLAND_DISPLAY"):
        if os.environ.get(k):
            env[k] = os.environ[k]
    return env


def wtype(*args: str) -> None:
    run("wtype", *args, check=True)


def press(key: str) -> None:
    """`ctrl+k`, `ctrl+shift+a`, `Return`, `Tab`, `1`: modifiers held around one key."""
    *mods, k = key.split("+")
    args: list[str] = []
    for m in mods:
        args += ["-M", m]
    args += ["-k", k] if len(k) > 1 else [k]
    for m in reversed(mods):
        args += ["-m", m]
    wtype(*args)


class Take:
    def __init__(self, spec_path: Path, args: argparse.Namespace) -> None:
        self.spec_path = spec_path
        self.spec = tomllib.loads(spec_path.read_text())
        self.args = args
        if getattr(args, "rehearse", False):
            # a rehearsal: the spec's keys on the test doer (no model), kept in the dry folder, never posted
            self.spec.update(dry=True, folder="dry", doer="test", doers=["test"])
            self.spec.pop("model", None)
        elif getattr(args, "dry", False):
            # a dry take: the spec's own doers, kept in the dry folder, never posted
            self.spec.update(dry=True, folder="dry")
        self.dry = bool(self.spec.get("dry"))
        self.folder = TAKES / self.spec.get("folder", self.spec["demo"])
        self.n, self.name, self.take_id = 0, "", ""
        self.mkv = self.raw = Path()
        self.beats: list[str] = []
        self.checks: list[str] = []
        self.reason = ""
        self.ok = False
        self.t0: float | None = None  # the clock: from the first line's Return
        self.started = dt.datetime.now().astimezone()
        self.procs: dict[str, subprocess.Popen] = {}
        self.watch: Watch | None = None
        self.desk: Desktop | None = None
        self.stem = ""
        self.usage_before = self.usage_after = None
        self.rss: dict[str, int] = {}
        self.capture: dict = {}
        self.project: Path | None = None
        self.trusted_folder: Path | None = None
        # the seq of each named Log beat, for a typed `{seq:<name>}` (the Log's find takes a seq as a word)
        self.seq_of: dict[str, int] = {}
        # when each ask was first seen on the `asks` topic
        self._seen: dict[str, float] = {}

    # -- the steps

    def beat(self, text: str) -> None:
        t = f"{time.monotonic() - self.t0:5.1f}s" if self.t0 else "  pre "
        line = f"{t} {text}"
        self.beats.append(line)
        say(line)

    def guard(self) -> None:
        if locked():
            raise Failed("the session is locked: nothing typed")
        app = self.procs["app"].pid
        active = (hypr_json("activewindow") or {}).get("pid")
        if active != app and (win := window_of(app)):
            # the keys went elsewhere (dry take 31: no active window 2 s after the start): the app's window is focused again
            # once, by its address, and checked again before anything is typed
            self.desk.log.append(f"refocus: {dispatch(f'hl.dsp.focus({{ window = \"address:{win['address']}\" }})') or 'ok'} (active was pid {active})")
            time.sleep(0.4)
            active = (hypr_json("activewindow") or {}).get("pid")
        if active != app:
            raise Failed(f"the app does not have the keys (the active window is pid {active}): nothing typed")

    def unnamed_card(self, names: list[str]) -> None:
        _, asks = self.watch.snapshot()
        for a in asks:
            if is_trust(a):
                raise Failed("a trust card is open: trust is the operator's, given before a take; listed for the operator")
            if self.spec.get("tolerate") and re.search(self.spec["tolerate"], effect_of(a)):
                if a["view"]["ask"] not in getattr(self, "_tolerated", set()):
                    self._tolerated = getattr(self, "_tolerated", set()) | {a["view"]["ask"]}
                    self.beat(f"card {a['view']['ask']} open, left for the operator (the spec's `tolerate`): {effect_of(a)}")
                continue
            if not any(re.search(n, effect_of(a)) for n in names):
                # an ask the Gate's own rule answers comes on the `asks` topic for a moment before it settles (take x1-3:
                # `python -m unittest; echo "exit=$?"` after the hold at stop, seq 103-108, "allowed by safe-lines" at 0 ms, no
                # card drawn): only an ask still open after CARD_GRACE seconds is a card the operator would see
                first = self._seen.setdefault(a["view"]["ask"], time.monotonic())
                if time.monotonic() - first >= CARD_GRACE:
                    raise Failed(f"a card the spec does not name: {effect_of(a)!r}")

    def wait_log(self, kind: str, where: dict, within: float, cards: list[str]) -> dict | None:
        end = time.monotonic() + within
        seen_from = getattr(self, "_from", 0)
        while time.monotonic() < end:
            events, _ = self.watch.snapshot()
            for e in events:
                if e["seq"] > seen_from and matches(e, kind, where):
                    self._from = e["seq"]
                    return e
            self.unnamed_card(cards)
            self.fail_on(events)
            self.jev_check()
            if self.procs["core"].poll() is not None:
                raise Failed("j4n serve exited")
            if self.procs["app"].poll() is not None:
                raise Failed("the app exited")
            time.sleep(0.2)
        return None

    def wait_card(self, effect: str, within: float, cards: list[str], after: dict | None = None) -> dict | None:
        """The card whose effect matches; None at the time, or at once when `after` (the next Log beat of an optional card)
        is already in the Log, so a card that never rises does not hold the take for its whole time."""
        end = time.monotonic() + within
        while time.monotonic() < end:
            events, asks = self.watch.snapshot()
            hit = next((a for a in asks if re.search(effect, effect_of(a))), None)
            if hit and not is_trust(hit):
                return hit
            if after and any(e["seq"] > getattr(self, "_from", 0) and matches(e, after["log"], after.get("where", {})) for e in events):
                return None
            self.unnamed_card(cards)
            time.sleep(0.2)
        return None

    def fail_on(self, events: list[dict]) -> None:
        """The spec's `fail_on` (a Log kind, `task.stopped` say): seen after the last beat, the take fails at once, with its why."""
        kind = self.spec.get("fail_on")
        if not kind:
            return
        for e in events:
            if e["seq"] > getattr(self, "_from", 0) and re.search(kind, e.get("kind", "")):
                why = (e.get("data") or {}).get("why") or (e.get("data") or {}).get("text") or ""
                raise Failed(f"{e['kind']} at seq {e['seq']}: {json.dumps(why)[:300]}")

    def jev_check(self) -> None:
        events, _ = self.watch.snapshot()
        _, usd = jev_usd(events)
        if usd > JEV_STOP_USD:
            raise Failed(f"Jev spend passed ${JEV_STOP_USD:.2f} in this take")

    def press_card(self, a: dict, key: str, show: float) -> None:
        """A named card pressed by key, Tab first, as the operator would; twice at most, then the take fails."""
        ask = a["view"]["ask"]
        self.beat(f"card {ask} rose: {effect_of(a)}")
        time.sleep(show)
        for attempt in range(2):
            self.guard()
            press("Tab")
            time.sleep(0.4)
            self.guard()
            press(key)
            gone = time.monotonic() + 4
            while time.monotonic() < gone:
                if all(x["view"]["ask"] != ask for x in self.watch.snapshot()[1]):
                    break
                time.sleep(0.2)
            else:
                self.beat(f"card {ask} still open after press {attempt + 1}")
                continue
            break
        else:
            raise Failed(f"card {ask} was pressed twice and stayed open")
        self.beat(f"card {ask} pressed: Tab, {key}")

    def cards_until(self, s: dict, cards: list[str]) -> None:
        """Every card whose effect matches `cards` pressed as it rises, until the Log beat `until` (a real doer raises its
        cards in its own order and words); a trust card or a card no step names still fails the take."""
        end = time.monotonic() + float(s.get("within", 60))
        pressed = 0
        while time.monotonic() < end:
            events, asks = self.watch.snapshot()
            hit = next((e for e in events if e["seq"] > getattr(self, "_from", 0) and matches(e, s["until"], s.get("where", {}))), None)
            if hit:
                self._from = hit["seq"]
                self.seq_of[s.get("name", s["until"])] = hit["seq"]
                self.beat(f"{s.get('name', s['until'])}: seq {hit['seq']} {hit['kind']} ({pressed} card(s) pressed)")
                if pressed < int(s.get("least", 0)):
                    raise Failed(f"beat missed: {pressed} card(s) matching {s['cards']!r} pressed, {s['least']} wanted")
                return
            self.unnamed_card(cards)
            self.fail_on(events)
            a = next((x for x in asks if re.search(s["cards"], effect_of(x))), None)
            if a:
                self.press_card(a, str(s.get("press", "1")), float(s.get("show", 1.0)))
                pressed += 1
                continue
            if self.procs["core"].poll() is not None:
                raise Failed("j4n serve exited")
            if self.procs["app"].poll() is not None:
                raise Failed("the app exited")
            time.sleep(0.2)
        raise Failed(f"beat missed: {s.get('name', s['until'])} not seen within {s.get('within', 60)} s ({pressed} card(s) pressed)")

    def play(self, part: str = "step") -> None:
        """The spec's steps; `prep`: its steps before the recording (lines a demo needs said before it is shown)."""
        steps = self.spec.get(part, [])
        cards = [s["card"] for s in steps if "card" in s] + [s["cards"] for s in steps if "cards" in s]
        flags: dict[str, bool] = {}
        for i, s in enumerate(steps):
            # `if = "<flag>"` or `if = "!<flag>"`: the step runs only as a `check` step set that flag (a real doer's path
            # varies: claude may stop after a block, or commit; may be held at its stop, or not)
            cond = s.get("if")
            if cond and flags.get(cond.lstrip("!"), False) == cond.startswith("!"):
                continue
            if "check" in s:
                events, _ = self.watch.snapshot()
                hit = next((e for e in events if matches(e, s["check"], s.get("where", {}))), None)
                flags[s["set"]] = bool(hit)
                self.beat(f"{s['set']}: {'yes, seq ' + str(hit['seq']) if hit else 'no'}")
                if hit:
                    self.seq_of[s["set"]] = hit["seq"]
            elif "hold" in s:
                time.sleep(float(s["hold"]))
            elif "type" in s:
                self.guard()
                # `{seq:<beat name>}` is the seq that beat was seen at (a missing name fails the take)
                text = re.sub(r"\{seq:([^}]+)\}", lambda m: str(self.seq_of[m.group(1)]) if m.group(1) in self.seq_of else Failed.at(f"no beat {m.group(1)!r} before a typed seq"), s["type"])
                wtype("-d", str(s.get("delay_ms", 35)), text)
                self.beat(f"typed: {text}")
            elif "key" in s:
                self.guard()
                press(s["key"])
                if s.get("clock"):
                    self.t0 = time.monotonic()
                self.beat(f"key {s['key']}")
            elif "log" in s:
                e = self.wait_log(s["log"], s.get("where", {}), float(s.get("within", 30)), cards)
                if e:
                    self.seq_of[s.get("name", s["log"])] = e["seq"]
                    self.beat(f"{s.get('name', s['log'])}: seq {e['seq']} {e['kind']}")
                elif s.get("optional"):
                    self.beat(f"{s.get('name', s['log'])}: not seen in {s.get('within', 30)} s (optional, skipped)")
                else:
                    raise Failed(f"beat missed: {s.get('name', s['log'])} not seen within {s.get('within', 30)} s")
            elif "card" in s:
                after = next((x for x in steps[i + 1:] if "log" in x), None) if s.get("optional") else None
                a = self.wait_card(s["card"], float(s.get("within", 30)), cards, after)
                if not a:
                    if s.get("optional"):
                        self.beat(f"card {s['card']!r}: did not rise (optional, skipped)")
                        continue
                    raise Failed(f"beat missed: card {s['card']!r} did not rise within {s.get('within', 30)} s")
                self.press_card(a, str(s.get("press", "1")), float(s.get("show", 1.5)))
            elif "cards" in s:
                self.cards_until(s, cards)
            elif "shot" in s:
                run("grim", "-o", self.desk.output, str(self.raw / f"{s['shot']}.png"))
                self.beat(f"shot {s['shot']}.png")
        if part != "step":
            return
        time.sleep(float(self.spec.get("tail", 3)))
        self.t_end = time.monotonic()

    # -- before

    def preflight(self) -> None:
        if os.environ.get("J4N_SLOT_HELD") != "1":
            raise SystemExit("run the take under the memory cap, which also holds the build slot: CAPPED_MEM=2G capped python3 take.py run …")
        if locked():
            raise SystemExit("the session is locked")
        waited = 0
        while (mb := mem_available_mb()) < MIN_MEM_MB:
            if waited == 0:
                say(f"waiting for {MIN_MEM_MB} MB available (now {mb} MB)")
            if waited > 600:
                raise SystemExit(f"memory stayed under {MIN_MEM_MB} MB for 10 minutes: no take")
            time.sleep(10)
            waited += 10
        self.checks.append(f"memory available before: {mem_available_mb()} MB (gate {MIN_MEM_MB} MB)")
        doers = set(self.spec.get("doers", [self.spec.get("doer", "test")]))
        core_env(self.spec)  # a missing or open token file refuses here, before a number is taken
        self.usage_before = usage()
        if "claude" in doers:
            if not self.usage_before:
                raise SystemExit("a claude take needs J4N_DEMO_USAGE_CMD, printing `5h <f> 7d <f>`")
            h5, wk = self.usage_before
            if h5 >= MAX_5H or wk >= MAX_WEEK:
                raise SystemExit(f"claude's windows are at 5h {h5:.0%}, week {wk:.0%}: no take above {MAX_5H:.0%} / {MAX_WEEK:.0%}; wait for the reset")
        if "pi" in doers:
            spent = sum(float(r.split("\t")[3] or 0) for r in self.spend_rows())
            stop = float(os.environ.get("J4N_DEMO_PI_STOP", "1.0"))
            if spent >= stop:
                raise SystemExit(f"pi has spent ${spent:.2f} over the takes, at or past the stop ${stop:.2f}")
        for tool in ("hyprctl", "wf-recorder", "wtype", "grim", "ffmpeg", "ffprobe", "git"):
            if not shutil.which(tool):
                raise SystemExit(f"needs {tool}")
        if list((DEMO_HOME / ".j4n" / "run").glob("p-*.json")):
            raise SystemExit("a J4n already serves in the demo home: stop it first")
        if self.spec.get("project", {}).get("trusted"):
            # P6: the operator trusts the take's folder beforehand, by J4n's own command; a script never gives it
            ready = prepared(self.spec, self.dry)
            if not ready:
                raise SystemExit(f"no prepared folder for {self.spec['demo']}: `take.py prepare {self.spec_path.name}{' --dry' if self.dry else ''}` makes one, then the operator trusts it")
            ok, said = trusted(self.args.core, ready[0])
            if not ok:
                raise SystemExit(f"{ready[0]} is not trusted ({said}). The operator trusts it by typing, once:\n  {trust_command(self.args.core, ready[0])}")
            self.checks.append(f"trust: {said}")
            self.trusted_folder = ready[0]

    def spend_rows(self) -> list[str]:
        f = TAKES / "SPEND.tsv"
        return f.read_text().splitlines()[1:] if f.exists() else []

    # -- the take

    def start_core(self) -> None:
        settings = DEMO_HOME / ".j4n" / "settings"
        own = self.spec.get("settings", {})
        (settings / "demo.toml").write_text(settings_toml({k: v for k, v in HOME_SETTINGS.items() if k not in own}, HOME_ENABLE))
        packs = "".join(f'[[enable]]\nid = "{p}"\non = true\n' for p in self.spec.get("enable", []))
        (settings / "take.toml").write_text(settings_toml(own, packs))
        if self.spec.get("pi_login"):
            self.copy_pi()
        root = DEMO_HOME / "takes" / f"{self.spec['demo']}-{self.name}"
        self.project = self.trusted_folder or make_project(self.spec, root)
        cmd = [self.args.core, "serve", "--doer", self.spec.get("doer", "test"), "--approval", "ask", "--place", self.spec.get("place", "box")]
        if self.spec.get("model"):
            cmd[4:4] = ["--model", self.spec["model"]]  # after `--doer <doer>`
        self.checks.append(f"core: {' '.join(cmd[1:])}")
        out = open(self.raw / "serve.out", "w")
        err = open(self.raw / "serve.err", "w")
        self.procs["core"] = subprocess.Popen(cmd, cwd=self.project, env=core_env(self.spec), stdout=out, stderr=err, start_new_session=True)
        run_dir = DEMO_HOME / ".j4n" / "run"
        for _ in range(100):
            found = []
            for f in run_dir.glob("p-*.json"):
                try:
                    if json.loads(f.read_text()).get("project") == str(self.project):
                        found.append(f)
                except (OSError, ValueError):
                    pass
            if found:
                self.stem = str(found[0])[:-5]
                break
            if self.procs["core"].poll() is not None:
                raise Failed("j4n serve exited at start (serve.err in the raw folder)")
            time.sleep(0.1)
        else:
            raise Failed("j4n serve did not serve a data socket in 10 s")
        self.watch = Watch(self.stem, self.spec.get("watch", []))
        self.watch.start()
        time.sleep(1.0)
        # a copied project comes with its past Log: the beats are looked for after it, never in it (take x3-1: the prep's
        # first two waits matched the kept take's own `task.settled` rows, seq 116 and 124, and the lines raced the answers)
        last = -1
        while (now := max((e["seq"] for e in self.watch.snapshot()[0]), default=0)) != last:
            last = now
            time.sleep(0.5)
        if self.spec.get("project", {}).get("copy"):
            self._from = last
            self.checks.append(f"the copied project's past Log ends at seq {last}: beats are looked for after it")
        _, asks = self.watch.snapshot()
        named = [x["card"] for x in self.spec.get("step", []) if "card" in x]
        for a in asks:
            left = bool(self.spec.get("tolerate")) and re.search(self.spec["tolerate"], effect_of(a))
            if is_trust(a) or not (left or any(re.search(n, effect_of(a)) for n in named)):
                raise Failed(f"a card is pending before the take: {effect_of(a)!r}")
        self.beat(f"served: {Path(self.stem).name}")

    def copy_pi(self) -> None:
        """pi's sign-in for the take: a copy of its `auth.json` alone (0600) in the demo home's `.pi/agent/`, the folder pi
        uses under the demo HOME, writable in the box as pi's login folder; removed at the end. The real `~/.pi` is only read."""
        src = os.environ.get("J4N_DEMO_PI_AUTH")
        if not src or not Path(src).expanduser().is_file():
            raise Failed("a pi spec needs J4N_DEMO_PI_AUTH, pi's own auth.json, to copy")
        agent = DEMO_HOME / ".pi" / "agent"
        agent.mkdir(parents=True, exist_ok=True)
        agent.chmod(0o700)
        # the spec's `pi_model`, as pi's own default for a line that names pi and no model
        own = {**PI_SETTINGS, **({"defaultModel": self.spec["pi_model"]} if self.spec.get("pi_model") else {})}
        (agent / "settings.json").write_text(json.dumps(own, indent=1) + "\n")
        auth = agent / "auth.json"
        if auth.is_symlink():
            auth.unlink()  # B5's link, if a take ended before it was removed
        write_secret(auth, Path(src).expanduser().read_text())
        self.checks.append(f"pi: a copy of its sign-in in the demo home for the take (0600); settings {json.dumps(own)}")

    def start_app(self) -> None:
        self.desk = Desktop()
        mode, scale = self.spec.get("output", "1920x1080@30"), float(self.spec.get("scale", 1.2))
        mon = self.desk.create(mode, scale)
        self.checks.append(f"output: {mon['width']}x{mon['height']} scale {mon['scale']} at {mon['refreshRate']:.0f} Hz")
        ws = str(mon["activeWorkspace"]["id"])
        cmd = [self.args.app, "--mode", "dark", "--palette", self.spec.get("palette", "tidewater"), "--private", self.spec.get("private", "on"), "--project", str(self.project)]
        # The app's layout (panels, docks, split, look) is the take's own, never the last take's: a fresh state folder,
        # with the spec's `[layout]` written into it when it has one
        self.state = DEMO_HOME / "state" / self.name
        shutil.rmtree(self.state, ignore_errors=True)
        (self.state / "j4n-app").mkdir(parents=True)
        if self.spec.get("layout"):
            (self.state / "j4n-app" / "layout.json").write_text(json.dumps(self.spec["layout"], indent=1) + "\n")
        self.checks.append("layout: " + ("the spec's" if self.spec.get("layout") else "the app's default") + " (a fresh state folder)")
        self.desk.hide_bar()
        log = open(self.raw / "app.log", "w")
        # a start counts once the window is placed: the GPU surface may still fail when it is made fullscreen (OutOfDeviceMemory,
        # dry-40), and the app is then started again after making room, up to three whole starts
        for placed in range(3):
            win = None
            for attempt in range(3):
                self.checks.append(f"app start {attempt + 1}: {make_room()}")
                self.procs["app"] = subprocess.Popen(cmd, env=app_env(self.state), stdout=log, stderr=log, start_new_session=True)
                for _ in range(80):
                    time.sleep(0.1)
                    if self.procs["app"].poll() is not None:
                        break
                    win = window_of(self.procs["app"].pid)
                    if win:
                        break
                if win:
                    break
                app = self.procs["app"]
                if app.poll() is None:
                    app.kill()
                    app.wait(5)
                log.flush()
                tail = (self.raw / "app.log").read_text().strip().splitlines()[-3:]
                why = next((x for x in tail if "panicked" in x or "Err" in x), tail[-1] if tail else "no output")
                self.checks.append(f"app start {attempt + 1}: no window (exit {app.returncode}; {why.strip()[:200]})")
                time.sleep(2)  # the next start makes room again first
            if not win:
                raise Failed("the app showed no window")
            addr = win["address"]
            if str(win["workspace"]["id"]) != ws:
                self.desk.log.append(f"move: {dispatch(f'hl.dsp.window.move({{ workspace = \"{ws}\", follow = false, window = \"address:{addr}\" }})') or 'ok'}")
            self.desk.log.append(f"focus window: {dispatch(f'hl.dsp.focus({{ window = \"address:{addr}\" }})') or 'ok'}")
            self.desk.log.append(f"fullscreen: {dispatch(f'hl.dsp.window.fullscreen({{ mode = \"fullscreen\", action = \"set\", window = \"address:{addr}\" }})') or 'ok'}")
            time.sleep(2.5)
            if self.procs["app"].poll() is not None and placed < 2:
                log.flush()
                tail = (self.raw / "app.log").read_text().strip().splitlines()[-3:]
                why = next((x for x in tail if "panicked" in x or "Err" in x), tail[-1] if tail else "no output")
                self.checks.append(f"start {placed + 1}: the app ended once placed (exit {self.procs['app'].returncode}; {why.strip()[:200]}); started again")
                time.sleep(2)
                continue
            win = window_of(self.procs["app"].pid) or {}
            on = win.get("monitor")
            mon_id = next((m["id"] for m in hypr_json("monitors") or [] if m["name"] == self.desk.output), None)
            self.checks.append(f"window: monitor {on} (headless id {mon_id}), fullscreen {win.get('fullscreen')}, size {win.get('size')}")
            if on != mon_id:
                raise Failed("the app's window is not on the headless output")
            break
        if not win.get("fullscreen"):
            raise Failed("the app's window is not fullscreen (the desktop bar would show)")
        mon = next((m for m in hypr_json("monitors") or [] if m["name"] == self.desk.output), mon)
        self.desk.park_cursor(mon)
        time.sleep(0.5)
        for _ in range(10):
            bar = self.desk.bar_shown()
            if not bar:
                break
            time.sleep(0.3)
        else:
            raise Failed(f"the desktop bar is on the take's output: {'; '.join(bar)}")
        run("grim", "-o", self.desk.output, str(self.raw / "before.png"))

    def record(self) -> None:
        cmd = ["wf-recorder", "-o", self.desk.output, "-c", "libx264", "-r", str(self.spec.get("fps", 30)), "-p", "preset=ultrafast", "-p", "crf=18", "-f", str(self.mkv)]
        self.procs["rec"] = subprocess.Popen(cmd, stdout=open(self.raw / "rec.log", "w"), stderr=subprocess.STDOUT, start_new_session=True)
        time.sleep(1.5)
        if self.procs["rec"].poll() is not None:
            raise Failed("wf-recorder exited at start (rec.log)")
        self.beat("recording")

    # -- the end, whatever happened

    def end(self) -> None:
        for name in ("rec", "app", "core"):
            p = self.procs.get(name)
            if p and p.poll() is None:
                self.rss[name] = max(vmhwm_kb(x) for x in tree_pids(p.pid))
        if self.procs.get("core") and self.procs["core"].poll() is None:
            self.rss["core+doers"] = sum(vmhwm_kb(x) for x in tree_pids(self.procs["core"].pid))
        rec = self.procs.get("rec")
        if rec and rec.poll() is None:
            rec.send_signal(signal.SIGINT)
            try:
                rec.wait(10)
            except subprocess.TimeoutExpired:
                rec.kill()
        if self.watch:
            events, _ = self.watch.snapshot()
            (self.raw / "log.jsonl").write_text("".join(json.dumps(e) + "\n" for e in events))
            if self.watch.topics:
                (self.raw / "topics.jsonl").write_text("".join(json.dumps(m) + "\n" for m in self.watch.topics))
        for name in ("app", "core"):
            p = self.procs.get(name)
            if p and p.poll() is None:
                p.terminate()
                try:
                    p.wait(10)
                except subprocess.TimeoutExpired:
                    p.kill()
        if self.desk:
            bar = self.desk.bar_shown() if self.desk.output else []
            if bar and self.ok:
                self.ok, self.reason = False, f"the desktop bar came on the take's output: {'; '.join(bar)}"
            self.desk.restore()
        kept = getattr(self, "state", None)
        if kept and (kept / "j4n-app" / "layout.json").exists():
            shutil.copy(kept / "j4n-app" / "layout.json", self.raw / "layout.json")
        try:
            (DEMO_HOME / ".j4n" / "settings" / "take.toml").unlink()
        except OSError:
            pass
        (DEMO_HOME / ".j4n" / "settings" / "demo.toml").write_text(settings_toml(HOME_SETTINGS, HOME_ENABLE))
        if self.spec.get("pi_login"):
            agent = DEMO_HOME / ".pi" / "agent"
            for left in (agent / "auth.json", agent / "auth.json.lock"):
                if left.is_dir() and not left.is_symlink():
                    shutil.rmtree(left, ignore_errors=True)
                elif left.exists() or left.is_symlink():
                    left.unlink()
            self.checks.append("pi: the copy of its sign-in removed from the demo home")
        self.usage_after = usage()
        mp4 = self.encode()
        if mp4 and self.args.ocr:
            self.checks.append(ocr(mp4, self.project))
        self.write_note(mp4)

    def encode(self) -> Path | None:
        if not self.mkv.exists() or self.mkv.stat().st_size == 0:
            self.checks.append("no capture: nothing was recorded")
            return None
        probe = run("ffprobe", "-v", "error", "-count_frames", "-select_streams", "v:0", "-show_entries",
                    "stream=width,height,nb_read_frames,r_frame_rate:format=duration", "-of", "json", str(self.mkv))
        try:
            j = json.loads(probe.stdout)
            st, fmt = j["streams"][0], j["format"]
            dur = float(fmt.get("duration", 0))
            frames = int(st.get("nb_read_frames", 0))
            self.capture = {"size": f"{st['width']}x{st['height']}", "frames": frames, "seconds": round(dur, 1),
                            "distinct": distinct_frames(self.mkv)}
        except (ValueError, KeyError, IndexError):
            self.capture = {"probe": (probe.stderr or "unreadable").strip()[:200]}
        mp4 = self.folder / f"{self.name}-{'ok' if self.ok else 'fail'}.mp4"
        clock = "drawtext=font=monospace:text='%{pts\\:hms}':x=w-tw-14:y=h-th-10:fontsize=24:fontcolor=white@0.9:box=1:boxcolor=black@0.55:boxborderw=6"
        r = run("ffmpeg", "-y", "-loglevel", "error", "-i", str(self.mkv), "-vf", clock, "-c:v", "libx264", "-preset", "veryfast",
                "-crf", "20", "-pix_fmt", "yuv420p", "-movflags", "+faststart", "-an", str(mp4))
        if r.returncode != 0:
            self.checks.append(f"encode failed, the mkv stays: {r.stderr.strip()[:300]}")
            return None
        return mp4

    def write_note(self, mp4: Path | None) -> None:
        events = self.watch.snapshot()[0] if self.watch else []
        seqs = [e["seq"] for e in events]
        build = next(((e.get("data") or {}).get("build", "") for e in events if e.get("kind") == "j4n.started"), "")
        tokens, jusd = jev_usd(events)
        spent = doer_usd(events)
        commit = run("git", "-C", str(HERE), "rev-parse", "--short", "HEAD").stdout.strip()
        result = "ok" if self.ok else "fail"
        note = self.folder / f"{self.name}-{result}.md"
        run_id = f"{Path(self.stem).name} seq {min(seqs)}–{max(seqs)}" if seqs else "none"
        end = getattr(self, "t_end", None)
        length = (f"{end - self.t0:.1f} s from the first line's Return to the end of the steps" if end else "the steps did not end") if self.t0 else "no line sent"
        ub, ua = self.usage_before, self.usage_after
        fmt_u = lambda u: f"5h {u[0]:.0%}, week {u[1]:.0%}" if u else "not read"  # noqa: E731
        lines = [
            f"# Take {self.take_id}: {result.upper()}",
            "",
            f"- When: {self.started:%Y-%m-%d %H:%M %Z}",
            f"- Spec: `{self.spec_path.name}` version {self.spec.get('version', 1)}; the repository at `{commit}`; the core `{build}`",
            f"- Demo: {self.spec['demo']} ({'dry, never posted' if self.dry else 'may be posted after its checks'})",
            f"- Doers: {', '.join(self.spec.get('doers', [self.spec.get('doer', 'test')]))}; core doer `{self.spec.get('doer', 'test')}`"
            + (f" model `{self.spec['model']}`" if self.spec.get("model") else ""),
            f"- Result: **{result}**" + (f": {self.reason}" if self.reason else ""),
            f"- Run id: {run_id}",
            f"- Length: {length}",
            f"- Capture: {json.dumps(self.capture) if self.capture else 'none'}",
            f"- Files: `{self.mkv.name}`" + (f", `{mp4.name}`" if mp4 else ", no mp4") + f", `{self.raw.name}/` (Log, logs, shots)",
            "",
            "## Lines typed, exactly",
            "",
            *[f"- before the recording: `{s['type']}`" for s in self.spec.get("prep", []) if "type" in s],
            *[f"- `{s['type']}`" for s in self.spec.get("step", []) if "type" in s],
            "",
            "## Beats",
            "",
            "```text",
            *self.beats,
            "```",
            "",
            "## Spend",
            "",
            f"- Claude windows: before {fmt_u(ub)}; after {fmt_u(ua)}",
            f"- Doers' own $ (run.metrics): {json.dumps({k: round(v, 4) for k, v in spent.items()}) if spent else 'none reported'}",
            f"- Jev: {tokens} tokens, about ${jusd:.4f}",
            f"- Peak RSS (VmHWM, kB): {json.dumps(self.rss)}",
            "",
            "## Checks",
            "",
            *[f"- {c}" for c in self.checks],
            *[f"- desktop: {c}" for c in (self.desk.log if self.desk else [])],
            "",
        ]
        note.write_text("\n".join(lines))
        index = TAKES / "INDEX.md"
        if not index.exists():
            index.write_text("# J4n demo takes\nEvery take is kept, failed ones included. One row per take.\n\n| take | when | result | why / notes | run id | file |\n|---|---|---|---|---|---|\n")
        why = (self.reason or "all Log beats seen; screen beats by watching").replace("|", "/")
        kept = mp4 or (self.mkv if self.mkv.exists() else None)
        rel = kept.relative_to(TAKES) if kept else "none (nothing recorded)"
        with index.open("a") as f:
            f.write(f"| {self.take_id} | {self.started:%Y-%m-%d %H:%M} | {result.upper()} | {why}; spec `{self.spec_path.name}` | {run_id} | {rel} |\n")
        spend = TAKES / "SPEND.tsv"
        if not spend.exists():
            spend.write_text("take\tclaude_5h_before\tclaude_5h_after\tpi_usd\tjev_usd\n")
        with spend.open("a") as f:
            f.write(f"{self.take_id}\t{ub[0] if ub else ''}\t{ua[0] if ua else ''}\t{spent.get('pi', 0.0):.4f}\t{jusd:.4f}\n")
        say(f"{result}: {note}")

    def number(self) -> None:
        """The take's number, taken once the checks before it passed: from here on it is kept, whatever happens."""
        self.folder.mkdir(parents=True, exist_ok=True)
        self.n = next_number(self.folder, self.dry)
        self.name = f"dry-{self.n}" if self.dry else str(self.n)
        self.take_id = f"dry-{self.n}" if self.dry else f"{self.spec['demo'].split('-')[0]}-{self.n}"
        self.mkv = self.folder / f"{self.name}.mkv"
        self.raw = self.folder / f"{self.name}-raw"
        self.raw.mkdir()

    def go(self) -> int:
        self.preflight()
        self.number()
        say(f"take {self.take_id} of {self.spec['demo']} into {self.folder}")
        try:
            self.start_core()
            self.start_app()
            if self.spec.get("prep"):
                self.beat("prep: the spec's lines before the recording")
                self.play("prep")
                self._from = max((e["seq"] for e in self.watch.snapshot()[0]), default=0)
                self.beat("prep done")
            self.record()
            self.play()
            self.ok = True
        except Failed as why:
            self.reason = str(why)
            say(f"failed: {why}")
        except KeyboardInterrupt:
            self.reason = "stopped by Ctrl+C"
        except Exception as why:  # noqa: BLE001: any crash is a failed take, kept
            self.reason = f"the take script crashed: {type(why).__name__}: {why}"
            say(self.reason)
        finally:
            self.end()
        return 0 if self.ok else 1


def distinct_frames(video: Path) -> int | None:
    """The frames that differ from the one before (`mpdecimate`). `-r` makes the capture's rate constant by repeating
    frames, so its frame count says nothing of frames lost; the distinct ones say how often the screen was caught changing."""
    r = run("ffmpeg", "-hide_banner", "-nostats", "-i", str(video), "-vf", "mpdecimate", "-fps_mode", "vfr", "-f", "null", "-")
    found = re.findall(r"frame=\s*(\d+)", r.stderr)
    return int(found[-1]) if found else None


# ---------------------------------------------------------------- the frame check


def git_ids(repo: Path | None) -> list[str]:
    """Every object id of the take's own project: a commit id drawn in the Log (a check's `base`) is 40 characters, the key
    shape, and is no secret."""
    if not repo or not (repo / ".git").exists():
        return []
    out = run("git", "-C", str(repo), "cat-file", "--batch-all-objects", "--batch-check=%(objectname)").stdout
    return [x for x in out.split() if re.fullmatch(r"[0-9a-f]{40}", x)]


def is_git_id(word: str, ids: list[str]) -> bool:
    """A key-shaped word read off a frame that is one of the project's object ids, as tesseract reads it (take x1-1 read
    `…b6a1` as `…bbal`): close by similarity, not equal."""
    w = word.lower()
    return any(difflib.SequenceMatcher(None, w[:44], i).ratio() >= 0.85 for i in ids)


def ocr(mp4: Path, repo: Path | None = None) -> str:
    """Every 10th frame read by tesseract, searched for the deny list's terms, an e-mail, key shapes, a home path, and the
    login and machine names (read now, written nowhere): the result says which kind hit, never the text. A key-shaped word
    that is an object id of the take's project (`repo`) is counted apart and is not a hit."""
    if not shutil.which("tesseract"):
        return "frame check: tesseract not installed"
    ids = git_ids(repo)
    allowed = 0
    terms = []
    deny = os.environ.get("J4N_DEMO_DENY")
    if deny and Path(deny).exists():
        terms = [t.strip().lower() for t in Path(deny).read_text().splitlines() if t.strip() and not t.startswith("#")]
    local = [os.environ.get("USER", ""), Path("/etc/hostname").read_text().strip() if Path("/etc/hostname").exists() else ""]
    local = [x.lower() for x in local if len(x) >= 3]
    shapes = {"e-mail": r"[\w.+-]+@[\w-]+\.[\w.]+", "key shape": r"\b(sk-[A-Za-z0-9_-]{16,}|sk-ant-[A-Za-z0-9_-]{8,})\b", "home path": r"/home/"}
    long_word = re.compile(r"\b[A-Za-z0-9]{40,}\b")
    work = mp4.parent / f"{mp4.stem}-frames"
    work.mkdir(exist_ok=True)
    run("ffmpeg", "-y", "-loglevel", "error", "-i", str(mp4), "-vf", "select=not(mod(n\\,10))", "-fps_mode", "vfr", str(work / "f%05d.png"))
    hits: list[str] = []
    frames = sorted(work.glob("f*.png"))
    read = 0
    for f in frames:
        text = run("tesseract", str(f), "-", "--psm", "11").stdout
        read += len(text.strip()) >= 40
        low = text.lower()
        kinds = [k for k, rx in shapes.items() if re.search(rx, text)]
        for word in long_word.findall(text):
            if is_git_id(word, ids):
                allowed += 1
            else:
                kinds.append("key shape")
        kinds += ["deny-list term"] * any(t in low for t in terms)
        kinds += ["login or machine name"] * any(x in low for x in local)
        if kinds:
            hits.append(f"frame {(int(f.stem[1:]) - 1) * 10}: {', '.join(sorted(set(kinds)))}")
    shutil.rmtree(work, ignore_errors=True)
    if hits:
        return f"frame check: {len(hits)} of {len(frames)} frames hit ({'; '.join(hits[:12])}): not for posting"
    git = f", {allowed} key-shaped word(s) read as the project's own git ids" if allowed else ""
    return f"frame check: {len(frames)} frames read ({read} with text read in them), no hit{git}"


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("home", help="make or refresh the demo home")
    r = sub.add_parser("run", help="one take of a spec")
    r.add_argument("spec", type=Path)
    r.add_argument("--core", default=shutil.which("j4n-next") or "j4n", help="the j4n binary that serves (default j4n-next, else j4n)")
    r.add_argument("--app", default=shutil.which("j4n-app") or "j4n-app", help="the desktop app")
    r.add_argument("--ocr", action="store_true", help="run the frame check on the take")
    r.add_argument("--rehearse", action="store_true", help="the spec on the test doer, no model, as a dry take")
    r.add_argument("--dry", action="store_true", help="the spec with its own doers, kept as a dry take")
    pr = sub.add_parser("prepare", help="an empty folder for a trusted demo (X7), and the command the operator types to trust it")
    pr.add_argument("spec", type=Path)
    pr.add_argument("--core", default=shutil.which("j4n-next") or "j4n", help="the j4n binary the operator trusts it with")
    pr.add_argument("--dry", action="store_true", help="a folder for dry takes and rehearsals (`<demo>-dry-p<k>`), never found by a real take")
    o = sub.add_parser("ocr", help="the frame check of a kept mp4")
    o.add_argument("mp4", type=Path)
    o.add_argument("--git", type=Path, help="the take's project: its object ids, read off a frame, are not key shapes")
    args = ap.parse_args()
    if args.cmd == "home":
        make_home()
        return 0
    if args.cmd == "ocr":
        print(ocr(args.mp4, args.git))
        return 0
    if args.cmd == "prepare":
        spec = tomllib.loads((args.spec if args.spec.exists() else HERE / "takes" / args.spec).read_text())
        proj = prepare(spec, args.dry)
        print(f"prepared {proj}\nthe operator trusts it by typing, once:\n  {trust_command(args.core, proj)}")
        return 0
    spec = args.spec if args.spec.exists() else HERE / "takes" / args.spec
    return Take(spec, args).go()


if __name__ == "__main__":
    sys.exit(main())
