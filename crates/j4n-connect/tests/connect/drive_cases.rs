//! The terminal verbs of the pack `drive` (DRIVE DV2), as code reaches them: a cell starts a program on a PTY (the one ask, at the
//! open), finds it again by name after a kernel restart, sends a tick's pick, and the rows say who chose each move. The Gate is the real
//! one with the base rules; the decider is a gateway on the loopback.

use crate::bench::base_layer;
use crate::mock::{Mock, Say};
use crate::world::Scratch;
use j4n_connect::decide::{Decider, DeciderConfig, DeciderWire};
use j4n_connect::drivetool::DriveTools;
use j4n_connect::kithost::{Host, KitSet};
use j4n_connect::model::Call;
use j4n_connect::model::doer::Tools;
use j4n_connect::net::Net;
use j4n_connect::py::PyTools;
use j4n_core::gate::check::Gates;
use j4n_core::gate::grant::Grants;
use j4n_core::gate::{Gate, ReadOnly};
use j4n_core::place::{BEHIND, Launch, Site};
use j4n_core::redact::Redactor;
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use j4n_drive::term::{Terms, wall};
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

const TAINT: &str = include_str!("../../../../packs/guard/gates/taint.toml");

/// A grid where a marker walks right to a goal, a move a key; it prints the keys it takes.
const WALK: &str = "import sys, os, tty, termios\nfd = sys.stdin.fileno()\nold = termios.tcgetattr(fd)\ntty.setraw(fd)\nx = 0\ndef draw():\n    sys.stdout.write('\\x1b[H\\x1b[2J' + '.' * x + '@' + '.' * (4 - x) + 'G\\r\\nkeys: Right Left\\r\\n' + ('WON\\r\\n' if x == 5 else ''))\n    sys.stdout.flush()\ndraw()\ntry:\n    while x < 5:\n        b = os.read(fd, 8)\n        if b in (b'\\x1b[C', b'\\x1bOC'):\n            x += 1\n        if b in (b'\\x1b[D', b'\\x1bOD'):\n            x = max(0, x - 1)\n        draw()\n    os.read(fd, 1)\nfinally:\n    termios.tcsetattr(fd, termios.TCSADRAIN, old)\n";

fn gate(taint: bool) -> Gate {
    let mut layers = vec![base_layer()];
    if taint {
        layers.push(Layer::new(LayerKind::Pack, "guard", vec![SourceFile { path: "taint.toml".into(), text: TAINT.into() }]));
    }
    let (tables, _) = Tables::load(layers);
    Gate::new(Gates::load(&tables).0, Grants::new("s1"))
}

fn terms() -> Arc<Terms> {
    Terms::new(wall::Walls { mem: None, path: None, manager: wall::Walls::manager() }, Redactor::new(), Duration::from_secs(600))
}

fn rig(mock: &Mock, terms: &Arc<Terms>, g: Gate) -> (PyTools, Arc<DriveTools>) {
    let drive = Arc::new(DriveTools::new(terms.clone(), Some(g.clone())));
    let jev = Arc::new(Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: mock.url(), key: "k-drive".into(), model: "jev-latest".into(), zone: None, net: Net::new().with_env(|_| None), backoff: vec![] }));
    let host = Host::new(KitSet { judge: true, red: Redactor::new(), egress: Arc::new(|_| Ok(())), ..KitSet::default() }).with_jev(Some(jev)).with_offer(Some(drive.clone() as Arc<dyn Tools>)).with_guard(Some(g.clone()));
    (PyTools::new().with_gate(g).with_host(Arc::new(host)), drive)
}

fn cell(t: &PyTools, site: &Site, code: &str, restart: bool) -> (String, Value) {
    let out = t.run(&Call { id: "c".into(), name: "py".into(), args: json!({ "code": code, "timeout": 60, "restart": restart }), bad: None }, site, &|l: Launch| l);
    (out.text.clone(), out.py.unwrap_or_default())
}

fn call(d: &DriveTools, site: &Site, name: &str, args: Value) -> (bool, String) {
    let c = Call { id: "d".into(), name: name.into(), args, bad: None };
    if let Some(g) = d.gate(&c, &site.task, site, ReadOnly::No) {
        return (false, format!("ASK {}", g.question));
    }
    let out = d.run(&c, site, &|l: Launch| l);
    (!out.error, out.text)
}

#[test]
fn a_cell_starts_a_game_ticks_and_sends_picks_and_a_later_cell_finds_it_by_name() {
    let mock = Mock::start(|_, _| Say::Json(200, json!({ "answers": { "move": { "choice": "Right", "confidence": 0.9 } }, "usage": { "input_tokens": 10, "output_tokens": 1 } })));
    let dir = Scratch::new("drive1");
    std::fs::write(dir.path().join("walk.py"), WALK).unwrap();
    let t = terms();
    let (py, _) = rig(&mock, &t, gate(false));
    let site = Site::new("dv1", dir.path());
    let start = "import j4n\ns = j4n.term.start(['python3', 'walk.py'], name='walk', cols=30, rows=5)\nprint(s.first.rows[0])";
    let (text, ev) = cell(&py, &site, start, false);
    assert!(text.contains("@....G"), "{text}");
    assert_eq!(ev["risk"], "read", "a driving cell reads: {ev}");
    // the kernel restarts: the session is the task's, found by name and argv
    let play = "import j4n\ns = j4n.term.start(['python3', 'walk.py'], name='walk')\nprint('resumed', s.first.resumed)\nj4n.tick(warm=True, session=s)\nsc = s.read()\nn = 0\nwhile 'WON' not in ''.join(sc.rows) and n < 10:\n    p = s.tick({'row': sc.rows[0]}, 'Which key now?', {'Right': 'one cell right', 'Left': 'one cell left'}, deadline=2.5)\n    sc = s.send(pick=p, wait={'until': 'change', 'timeout_ms': 1500})\n    n += 1\nprint(n, sc.rows[0], sc.sent)";
    let (text, ev) = cell(&py, &site, play, true);
    assert!(text.contains("resumed True") && text.contains("5 .....@G"), "{text}");
    let rows = ev["host"].as_array().unwrap();
    let sends: Vec<&Value> = rows.iter().filter(|r| r["tool"] == "term_send").collect();
    assert_eq!(sends.len(), 5, "{rows:?}");
    assert!(sends.iter().all(|r| r["by"] == "jev" && r["key"] == "Right"), "who chose each move is the host's row: {sends:?}");
    // the same pick twice is refused, and raw keys are `by: code`
    let (ok, said) = call(&py_drive(&t), &site, "term_send", json!({ "session": "walk", "pick": "pk-none" }));
    assert!(!ok && said.contains("not known"), "{said}");
    t.end("dv1");
}

fn py_drive(t: &Arc<Terms>) -> DriveTools {
    DriveTools::new(t.clone(), Some(gate(false)))
}

#[test]
fn a_shell_asks_on_every_send_and_forced_is_refused_after_a_tick_that_offered_none() {
    let dir = Scratch::new("drive2");
    std::fs::write(dir.path().join("walk.py"), WALK).unwrap();
    let t = terms();
    let d = py_drive(&t);
    let site = Site::new("dv2", dir.path());
    let (ok, said) = call(&d, &site, "term_start", json!({ "argv": ["cat"], "name": "sh" }));
    assert!(ok, "{said}");
    // `cat` is not a shell: a send goes; a shell's sends ask
    assert!(call(&d, &site, "term_send", json!({ "session": "sh", "text": "hi" })).0);
    let (ok, _) = call(&d, &site, "term_start", json!({ "argv": ["bash", "--norc"], "name": "bash" }));
    if ok {
        let (_, said) = call(&d, &site, "term_send", json!({ "session": "bash", "keys": ["Enter"] }));
        assert!(said.starts_with("ASK") && said.contains("is a shell"), "{said}");
    }
    // another task does not find the session at all
    let other = Site::new("dv2b", dir.path());
    let (ok, said) = call(&d, &other, "term_send", json!({ "session": "sh", "text": "x" }));
    assert!(!ok && said.contains("no terminal session"), "{said}");
    // a raw send is `by: code`; forced after a tick that offered none is refused
    let (_, said) = call(&d, &site, "term_send", json!({ "session": "sh", "keys": "a" }));
    assert_eq!(serde_json::from_str::<Value>(&said).unwrap()["sent"]["by"], "code");
    t.end("dv2");
}

#[test]
fn after_taint_a_send_asks_here_and_goes_in_a_box() {
    let dir = Scratch::new("drive3");
    let t = terms();
    let g = gate(true);
    let d = DriveTools::new(t.clone(), Some(g.clone()));
    let site = Site::new("dv3", dir.path());
    assert!(call(&d, &site, "term_start", json!({ "argv": ["cat"], "name": "c" })).0);
    assert!(g.taint("dv3", "https://example.com"));
    let (_, said) = call(&d, &site, "term_send", json!({ "session": "c", "text": "x" }));
    assert!(said.starts_with("ASK") && said.contains("example.com"), "{said}");
    let mut boxed = site.clone();
    boxed.notes.push(format!("{BEHIND}test: a box"));
    assert!(call(&d, &boxed, "term_send", json!({ "session": "c", "text": "x" })).0);
    t.end("dv3");
}

#[test]
fn a_program_outside_the_project_has_an_untrusted_screen() {
    let dir = Scratch::new("drive4");
    std::fs::write(dir.path().join("walk.py"), WALK).unwrap();
    let t = terms();
    let d = py_drive(&t);
    let site = Site::new("dv4", dir.path());
    let c = Call { id: "u".into(), name: "term_start".into(), args: json!({ "argv": ["cat"], "name": "c" }), bad: None };
    assert!(!d.run(&c, &site, &|l| l).error);
    assert_eq!(d.untrusted(&c).as_deref(), Some("terminal:cat"));
    let c2 = Call { id: "u2".into(), name: "term_start".into(), args: json!({ "argv": ["python3", "walk.py"], "name": "w" }), bad: None };
    let out = d.run(&c2, &site, &|l| l);
    assert!(!out.error && out.text.contains("\"project\":true"), "{}", out.text);
    assert_eq!(d.untrusted(&c2), None, "a game of the project is the project's");
    t.end("dv4");
}

#[test]
fn a_start_is_the_gates_one_question_and_a_resumed_start_asks_nothing() {
    let dir = Scratch::new("drive5");
    std::fs::write(dir.path().join("walk.py"), WALK).unwrap();
    let t = terms();
    let d = py_drive(&t);
    let site = Site::new("dv5", dir.path());
    let start = Call { id: "s".into(), name: "term_start".into(), args: json!({ "argv": ["python3", "walk.py"], "name": "w" }), bad: None };
    // read-only: the start is a program that may write, so the Gate holds it
    assert!(d.gate(&start, "dv5", &site, ReadOnly::Explicit).is_some());
    assert!(d.gate(&start, "dv5", &site, ReadOnly::No).is_none(), "a project's program in a task that writes starts");
    assert!(!d.run(&start, &site, &|l| l).error);
    assert!(d.gate(&start, "dv5", &site, ReadOnly::Explicit).is_none(), "the same name and argv while it runs is no new open");
    let read = Call { id: "r".into(), name: "term_read".into(), args: json!({}), bad: None };
    assert!(d.gate(&read, "dv5", &site, ReadOnly::Explicit).is_none());
    assert!(d.run(&read, &site, &|l| l).text.contains("\"session\":\"w\""));
    t.end("dv5");
}

/// The `tui-game` skill's files, as the doer copies them (DRIVE DV7): the fenced block after `` `name`: `` in its SKILL.md.
fn skill_file(name: &str) -> String {
    let text = include_str!("../../../../packs/drive/skills/tui-game/SKILL.md");
    let at = text.find(&format!("`{name}`:\n```python\n")).unwrap_or_else(|| panic!("{name} in the skill")) + name.len() + 14;
    text[at..].split("\n```").next().unwrap().to_string()
}

/// A decider that reads the facts of each key as a greedy player would: never drift or a block, the fewest steps to the beacon.
fn greedy(seen: &crate::mock::Seen, _: usize) -> Say {
    let body: Value = serde_json::from_str(&seen.body).unwrap_or_default();
    let crit = body.pointer("/questions/move/criteria").or_else(|| body.pointer("/question/criteria")).cloned().unwrap_or_else(|| {
        // the criteria sit under the one question, whatever its id
        body["questions"].as_object().and_then(|q| q.values().next()).map(|q| q["criteria"].clone()).unwrap_or_default()
    });
    let steps = |f: &str| if f.contains("drift") || f.contains("blocked") { 999 } else { f.split_whitespace().next().and_then(|n| n.parse::<i64>().ok()).unwrap_or(500) };
    let best = crit.as_object().and_then(|m| m.iter().min_by_key(|(_, f)| steps(f.as_str().unwrap_or(""))).map(|(k, _)| k.clone())).unwrap_or_default();
    Say::Json(200, json!({ "answers": { "move": { "choice": best, "confidence": 0.9 } }, "usage": { "input_tokens": 10, "output_tokens": 1 } }))
}

/// DV7: the skill's `drive.py`, as written there, plays the reference game (`fixtures/drive/ember`) on a PTY to its end with every move
/// picked by the decider, and prints `PLAYED`; the host's rows say `by: jev`, which the `played` claim reads. A game whose `state:` names a
/// key its `keys:` row does not list stops at the first screen with `STOP adapter`, sending nothing.
#[test]
fn the_skills_drive_py_plays_the_reference_game_to_a_win_and_stops_a_game_that_breaks_the_contract() {
    let mock = Mock::start(greedy);
    let dir = Scratch::new("dv7");
    let game = include_str!("../../../../fixtures/drive/ember/game.py");
    std::fs::write(dir.path().join("game.py"), game).unwrap();
    let t = terms();
    let (py, _) = rig(&mock, &t, gate(false));
    let site = Site::new("dv7", dir.path());
    let drive = skill_file("drive.py").replace("RULES = \"...\"", "RULES = \"Steer the ferry @ to the beacon B; drift ~ sinks it.\"");
    let (text, ev) = cell(&py, &site, &drive, false);
    assert!(text.contains("PLAYED") && text.contains("'end': 'won'"), "{text}");
    let sends: Vec<&Value> = ev["host"].as_array().unwrap().iter().filter(|r| r["tool"] == "term_send").collect();
    assert!(!sends.is_empty() && sends.iter().all(|r| r["by"] == "jev"), "{sends:?}");
    assert_eq!(ev["risk"], "read", "the skill's loop is a read for the kit's reader: {ev}");
    t.end("dv7");
    // a broken contract: the state row names a key that is not legal
    let bad = Scratch::new("dv7-bad");
    std::fs::write(bad.path().join("game.py"), game.replace("rows.append(\"state: \" + '{\"%s\": \"%s\"}' % (k, f[k]))", "rows.append('state: {\"Jump\": \"x\"}')")).unwrap();
    let site = Site::new("dv7b", bad.path());
    let (text, ev) = cell(&py, &site, &drive, false);
    assert!(text.contains("STOP adapter"), "{text}");
    assert!(ev["host"].as_array().is_none_or(|r| r.iter().all(|r| r["tool"] != "term_send")), "{ev}");
    t.end("dv7b");
}

/// A task whose place is a box with a memory scope of its own (the sealed row starts with `systemd-run`) starts its program as the box
/// made it: put in the drive's own scope, the box's `systemd-run` would find the names it reaches the user's manager by taken away by the
/// outer scope's `env -u`. A stand-in `systemd-run` says what it was given and runs what follows its `--`.
#[test]
fn a_program_of_a_task_in_a_box_with_its_own_scope_starts_as_the_box_made_it_and_its_scope_reaches_the_manager() {
    use std::os::unix::fs::PermissionsExt;
    let dir = Scratch::new("drive-scoped");
    let bin = dir.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let run = bin.join("systemd-run");
    std::fs::write(&run, "#!/bin/sh\necho \"scope xdg=[$XDG_RUNTIME_DIR]\"\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"\n").unwrap();
    std::fs::set_permissions(&run, std::fs::Permissions::from_mode(0o755)).unwrap();
    let env = std::process::Command::new("sh").args(["-c", "command -v env"]).output().unwrap();
    std::os::unix::fs::symlink(String::from_utf8_lossy(&env.stdout).trim(), bin.join("env")).unwrap();
    let walls = wall::Walls { mem: Some("1G".into()), path: Some(bin.display().to_string()), manager: vec![("XDG_RUNTIME_DIR".into(), "/run/user/1".into())] };
    let t = Terms::new(walls, Redactor::new(), Duration::from_secs(600));
    let d = DriveTools::new(t.clone(), None);
    let site = Site::new("dvs", dir.path());
    let sealed = run.display().to_string();
    let boxed = move |l: Launch| Launch { argv: [sealed.clone(), "--user".into(), "--scope".into(), "--".into()].into_iter().chain(l.argv.clone()).collect(), ..l };
    let out = d.run(&Call { id: "d".into(), name: "term_start".into(), args: json!({ "argv": ["cat"], "name": "c" }), bad: None }, &site, &boxed);
    assert!(!out.error, "{}", out.text);
    let (screen, how) = t.get("dvs", "c").unwrap().wait(&j4n_drive::term::Until::parse("text(scope)").unwrap(), Duration::from_secs(10));
    std::thread::sleep(Duration::from_millis(300));
    let rows = t.get("dvs", "c").unwrap().screen().rows.join("\n");
    assert_eq!(how, "met", "{:?}", screen.rows);
    assert!(rows.contains("scope xdg=[/run/user/1]") && !rows.contains("xdg=[]"), "one scope, the box's, and it reaches the manager:\n{rows}");
    t.end("dvs");
}
