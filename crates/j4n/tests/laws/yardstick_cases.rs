//! The yardstick of the speed bench holds what it is measured with: the generated Log is a project's size, written through the
//! real writer so its chain holds, the same bytes each time, every task in it settled, and it opens as the binary opens a Log with
//! nothing to repair; the miner finds a line's work at the task whose role is work, not at the look, and counts a line sent to
//! another chat and typed again as one line from the first time it was said.

#[allow(dead_code)]
#[path = "../../benches/support/yardstick.rs"]
mod stick;

use j4n_core::change::Actor;
use j4n_core::log::{Ev, Log, Opts as LogOpts, Scope};
use j4n_core::redact::Redactor;
use serde_json::{Value, json};
use std::path::Path;

fn read_all(project: &Path) -> Vec<Ev> {
    let (log, problems) = Log::open(&project.join(".j4n"), Scope::Project, LogOpts::default(), Redactor::new()).expect("the Log opens");
    assert!(problems.is_empty(), "nothing to repair: {problems:?}");
    log.read(0).collect()
}

fn bytes(dir: &Path) -> Vec<u8> {
    let mut files: Vec<_> = std::fs::read_dir(dir).expect("the Log's folder").flatten().map(|e| e.path()).collect();
    files.sort();
    files.iter().flat_map(|f| std::fs::read(f).expect("a segment")).collect()
}

#[test]
fn the_generated_log_is_a_projects_size_the_same_each_time_settled_and_opens_with_nothing_to_repair() {
    let dir = std::env::temp_dir().join(format!("j4n-yardstick-law-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (a, b) = (dir.join("a"), dir.join("b"));
    let head = stick::write_log(&a, false, stick::EVENTS);
    stick::write_log(&b, false, stick::EVENTS);
    let all = bytes(&a.join(".j4n/log"));
    assert_eq!(all, bytes(&b.join(".j4n/log")), "the same bytes each time");
    assert!((2_400_000..3_100_000).contains(&all.len()), "about 2.7 MB, as a project's Log: {} bytes", all.len());
    let events = read_all(&a);
    assert!((stick::EVENTS..stick::EVENTS + 40).contains(&head) && events.len() as u64 == head, "about 4,000 events: {head}");
    let kinds = stick::kinds(&events);
    for kind in ["chat.say", "task.queued", "task.started", "task.settled", "run.message", "run.metrics", "ask.step", "orchestrate.looked", "intake.decided"] {
        assert!(kinds.contains_key(kind), "the mix has `{kind}`: {kinds:?}");
    }
    assert_eq!(kinds["task.queued"], kinds["task.settled"], "every task is settled");
    assert!(events.iter().all(|e| !serde_json::to_string(&e.data).unwrap().contains(stick::FIRST_WORD)), "no event says the turn's first word");
    assert!(events.windows(2).all(|w| w[0].at_ms < w[1].at_ms) && events.last().unwrap().at_ms < 1_800_000_000_000, "its clock steps, in the past");
    // the binary's open path finds nothing to say about it: no repair, no fold that cannot read it
    let home = dir.join("home");
    stick::home(&home, None);
    let claude = stick::claude(&dir.join("bin"), &stick::turn(None));
    let world = stick::open(&a, &home, &claude);
    let said: Vec<&String> = world.notices.iter().filter(|n| n.contains("log") || n.contains("fold")).collect();
    assert!(said.is_empty(), "{said:?}");
    assert!(world.front.log().head() >= head);
    world.close();
    // the chat `main` is let go at the end of the other shape, and only there
    let c = dir.join("c");
    stick::write_log(&c, true, stick::EVENTS);
    let last = read_all(&c).pop().unwrap();
    assert_eq!((last.kind.as_str(), last.thread.as_deref()), ("thread.fresh", Some("main")));
    let _ = std::fs::remove_dir_all(&dir);
}

fn ev(seq: u64, at_ms: u64, kind: &str, thread: &str, task: Option<&str>, by: Actor, data: Value) -> Ev {
    Ev { seq, at_ms, kind: kind.into(), task: task.map(String::from), thread: Some(thread.into()), by, cause: None, class: Default::default(), data }
}

fn say(seq: u64, at_ms: u64, thread: &str, text: &str) -> Ev {
    ev(seq, at_ms, "chat.say", thread, None, Actor::Operator, json!({ "text": text }))
}

fn task(seq: u64, at_ms: u64, thread: &str, id: &str, role: Option<&str>, doer: &str) -> [Ev; 2] {
    let spec = json!({ "doer": doer, "role": role, "thread": thread, "goal": "g" });
    [ev(seq, at_ms, "task.queued", thread, Some(id), Actor::Core, json!({ "spec": spec })), ev(seq + 1, at_ms, "task.started", thread, Some(id), Actor::Core, json!({ "doer": doer, "parent": null }))]
}

#[test]
fn the_miner_finds_a_lines_work_at_the_work_task_not_at_the_look_and_a_line_typed_again_after_a_route_is_one_line() {
    let mut evs = vec![say(1, 1_000, "main", "look at the parser and say what it does")];
    // the look starts first; its task is not the work
    evs.extend(task(2, 1_200, "main", "t1", Some("look"), "claude"));
    evs.push(ev(4, 2_500, "ask.step", "main", None, Actor::Core, json!({ "kind": "decider", "outcome": "answered", "ms": 1_100 })));
    evs.push(ev(5, 2_600, "ask.step", "main", None, Actor::Core, json!({ "kind": "decider", "outcome": "skipped", "ms": 0 })));
    // the operator's own question is no work either
    evs.extend(task(6, 2_700, "main", "t2", None, "human"));
    evs.extend(task(8, 8_000, "main", "t3", Some("work"), "claude"));
    // a command, and a line followed by another before any work: neither is a line with a cost
    evs.push(say(10, 9_000, "main", ":q"));
    evs.push(say(11, 9_500, "main", "what about the server"));
    evs.push(say(12, 9_600, "main", "fix the login page"));
    // that line is sent to another chat, whose work is not this chat's; the operator types it again here
    evs.push(ev(13, 9_700, "chat.routed", "main", None, Actor::Core, json!({ "to": "c1", "line": "fix the login page" })));
    evs.extend(task(14, 9_900, "c1", "t4", Some("work"), "claude"));
    evs.push(say(16, 15_000, "main", "@main fix the login page"));
    evs.extend(task(17, 16_000, "main", "t5", None, "claude"));
    let lines = stick::lines(&evs);
    assert_eq!(lines.len(), 2, "{lines:#?}");
    let (read, again) = (&lines[0], &lines[1]);
    assert_eq!((read.say_seq, read.work, read.ms(), read.again), (1, Some((9, 8_000)), Some(7_000), false), "the work task, not the look at 1.2 s");
    assert_eq!(read.rounds, [1_100], "the Decider round asked, not the one skipped");
    assert_eq!((again.say_seq, again.work, again.ms(), again.again), (12, Some((18, 16_000)), Some(6_400), true), "from the first time it was said");
    // a line sent elsewhere and followed by other words is not one line with them
    let mut other = evs[..14].to_vec();
    other.push(say(16, 15_000, "main", "now the readme"));
    other.extend(task(17, 16_000, "main", "t5", None, "claude"));
    let lines = stick::lines(&other);
    assert_eq!(lines.last().map(|l| (l.say_seq, l.again)), Some((16, false)), "{lines:#?}");
}
