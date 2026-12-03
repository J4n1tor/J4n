//! `j4n.tick` (DRIVE DV1): the host keeps the deadline, a late answer is `none` and never seen by a later call, at most two requests
//! of a session are out (`busy` past that), a request is cut at 3 s, and every answer is a pick used once on its own session. The
//! decider is the real client against a gateway on the loopback that answers as each case says.

use crate::mock::{Mock, Say};
use crate::world::Scratch;
use j4n_connect::decide::{Decider, DeciderConfig, DeciderWire};
use j4n_connect::jevcap::{JevCap, Price};
use j4n_connect::kithost::{Host, KitSet};
use j4n_connect::model::Call;
use j4n_connect::model::doer::Tools;
use j4n_connect::net::Net;
use j4n_connect::py::PyTools;
use j4n_connect::tick::{self, ticks};
use j4n_core::place::{Launch, Site};
use j4n_core::redact::Redactor;
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

fn decider(mock: &Mock) -> Arc<Decider> {
    Arc::new(Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: mock.url(), key: "k-tick".into(), model: "jev-latest".into(), zone: None, net: Net::new().with_env(|_| None), backoff: vec![Duration::ZERO; 2] }))
}

/// A gateway that answers `choice` after `wait`, with a price.
fn answers(choice: &'static str, wait: Duration) -> Mock {
    Mock::start(move |_, _| Say::After(wait, Box::new(Say::Json(200, json!({ "answers": { "move": { "type": "choice", "choice": choice, "confidence": 0.8 } }, "usage": { "input_tokens": 100, "output_tokens": 2, "cost_usd": 0.001 } })))))
}

/// A tick's payload: options Left and Right, `none` when asked for.
fn asked(session: &str, within_ms: u64, none: bool, lanes: Option<u64>) -> Value {
    let mut crit = json!({ "Left": "turn left", "Right": "turn right" });
    if none {
        crit["none"] = json!("send nothing; the game keeps running");
    }
    let mut p = json!({ "calls": [{ "state": { "rules": "r", "how_to_read": "h", "game": { "head": [1, 2] } }, "questions": { "move": { "type": "choice", "instructions": "Which key now?", "criteria": crit } } }], "within_ms": within_ms, "session": session });
    if let Some(n) = lanes {
        p["lanes"] = json!(n);
    }
    p
}

/// A warmed session: its first tick does not wait past its deadline.
fn warmed(jev: &Arc<Decider>, task: &str, session: &str) {
    tick::tick(jev, None, task, &json!({ "warm": true, "session": session })).unwrap();
}

#[test]
fn an_answer_in_time_is_jevs_pick_and_its_id_is_used_once_on_its_own_session() {
    let mock = answers("Left", Duration::ZERO);
    let jev = decider(&mock);
    let (v, row) = tick::tick(&jev, None, "tk1", &asked("game", 1000, true, None)).unwrap();
    assert_eq!((v["choice"].as_str(), v["by"].as_str(), v["late"].as_bool()), (Some("Left"), Some("jev"), Some(false)), "{v}");
    assert_eq!(row["first"], true, "the first tick waits for its answer: {row}");
    let id = v["id"].as_str().unwrap();
    assert!(ticks().redeem("tk1", "other", id).unwrap_err().contains("another session"));
    assert!(ticks().redeem("tk1x", "game", id).unwrap_err().contains("another session"));
    let p = ticks().redeem("tk1", "game", id).unwrap();
    assert_eq!((p.choice.as_str(), p.by.as_str(), p.offered_none), ("Left", "jev", true));
    assert!(ticks().redeem("tk1", "game", id).unwrap_err().contains("not known"), "used once");
    assert!(ticks().redeem("tk1", "game", "pk-made-up").unwrap_err().contains("not known"));
    // the body to Jev is the wire's: state and one choice question, nothing of the tick's own
    let body = mock.seen().last().unwrap().json();
    assert_eq!(body["questions"]["move"]["type"], "choice");
    assert!(body.get("within_ms").is_none() && body.get("session").is_none(), "{body}");
}

#[test]
fn a_late_answer_is_none_and_is_kept_for_the_next_row_never_returned() {
    let n = Arc::new(AtomicUsize::new(0));
    let k = n.clone();
    let mock = Mock::start(move |seen, _| {
        let wait = if seen.method == "POST" && k.fetch_add(1, Ordering::SeqCst) == 0 { 600 } else { 0 };
        Say::After(Duration::from_millis(wait), Box::new(Say::Json(200, json!({ "answers": { "move": { "choice": "Right", "confidence": 0.7 } }, "usage": { "input_tokens": 50, "output_tokens": 1, "cost_usd": 0.002 } }))))
    });
    let jev = decider(&mock);
    warmed(&jev, "tk2", "g");
    let t = Instant::now();
    let (v, row) = tick::tick(&jev, None, "tk2", &asked("g", 200, true, None)).unwrap();
    assert!(t.elapsed() < Duration::from_millis(250), "the tick returns within its deadline + 50 ms: {:?}", t.elapsed());
    assert_eq!((v["choice"].as_str(), v["by"].as_str(), v["late"].as_bool()), (Some("none"), Some("late"), Some(true)), "{v}");
    assert_eq!(row["by"], "late");
    std::thread::sleep(Duration::from_millis(600));
    let (v2, row2) = tick::tick(&jev, None, "tk2", &asked("g", 800, true, None)).unwrap();
    assert_eq!((v2["choice"].as_str(), v2["by"].as_str()), (Some("Right"), Some("jev")), "the next tick is its own answer: {v2}");
    let late = row2["late_done"].as_array().expect("the late answer is in the next row");
    assert_eq!((late.len(), late[0]["choice"].as_str()), (1, Some("Right")));
    assert!((row2["usd"].as_f64().unwrap() - 0.004).abs() < 1e-9, "the late request's spend is counted: {row2}");
}

#[test]
fn without_none_a_late_or_busy_tick_fails_closed() {
    let mock = answers("Left", Duration::from_millis(500));
    let jev = decider(&mock);
    warmed(&jev, "tk3", "g");
    let late = tick::tick(&jev, None, "tk3", &asked("g", 100, false, Some(1))).unwrap_err();
    assert!(late.contains("no answer within 100 ms") && late.contains("offers no `none`"), "{late}");
    let busy = tick::tick(&jev, None, "tk3", &asked("g", 100, false, Some(1))).unwrap_err();
    assert!(busy.contains("still out"), "{busy}");
}

#[test]
fn two_requests_out_then_busy_and_one_lane_when_asked() {
    let mock = answers("Left", Duration::from_millis(900));
    let jev = decider(&mock);
    warmed(&jev, "tk4", "g");
    let by = |lanes| tick::tick(&jev, None, "tk4", &asked("g", 100, true, lanes)).unwrap().0["by"].as_str().unwrap().to_string();
    assert_eq!([by(None), by(None), by(None)], ["late", "late", "busy"]);
    assert_eq!(ticks().out("tk4", "g"), 2);
    std::thread::sleep(Duration::from_millis(1000));
    assert_eq!(ticks().out("tk4", "g"), 0, "both ended");
    assert_eq!([by(Some(1)), by(Some(1))], ["late", "busy"]);
    let before = mock.seen().len();
    by(Some(1));
    assert_eq!(mock.seen().len(), before, "a busy tick sends nothing");
}

#[test]
fn a_decider_that_stalls_is_cut_at_3_s_and_the_lane_frees() {
    let n = Arc::new(AtomicUsize::new(0));
    let k = n.clone();
    let mock = Mock::start(move |seen, _| {
        let wait = if seen.method == "POST" && k.fetch_add(1, Ordering::SeqCst) == 0 { 30_000 } else { 0 };
        Say::After(Duration::from_millis(wait), Box::new(Say::Json(200, json!({ "answers": { "move": { "choice": "Left" } } }))))
    });
    let jev = decider(&mock);
    warmed(&jev, "tk5", "g");
    let t = Instant::now();
    let mut bys = Vec::new();
    for _ in 0..50 {
        let (v, _) = tick::tick(&jev, None, "tk5", &asked("g", 60, true, Some(1))).unwrap();
        bys.push(v["by"].as_str().unwrap().to_string());
        assert!(ticks().out("tk5", "g") <= 1);
        std::thread::sleep(Duration::from_millis(80));
    }
    assert_eq!(bys[0], "late");
    assert!(bys[1..].iter().all(|b| b == "busy" || b == "jev" || b == "late"), "{bys:?}");
    let busy = bys.iter().filter(|b| *b == "busy").count();
    assert!(busy >= 30, "the stalled request held the one lane: {busy} busy of 50");
    assert!(bys.iter().rev().take(3).any(|b| b == "jev"), "after the cut the lane answers again: {bys:?}");
    assert!(t.elapsed() < Duration::from_secs(8));
}

#[test]
fn a_pick_outside_the_options_is_refused() {
    let mock = answers("Up", Duration::ZERO);
    let jev = decider(&mock);
    let why = tick::tick(&jev, None, "tk6", &asked("g", 1000, true, None)).unwrap_err();
    assert!(why.contains("not one of the options"), "{why}");
}

#[test]
fn a_pick_expires_a_second_after_its_deadline() {
    let mock = answers("Left", Duration::ZERO);
    let jev = decider(&mock);
    warmed(&jev, "tk7", "g");
    let (v, _) = tick::tick(&jev, None, "tk7", &asked("g", 100, true, None)).unwrap();
    std::thread::sleep(Duration::from_millis(1200));
    let why = ticks().redeem("tk7", "g", v["id"].as_str().unwrap()).unwrap_err();
    assert!(why.contains("expired") || why.contains("not known"), "{why}");
}

#[test]
fn a_late_request_holds_against_the_cap_and_settles_when_it_ends() {
    let mock = answers("Left", Duration::from_millis(400));
    let jev = decider(&mock);
    let cap = Arc::new(JevCap::new(1.0, Some(Price { p_in: 1.0, p_out: 1.0 }), &[]));
    warmed(&jev, "tk8", "g");
    let (v, _) = tick::tick(&jev, Some(&cap), "tk8", &asked("g", 100, true, None)).unwrap();
    assert_eq!(v["by"], "late");
    assert_eq!(cap.spent(), 0.0, "held, not spent, while it runs");
    std::thread::sleep(Duration::from_millis(600));
    assert!((cap.spent() - 0.001).abs() < 1e-9, "settled at the reply's price: {}", cap.spent());
    // a refused reservation sends nothing and frees the lane
    let full = Arc::new(JevCap::new(0.000_001, Some(Price { p_in: 1.0, p_out: 1.0 }), &[]));
    let before = mock.seen().len();
    assert!(tick::tick(&jev, Some(&full), "tk8", &asked("g", 100, true, None)).unwrap_err().contains("kit.jev_usd"));
    assert_eq!((mock.seen().len(), ticks().out("tk8", "g")), (before, 0));
}

#[test]
fn bad_shapes_are_refused_before_anything_is_sent() {
    let mock = answers("Left", Duration::ZERO);
    let jev = decider(&mock);
    let mut two = asked("g", 100, true, None);
    two["calls"] = json!([two["calls"][0], two["calls"][0]]);
    let mut slow = asked("g", 5000, true, None);
    slow["lanes"] = json!(1);
    for (p, says) in [(two, "one request"), (slow, "deadline"), (asked("g", 100, true, Some(3)), "lanes"), (asked("bad name!", 100, true, None), "session")] {
        assert!(tick::tick(&jev, None, "tk9", &p).unwrap_err().contains(says), "{says}");
    }
    assert!(mock.seen().is_empty());
}

fn site(dir: &Scratch, task: &str) -> Site {
    Site::new(task, dir.path())
}

#[test]
fn sixty_ticks_from_a_cell_are_rows_of_its_one_py_cell_event() {
    let mock = answers("Right", Duration::ZERO);
    let host = Host::new(KitSet { judge: true, red: Redactor::new(), egress: Arc::new(|_| Ok(())), ..KitSet::default() }).with_jev(Some(decider(&mock)));
    let tools = PyTools::new().with_host(Arc::new(host));
    let dir = Scratch::new("tick60");
    let code = "import j4n\nj4n.tick(warm=True, session='g')\nbys = {}\nfor i in range(60):\n    p = j4n.tick({'game': i}, 'Which key now?', {'Left': 'turn left', 'Right': 'turn right'}, none='send nothing', deadline=0.8, session='g')\n    bys[p.by] = bys.get(p.by, 0) + 1\nprint(bys, p.choice, p)";
    let out = tools.run(&Call { id: "c".into(), name: "py".into(), args: json!({ "code": code, "timeout": 60 }), bad: None }, &site(&dir, "tk10"), &|l: Launch| l);
    assert!(!out.error, "{}", out.text);
    assert!(out.text.contains("Right Pick(choice='Right'"), "{}", out.text);
    let cell = out.py.expect("one py.cell");
    let rows = cell["host"].as_array().unwrap();
    assert_eq!(rows.iter().filter(|r| r["call"] == "tick" && r.get("by").is_some()).count(), 60, "{}", out.text);
    assert_eq!(cell["risk"], "read", "a tick loop is a reading cell");
}

#[test]
fn with_kit_judge_off_a_tick_sends_nothing() {
    let mock = answers("Right", Duration::ZERO);
    let host = Host::new(KitSet { judge: false, ..KitSet::default() }).with_jev(Some(decider(&mock)));
    let (reply, _) = host.serve_for("tk11", "jev_many", &asked("g", 500, true, None));
    assert!(reply["error"].as_str().unwrap().contains("kit.judge"));
    assert!(mock.seen().is_empty());
}
