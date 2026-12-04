---
name: tui-game
when: game, games, terminal game, tui, curses, play it, turn-based
description: Read when asked to make a terminal game and play it. It gives the play contract (the rows J4n reads), the contract test to copy, and the drive.py that lets Jev play it through J4n's terminal.
cost: 2300
---
# Make an original turn-based terminal game, then let Jev play it

Work in this order, one plain command per shell line (no `&&`, no pipes, no heredocs), and ask nothing: pick and say.

1. **Invent the game.** Your own idea: a new name, new rules, new pieces. Never a known game's name, characters, rules or look
   (no snake, tetris, 2048, minesweeper, sokoban, pac-man, chess, wordle, rogue, or the like). Small: a board of at most
   12 x 8 cells, won or lost within 30 turns, and a greedy player that reads the `state:` facts can win.
2. **Write `game.py`** (Python 3 standard library only; `curses`; one file) with three parts:
   - `rules`: pure functions, no I/O: `new(seed)`, `legal(g)` (the keys this turn), `step(g, key)`, `facts(g)`
     (for each legal key, what that key would do by your own rules: how many steps from the nearest goal it then is,
     points it gains, danger; facts, never advice), `over(g)` (`"play"`, `"won"` or `"lost"`).
   - `frame(g) -> list[str]`: the screen as plain rows, at most 58 columns and 20 rows, ASCII and box drawing only:
     ```
     <TITLE IN CAPS>                       (row 0: the game's name)
     <the board>
     turn: 3/24  score: 40
     status: play                          (play, won or lost)
     keys: Up Down Left Right              (the legal keys now; names: Up Down Left Right Enter Space a-z 0-9)
     state: {"Up": "4 to goal, +5", "Down": "blocked"}
     ```
     `state:` rows are compact JSON objects naming only keys of the `keys:` row; split them one key a row if a row would pass
     58 columns. On a win or a loss, `frame` shows a big end banner (`YOU WIN` / `GAME OVER`) and the final score, and the
     `keys:` row is `keys: q`.
   - the curses part: colours (`curses.start_color`, at least four pairs: board, player, goal or danger, rows), the
     cursor hidden, `frame(g)` drawn each turn, one key read per turn. `KEY_RESIZE` and unknown keys are no move: redraw and
     read again. The game stays on its last screen until `q`. A window smaller than the frame draws what fits, never crashes.
   - `python3 game.py --seed N` plays; `python3 game.py --frame --seed N --moves Up,Left` prints `frame(g)` after those moves
     as plain text and exits (no curses).
3. **Write `test_game.py`** (`unittest`): your rules (a step, a block, a win, a loss), each a few lines.
4. **Copy `test_contract.py` below as it is** (it checks the rows J4n reads), then run `python3 -m unittest -q` until green.
   Never run `python3 game.py` without `--frame` in the shell: it has no terminal there.
5. **Copy `drive.py` below**, filling in only `RULES` (two sentences of your rules) and `QUESTION`. Run
   `j4n py --timeout 110 -f drive.py` (no Bash timeout of your own). It starts the game on J4n's terminal and Jev picks every
   move. If it prints `STOP stall`, you may change only `RULES` or `QUESTION` and run it again, at most twice. Never change
   `game.py` or the tests after the first run, never send a key yourself, never call a model from code.
6. **Report** the line `drive.py` printed, as it is, and the test line. Do not say it was played unless that line says
   `PLAYED`.

`test_contract.py`:
```python
import json, re, subprocess, sys, unittest

def frame(moves=""):
    argv = [sys.executable, "game.py", "--frame", "--seed", "7"] + (["--moves", moves] if moves else [])
    return subprocess.run(argv, capture_output=True, text=True, timeout=20, check=True).stdout.rstrip("\n").split("\n")

def rows(f, head):
    return [r.strip()[len(head):].strip() for r in f if r.strip().startswith(head)]

class Contract(unittest.TestCase):
    def check(self, f):
        self.assertLessEqual(len(f), 20)
        self.assertTrue(all(len(r) <= 58 for r in f), "a row passes 58 columns")
        self.assertTrue(f[0].strip(), "row 0 is the title")
        self.assertRegex(" ".join(rows(f, "turn:")), r"^\d+/\d+")
        self.assertLessEqual(int(re.search(r"/(\d+)", rows(f, "turn:")[0]).group(1)), 30)
        self.assertIn(rows(f, "status:")[0], ("play", "won", "lost"))
        keys = " ".join(rows(f, "keys:")).split()
        self.assertTrue(keys)
        for r in rows(f, "state:"):
            self.assertLessEqual(set(json.loads(r)), set(keys))
        self.assertFalse(re.search(r"[A-Za-z0-9_\-]{24,}", "\n".join(f)), "a long token-like string")
        return keys, rows(f, "status:")[0]

    def test_first_frame(self):
        keys, status = self.check(frame())
        self.assertEqual(status, "play")
        self.assertTrue(rows(frame(), "state:"), "facts for the keys")

    def test_the_game_ends_within_its_turns(self):
        moves = []
        for _ in range(31):
            keys, status = self.check(frame(",".join(moves)))
            if status != "play":
                return
            moves.append(keys[0])
        self.fail("still playing after its last turn")
```

`drive.py`:
```python
import j4n, json, time
RULES = "..."
HOW = "Each option is a key legal now; its facts come from the game's own rules (the state: rows)."
QUESTION = "Which key gets closest to winning?"

def rows(sc, head):
    return [r.strip()[len(head):].strip() for r in sc.rows if r.strip().startswith(head)]

def options(sc):
    keys, facts = " ".join(rows(sc, "keys:")).split(), {}
    for r in rows(sc, "state:"):
        facts.update(json.loads(r))
    return {k: str(facts.get(k, "")) for k in keys}, set(facts) - set(keys)

s = j4n.term.start(["python3", "game.py", "--seed", "7"], name="game")
j4n.tick(warm=True, session=s)
# a screen is read only once the program is quiet: one read mid-redraw shows a board and facts of two different turns
sc = s.wait("idle(150)", 3000)
opts, extra = options(sc)
if not opts or extra or not rows(sc, "status:"):
    print("STOP adapter", [r for r in sc.rows if r.strip()][-6:])
else:
    seen, by, sends, t0, stop = {}, {}, 0, time.monotonic(), ""
    while not stop:
        status = (rows(sc, "status:") or ["play"])[0]
        if status != "play" or sc.exited:
            stop = status
        elif time.monotonic() - t0 > 100 or sends >= 190:
            stop = "time"
        else:
            now = "\n".join(sc.rows)
            seen[now] = seen.get(now, 0) + 1
            if seen[now] >= 4:
                stop = "stall"
            else:
                opts, extra = options(sc)
                try:
                    p = s.tick({"rules": RULES, "how_to_read": HOW, "game": [r for r in sc.rows if r.strip()]}, QUESTION, opts, deadline=2.5)
                except j4n.HostError:
                    sc = s.wait("change", 200)
                    continue
                by[p.by] = by.get(p.by, 0) + 1
                sc = s.send(pick=p, wait={"until": "idle(150)", "timeout_ms": 3000})
                sends += 1
    last = [r for r in sc.rows if r.strip().startswith(("turn:", "status:"))]
    print("PLAYED" if by.get("jev") else "STOP", {"end": stop, "moves": sends, "by": by, "last": last})
```
