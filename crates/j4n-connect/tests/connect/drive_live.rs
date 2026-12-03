//! DRIVE DV1's live check, run by hand (`#[ignore]`): Lantern Walk (`docs/dev/dg0/dv1/lantern.py`, an original grid) on a terminal
//! J4n holds, behind the real net cut, played by the real Jev through `j4n.tick` from the kit's kernel, under the kit's Jev cap.
//! In: `TYPESAFE_API_KEY`; `DV1_PLAN` as `tick:lanes:seeds` arms joined by `,` (e.g. `0:2:0-9,1.0:1:0-9,1.0:2:0-9`); `DV1_OUT`, a
//! file the games are written to as JSON lines; `DV1_USD`, the cap (0.30 by default).

use crate::bench::base_layer;
use crate::world::Scratch;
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
use j4n_core::table::Tables;
use j4n_drive::term::{Terms, wall};
use serde_json::json;
use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

#[test]
#[ignore = "live: spends Jev; run by hand with TYPESAFE_API_KEY"]
fn dv1_lantern_walk_played_by_jev() {
    let key = std::env::var("TYPESAFE_API_KEY").expect("TYPESAFE_API_KEY");
    let plan = std::env::var("DV1_PLAN").unwrap_or_else(|_| "0:2:0-2".into());
    let usd: f64 = std::env::var("DV1_USD").ok().and_then(|v| v.parse().ok()).unwrap_or(0.30);
    let out_path = std::env::var("DV1_OUT").unwrap_or_else(|_| "/tmp/dv1-games.jsonl".into());
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/dev/dg0/dv1");
    let dir = Scratch::new("dv1-live");
    std::fs::copy(root.join("lantern.py"), dir.path().join("lantern.py")).unwrap();
    let play = std::fs::read_to_string(root.join("play.py")).unwrap();
    let (tables, _) = Tables::load(vec![base_layer()]);
    let gate = Gate::new(Gates::load(&tables).0, Grants::new("s1"));
    let terms = Terms::new(wall::Walls { mem: Some("1G".into()), path: None, manager: wall::Walls::manager() }, Redactor::new(), Duration::from_secs(600));
    let drive = Arc::new(DriveTools::new(terms.clone(), Some(gate.clone())));
    let jev = Arc::new(Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: "https://api.typesafe.ai".into(), key, model: "jev-latest".into(), zone: None, net: Net::new(), backoff: vec![] }));
    let cap = Arc::new(JevCap::new(usd, Some(Price { p_in: 0.042, p_out: 0.042 }), &[]));
    let set = KitSet { judge: true, red: Redactor::new(), egress: Arc::new(|_| Ok(())), jev_cap: Some(cap.clone()), ..KitSet::default() };
    let host = Host::new(set).with_jev(Some(jev)).with_offer(Some(drive as Arc<dyn Tools>)).with_guard(Some(gate.clone()));
    let py = PyTools::new().with_gate(gate).with_host(Arc::new(host));
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&out_path).unwrap();
    for arm in plan.split(',') {
        let p: Vec<&str> = arm.split(':').collect();
        let (tick, lanes) = (p[0], p[1]);
        let (a, b) = p[2].split_once('-').unwrap_or((p[2], p[2]));
        for seed in a.parse::<u32>().unwrap()..=b.parse::<u32>().unwrap() {
            let site = Site::new(&format!("dv1-{tick}-{lanes}-{seed}"), dir.path());
            let code = format!("SEED = {seed}\nTICK = {tick}\nLANES = {lanes}\nNAME = 'lantern'\n{play}");
            let call = Call { id: format!("g{seed}"), name: "py".into(), args: json!({ "code": code, "timeout": 170 }), bad: None };
            let done = py.run(&call, &site, &|l: Launch| l);
            let line = done.text.lines().find_map(|l| l.strip_prefix("GAME ")).map(String::from);
            let rows = done.py.as_ref().map(|v| v["host"].clone()).unwrap_or_default();
            let sends = rows.as_array().map_or(0, |r| r.iter().filter(|r| r["tool"] == "term_send").count());
            let rec = match line {
                Some(l) => {
                    let mut v: serde_json::Value = serde_json::from_str(&l).unwrap();
                    v["send_rows"] = json!(sends);
                    v
                }
                None => json!({ "seed": seed, "tick": tick, "lanes": lanes, "error": done.text }),
            };
            eprintln!("{rec}");
            writeln!(out, "{rec}").unwrap();
            terms.end(&site.task);
        }
    }
    eprintln!("spent by the cap's count: ${:.4}", cap.spent());
}

/// How long a tick's round takes on the decider's kept connections: five ticks in a row, each timed (live, by hand).
#[test]
#[ignore = "live: five Jev calls"]
fn dv1_tick_rounds_on_kept_connections() {
    let key = std::env::var("TYPESAFE_API_KEY").expect("TYPESAFE_API_KEY");
    let jev = Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: "https://api.typesafe.ai".into(), key, model: "jev-latest".into(), zone: None, net: Net::new(), backoff: vec![] });
    let q = json!({ "move": { "type": "choice", "instructions": "Which key?", "criteria": { "Up": "lands on (2,2), 9 steps", "Right": "lands on (3,3), 8 steps" } } });
    jev.warm_tick(Duration::from_secs(3));
    for _ in 0..5 {
        let t = std::time::Instant::now();
        let r = jev.tick(&json!({ "at": "(2,3)" }), &q, Duration::from_secs(3));
        eprintln!("ROUND {} ms ok {}", t.elapsed().as_millis(), r.is_ok());
    }
}
