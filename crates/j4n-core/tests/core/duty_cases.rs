//! The core's duties (the usage count, the look file's misses, the plan's step, the envoys' watch, the archive sweep) run once per
//! process, whatever number of screens are connected, and still run when none is: each screen is handed an event only after the
//! duties have seen it.

use crate::front_cases::{Fx, fx, fx_over, fx_trusting};
use crate::scripted::{Beat, Scripted, end, say};
use crate::world::{Scratch, open_log};
use j4n_core::branch::Switch;
use j4n_core::change::Actor;
use j4n_core::clock::Clock;
use j4n_core::doer::Caps;
use j4n_core::front::{Cfg, Said};
use j4n_core::log::New;
use j4n_proto::{Down, Up};
use serde_json::json;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

/// Wait until `ready`, for ten seconds at most.
fn wait(what: &str, ready: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !ready() {
        assert!(Instant::now() < end, "never: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// The screen leaves, and its channel is closed behind it.
fn leave(tx: &Sender<Up>, rx: &Receiver<Down>) {
    tx.send(Up::Quit).unwrap();
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Err(RecvTimeoutError::Disconnected) = rx.recv_timeout(Duration::from_millis(50)) {
            return;
        }
    }
    panic!("the channel stayed open after Quit");
}

fn looked(made: &str) -> Fx {
    let (project, home) = (Scratch::new("proj"), Scratch::new("home"));
    let (log, clock) = open_log(&project);
    let made = Scratch::new(made).join("look.generated.toml");
    fx_over(project, home, log, clock, Vec::new(), None, move |c: &mut Cfg| c.look_made = Some(made))
}

fn misses(f: &Fx, kind: &str) -> u32 {
    f.front.look_misses().get(&format!("kind:{kind}")).map_or(0, |m| m.n)
}

#[test]
fn two_screens_count_an_event_the_look_does_not_cover_once() {
    let f = looked("two");
    let (a, b) = (f.front.connect(), f.front.connect());
    f.rig.log.append(New::of("zz.seen", Actor::Core, json!({}))).unwrap();
    wait("the miss is counted", || misses(&f, "zz.seen") > 0);
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(misses(&f, "zz.seen"), 1, "one event, one miss, with two screens connected");
    drop((a, b));
}

fn three() -> String {
    let items: Vec<_> = ["a", "b", "c"].iter().map(|id| json!({ "id": id, "goal": format!("do {id}"), "reads": [], "writes": [], "depends": [], "done": format!("{id} works"), "where": "inline" })).collect();
    json!({ "approach": "Do a, b, then c.", "items": items }).to_string()
}

/// A front whose first line plans three items, and whose doer does each one it is given.
fn planned() -> Fx {
    let planning = vec![Beat::Session("sess".into()), say(&three()), end(&three())];
    let turns = vec![planning, vec![say("did a"), end("did a")], vec![say("did b"), end("did b")], vec![say("did c"), end("did c")]];
    let doer = Scripted::with_caps("claude", Caps { live: true, resume: true, ..Caps::default() }, turns);
    fx_trusting(vec![doer], Some("intake=flow"), |c: &mut Cfg| {
        c.doer = Some("claude".into());
        c.lanes = Switch::Auto;
    })
}

fn started(f: &Fx, goal: &str) -> usize {
    f.tasks().iter().filter(|r| r.spec.goal.starts_with(goal)).count()
}

#[test]
fn with_no_screen_connected_a_settled_turn_still_steps_the_plan() {
    let f = planned();
    let (tx, rx) = f.front.connect();
    leave(&tx, &rx);
    let Said::Started { task } = f.say("plan how to do a, b and c, then do them") else { panic!("{}", f.rig.dump()) };
    f.rig.finished(&task);
    wait("the plan starts its first item", || started(&f, "do a") > 0);
}

#[test]
fn a_front_that_never_had_a_screen_steps_the_plan() {
    let f = planned();
    f.front.drive();
    let Said::Started { task } = f.say("plan how to do a, b and c, then do them") else { panic!("{}", f.rig.dump()) };
    f.rig.finished(&task);
    wait("the plan starts its first item", || started(&f, "do a") > 0);
}

#[test]
fn two_screens_step_the_plan_once_for_each_settled_turn() {
    let f = planned();
    let (a, b) = (f.front.connect(), f.front.connect());
    let Said::Started { task } = f.say("plan how to do a, b and c, then do them") else { panic!("{}", f.rig.dump()) };
    f.rig.finished(&task);
    wait("the plan is reported", || !f.rig.of_kind("plan.reported").is_empty());
    std::thread::sleep(Duration::from_millis(400));
    let merged = |id: &str| f.rig.of_kind("plan.item").iter().filter(|e| e.data["id"] == id && e.data["state"] == "merged").count();
    let each = (started(&f, "do a"), started(&f, "do b"), started(&f, "do c"), merged("a"), merged("b"), merged("c"));
    assert_eq!(each, (1, 1, 1, 1, 1, 1), "{}", f.rig.dump());
    assert_eq!(f.rig.of_kind("plan.reported").len(), 1, "{}", f.rig.dump());
    drop((a, b));
}

#[test]
fn the_usage_a_screen_is_sent_after_a_reading_counts_it() {
    let f = fx(vec![Scripted::new("alpha", vec![vec![Beat::Session("s".into()), say("a"), end("a")]])], |_| {});
    let (tx, rx) = f.front.connect();
    tx.send(Up::Watch { bind: "usage:all".into() }).unwrap();
    let usage = |rx: &Receiver<Down>, want: &str| {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if let Ok(Down::Value { bind, value, .. }) = rx.recv_timeout(Duration::from_millis(50))
                && bind == "usage:all"
            {
                return value.to_string().contains(want);
            }
        }
        panic!("no usage was sent");
    };
    assert!(!usage(&rx, "0.37"), "nothing read yet");
    let at = f.rig.clock.now_ms();
    f.rig.log.append(New::of("run.window", Actor::Doer("claude".into()), json!({ "window": "five_hour", "utilization": 0.37, "resets_at": (at / 1000 + 4 * 3600) as i64, "status": "allowed" })).task("t9").thread("other")).unwrap();
    assert!(usage(&rx, "0.37"), "the first usage sent after the reading holds it");
    f.rig.log.append(New::of("run.metrics", Actor::Doer("claude".into()), json!({ "usd": 0.4321, "tokens_in": 10, "tokens_out": 5 })).task("t9").thread("other")).unwrap();
    assert!(usage(&rx, "1 run · 15 tokens · $0.43"), "the first usage sent after a run's cost holds it");
}
