//! The chat a screen is sent is its last turns, read from where they begin in the Log; the turns before them come as the screen scrolls
//! back, until it holds what a reading of the whole Log gives. Each case holds the rows sent against the rows of every event of the thread.

use crate::front_cases::{Fx, fx};
use crate::scripted::Scripted;
use j4n_core::change::Actor;
use j4n_core::fold::Fold;
use j4n_core::front::serve::{Serve, TURNS};
use j4n_core::front::turns::Turns;
use j4n_core::log::{Ev, Log, New};
use j4n_proto::{Down, Row, Up};
use serde_json::json;

const CHAT: &str = "chat:main";

fn put(log: &Log, kind: &str, by: Actor, data: serde_json::Value, task: Option<&str>) {
    let n = New::of(kind, by, data).thread("main");
    log.append(match task {
        Some(t) => n.task(t),
        None => n,
    })
    .expect("written");
}

/// `turns` turns of the chat `main` from turn `first` on: a line, a task, its words and its end. The task of every seventh turn ends only
/// after the next line, so that turn's lane still works when the line after it comes. `bound` writes a binding at the first turn.
fn talk(f: &Fx, first: usize, turns: usize, bound: Option<&str>) {
    let log = &f.rig.log;
    let mut late: Option<String> = None;
    for i in first..first + turns {
        if i == first
            && let Some(doer) = bound
        {
            put(log, "thread.bound", Actor::Core, json!({ "doer": doer, "model": "m1", "how": "elected" }), None);
        }
        f.rig.clock.advance(60_000);
        put(log, "chat.say", Actor::Operator, json!({ "text": format!("line {i}") }), None);
        if let Some(t) = late.take() {
            put(log, "task.settled", Actor::Core, json!({ "answer": "done", "ok": true }), Some(&t));
        }
        let task = format!("t{i}");
        let spec = json!({ "doer": "alpha", "goal": format!("line {i}"), "role": "work", "thread": "main", "place": "here" });
        put(log, "task.queued", Actor::Core, json!({ "spec": spec }), Some(&task));
        put(log, "task.started", Actor::Core, json!({ "doer": "alpha", "place": "here" }), Some(&task));
        f.rig.clock.advance(2_000);
        put(log, "run.message", Actor::Doer("alpha".into()), json!({ "final": true, "role": "assistant", "text": format!("answer {i}") }), Some(&task));
        if i % 7 == 3 {
            late = Some(task);
        } else {
            put(log, "task.settled", Actor::Core, json!({ "answer": "done", "ok": true }), Some(&task));
        }
    }
    if let Some(t) = late {
        put(log, "task.settled", Actor::Core, json!({ "answer": "done", "ok": true }), Some(&t));
    }
}

/// The rows of the chat as a reading of every event of the thread gives them: what was sent before the chat was read by its turns.
fn whole(f: &Fx) -> Vec<Row> {
    let events: Vec<Ev> = f.rig.log.read(0).filter(|e| e.thread.as_deref() == Some("main")).collect();
    let cut = j4n_core::front::chats::cleared_before(&events);
    let tagged: Vec<Ev> = events.iter().filter(|e| e.seq > cut).cloned().collect();
    // a lane row is sent with what runs it, which the Log alone does not say: the front adds it to every chat row it sends
    let mut rows = j4n_core::front::rows::fold_in(f.front.screen().show(), None, tagged.iter()).rows();
    f.front.lane_runs(&mut rows);
    rows
}

/// The rows of the chat in the last `Rows` of `downs`, and their `from`.
fn sent(downs: &[Down]) -> (Vec<Row>, u64) {
    downs
        .iter()
        .rev()
        .find_map(|d| match d {
            Down::Rows { bind, rows, from, total, .. } if bind == CHAT => {
                assert_eq!(*total, from + rows.len() as u64, "the total is the turns left out and the rows");
                Some((rows.clone(), *from))
            }
            _ => None,
        })
        .expect("the chat is sent")
}

fn more(s: &mut Serve) -> Vec<Down> {
    s.up(Up::Window { bind: CHAT.into(), from: 0, count: 0, sort: String::new(), find: String::new() }).0
}

/// The rows sent are the end of the whole chat, from the first of them on.
fn is_end_of(part: &[Row], all: &[Row]) {
    let at = all.iter().position(|r| r.key == part[0].key).unwrap_or_else(|| panic!("the first row sent, {:?}, is a row of the whole chat", part[0].key));
    assert_eq!(part, &all[at..], "the rows sent are the whole chat's from {:?} on", part[0].key);
}

#[test]
fn a_chat_is_sent_its_last_turns_and_the_turns_before_them_as_the_screen_scrolls_back() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    // a binding, then more turns than are sent, a `:fresh`, a second binding, and more
    talk(&f, 0, 50, Some("alpha"));
    put(&f.rig.log, "thread.fresh", Actor::Operator, json!({}), None);
    talk(&f, 50, 60, Some("beta"));
    let all = whole(&f);
    let mut s = Serve::new(f.front.clone());
    let reads = f.rig.log.reads();
    let (first, from) = sent(&s.up(Up::Watch { bind: CHAT.into() }).0);
    assert_eq!(f.rig.log.reads(), reads, "the chat was not read from the first event of the Log");
    assert!(from > 0 && first.len() < all.len(), "turns are left out: from {from}, {} of {} rows", first.len(), all.len());
    let lines = first.iter().filter(|r| r.parent.is_none()).count();
    assert!((TURNS..=TURNS + 1).contains(&lines), "the last turns, and the one a lane that still worked began in: {lines}");
    is_end_of(&first, &all);
    // the screen at the oldest turn it holds: more come, until none is left out, and then they are all of them
    let mut held = first;
    let mut asks = 0;
    loop {
        let (rows, from) = sent(&more(&mut s));
        assert!(rows.len() >= held.len(), "a scroll back never takes rows away");
        is_end_of(&rows, &all);
        held = rows;
        asks += 1;
        if from == 0 {
            break;
        }
        assert!(asks < 10, "the turns before come in a few asks");
    }
    assert_eq!(held, all, "scrolled back to the oldest turn, the chat is the whole of it");
    // asked again with none left out, nothing changed and nothing is sent
    assert!(more(&mut s).is_empty());
    // a screen that comes after the next line is sent the last turns again
    let mut again = Serve::new(f.front.clone());
    let (rows, from) = sent(&again.up(Up::Watch { bind: CHAT.into() }).0);
    assert!(from > 0);
    is_end_of(&rows, &all);
}

#[test]
fn a_cleared_chat_is_read_from_its_clear_and_history_brings_the_turns_before_it_back() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    talk(&f, 0, 30, Some("alpha"));
    put(&f.rig.log, "chat.cleared", Actor::Operator, json!({ "rows": 60 }), None);
    // fewer turns after the clear than are sent: the chat is what came after it, and nothing is left out
    talk(&f, 30, 10, None);
    let (rows, from) = sent(&Serve::new(f.front.clone()).up(Up::Watch { bind: CHAT.into() }).0);
    assert_eq!((rows, from), (whole(&f), 0), "the chat since the clear");
    // more turns after the clear than are sent
    talk(&f, 40, 50, None);
    let (rows, from) = sent(&Serve::new(f.front.clone()).up(Up::Watch { bind: CHAT.into() }).0);
    assert!(from > 0);
    is_end_of(&rows, &whole(&f));
    // `:history`: every turn is there again, the ones before the clear too, as the screen scrolls back
    put(&f.rig.log, "chat.history", Actor::Operator, json!({}), None);
    let all = whole(&f);
    assert!(all.iter().any(|r| r.cells.first().is_some_and(|c| c.text == "line 0")), "the whole chat holds the turns before the clear");
    let mut s = Serve::new(f.front.clone());
    let (mut rows, mut from) = sent(&s.up(Up::Watch { bind: CHAT.into() }).0);
    while from > 0 {
        (rows, from) = sent(&more(&mut s));
    }
    assert_eq!(rows, all);
}

#[test]
fn a_chat_seen_live_and_one_read_back_by_its_turns_are_the_same_rows() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    talk(&f, 0, 60, Some("alpha"));
    let mut live = Serve::new(f.front.clone());
    let (_, head) = (sent(&live.up(Up::Watch { bind: CHAT.into() }).0), f.rig.log.head());
    talk(&f, 60, 3, None);
    let fed: Vec<Down> = f.rig.log.read(head + 1).flat_map(|e| live.ev(&e)).collect();
    let (seen, from) = sent(&fed);
    let (read, again) = sent(&Serve::new(f.front.clone()).up(Up::Watch { bind: CHAT.into() }).0);
    assert!(from > 0 && again > 0);
    // the screen that watched holds more turns before them; from the first the new one holds, the rows are the same
    is_end_of(&read, &seen);
    is_end_of(&read, &whole(&f));
}

/// Scrolled back until none is left out: the rows the screen then holds, after how many asks.
fn scrolled_back(s: &mut Serve) -> (Vec<Row>, usize) {
    let (mut rows, mut from) = sent(&s.up(Up::Watch { bind: CHAT.into() }).0);
    let mut asks = 0;
    while from > 0 {
        assert!(asks < 20, "the turns before come in a few asks: still {from} left out");
        (rows, from) = sent(&more(s));
        asks += 1;
    }
    (rows, asks)
}

#[test]
fn a_task_that_runs_on_over_many_lines_does_not_stop_the_scroll_back() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    talk(&f, 0, 20, Some("alpha"));
    // a line whose task is still open a hundred lines on (a question nobody answered): every later turn begins where it did
    f.rig.clock.advance(60_000);
    put(&f.rig.log, "chat.say", Actor::Operator, json!({ "text": "a long one" }), None);
    let spec = json!({ "doer": "alpha", "goal": "a long one", "role": "work", "thread": "main", "place": "here" });
    put(&f.rig.log, "task.queued", Actor::Core, json!({ "spec": spec }), Some("long"));
    talk(&f, 21, 100, None);
    let mut s = Serve::new(f.front.clone());
    let (first, from) = sent(&s.up(Up::Watch { bind: CHAT.into() }).0);
    assert!(from > 0, "the turns before the long one are left out");
    is_end_of(&first, &whole(&f));
    let (rows, asks) = scrolled_back(&mut Serve::new(f.front.clone()));
    assert!(rows == whole(&f), "scrolled back, the whole chat");
    assert!(asks <= 2, "each ask reaches past the turn the long task began in: {asks} asks");
}

#[test]
fn a_chat_longer_than_the_rows_sent_scrolls_back_to_what_a_whole_reading_sends() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    talk(&f, 0, 220, Some("alpha"));
    let all = whole(&f);
    assert_eq!(all.len(), j4n_core::front::rows::SENT.min(all.len()));
    assert!(f.rig.log.read(0).filter(|e| e.kind == "chat.say").count() * 3 > j4n_core::front::rows::SENT, "the whole reading is cut to the rows sent");
    let (rows, _) = scrolled_back(&mut Serve::new(f.front.clone()));
    assert_eq!(rows, all, "the screen stops asking once the rows are more than are sent, holding what a whole reading sends");
}

#[test]
fn in_the_group_view_the_last_turns_are_the_end_of_the_whole_reading() {
    let f = fx(vec![Scripted::new("alpha", Vec::new())], |_| {});
    talk(&f, 0, 50, Some("alpha"));
    put(&f.rig.log, "thread.fresh", Actor::Operator, json!({}), None);
    talk(&f, 50, 60, Some("beta"));
    let show = f.front.screen().show();
    let group = || Some("Main".to_string());
    let of_main = |from: u64| -> Vec<Ev> { f.rig.log.read(from).filter(|e| e.thread.as_deref() == Some("main")).collect() };
    let all = j4n_core::front::rows::fold_in(show, group(), of_main(0).iter()).rows();
    for turns in [1, 7, TURNS, 80] {
        let w = f.front.turns_window("main", turns);
        assert!(w.from > 0, "{turns} turns: a window");
        let part = j4n_core::front::rows::fold_after(show, group(), w.bound.clone(), of_main(w.from).iter()).rows();
        is_end_of(&part, &all);
    }
}

/// Every event of the Log, through a fold of its own: where the fold the host kept should be.
fn every(log: &Log) -> Turns {
    let mut t = Turns::new();
    for e in log.read(0) {
        if t.wants(&e.kind) {
            t.apply(&e);
        }
    }
    t
}

#[test]
fn where_the_turns_of_an_old_log_begin_is_read_once_and_then_kept_in_a_snapshot() {
    use crate::world::Scratch;
    use j4n_core::clock::ManualClock;
    use j4n_core::fold::Folds;
    use j4n_core::log::Scope;
    use std::sync::Arc;
    let s = Scratch::new("turns-fold");
    let reopen = || {
        let clock = Arc::new(ManualClock::at(1_000));
        let (log, problems) = Log::open(&s.join(".j4n"), Scope::Project, crate::world::opts(&clock), j4n_core::redact::Redactor::new()).expect("opens");
        assert!(problems.is_empty(), "{problems:?}");
        log
    };
    let write = |log: &Log, first: usize| {
        for i in first..first + 45 {
            let n = |kind: &str, data| New::of(kind, Actor::Operator, data).thread("main");
            log.append(n("chat.say", json!({ "text": format!("line {i}") }))).expect("written");
            log.append(n("task.queued", json!({ "spec": { "doer": "alpha" } })).task(&format!("t{i}"))).expect("written");
            log.append(n("task.settled", json!({ "ok": true })).task(&format!("t{i}"))).expect("written");
        }
    };
    // a Log of 0.1.x and its folds: another fold's snapshot, none of the turns
    let log = reopen();
    log.append(New::of("thread.bound", Actor::Core, json!({ "doer": "alpha", "model": "m1" })).thread("main")).expect("written");
    write(&log, 0);
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(j4n_core::lanes::Lanes::new()), log.head());
    folds.attach(&log).expect("attached");
    log.sync();
    drop((folds, log));
    assert!(!s.join(".j4n/folds/turns.v1.json").exists());
    // the next start adds the fold as the wiring does, after the attach: its catch-up reads the Log once
    let start = || {
        let log = reopen();
        let folds = Folds::new(&s.join(".j4n/folds"));
        folds.add(Box::new(j4n_core::lanes::Lanes::new()), log.head());
        assert!(folds.attach_start(&log).expect("attached").is_empty());
        let turns = Turns::new();
        let added = folds.add(Box::new(turns.clone()), log.head());
        assert!(added.is_empty(), "{added:?}");
        (log, folds, turns)
    };
    let (log, folds, turns) = start();
    assert_eq!(folds.applied("turns"), Some(0), "no snapshot: it starts from the first event");
    assert!(folds.catch_up(&log).is_empty());
    let want = every(&log);
    for n in [1, TURNS, 44, 45, 46] {
        assert_eq!(turns.window("main", n), want.window("main", n), "the last {n} turns");
    }
    let w = turns.window("main", TURNS);
    assert_eq!((w.older, w.bound.clone()), (5, Some(("alpha".to_string(), "m1".to_string()))), "{w:?}");
    write(&log, 45);
    log.sync();
    log.wait_check();
    let head = log.head();
    drop((folds, log, turns));
    // a start after that takes the snapshot, and the events written after it, to the same windows
    let (log, folds, turns) = start();
    assert_eq!(folds.applied("turns"), Some(head), "the snapshot is at the head");
    write(&log, 90);
    assert!(folds.catch_up(&log).is_empty());
    let want = every(&log);
    for n in [1, TURNS, 100, 135, 136] {
        assert_eq!(turns.window("main", n), want.window("main", n), "the last {n} turns");
    }
    log.wait_check();
}
