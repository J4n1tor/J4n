//! Each line of the Log carries `prev`, the link of the line before it, and a reader says where the
//! chain breaks. A break is told in the Log once (`log.broken`), and what the Lanes fold holds as the commands a task ran (the evidence
//! of the items' checks) from the lines between the break and that note is dropped.

use crate::world::*;
use j4n_core::change::Actor;
use j4n_core::clock::ManualClock;
use j4n_core::fold::Fold;
use j4n_core::lanes::Lanes;
use j4n_core::log::{Ev, Log, Opts, Scope, link};
use j4n_core::redact::Redactor;
use j4n_core::table::Problem;
use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::Write;
use std::sync::Arc;

const SEG: &str = ".j4n/log/0001.jsonl";

fn lines(s: &Scratch, seg: &str) -> Vec<String> {
    s.read(seg).lines().map(String::from).collect()
}

fn reopen(s: &Scratch, segment_bytes: u64) -> (Log, Vec<Problem>) {
    let clock = Arc::new(ManualClock::at(5_000));
    Log::open(&s.join(".j4n"), Scope::Project, Opts { segment_bytes, ..opts(&clock) }, Redactor::new()).expect("opens")
}

/// A log of `n` events, written and closed.
fn seed(tag: &str, n: u64) -> Scratch {
    let s = Scratch::new(tag);
    let (log, _) = open_log(&s);
    for i in 0..n {
        log.append(ev("run.shell", json!({ "i": i, "cmd": "cargo test", "exit": 0 }))).unwrap();
    }
    drop(log);
    s
}

fn problems_of(log: &Log) -> Vec<String> {
    let mut r = log.read(0);
    r.by_ref().for_each(drop);
    r.into_problems().iter().map(|p| p.to_string()).collect()
}

fn told(log: &Log) -> Vec<Ev> {
    all(log).into_iter().filter(|e| e.kind == "log.broken").collect()
}

#[test]
fn every_line_carries_the_link_of_the_one_before_across_segments_and_restarts() {
    let s = Scratch::new("i9-links");
    let clock = Arc::new(ManualClock::at(1_000));
    let (log, _) = Log::open(&s.join(".j4n"), Scope::Project, Opts { segment_bytes: 600, ..opts(&clock) }, Redactor::new()).unwrap();
    for i in 0..6 {
        log.append(ev("a.b", json!({ "i": i }))).unwrap();
    }
    drop(log);
    let (log, found) = reopen(&s, 600);
    assert!(found.is_empty(), "{found:?}");
    log.append(ev("a.b", json!({ "i": 6 }))).unwrap();
    drop(log);
    let segs: Vec<String> = (1..=9).map(|i| format!(".j4n/log/{i:04}.jsonl")).filter(|p| s.exists(p)).collect();
    assert!(segs.len() > 1, "the log rotated: {segs:?}");
    let all_lines: Vec<String> = segs.iter().flat_map(|p| lines(&s, p)).collect();
    assert_eq!(all_lines.len(), 7);
    assert!(!all_lines[0].contains("\"prev\""), "the first line has nothing before it");
    for pair in all_lines.windows(2) {
        let prev: Value = serde_json::from_str(&pair[1]).unwrap();
        assert_eq!(prev["prev"], link(pair[0].as_bytes()), "{}", pair[1]);
    }
    let (log, found) = reopen(&s, 600);
    assert!(found.is_empty() && problems_of(&log).is_empty() && told(&log).is_empty());
}

#[test]
fn an_edited_line_breaks_the_chain_and_the_read_says_where() {
    let s = seed("i9-edit", 5);
    let text = s.read(SEG);
    // the doer's edit: a failed command made to look green, in the third event
    let forged = text.lines().map(|l| if l.contains("\"i\":2") { l.replace("\"exit\":0", "\"exit\":1").replace("cargo test", "cargo tes_") } else { l.to_string() }).collect::<Vec<_>>().join("\n") + "\n";
    assert_ne!(forged, text);
    fs::write(s.join(SEG), forged).unwrap();
    let (log, found) = reopen(&s, 8 << 20);
    let said = problems_of(&log);
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("0001.jsonl:4") && said[0].contains("chain of the log is broken"), "{said:?}");
    assert!(found.is_empty(), "the open itself reads only the tail: {found:?}");
    let mut r = log.read(0);
    r.by_ref().for_each(drop);
    assert_eq!(r.broken(), [(2, "0001.jsonl:4".to_string())], "events up to 2 still fit");
}

#[test]
fn a_line_added_while_the_log_is_open_is_found_at_the_core_s_next_line() {
    let s = Scratch::new("i9-add");
    let (log, _) = open_log(&s);
    log.append(ev("run.shell", json!({ "cmd": "cargo test", "exit": 1 }))).unwrap();
    // a doer that read the last line makes a line that follows it perfectly, and says its command passed
    let last = lines(&s, SEG).pop().unwrap();
    let fake = json!({ "seq": 2, "at_ms": 1, "kind": "run.shell", "task": "t1", "by": "core", "prev": link(last.as_bytes()), "data": { "cmd": "cargo test", "exit": 0 } });
    File::options().append(true).open(s.join(SEG)).unwrap().write_all(format!("{fake}\n").as_bytes()).unwrap();
    assert_eq!(problems_of(&log), Vec::<String>::new(), "a line that fits is no break until something follows it");
    log.append(ev("task.settled", json!({}))).unwrap();
    let said = problems_of(&log);
    assert!(said.iter().any(|m| m.contains("0001.jsonl:3") && m.contains("broken")), "{said:?}");
}

#[test]
fn a_break_is_told_in_the_log_once_to_the_sinks_and_not_again_at_the_next_start() {
    let s = seed("i9-told", 4);
    let text = s.read(SEG);
    let mut v: Vec<String> = text.lines().map(String::from).collect();
    v.remove(1); // an event cut out: seq 3 now follows seq 1 (line 2 does not fit line 1)
    fs::write(s.join(SEG), v.join("\n") + "\n").unwrap();
    let (log, _) = reopen(&s, 8 << 20);
    struct Spy(Arc<std::sync::Mutex<Vec<String>>>);
    impl j4n_core::log::Sink for Spy {
        fn event(&mut self, ev: &Ev) {
            self.0.lock().unwrap().push(format!("{}:{}", ev.seq, ev.kind));
        }
    }
    let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
    let attached = log.attach(Box::new(Spy(seen.clone())), 0).unwrap();
    assert!(attached.iter().any(|p| p.to_string().contains("broken")), "{attached:?}");
    let tell = told(&log);
    assert_eq!(tell.len(), 1, "{tell:?}");
    assert_eq!((tell[0].by.clone(), tell[0].data["after"].as_u64(), tell[0].data["at"].as_str()), (Actor::Core, Some(0), Some("0001.jsonl:2")), "nothing before the cut was ever matched by a successor, so none of it is trusted");
    assert_eq!(seen.lock().unwrap().last().map(String::as_str), Some("5:log.broken"), "the sink that replayed is told too");
    // a second attach in the same run, and a new start: the break is still in the file, and no second note is made
    log.attach(Box::new(Spy(seen.clone())), log.head()).unwrap();
    drop(log);
    let (log, _) = reopen(&s, 8 << 20);
    log.attach(Box::new(Spy(seen.clone())), 0).unwrap();
    assert_eq!(told(&log).len(), 1);
    // the events the core writes after the note chain from it
    log.append(ev("a.b", json!({}))).unwrap();
    let said = problems_of(&log);
    assert_eq!(said.iter().filter(|m| m.contains("broken")).count(), 1, "only the one old break: {said:?}");
}

/// A sink that follows from the head reads the files only while no attach of the run has: the first checks the chain and tells a
/// break, a later one at the head reads nothing, and one from behind the head is caught up from the files as an attach is.
#[test]
fn a_sink_that_follows_from_the_head_reads_nothing_once_the_chain_was_checked_and_one_from_behind_is_caught_up() {
    let s = seed("follow-head", 4);
    let text = s.read(SEG);
    let mut v: Vec<String> = text.lines().map(String::from).collect();
    v.remove(1);
    fs::write(s.join(SEG), v.join("\n") + "\n").unwrap();
    let (log, _) = reopen(&s, 8 << 20);
    struct Spy(Arc<std::sync::Mutex<Vec<u64>>>);
    impl j4n_core::log::Sink for Spy {
        fn event(&mut self, ev: &Ev) {
            self.0.lock().unwrap().push(ev.seq);
        }
    }
    let (first, ahead, behind) = (Arc::new(std::sync::Mutex::new(Vec::new())), Arc::new(std::sync::Mutex::new(Vec::new())), Arc::new(std::sync::Mutex::new(Vec::new())));
    // the run's first: it reads, and the break is told
    let said = log.follow(Box::new(Spy(first.clone())), log.head()).unwrap();
    assert!(said.iter().any(|p| p.to_string().contains("broken")), "{said:?}");
    assert_eq!(told(&log).len(), 1);
    let head = log.head();
    let said = log.follow(Box::new(Spy(ahead.clone())), head).unwrap();
    assert!(said.is_empty(), "the files were read again: {said:?}");
    let said = log.follow(Box::new(Spy(behind.clone())), 1).unwrap();
    assert!(said.iter().any(|p| p.to_string().contains("broken")), "{said:?}");
    assert_eq!(told(&log).len(), 1, "the break is told once");
    log.append(ev("a.b", json!({}))).unwrap();
    assert_eq!(*first.lock().unwrap(), vec![head, head + 1], "from the head on: the note of the break and the new event");
    assert_eq!(*ahead.lock().unwrap(), vec![head + 1], "the new event");
    assert_eq!(*behind.lock().unwrap(), vec![3, 4, head, head + 1], "the events after seq 1, the note and the new event");
}

/// A start checks the chain once. With its folds saved at the head, their attach reads the files and tells an old line edited between
/// two starts, and the task loop that follows reads nothing and tells nothing twice; a loop started with no attach before it reads
/// the files itself.
#[test]
fn a_start_tells_a_line_edited_since_the_last_start_once_with_its_folds_saved_and_without_them() {
    use j4n_core::fold::Folds;
    use j4n_core::task::{Config, Tasks};
    use j4n_core::timer::Timers;
    let home = Scratch::new("start-edited-home");
    let start = |s: &Scratch, attach: bool| {
        let (log, _) = reopen(s, 8 << 20);
        let folds = Folds::new(&s.join(".j4n/folds"));
        if attach {
            folds.attach(&log).unwrap();
        }
        let timers = Arc::new(Timers::start(&log));
        let (tasks, _) = Tasks::start(Config::new(&log, &folds, &timers, s.path(), home.path())).unwrap();
        log.sync();
        drop(tasks);
        told(&log).len()
    };
    let edit = |s: &Scratch| fs::write(s.join(SEG), s.read(SEG).replacen("cargo test", "cargo build", 1)).unwrap();
    let saved = seed("start-edited", 4);
    assert_eq!(start(&saved, true), 0, "a clean start tells nothing");
    assert!(fs::read_dir(saved.join(".j4n/folds")).is_ok_and(|d| d.count() > 0), "a start saves the folds");
    edit(&saved);
    assert_eq!(start(&saved, true), 1, "the start with its folds saved tells the edit once");
    assert_eq!(start(&saved, true), 1, "and the next start does not tell it again");
    let bare = seed("start-edited-bare", 4);
    edit(&bare);
    assert_eq!(start(&bare, false), 1, "a loop with no attach before it checks the chain");
}

/// The start's attach with the folds saved at the head reads no file on the way: an old line edited between two starts is told by the check
/// that runs beside the start, once, even when an attach from behind meets the same break, and the next start does not tell it again.
/// Until the note comes the Lanes fold still holds the old evidence; once it comes the command a task ran before it is no evidence.
#[test]
fn a_start_with_its_folds_saved_reads_nothing_on_the_way_and_tells_an_edited_old_line_once_from_beside_it() {
    use j4n_core::fold::Folds;
    use j4n_core::log::New;
    use j4n_core::task::{Config, Tasks};
    use j4n_core::timer::Timers;
    let s = Scratch::new("start-later");
    let home = Scratch::new("start-later-home");
    let (log, _) = open_log(&s);
    let spec = json!({ "spec": { "goal": "g", "doer": "d", "parent": "t1", "thread": "main", "role": "check", "tune": {} } });
    log.append(New { task: Some("t2".into()), thread: Some("main".into()), ..New::of("task.queued", Actor::Core, spec) }).unwrap();
    log.append(New { task: Some("t2".into()), ..New::of("run.shell", Actor::Doer("claude".into()), json!({ "cmd": "cargo test", "exit": 0 })) }).unwrap();
    for i in 0..40 {
        log.append(ev("a.b", json!({ "i": i, "text": "placeholder words of a line" }))).unwrap();
    }
    drop(log);
    // a start and a quit save the folds at the head
    let start = || {
        let (log, _) = reopen(&s, 8 << 20);
        let (folds, lanes) = (Folds::new(&s.join(".j4n/folds")), Lanes::new());
        folds.add(Box::new(lanes.clone()), log.head());
        let said = folds.attach_start(&log).unwrap();
        let timers = Arc::new(Timers::start(&log));
        let (tasks, _) = Tasks::start(Config::new(&log, &folds, &timers, s.path(), home.path())).unwrap();
        (log, folds, lanes, tasks, said)
    };
    let (log, _folds, lanes, tasks, said) = start();
    assert!(said.is_empty(), "{said:?}");
    log.wait_check();
    assert_eq!((told(&log).len(), lanes.ran("t2").len()), (0, 1), "a clean start tells nothing");
    log.sync();
    drop((tasks, log));
    fs::write(s.join(SEG), s.read(SEG).replacen("\"goal\":\"g\"", "\"goal\":\"h\"", 1)).unwrap();
    let (log, _folds, lanes, tasks, said) = start();
    assert!(said.is_empty(), "the start read the segment on its way: {said:?}");
    // the core writes on while the check runs, and an attach from behind meets the same break
    for i in 0..20 {
        log.append(ev("a.c", json!({ "i": i }))).unwrap();
    }
    struct Spy;
    impl j4n_core::log::Sink for Spy {
        fn event(&mut self, _: &Ev) {}
    }
    log.attach(Box::new(Spy), 0).unwrap();
    log.wait_check();
    let tell = told(&log);
    assert_eq!(tell.len(), 1, "{tell:?}");
    assert_eq!((tell[0].data["after"].as_u64(), tell[0].data["at"].as_str()), (Some(0), Some("0001.jsonl:2")));
    assert!(log.notes().iter().any(|p| p.to_string().contains("0001.jsonl:2") && p.to_string().contains("broken")), "the check says where: {:?}", log.notes());
    assert_eq!(lanes.ran("t2"), Vec::<(String, i64)>::new(), "the green exit before the note is no evidence");
    assert!(problems_of(&log).iter().filter(|m| m.contains("broken")).count() == 1, "the events written while the check ran chain clean");
    log.sync();
    drop((tasks, log));
    let (log, _folds, _lanes, tasks, said) = start();
    assert!(said.is_empty(), "{said:?}");
    log.wait_check();
    assert_eq!(told(&log).len(), 1, "the next start does not tell it again");
    drop((tasks, log));
}

/// A fold added after the start's attach with no snapshot of its own (new in this version, or of a new version) has not seen the Log:
/// an event written before its catch-up, such as the note of a break the check beside the start found, waits for the catch-up, and
/// the fold gets the whole Log, not only what came after that event.
#[test]
fn a_fold_added_after_the_starts_attach_with_no_snapshot_gets_the_whole_log_whatever_is_written_before_its_catch_up() {
    use j4n_core::changes::Changes;
    use j4n_core::fold::Folds;
    use j4n_core::log::New;
    let s = Scratch::new("start-late-fold");
    let (log, _) = open_log(&s);
    let spec = json!({ "spec": { "goal": "g", "doer": "d", "parent": "t1", "thread": "main", "role": "check", "tune": {} } });
    log.append(New { task: Some("t2".into()), thread: Some("main".into()), ..New::of("task.queued", Actor::Core, spec) }).unwrap();
    log.append(New { task: Some("t2".into()), ..New::of("run.shell", Actor::Doer("claude".into()), json!({ "cmd": "cargo test", "exit": 0 })) }).unwrap();
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Changes::new()), log.head());
    folds.attach(&log).unwrap();
    log.sync();
    drop((folds, log));
    // the next start: the fold saved at the head, then one with no snapshot, as `wire::open` adds them
    let (log, _) = reopen(&s, 8 << 20);
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Changes::new()), log.head());
    assert!(folds.attach_start(&log).unwrap().is_empty());
    let lanes = Lanes::new();
    folds.add(Box::new(lanes.clone()), log.head());
    log.append(ev("a.b", json!({}))).unwrap();
    folds.catch_up(&log);
    assert_eq!(lanes.ran("t2"), [("cargo test".to_string(), 0)], "the fold got the Log from its first event");
    log.wait_check();
}

/// A Log of 0.1.0, written before the chain, starts clean through the start's attach, and its check says nothing.
#[test]
fn a_log_from_before_the_chain_starts_clean_with_the_check_beside_the_start() {
    use j4n_core::fold::Folds;
    let s = Scratch::new("start-later-old");
    let plain: Vec<String> = (1..=30).map(|i| json!({ "seq": i, "at_ms": i, "kind": "a.b", "by": "core", "class": "project", "data": { "i": i } }).to_string()).collect();
    s.put(SEG, &(plain.join("\n") + "\n"));
    let (log, _) = reopen(&s, 8 << 20);
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), log.head());
    folds.attach(&log).unwrap();
    log.sync();
    drop((folds, log));
    let (log, _) = reopen(&s, 8 << 20);
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), log.head());
    assert!(folds.attach_start(&log).unwrap().is_empty());
    log.wait_check();
    assert!(told(&log).is_empty() && log.notes().is_empty(), "{:?}", log.notes());
    log.append(ev("a.b", json!({}))).unwrap();
    assert!(problems_of(&log).is_empty());
}

#[test]
fn a_log_from_before_the_chain_reads_clean_and_the_chain_starts_at_the_first_new_line() {
    let s = Scratch::new("i9-old");
    let plain: Vec<String> = (1..=3).map(|i| json!({ "seq": i, "at_ms": i, "kind": "a.b", "by": "core", "class": "project", "data": { "i": i } }).to_string()).collect();
    s.put(SEG, &(plain.join("\n") + "\n"));
    let (log, found) = reopen(&s, 8 << 20);
    assert!(found.is_empty(), "{found:?}");
    log.append(ev("a.b", json!({}))).unwrap();
    let all_lines = lines(&s, SEG);
    let fourth: Value = serde_json::from_str(&all_lines[3]).unwrap();
    assert_eq!(fourth["prev"], link(plain[2].as_bytes()));
    assert!(problems_of(&log).is_empty());
    // a line without a link after linked ones is a break: a doer cannot slip a bare line in
    File::options().append(true).open(s.join(SEG)).unwrap().write_all(format!("{}\n", plain[0].replace("\"seq\":1", "\"seq\":5")).as_bytes()).unwrap();
    assert!(problems_of(&log).iter().any(|m| m.contains("0001.jsonl:5")));
}

fn shell(seq: u64, task: &str, exit: i64) -> Ev {
    Ev { seq, at_ms: seq, kind: "run.shell".into(), task: Some(task.into()), thread: None, by: Actor::Doer("claude".into()), cause: None, class: Default::default(), data: json!({ "cmd": "cargo test", "exit": exit }) }
}

fn queued(seq: u64, task: &str) -> Ev {
    Ev { seq, at_ms: seq, kind: "task.queued".into(), task: Some(task.into()), thread: Some("main".into()), by: Actor::Core, cause: None, class: Default::default(), data: json!({ "spec": { "goal": "g", "doer": "d", "parent": "t1", "thread": "main", "role": "check", "tune": {} } }) }
}

#[test]
fn what_a_task_ran_between_the_break_and_the_note_is_no_evidence() {
    let mut lanes = Lanes::new();
    for e in [queued(1, "t2"), shell(2, "t2", 1), shell(4, "t2", 0), queued(5, "t3"), shell(6, "t3", 0)] {
        lanes.apply(&e);
    }
    assert_eq!(lanes.ran("t2").len(), 2);
    // the chain broke after event 2; the note is event 8; t3's check ran again at 9, under J4n
    lanes.apply(&Ev { kind: "log.broken".into(), by: Actor::Core, data: json!({ "after": 2, "at": "0001.jsonl:3", "lines": 1 }), task: None, ..shell(8, "", 0) });
    lanes.apply(&shell(9, "t3", 0));
    assert_eq!(lanes.ran("t2"), [("cargo test".to_string(), 1)], "the green exit at 4 is gone and the red one at 2 stays");
    assert_eq!(lanes.ran("t3"), [("cargo test".to_string(), 0)], "the line at 6 is gone, the one at 9 is the core's own");
}

/// An edit can set a line's own `seq` to the head: the check beside the start trusts no `seq` to stop, so the break that line
/// makes with the next one is told, as a full read tells it.
#[test]
fn the_check_beside_the_start_tells_an_old_line_whose_seq_was_edited_up_to_the_head() {
    use j4n_core::fold::Folds;
    let s = Scratch::new("start-later-seq");
    let (log, _) = open_log(&s);
    for i in 0..42 {
        log.append(ev("a.b", json!({ "i": i }))).unwrap();
    }
    let head = log.head();
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), head);
    folds.attach(&log).unwrap();
    log.sync();
    drop((folds, log));
    let text = s.read(SEG);
    let edited = text.replacen("{\"seq\":2,", &format!("{{\"seq\":{head},"), 1);
    assert_ne!(edited, text, "the line was edited");
    fs::write(s.join(SEG), edited).unwrap();
    let (log, _) = reopen(&s, 8 << 20);
    assert_eq!(log.head(), head);
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), log.head());
    assert!(folds.attach_start(&log).unwrap().is_empty(), "the start read the segment on its way");
    log.wait_check();
    let tell = told(&log);
    assert_eq!(tell.len(), 1, "{tell:?} {:?}", log.notes());
    let full: Vec<String> = problems_of(&log).into_iter().filter(|m| m.contains("broken")).collect();
    assert!(full.len() == 1 && full[0].contains(tell[0].data["at"].as_str().unwrap()), "the check and a full read meet the same break: {tell:?} {full:?}");
    assert_eq!(tell[0].data["at"].as_str(), Some("0001.jsonl:3"));
}

/// A Log of many small segments, its folds saved at the head (or `behind`, a few events short of it): the `run.shell` of t2 sits in
/// the first segment, far from the head's.
fn small_segments(tag: &str, behind: bool) -> Scratch {
    use j4n_core::fold::Folds;
    use j4n_core::log::New;
    let s = Scratch::new(tag);
    let (log, _) = reopen(&s, 2_000);
    let spec = json!({ "spec": { "goal": "g", "doer": "d", "parent": "t1", "thread": "main", "role": "check", "tune": {} } });
    log.append(New { task: Some("t2".into()), thread: Some("main".into()), ..New::of("task.queued", Actor::Core, spec) }).unwrap();
    log.append(New { task: Some("t2".into()), ..New::of("run.shell", Actor::Doer("claude".into()), json!({ "cmd": "cargo test", "exit": 0 })) }).unwrap();
    for i in 0..60 {
        log.append(ev("a.b", json!({ "i": i, "text": "placeholder words of a line, long enough to fill a segment soon" }))).unwrap();
    }
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), log.head());
    folds.attach(&log).unwrap();
    log.sync();
    drop((folds, log));
    if behind {
        let (log, _) = reopen(&s, 2_000);
        for i in 0..3 {
            log.append(ev("a.c", json!({ "i": i }))).unwrap();
        }
        drop(log);
    }
    assert!(s.exists(".j4n/log/0004.jsonl"), "the Log is in small segments");
    s
}

/// With small segments the head's segment is a short tail of the Log: an edit in a closed segment far behind it is told at the next
/// start all the same, with the folds saved at the head and with them a few events behind, at the place a full read gives, and the
/// command it touched is no evidence.
#[test]
fn a_start_tells_an_edit_in_a_closed_segment_far_behind_the_head_with_its_folds_saved_and_behind() {
    use j4n_core::fold::Folds;
    for behind in [false, true] {
        let s = small_segments(if behind { "far-edit-behind" } else { "far-edit" }, behind);
        fs::write(s.join(SEG), s.read(SEG).replacen("cargo test", "cargo tesx", 1)).unwrap();
        let (log, _) = reopen(&s, 2_000);
        let (folds, lanes) = (Folds::new(&s.join(".j4n/folds")), Lanes::new());
        folds.add(Box::new(lanes.clone()), log.head());
        folds.attach_start(&log).unwrap();
        folds.catch_up(&log);
        log.wait_check();
        let tell = told(&log);
        assert_eq!(tell.len(), 1, "behind {behind}: {tell:?} {:?}", log.notes());
        let full: Vec<String> = problems_of(&log).into_iter().filter(|m| m.contains("broken")).collect();
        assert!(full.len() == 1 && full[0].contains("0001.jsonl:3"), "{full:?}");
        assert_eq!((tell[0].data["after"].as_u64(), tell[0].data["at"].as_str()), (Some(1), Some("0001.jsonl:3")));
        assert_eq!(lanes.ran("t2"), Vec::<(String, i64)>::new(), "behind {behind}: the edited command is no evidence");
    }
}

/// A Log of 0.1.x is one segment of up to 8 MiB. It opens as it is, with the folds it saved and a check that finds nothing; its next
/// line starts a small segment that chains from its last line, and the old file is left as it was; a read from the head opens the
/// new segment alone, and an edit in the old one is still told at the next start.
#[test]
fn a_log_of_one_big_segment_keeps_its_folds_and_goes_on_in_small_segments() {
    use j4n_core::fold::Folds;
    use j4n_core::log::New;
    use std::os::unix::fs::PermissionsExt;
    let small = Opts::default().segment_bytes;
    assert!(small < 1 << 20, "segments are small: {small}");
    let s = Scratch::new("old-big-segment");
    let (log, _) = reopen(&s, 8 << 20);
    let spec = json!({ "spec": { "goal": "g", "doer": "d", "parent": "t1", "thread": "main", "role": "check", "tune": {} } });
    log.append(New { task: Some("t2".into()), thread: Some("main".into()), ..New::of("task.queued", Actor::Core, spec) }).unwrap();
    log.append(New { task: Some("t2".into()), ..New::of("run.shell", Actor::Doer("claude".into()), json!({ "cmd": "cargo test", "exit": 0 })) }).unwrap();
    let words = "placeholder ".repeat(80);
    while fs::metadata(s.join(SEG)).unwrap().len() < 2 * small {
        log.append(ev("a.b", json!({ "text": words }))).unwrap();
    }
    let folds = Folds::new(&s.join(".j4n/folds"));
    folds.add(Box::new(Lanes::new()), log.head());
    folds.attach(&log).unwrap();
    log.sync();
    let head = log.head();
    drop((folds, log));
    let old = s.read(SEG);
    let start = |s: &Scratch| {
        let clock = Arc::new(ManualClock::at(9_000));
        let (log, found) = Log::open(&s.join(".j4n"), Scope::Project, Opts { clock, ..Opts::default() }, Redactor::new()).unwrap();
        assert!(found.is_empty(), "{found:?}");
        let (folds, lanes) = (Folds::new(&s.join(".j4n/folds")), Lanes::new());
        folds.add(Box::new(lanes.clone()), log.head());
        let said = folds.attach_start(&log).unwrap();
        assert!(said.is_empty(), "the start read the segment on its way: {said:?}");
        log.wait_check();
        (log, folds, lanes)
    };
    let (log, _folds, lanes) = start(&s);
    assert_eq!(log.head(), head);
    assert!(told(&log).is_empty() && log.notes().is_empty(), "{:?}", log.notes());
    assert_eq!(lanes.ran("t2"), [("cargo test".to_string(), 0)], "the saved fold loads");
    assert_eq!(all(&log).len() as u64, head);
    log.append(ev("a.c", json!({}))).unwrap();
    assert_eq!(s.read(SEG), old, "the old segment is left as it was");
    let next = lines(&s, ".j4n/log/0002.jsonl");
    let first: Value = serde_json::from_str(&next[0]).unwrap();
    assert_eq!((first["seq"].as_u64(), &first["prev"]), (Some(head + 1), &json!(link(old.lines().last().unwrap().as_bytes()))));
    assert!(problems_of(&log).is_empty(), "{:?}", problems_of(&log));
    // a read from the head opens the new segment alone: the old one, made unreadable, is not missed
    let path = s.join(SEG);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o000)).unwrap();
    let mut r = log.read(head + 1);
    let got: Vec<u64> = r.by_ref().map(|e| e.seq).collect();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!((got, r.problems().len()), (vec![head + 1], 0), "{:?}", r.problems());
    log.sync();
    drop(log);
    // an edit in the old segment, behind the new one: the next start tells it
    fs::write(&path, old.replacen("cargo test", "cargo tesx", 1)).unwrap();
    let (log, _folds, lanes) = start(&s);
    assert_eq!(told(&log).len(), 1, "{:?}", log.notes());
    assert_eq!(lanes.ran("t2"), Vec::<(String, i64)>::new());
}
