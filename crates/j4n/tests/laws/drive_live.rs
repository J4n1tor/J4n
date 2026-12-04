//! DRIVE DV3's live check, run by hand (`#[ignore]`): a J4n with the pack `drive` on serves its data socket, a kit cell plays Lantern
//! Walk (`docs/dev/dg0/dv1/lantern.py`) with the real Jev, and the desktop app, attached from outside, shows the session. The test
//! waits on files in `DV3_DIR` so a shot can be taken at each beat: it writes `ready` (the J4n home) and waits for `go`, plays one
//! game, writes `played`, starts a second session (a program that echoes its lines in capitals), writes `echo`, and ends at `done`.
//! In: `TYPESAFE_API_KEY`, `DV3_DIR`.

use crate::run_cases::Dirs;
use j4n_connect::decide::{Decider, DeciderConfig, DeciderWire};
use j4n_connect::drivetool::DriveTools;
use j4n_connect::jevcap::{JevCap, Price};
use j4n_connect::kithost::{Host, KitSet};
use j4n_connect::model::Call;
use j4n_connect::model::doer::Tools;
use j4n_connect::net::Net;
use j4n_connect::py::PyTools;
use j4n_core::gate::Gate;
use j4n_core::gate::check::Gates;
use j4n_core::gate::grant::Grants;
use j4n_core::place::{Launch, Site};
use j4n_core::redact::Redactor;
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn wait_for(dir: &Path, name: &str) {
    let t = Instant::now();
    while !dir.join(name).exists() {
        assert!(t.elapsed() < Duration::from_secs(900), "no {name}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
#[ignore = "live: spends Jev and waits for a person or a script; run by hand"]
fn dv3_the_app_follows_a_session_jev_plays() {
    let key = std::env::var("TYPESAFE_API_KEY").expect("TYPESAFE_API_KEY");
    let beat = std::path::PathBuf::from(std::env::var("DV3_DIR").expect("DV3_DIR"));
    fs::create_dir_all(&beat).unwrap();
    let d = Dirs::new("dv3");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"drive\"\n").unwrap();
    fs::write(d.j4n_home().join("settings/wire-on.toml"), "api = 1\n[[setting]]\nid = \"wire.on\"\nvalue = true\n").unwrap();
    let root = crate::support::root().join("docs/dev/dg0/dv1");
    fs::copy(root.join("lantern.py"), d.project().join("lantern.py")).unwrap();
    let play = fs::read_to_string(root.join("play.py")).unwrap();
    let w = crate::doctor_flow::world(&d, true);
    let terms = w.terms.clone().expect("the pack is on");
    let served = j4n::sock::serve(&w.front, &d.j4n_home(), &d.project(), Some(terms.clone()), w.you.clone()).expect("the socket");
    let base = |p: &str| SourceFile { path: p.into(), text: fs::read_to_string(crate::support::root().join("packs/base").join(p)).unwrap() };
    let (tables, _) = Tables::load(vec![Layer::new(LayerKind::Pack, "base", vec![base("gates/shell.toml"), base("gates/modes.toml"), base("gates/paths.toml"), base("gates/egress.toml")])]);
    let gate = Gate::new(Gates::load(&tables).0, Grants::new("s1"));
    let drive = Arc::new(DriveTools::new(terms.clone(), Some(gate.clone())));
    let jev = Arc::new(Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: "https://api.typesafe.ai".into(), key, model: "jev-latest".into(), zone: None, net: Net::new(), backoff: vec![] }));
    let cap = Arc::new(JevCap::new(0.05, Some(Price { p_in: 0.042, p_out: 0.042 }), &[]));
    let set = KitSet { judge: true, red: Redactor::new(), egress: Arc::new(|_| Ok(())), jev_cap: Some(cap.clone()), ..KitSet::default() };
    let host = Host::new(set).with_jev(Some(jev)).with_offer(Some(drive.clone() as Arc<dyn Tools>)).with_guard(Some(gate.clone()));
    let py = PyTools::new().with_gate(gate).with_host(Arc::new(host));
    fs::write(beat.join("ready"), d.j4n_home().display().to_string()).unwrap();
    wait_for(&beat, "go");
    let site = Site::new("t1", &d.project());
    // a slower game than the check's own, so the app is seen between moves: each pick is held 1.2 s before it is sent
    let code = format!("SEED = 3\nTICK = 0\nLANES = 2\nNAME = 'lantern'\n{}", play.replace("    sc = s.send(pick=p,", "    time.sleep(1.2)\n    sc = s.send(pick=p,").replace("s.close()\n", "s.wait('change', 4000)\n"));
    let done = py.run(&Call { id: "g".into(), name: "py".into(), args: json!({ "code": code, "timeout": 170 }), bad: None }, &site, &|l: Launch| l);
    let game = done.text.lines().find_map(|l| l.strip_prefix("GAME ")).unwrap_or(&done.text).to_string();
    fs::write(beat.join("played"), &game).unwrap();
    eprintln!("{game}\nspent: ${:.4}", cap.spent());
    wait_for(&beat, "next");
    terms.end("t1");
    let echo = Call { id: "e".into(), name: "term_start".into(), args: json!({ "argv": ["python3", "-c", "import sys\nprint('type a line:', flush=True)\nfor l in sys.stdin: print(l.upper(), end='', flush=True)"], "name": "echo", "cols": 60, "rows": 8 }), bad: None };
    let out = drive.run(&echo, &Site::new("t2", &d.project()), &|l: Launch| l);
    assert!(!out.error, "{}", out.text);
    fs::write(beat.join("echo"), "").unwrap();
    wait_for(&beat, "done");
    let s = terms.get("t2", "echo").unwrap();
    fs::write(beat.join("echo.json"), s.value().to_string()).unwrap();
    terms.end("t2");
    drop(served);
    w.close();
}

/// The keys typed in the app's own Terminal panel reach the PTY, and the PTY takes the pane's size (run by hand, `#[ignore]`; no Jev).
/// A J4n with `drive` on serves its socket and starts a session that echoes its lines in capitals at 60 × 8; it writes `ready` (the J4n
/// home) in `DV3_DIR` and waits for `done`, while a driver opens the app on a headless output and types into its window
/// (`docs/dev/dg0/flagship/keys_live.py`); then it writes the session's value to `keys.json`.
#[test]
#[ignore = "live: waits for the app and a driver; run by hand"]
fn dv3_keys_typed_in_the_apps_window_reach_the_pty() {
    let beat = std::path::PathBuf::from(std::env::var("DV3_DIR").expect("DV3_DIR"));
    fs::create_dir_all(&beat).unwrap();
    let d = Dirs::new("dv3-keys");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"drive\"\n").unwrap();
    fs::write(d.j4n_home().join("settings/wire-on.toml"), "api = 1\n[[setting]]\nid = \"wire.on\"\nvalue = true\n").unwrap();
    let w = crate::doctor_flow::world(&d, true);
    let terms = w.terms.clone().expect("the pack is on");
    let served = j4n::sock::serve(&w.front, &d.j4n_home(), &d.project(), Some(terms.clone()), w.you.clone()).expect("the socket");
    let drive = DriveTools::new(terms.clone(), None);
    let echo = Call { id: "e".into(), name: "term_start".into(), args: json!({ "argv": ["python3", "-c", "import shutil, sys\nprint('type a line:', flush=True)\nfor l in sys.stdin: print(l.upper().rstrip(), shutil.get_terminal_size(), flush=True)"], "name": "echo", "cols": 60, "rows": 8 }), bad: None };
    let out = drive.run(&echo, &Site::new("t2", &d.project()), &|l: Launch| l);
    assert!(!out.error, "{}", out.text);
    fs::write(beat.join("ready"), format!("{}\n{}", d.j4n_home().display(), d.project().display())).unwrap();
    wait_for(&beat, "done");
    let s = terms.get("t2", "echo").unwrap();
    fs::write(beat.join("keys.json"), s.value().to_string()).unwrap();
    terms.end("t2");
    drop(served);
    w.close();
}
