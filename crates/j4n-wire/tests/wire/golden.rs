//! `tests/golden/client.jsonl` and `server.jsonl` hold every message as it is written; `J4N_BLESS=1` writes them, and the diff
//! is read before it is kept. Each line also reads back to the same value and the same bytes. `spec.jsonl` holds the protocol
//! document's own example lines; `growth.jsonl` holds lines of a newer J4n or client, which this build reads without a break.

use j4n_proto::{AskView, Act, By, Cell, Choice, Control, Fold, Intent, Reply, Row, Shape, Tone};
use j4n_wire::{Asked, Client, Code, Event, Hello, Said, Server, Topic};
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;
use std::path::PathBuf;

const CLIENT_KINDS: [&str; 20] = [
    "hello", "watch", "unwatch", "window", "say", "answer", "control", "set", "run", "enter", "leave", "term.input", "term.resize", "term.open", "term.close",
    "term.scroll", "term.look", "layout", "bye", "other",
];
const SERVER_KINDS: [&str; 10] = ["hello", "rows", "value", "same", "events", "asks", "ack", "error", "note", "other"];
const TOPICS: [Topic; 10] =
    [Topic::Chat, Topic::Chats, Topic::Asks, Topic::Tasks, Topic::Usage, Topic::Settings, Topic::Busy, Topic::Log, Topic::Bind, Topic::Term];
const CODES: [Code; 10] = [
    Code::BadJson,
    Code::TooLong,
    Code::ApiNewer,
    Code::Refused,
    Code::UnknownTopic,
    Code::UnknownAction,
    Code::NotBound,
    Code::SaidNo,
    Code::NotHere,
    Code::Busy,
];

/// The name of each kind of client line; a new kind does not build until it is named here and given a golden line.
fn client_kind(c: &Client) -> &'static str {
    match c {
        Client::Hello { .. } => "hello",
        Client::Watch { .. } => "watch",
        Client::Unwatch { .. } => "unwatch",
        Client::Window { .. } => "window",
        Client::Say { .. } => "say",
        Client::Answer { .. } => "answer",
        Client::Control { .. } => "control",
        Client::Set { .. } => "set",
        Client::Run { .. } => "run",
        Client::Enter { .. } => "enter",
        Client::Leave { .. } => "leave",
        Client::TermInput { .. } => "term.input",
        Client::TermResize { .. } => "term.resize",
        Client::TermOpen { .. } => "term.open",
        Client::TermClose { .. } => "term.close",
        Client::TermScroll { .. } => "term.scroll",
        Client::TermLook { .. } => "term.look",
        Client::Layout { .. } => "layout",
        Client::Bye => "bye",
        Client::Other => "other",
    }
}

fn server_kind(s: &Server) -> &'static str {
    match s {
        Server::Hello(_) => "hello",
        Server::Rows { .. } => "rows",
        Server::Value { .. } => "value",
        Server::Same { .. } => "same",
        Server::Events { .. } => "events",
        Server::Asks { .. } => "asks",
        Server::Ack { .. } => "ack",
        Server::Error { .. } => "error",
        Server::Note { .. } => "note",
        Server::Other => "other",
    }
}

fn said_kind(s: &Said) -> &'static str {
    match s {
        Said::Started { .. } => "started",
        Said::Steered { .. } => "steered",
        Said::Stopped { .. } => "stopped",
        Said::Answered { .. } => "answered",
        Said::Command { .. } => "command",
        Said::Kept { .. } => "kept",
        Said::Asking { .. } => "asking",
        Said::Open { .. } => "open",
        Said::Term { .. } => "term",
        Said::Enter { .. } => "enter",
        Said::Held => "held",
        Said::Nothing => "nothing",
        Said::Other => "other",
    }
}

/// A new topic or code does not build until it is named here and in `TOPICS` or `CODES`, and so given a golden line.
fn listed(topic: Topic, code: Code) -> bool {
    let topic = match topic {
        Topic::Chat | Topic::Chats | Topic::Asks | Topic::Tasks | Topic::Usage | Topic::Settings | Topic::Busy | Topic::Log | Topic::Bind | Topic::Term => {
            TOPICS.contains(&topic)
        }
        Topic::Other => true,
    };
    let code = match code {
        Code::BadJson
        | Code::TooLong
        | Code::ApiNewer
        | Code::Refused
        | Code::UnknownTopic
        | Code::UnknownAction
        | Code::NotBound
        | Code::SaidNo
        | Code::NotHere
        | Code::Busy => CODES.contains(&code),
        Code::Other => true,
    };
    topic && code
}

fn golden(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/golden").join(name)
}

fn every_said() -> Vec<Said> {
    vec![
        Said::Started { task: "t4".into() },
        Said::Steered { task: "t4".into() },
        Said::Stopped { task: "t4".into() },
        Said::Answered { ask: "a2".into() },
        Said::Command { name: "set".into() },
        Said::Kept { id: "i1".into() },
        Said::Asking { ask: "route:3".into() },
        Said::Open { node: "settings".into() },
        Said::Term { task: "you".into(), session: "1".into() },
        Said::Enter { chat: "c3".into() },
        Said::Held,
        Said::Nothing,
    ]
}

fn every_client() -> Vec<Client> {
    let mut lines = vec![Client::Hello { api: 1, client: "j4n-app 0.1.0".into(), key: "00112233445566778899aabbccddeeff".into() }];
    for (n, topic) in TOPICS.into_iter().enumerate() {
        let (thread, view, kinds, bind) = match topic {
            Topic::Chat | Topic::Tasks | Topic::Busy => ("main", "", "", ""),
            Topic::Settings => ("", "settings-look", "", ""),
            Topic::Log => ("", "", "ask.*", ""),
            Topic::Bind => ("", "", "", "view:models"),
            _ => ("", "", "", ""),
        };
        let from = matches!(topic, Topic::Chat | Topic::Log).then_some(4100);
        lines.push(Client::Watch {
            id: json!(n + 1),
            topic,
            from,
            thread: thread.into(),
            view: view.into(),
            kinds: kinds.into(),
            bind: bind.into(),
            session: if topic == Topic::Term { "you/2".into() } else { String::new() },
        });
    }
    lines.extend([
        Client::Unwatch { topic: Topic::Chat },
        Client::Window {
            id: json!("w1"),
            topic: Topic::Chat,
            from: 0,
            count: 40,
            sort: String::new(),
            find: String::new(),
            older: true,
        },
        Client::Window { id: json!(12), topic: Topic::Tasks, from: 20, count: 20, sort: "-spent".into(), find: "build".into(), older: false },
        Client::Say { id: json!(13), text: "make the build pass".into(), with: vec!["note:2".into()], thread: "main".into() },
        Client::Say { id: json!(14), text: ":undo".into(), with: vec![], thread: String::new() },
        Client::Answer { id: json!(15), ask: "a2".into(), reply: Reply::Yes, confirm: false },
        Client::Answer { id: json!(16), ask: "a2".into(), reply: Reply::No, confirm: false },
        Client::Answer { id: json!(17), ask: "a3".into(), reply: Reply::Pick { id: "b".into() }, confirm: false },
        Client::Answer { id: json!(18), ask: "a4".into(), reply: Reply::Text { text: "the second one".into() }, confirm: false },
        Client::Answer { id: json!(19), ask: "a5".into(), reply: Reply::Grant { scope: "session".into() }, confirm: true },
        Client::Control { id: json!(20), task: "t4".into(), control: Control::Steer { text: "use the other file".into() } },
        Client::Control { id: json!(21), task: "t4".into(), control: Control::Abort },
        Client::Control { id: json!(22), task: "t4".into(), control: Control::Kill },
        Client::Set { id: json!(23), kind: "doer".into(), name: "test".into(), field: "model".into(), value: json!("small") },
        Client::Run { id: json!(24), command: "undo".into(), args: vec![], thread: String::new() },
        Client::Run { id: json!(25), command: "switch".into(), args: vec!["c3".into()], thread: String::new() },
        Client::Enter { id: json!(26), chat: "c3".into() },
        Client::Leave { id: json!(27) },
        Client::TermInput { id: json!(28), task: "t4".into(), session: "grid".into(), keys: vec!["Right".into(), "C-c".into()], text: String::new() },
        Client::TermInput { id: json!(29), task: "t4".into(), session: "grid".into(), keys: vec![], text: "go".into() },
        Client::TermResize { id: json!(30), task: "t4".into(), session: "grid".into(), cols: 100, rows: 30 },
        Client::TermOpen { id: json!(31), argv: vec![], cwd: String::new() },
        Client::TermOpen { id: json!(32), argv: vec!["htop".into()], cwd: "/home/user/project".into() },
        Client::TermClose { id: json!(33), task: "you".into(), session: "2".into() },
        Client::TermScroll { id: json!(34), task: "you".into(), session: "1".into(), lines: 12 },
        Client::TermLook { id: json!(35), task: "you".into(), session: "1".into(), look: "blocks".into() },
        Client::Layout { chat: "left".into(), panels: vec![j4n_wire::PanelAt { id: "terminal".into(), place: "bottom".into(), open: true }] },
        Client::Bye,
    ]);
    lines
}

fn turn_rows() -> Vec<Row> {
    let turn = Row {
        key: "turn:t4".into(),
        cells: vec![Cell::with_icon("done", "make the build pass", Tone::Plain), Cell::new("13:43", Tone::Dim)],
        fold: Some(Fold::Open),
        data: Some(json!({"kind": "turn", "at_ms": 1_700_000_000_000_u64, "task": "t4", "state": "settled"})),
        ..Row::default()
    };
    let lane = Row {
        key: "lane:t4".into(),
        cells: vec![Cell::new("test", Tone::Accent), Cell::new("$0.0123", Tone::Dim)],
        parent: Some("turn:t4".into()),
        by: By::Model,
        fold: Some(Fold::Folded),
        merge: true,
        detail: vec![Cell::new("the build passes", Tone::Good)],
        actions: vec![Act {
            key: "x".into(),
            label: "stop".into(),
            intent: Intent::Control { task: "t4".into(), control: Control::Abort },
            risk: 10,
        }],
        data: Some(json!({"kind": "lane", "doer": "test", "model": "small", "usd_micros": 12_300})),
        ..Row::default()
    };
    vec![turn, lane]
}

fn ask_view() -> AskView {
    AskView {
        ask: "a5".into(),
        asker: "t4".into(),
        question: "Run make build?".into(),
        shape: Shape::Approval,
        options: vec![
            Choice { id: "yes".into(), recommended: true, by: By::Core, ..Choice::default() },
            Choice { id: "session".into(), label: "yes, this session".into(), widens: true, ..Choice::default() },
        ],
        effect: "shell: make build".into(),
        risk: 30,
        grants: vec!["session".into(), "here".into()],
        wait: "0:12".into(),
        facts: vec![Cell::with_icon("branch", "main", Tone::Dim)],
        change: vec![Row { key: "c1".into(), cells: vec![Cell::new("Makefile", Tone::Plain)], ..Row::default() }],
        why: "it runs a program".into(),
    }
}

fn every_server() -> Vec<Server> {
    let mut lines = vec![Server::Hello(Hello {
        api: 1,
        name: "J4n".into(),
        version: "0.1.1".into(),
        project: "app".into(),
        thread: "main".into(),
        head: 4127,
        topics: TOPICS.iter().map(|t| serde_json::to_value(t).unwrap().as_str().unwrap().to_owned()).collect(),
        actions: ["say", "answer", "control", "set", "run", "enter", "leave", "window", "watch", "unwatch", "bye"].map(String::from).to_vec(),
    })];
    let rows = turn_rows();
    lines.extend([
        Server::Rows { topic: Topic::Chat, seq: 4127, reset: true, rows: rows.clone(), total: 312, from: 0, put: vec![], drop: vec![], order: None },
        Server::Rows { topic: Topic::Chats, seq: 4127, reset: true, rows: vec![], total: 0, from: 0, put: vec![], drop: vec![], order: None },
        Server::Rows {
            topic: Topic::Chat,
            seq: 4131,
            reset: false,
            rows: vec![],
            total: 0,
            from: 0,
            put: vec![rows[1].clone()],
            drop: vec!["k12".into()],
            order: Some(vec!["lane:t4".into(), "turn:t4".into()]),
        },
        Server::Value { topic: Topic::Usage, seq: 4127, value: json!({"today_micros": 4_100, "limits": []}) },
        Server::Value {
            topic: Topic::Busy,
            seq: 4128,
            value: json!({"taking": {"line": "make the build pass", "since_ms": 1_700_000_000_000_u64}, "work": [{"task": "t4", "label": "starting", "since_ms": 1_700_000_000_100_u64}], "asks": 1}),
        },
        Server::Value {
            topic: Topic::Term,
            seq: 4131,
            value: json!({"task": "t4", "session": "grid", "argv": ["python3", "grid.py"], "size": [30, 3], "cursor": [0, 6], "alt": true, "exited": false, "driver": "jev",
                "rows": ["..@..G", "keys: Right Left", ""], "runs": [[{"from": 2, "to": 3, "fg": 11, "bold": true}, {"from": 5, "to": 6, "fg": 2}], [], []],
                "last_move": {"key": "Right", "by": "jev", "p": 0.9, "ms": 640, "counts": {"jev": 2, "late": 1}}}),
        },
        Server::Same { topic: Topic::Log, seq: 4127 },
        Server::Events {
            seq: 4127,
            events: vec![
                Event { seq: 4126, at_ms: 1_700_000_000_000, kind: "ask.step".into(), task: "t4".into(), thread: "main".into(), by: "core".into(), data: Some(json!({"step": "read"})) },
                Event { seq: 4127, at_ms: 1_700_000_000_050, kind: "key.set".into(), ..Event::default() },
            ],
            more: true,
        },
        Server::Asks { seq: 4129, open: vec![Asked { view: ask_view(), asked_ms: 1_700_000_000_200, thread: "main".into(), task: "t4".into() }] },
        Server::Asks { seq: 4130, open: vec![] },
    ]);
    for (n, said) in every_said().into_iter().enumerate() {
        lines.push(Server::Ack { id: json!(n + 13), said });
    }
    lines.push(Server::Ack { id: json!("w1"), said: Said::Nothing });
    for code in CODES {
        let id = if code == Code::BadJson { Json::Null } else { json!(9) };
        lines.push(Server::Error { id, code, why: "words the operator can read".into() });
    }
    lines.push(Server::Note { text: "the key is kept".into(), tone: Tone::Good });
    lines
}

fn lines(name: &str) -> Vec<String> {
    std::fs::read_to_string(golden(name))
        .unwrap_or_else(|e| panic!("{name}: {e}"))
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect()
}

/// The lines of `values` as written, compared with (or, when blessing, written to) the golden file `name`.
fn check_golden(name: &str, written: &[String]) {
    let text = written.join("\n") + "\n";
    if std::env::var_os("J4N_BLESS").is_some_and(|v| !v.is_empty()) {
        std::fs::write(golden(name), &text).unwrap();
    }
    let kept = std::fs::read_to_string(golden(name)).unwrap_or_default();
    for (n, (want, got)) in kept.lines().zip(text.lines()).enumerate() {
        assert_eq!(got, want, "tests/golden/{name} line {}: J4N_BLESS=1 writes it, and the diff is read before it is kept", n + 1);
    }
    assert_eq!(kept.lines().count(), text.lines().count(), "tests/golden/{name}: the number of lines (J4N_BLESS=1 writes it)");
}

#[test]
fn every_client_line_is_its_golden_and_reads_back_to_the_same_bytes() {
    let values = every_client();
    let written: Vec<String> = values.iter().map(|v| serde_json::to_string(v).unwrap()).collect();
    check_golden("client.jsonl", &written);
    for (line, value) in lines("client.jsonl").iter().zip(&values) {
        let read = Client::read(line).unwrap_or_else(|f| panic!("{line}: {f:?}"));
        assert_eq!(&read, value, "{line}");
        assert_eq!(&serde_json::to_string(&read).unwrap(), line);
        assert_ne!(read, Client::Other, "{line} reads as an unknown line");
    }
    let named: BTreeSet<&str> = values.iter().map(client_kind).collect();
    let all: BTreeSet<&str> = CLIENT_KINDS.into_iter().filter(|k| *k != "other").collect();
    assert_eq!(named, all, "every kind of client line has a golden line");
    let watched: Vec<Topic> =
        values.iter().filter_map(|v| if let Client::Watch { topic, .. } = v { Some(*topic) } else { None }).collect();
    assert_eq!(watched, TOPICS, "every topic is watched in a golden line");
}

#[test]
fn every_server_line_is_its_golden_and_reads_back_to_the_same_bytes() {
    let values = every_server();
    let written: Vec<String> = values.iter().map(|v| serde_json::to_string(v).unwrap()).collect();
    check_golden("server.jsonl", &written);
    for (line, value) in lines("server.jsonl").iter().zip(&values) {
        let read = Server::read(line).unwrap_or_else(|e| panic!("{line}: {e}"));
        assert_eq!(&read, value, "{line}");
        assert_eq!(&serde_json::to_string(&read).unwrap(), line);
        assert_ne!(read, Server::Other, "{line} reads as an unknown line");
    }
    let named: BTreeSet<&str> = values.iter().map(server_kind).collect();
    let all: BTreeSet<&str> = SERVER_KINDS.into_iter().filter(|k| *k != "other").collect();
    assert_eq!(named, all, "every kind of server line has a golden line");
    let said: BTreeSet<&str> =
        values.iter().filter_map(|v| if let Server::Ack { said, .. } = v { Some(said_kind(said)) } else { None }).collect();
    assert_eq!(said.len(), 12, "every ack word has a golden line: {said:?}");
    let codes: BTreeSet<String> =
        values.iter().filter_map(|v| if let Server::Error { code, .. } = v { Some(format!("{code:?}")) } else { None }).collect();
    assert_eq!(codes.len(), CODES.len(), "every error code has a golden line");
    assert!(TOPICS.iter().all(|t| CODES.iter().all(|c| listed(*t, *c))));
}

#[test]
fn the_documents_example_lines_read_as_what_they_say() {
    let lines = lines("spec.jsonl");
    let hello = Client::read(&lines[0]).unwrap();
    assert!(matches!(hello, Client::Hello { api: 1, ref client, .. } if client == "j4n-app 0.1.0"));
    let Server::Hello(h) = Server::read(&lines[1]).unwrap() else { panic!("{}", lines[1]) };
    assert_eq!((h.head, h.topics.len(), h.actions.len(), h.thread.as_str()), (4127, 9, 11, "main"));
    assert!(matches!(Client::read(&lines[2]).unwrap(), Client::Watch { topic: Topic::Chat, from: Some(4100), .. }));
    let Server::Rows { reset: true, total: 312, rows, .. } = Server::read(&lines[3]).unwrap() else { panic!("{}", lines[3]) };
    assert_eq!(rows.len(), 1);
    let Server::Rows { reset: false, put, drop, order: None, seq: 4131, .. } = Server::read(&lines[4]).unwrap() else { panic!("{}", lines[4]) };
    assert_eq!((put.len(), drop), (1, vec!["k12".to_owned()]));
    assert!(matches!(Server::read(&lines[5]).unwrap(), Server::Same { topic: Topic::Log, seq: 4127 }));
    assert!(matches!(Client::read(&lines[6]).unwrap(), Client::Unwatch { topic: Topic::Chat }));
    assert!(matches!(Server::read(&lines[7]).unwrap(), Server::Error { code: Code::ApiNewer, .. }));
    assert!(matches!(Server::read(&lines[8]).unwrap(), Server::Note { tone: Tone::Warn, .. }));
}

#[test]
fn a_newer_clients_lines_are_read_by_this_j4n_without_a_break() {
    let lines = lines("growth.jsonl");
    // An unknown kind of line is read as one: the server's end answers it as an unknown action, with its id.
    let fault = Client::read(&lines[0]).unwrap_err();
    assert_eq!((fault.code, fault.id), (Code::UnknownAction, json!(30)));
    assert_eq!(serde_json::from_str::<Client>(&lines[0]).unwrap(), Client::Other);
    // Extra fields are skipped; an unknown topic is read as one.
    let Client::Watch { topic, thread, id, .. } = Client::read(&lines[1]).unwrap() else { panic!("{}", lines[1]) };
    assert_eq!((topic, thread.as_str(), id), (Topic::Other, "main", json!(31)));
    let Client::Say { text, .. } = Client::read(&lines[2]).unwrap() else { panic!("{}", lines[2]) };
    assert_eq!(text, "hi");
    // A reply this build does not know is a bad line that keeps its id for the answer.
    let fault = Client::read(&lines[3]).unwrap_err();
    assert_eq!((fault.code, fault.id), (Code::BadJson, json!("r1")));
    let fault = Client::read("{not json").unwrap_err();
    assert_eq!((fault.code, fault.id), (Code::BadJson, Json::Null));
    assert_eq!(Client::read("[1]").unwrap_err().code, Code::BadJson);
}

#[test]
fn a_newer_j4ns_lines_are_read_by_this_client_without_a_break() {
    let lines = lines("growth.jsonl");
    assert_eq!(Server::read(&lines[4]).unwrap(), Server::Other);
    let Server::Hello(h) = Server::read(&lines[5]).unwrap() else { panic!("{}", lines[5]) };
    assert!(h.topics.contains(&"files".to_owned()), "a topic this build does not know is still listed");
    // A row with a newer tone, fold and act loses only those; the next row is untouched; `data` keeps every key.
    let raw: Json = serde_json::from_str(&lines[6]).unwrap();
    assert!(serde_json::from_value::<Row>(raw["rows"][0].clone()).is_err(), "the screen protocol alone cannot read the newer row");
    assert!(serde_json::from_value::<AskView>(serde_json::from_str::<Json>(&lines[7]).unwrap()["open"][0]["view"].clone()).is_err());
    let Server::Rows { rows, topic, .. } = Server::read(&lines[6]).unwrap() else { panic!("{}", lines[6]) };
    assert_eq!(topic, Topic::Other);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].tone, rows[0].cells[0].tone, rows[0].fold, rows[0].by), (Tone::Plain, Tone::Plain, None, By::Model));
    assert_eq!(rows[0].actions.len(), 1, "the act this build knows is kept");
    assert_eq!(rows[0].data, Some(json!({"tone": "glow", "kind": "turn"})));
    assert_eq!(rows[1].tone, Tone::Good);
    // An ask of a newer shape reads with the default shape and every other field.
    let Server::Asks { open, .. } = Server::read(&lines[7]).unwrap() else { panic!("{}", lines[7]) };
    assert_eq!((open[0].view.shape, open[0].view.question.as_str(), open[0].asked_ms), (Shape::YesNo, "Go on?", 5));
    // Unknown words of the protocol's own enums.
    let Server::Ack { said, .. } = Server::read(&lines[8]).unwrap() else { panic!("{}", lines[8]) };
    assert_eq!(said, Said::Other);
    let Server::Error { code, .. } = Server::read(&lines[9]).unwrap() else { panic!("{}", lines[9]) };
    assert_eq!(code, Code::Other);
    let Server::Note { tone, .. } = Server::read(&lines[10]).unwrap() else { panic!("{}", lines[10]) };
    assert_eq!(tone, Tone::Plain);
}
