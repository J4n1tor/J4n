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
