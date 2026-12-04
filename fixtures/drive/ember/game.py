"""Ember Ferry: a reference game for the tui-game skill's play contract (DRIVE DV7). A ferry @ crosses a marsh to the beacon B,
picking up embers * on the way; drift ~ sinks it. Turn-based, 24 turns. Original, made for J4n's tests."""
import argparse, random
from collections import deque

W, H, TURNS = 11, 7, 24
DIRS = {"Up": (0, -1), "Down": (0, 1), "Left": (-1, 0), "Right": (1, 0)}


def new(seed):
    r = random.Random(seed)
    while True:
        drift = {(r.randrange(W), r.randrange(H)) for _ in range(12)}
        at, beacon = (0, r.randrange(H)), (W - 1, r.randrange(H))
        drift -= {at, beacon}
        embers = {(r.randrange(1, W - 1), r.randrange(H)) for _ in range(4)} - drift
        g = {"at": at, "beacon": beacon, "drift": drift, "embers": embers, "turn": 0, "score": 0, "state": "play"}
        if dist(g, at) is not None:
            return g


def dist(g, p):
    seen, q = {p: 0}, deque([p])
    while q:
        c = q.popleft()
        if c == g["beacon"]:
            return seen[c]
        for dx, dy in DIRS.values():
            n = (c[0] + dx, c[1] + dy)
            if 0 <= n[0] < W and 0 <= n[1] < H and n not in g["drift"] and n not in seen:
                seen[n] = seen[c] + 1
                q.append(n)
    return None


def legal(g):
    return list(DIRS) if g["state"] == "play" else ["q"]


def land(g, key):
    dx, dy = DIRS[key]
    n = (g["at"][0] + dx, g["at"][1] + dy)
    return n if 0 <= n[0] < W and 0 <= n[1] < H else None


def facts(g):
    out = {}
    for k in legal(g):
        n = land(g, k) if k in DIRS else None
        if n is None:
            out[k] = "blocked"
        elif n in g["drift"]:
            out[k] = "drift: sinks"
        else:
            out[k] = f"{dist(g, n)} to B" + (", ember +10" if n in g["embers"] else "")
    return out


def step(g, key):
    if g["state"] != "play" or key not in DIRS:
        return g
    n = land(g, key)
    g["turn"] += 1
    if n is not None:
        g["at"] = n
        if n in g["embers"]:
            g["embers"].discard(n)
            g["score"] += 10
    if g["at"] in g["drift"]:
        g["state"] = "lost"
    elif g["at"] == g["beacon"]:
        g["state"], g["score"] = "won", g["score"] + TURNS - g["turn"]
    elif g["turn"] >= TURNS:
        g["state"] = "lost"
    return g


def frame(g):
    rows = ["EMBER FERRY", "+" + "-" * W + "+"]
    for y in range(H):
        line = ""
        for x in range(W):
            p = (x, y)
            line += "@" if p == g["at"] else "B" if p == g["beacon"] else "~" if p in g["drift"] else "*" if p in g["embers"] else "."
        rows.append("|" + line + "|")
    rows.append("+" + "-" * W + "+")
    if g["state"] != "play":
        rows.append("*** YOU WIN ***" if g["state"] == "won" else "*** GAME OVER ***")
    rows += [f"turn: {g['turn']}/{TURNS}  score: {g['score']}", f"status: {g['state']}", "keys: " + " ".join(legal(g))]
    f = facts(g)
    if g["state"] == "play":
        for k in legal(g):
            rows.append("state: " + '{"%s": "%s"}' % (k, f[k]))
    return rows


def play(scr, g):
    import curses
    curses.curs_set(0)
    curses.start_color()
    for n, c in enumerate([curses.COLOR_CYAN, curses.COLOR_YELLOW, curses.COLOR_GREEN, curses.COLOR_RED], 1):
        curses.init_pair(n, c, curses.COLOR_BLACK)
    look = {"@": 2, "B": 3, "~": 4, "*": 2, "E": 1}
    names = {curses.KEY_UP: "Up", curses.KEY_DOWN: "Down", curses.KEY_LEFT: "Left", curses.KEY_RIGHT: "Right"}
    while True:
        scr.erase()
        hh, ww = scr.getmaxyx()
        for y, row in enumerate(frame(g)[: hh - 1]):
            for x, ch in enumerate(row[: ww - 1]):
                scr.addstr(y, x, ch, curses.color_pair(1 if y == 0 else look.get(ch, 0)))
        scr.refresh()
        k = scr.getch()
        if k == ord("q") and g["state"] != "play":
            return
        if k in names:
            step(g, names[k])


def main():
    a = argparse.ArgumentParser()
    a.add_argument("--seed", type=int, default=7)
    a.add_argument("--frame", action="store_true")
    a.add_argument("--moves", default="")
    o = a.parse_args()
    g = new(o.seed)
    for m in filter(None, o.moves.split(",")):
        step(g, m)
    if o.frame:
        print("\n".join(frame(g)))
    else:
        import curses
        curses.wrapper(play, g)


if __name__ == "__main__":
    main()
