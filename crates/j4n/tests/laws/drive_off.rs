//! The pack `drive` off is J4n without it (DRIVE DV2): it ships experimental and off, nothing of it is built while it is off (no
//! terminal sessions, no `term_*` verb in what a cell may call), and turned on it holds the sessions the bridge and the data socket share.

use crate::run_cases::Dirs;
use std::fs;

#[test]
fn the_drive_pack_ships_off_and_off_builds_nothing() {
    assert!(!j4n::pack::ON.contains(&"drive"), "drive is not on by default");
    let toml = include_str!("../../../../packs/drive/pack.toml");
    assert!(toml.contains("stability = \"experimental\""), "drive is experimental");
    let d = Dirs::new("drive-off");
    let w = crate::doctor_flow::world(&d, true);
    assert!(w.terms.is_none(), "off: no terminal sessions are held");
    w.close();
}

#[test]
fn turned_on_the_drive_pack_holds_the_terminal_sessions() {
    let d = Dirs::new("drive-on");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"drive\"\n").unwrap();
    let w = crate::doctor_flow::world(&d, true);
    let terms = w.terms.clone().expect("on: the sessions are held");
    assert!(terms.all().is_empty());
    w.close();
}

/// The `term` topic on the data socket (DRIVE DV3): listed in the hello only with the pack on, the newest session's screen as a value, the
/// operator's keys typed into it untouched by the Gate, and from the first one code's moves refused and a wait in flight interrupted.
#[test]
fn the_socket_serves_the_term_topic_and_the_operators_keys_take_over() {
    use j4n_wire::{Client, Link, Server, Topic};
    use serde_json::json;
    use std::time::{Duration, Instant};
    let d = Dirs::new("drive-sock");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"drive\"\n").unwrap();
    let w = crate::doctor_flow::world(&d, true);
    let terms = w.terms.clone().expect("on");
    let served = j4n::sock::serve(&w.front, &d.j4n_home(), &d.project(), Some(terms.clone()), w.you.clone()).expect("the socket");
    let key = fs::read_to_string(served.sock().with_extension("key")).unwrap();
    let (mut link, hello) = Link::connect(served.sock(), key.trim(), "j4n-test 0.0.0").unwrap();
    assert!(hello.topics.contains(&"term".to_string()) && hello.actions.contains(&"term.input".to_string()), "{hello:?}");
    link.wait(Some(crate::support::PATIENCE)).unwrap();
    // a program that echoes each line it reads, uppercased
    let spec = j4n_drive::term::Spec { task: "t1".into(), name: "up".into(), argv: vec!["python3".into(), "-c".into(), "import sys\nfor l in sys.stdin: print(l.upper(), end='', flush=True)".into()], cwd: d.project(), cols: 40, rows: 6, ..Default::default() };
    let s = terms.start(&spec, spec.argv.clone()).expect("a session").0;
    link.send(&Client::Watch { id: json!(1), topic: Topic::Term, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: String::new(), session: String::new() }).unwrap();
    let until = |link: &mut Link, what: &str, ok: &dyn Fn(&serde_json::Value) -> bool| -> serde_json::Value {
        let t = Instant::now();
        loop {
            assert!(t.elapsed() < crate::support::PATIENCE, "no {what}");
            if let Some(Server::Value { topic: Topic::Term, value, .. }) = link.take().unwrap()
                && ok(&value)
            {
                return value;
            }
        }
    };
    let v = until(&mut link, "screen", &|v| v["session"] == "up");
    assert_eq!((v["task"].clone(), v["size"].clone()), (json!("t1"), json!([40, 6])));
    // a wait in flight in code ends when the operator types
    let waiter = std::thread::spawn({
        let s = s.clone();
        move || s.wait(&j4n_drive::term::Until::parse("text(NEVER)").unwrap(), Duration::from_secs(20)).1
    });
    std::thread::sleep(Duration::from_millis(200));
    // typed on the link that watches: its keys leave the watcher running
    link.send(&Client::TermInput { id: json!(2), task: "t1".into(), session: "up".into(), keys: vec![], text: "hi there\r".into() }).unwrap();
    assert_eq!(waiter.join().unwrap(), "interrupted_by_user");
    let v = until(&mut link, "the typed line", &|v| v["rows"].as_array().is_some_and(|r| r.iter().any(|r| r == "HI THERE")));
    assert_eq!(v["driver"], "you", "{v}");
    assert_eq!(v["last_move"]["counts"]["you"], 1);
    assert!(s.taken());
    terms.end("t1");
    drop(served);
    w.close();
}

/// The operator's own terminals: held with the pack on or off, opened, watched by name and typed into over the socket, opened by
/// `:shell` too, and never found by a task's verbs, not even by a task that calls itself `you`: a task looks in the tasks' sessions only.
#[test]
fn the_operators_terminals_are_opened_from_the_socket_and_no_task_reaches_them() {
    use j4n_connect::drivetool::DriveTools;
    use j4n_connect::model::Call;
    use j4n_connect::model::doer::Tools;
    use j4n_core::place::{Launch, Site};
    use j4n_wire::{Client, Link, Said, Server, Topic};
    use serde_json::json;
    use std::time::Instant;
    let d = Dirs::new("you-terms");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"drive\"\n").unwrap();
    let w = crate::doctor_flow::world(&d, true);
    let agents = w.terms.clone().expect("on");
    let served = j4n::sock::serve(&w.front, &d.j4n_home(), &d.project(), Some(agents.clone()), w.you.clone()).expect("the socket");
    let key = fs::read_to_string(served.sock().with_extension("key")).unwrap();
    let (mut link, hello) = Link::connect(served.sock(), key.trim(), "j4n-test 0.0.0").unwrap();
    assert!(["term.open", "term.close", "term.scroll"].iter().all(|a| hello.actions.contains(&a.to_string())), "{hello:?}");
    let next = |link: &mut Link, what: &str, ok: &dyn Fn(&Server) -> bool| -> Server {
        let t = Instant::now();
        loop {
            assert!(t.elapsed() < crate::support::PATIENCE, "no {what}");
            if let Some(m) = link.take().unwrap()
                && ok(&m)
            {
                return m;
            }
        }
    };
    let upper = "import sys\nfor l in sys.stdin: print(l.upper(), end='', flush=True)";
    link.send(&Client::TermOpen { id: json!(1), argv: vec!["python3".into(), "-c".into(), upper.into()], cwd: String::new() }).unwrap();
    let ack = next(&mut link, "the open's ack", &|m| matches!(m, Server::Ack { id, .. } | Server::Error { id, .. } if *id == json!(1)));
    assert!(matches!(&ack, Server::Ack { said: Said::Term { task, session }, .. } if task == "you" && session == "1"), "{ack:?}");
    link.send(&Client::Watch { id: json!(2), topic: Topic::Term, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: String::new(), session: "you/1".into() }).unwrap();
    link.send(&Client::TermInput { id: json!(3), task: "you".into(), session: "1".into(), keys: vec![], text: "hi there\r".into() }).unwrap();
    let v = next(&mut link, "the typed line", &|m| matches!(m, Server::Value { topic: Topic::Term, value, .. } if value["rows"].as_array().is_some_and(|r| r.iter().any(|r| r == "HI THERE"))));
    let Server::Value { value: v, .. } = v else { unreachable!() };
    assert_eq!((v["task"].clone(), v["sessions"][0]["id"].clone(), v["sessions"][0]["kind"].clone()), (json!("you"), json!("you/1"), json!("you")), "{v}");
    // a task's verbs look among the tasks' sessions: by its own id and by the id `you`, the operator's terminal is not there
    let drive = DriveTools::new(agents.clone(), None);
    let wrap = |l: Launch| l;
    for task in ["t1", "you"] {
        let site = Site::new(task, &d.project());
        let call = |name: &str, args: serde_json::Value| drive.run(&Call { id: "c".into(), name: name.into(), args, bad: None }, &site, &wrap);
        let read = call("term_read", json!({ "session": "1" }));
        assert!(read.error && read.text.contains("no terminal session"), "{task}: {}", read.text);
        let send = call("term_send", json!({ "session": "1", "text": "rm -rf x\r" }));
        assert!(send.error, "{task}: {}", send.text);
        assert_eq!(call("term_read", json!({})).text, r#"{"sessions":[]}"#, "{task}: a task lists none of the operator's");
    }
    // a scroll is the operator's own terminals' only
    link.send(&Client::TermScroll { id: json!(4), task: "t1".into(), session: "1".into(), lines: 3 }).unwrap();
    assert!(matches!(next(&mut link, "the scroll's answer", &|m| matches!(m, Server::Error { id, .. } | Server::Ack { id, .. } if *id == json!(4))), Server::Error { .. }));
    // `:shell` opens the next one and the app is told to show the Terminal panel
    link.send(&Client::Say { id: json!(5), text: ":shell".into(), with: vec![], thread: String::new() }).unwrap();
    let ack = next(&mut link, "the shell's ack", &|m| matches!(m, Server::Ack { id, .. } | Server::Error { id, .. } if *id == json!(5)));
    assert!(matches!(&ack, Server::Ack { said: Said::Open { node }, .. } if node == "terminal"), "{ack:?}");
    assert_eq!(w.you.all().len(), 2);
    link.send(&Client::TermClose { id: json!(6), task: "you".into(), session: "2".into() }).unwrap();
    next(&mut link, "the close's ack", &|m| matches!(m, Server::Ack { id, .. } if *id == json!(6)));
    assert_eq!(w.you.all().len(), 1);
    w.you.end("you");
    drop(served);
    w.close();
}
