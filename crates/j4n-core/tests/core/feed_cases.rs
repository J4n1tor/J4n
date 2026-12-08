//! A client of another process, on the data protocol: what it is sent for what it says and for what the Log records. Its rows come as
//! keyed changes no oftener than every 50 ms a topic, which bring what it holds to what a fresh snapshot holds; a reconnect resumes the
//! `log` exactly and sends every other topic whole; a slow client is sent its topics again; and what only the place J4n was started may do
//! (leave, start again, take a key, widen what is allowed without the second press) is refused. The doers are scripted.

use crate::front_cases::{Fx, fx};
use crate::scripted::{Beat, Scripted, approval, end, say};
use j4n_core::change::Actor;
use j4n_core::front::feed::{EVERY, Feed, OUTBOX, Outbox};
use j4n_core::front::serve::Serve;
use j4n_core::log::Ev;
use j4n_core::task::State;
use j4n_proto::{Down, Intent, Reply, Row, Up};
use j4n_wire::{Client, Code, Said, Server, Topic};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn chatty(answers: &[&str]) -> std::sync::Arc<Scripted> {
    Scripted::new("alpha", answers.iter().map(|a| vec![Beat::Session("s".into()), say(a), end(a)]).collect())
}

fn feed(f: &Fx) -> Feed {
    Feed::of(Serve::new(f.front.clone()))
}

fn watch(topic: Topic, from: Option<u64>) -> Client {
    Client::Watch { id: json!(1), topic, from, thread: String::new(), view: String::new(), kinds: String::new(), bind: String::new(), session: String::new() }
}

fn say_line(id: u64, text: &str) -> Client {
    Client::Say { id: json!(id), text: text.into(), with: Vec::new(), thread: String::new() }
}

fn run(feed: &mut Feed, c: Client, now: Instant) -> Vec<Server> {
    let (out, close) = feed.client(c, now);
    assert!(!close, "{out:?}");
    out
}

/// The events the Log holds after `from`, fed to the client 100 ms apart, then a last flush: what a client is sent for them.
fn events(feed: &mut Feed, f: &Fx, from: u64, mut now: Instant) -> Vec<Server> {
    let mut out = Vec::new();
    for e in f.rig.log.read(from + 1) {
        now += Duration::from_millis(100);
        out.extend(feed.ev(&e, now));
    }
    out.extend(feed.flush(now + Duration::from_secs(1)));
    out
}

/// What a client holds of each topic, from the lines it was sent: a snapshot replaces it, a change puts, drops and orders.
#[derive(Default)]
struct Held {
    rows: Vec<Row>,
}

impl Held {
    fn apply(&mut self, line: &Server) {
        let Server::Rows { reset, rows, put, drop, order, .. } = line else { return };
        if *reset {
            self.rows = rows.clone();
            return;
        }
        self.rows.retain(|r| !drop.contains(&r.key));
        for p in put {
            match self.rows.iter_mut().find(|r| r.key == p.key) {
                Some(r) => *r = p.clone(),
                None => self.rows.push(p.clone()),
            }
        }
        if let Some(order) = order {
            self.rows.sort_by_key(|r| order.iter().position(|k| *k == r.key));
        }
    }
}

fn of_topic(lines: &[Server], topic: Topic) -> Vec<&Server> {
    lines.iter().filter(|l| matches!(l, Server::Rows { topic: t, .. } if *t == topic)).collect()
}

/// The rows a client that comes now is sent of `topic`.
fn fresh(f: &Fx, topic: Topic) -> Vec<Row> {
    let mut again = feed(f);
    let out = run(&mut again, watch(topic, None), Instant::now());
    match of_topic(&out, topic).first() {
        Some(Server::Rows { reset: true, rows, .. }) => rows.clone(),
        other => panic!("no snapshot: {other:?}"),
    }
}

fn acks(lines: &[Server]) -> Vec<Said> {
    lines.iter().filter_map(|l| if let Server::Ack { said, .. } = l { Some(said.clone()) } else { None }).collect()
}

#[test]
fn a_line_comes_back_as_one_ack_and_its_chat_as_changes_that_end_where_a_fresh_snapshot_is() {
    let f = fx(vec![chatty(&["it prints a greeting", "it reads a file"])], |_| {});
    let mut c = feed(&f);
    let t0 = Instant::now();
    let Server::Hello(hello) = &run(&mut c, Client::Hello { api: 1, client: "test".into(), key: String::new() }, t0)[0] else { panic!() };
    assert_eq!((hello.api, hello.thread.as_str()), (1, "main"));
    assert!(hello.topics.contains(&"busy".to_string()), "a topic is listed once it is served");
    let mut held = Held::default();
    let first = run(&mut c, watch(Topic::Chat, None), t0);
    let snap = of_topic(&first, Topic::Chat);
    assert!(matches!(snap.as_slice(), [Server::Rows { reset: true, .. }]), "{first:?}");
    held.apply(snap[0]);
    let head = f.rig.log.head();
    let said = run(&mut c, say_line(7, "what does main.rs do?"), t0);
    assert!(matches!(acks(&said).as_slice(), [Said::Started { task }] if task == "t1"), "{said:?}");
    assert!(said.iter().any(|l| matches!(l, Server::Ack { id, .. } if *id == json!(7))), "the ack carries the line's id");
    f.rig.finished("t1");
    let mut lines = said;
    lines.extend(events(&mut c, &f, head, t0));
    let chat = of_topic(&lines, Topic::Chat);
    assert!(!chat.is_empty());
    assert!(chat.iter().all(|l| matches!(l, Server::Rows { reset: false, .. })), "after the snapshot only changes: {chat:?}");
    for l in &chat {
        held.apply(l);
    }
    assert_eq!(held.rows, fresh(&f, Topic::Chat), "the changes bring the client to what a fresh snapshot holds");
    assert!(held.rows.iter().any(|r| r.cells.first().is_some_and(|c| c.text == "it prints a greeting")));
    assert_eq!(acks(&lines).len(), 1);
    // every line that carries state is stamped with the Log's head at the time
    assert!(lines.iter().all(|l| !matches!(l, Server::Rows { seq: 0, .. })));
}

#[test]
fn the_newest_task_first_is_sent_with_its_order_and_ends_where_a_fresh_snapshot_is() {
    let f = fx(vec![chatty(&["a", "b"])], |_| {});
    let mut c = feed(&f);
    let t0 = Instant::now();
    let mut held = Held::default();
    for l in run(&mut c, watch(Topic::Tasks, None), t0) {
        held.apply(&l);
    }
    let head = f.rig.log.head();
    run(&mut c, say_line(1, "one"), t0);
    f.rig.finished("t1");
    let mid = f.rig.log.head();
    let mut lines = events(&mut c, &f, head, t0);
    run(&mut c, say_line(2, "two"), t0);
    f.rig.finished("t2");
    lines.extend(events(&mut c, &f, mid, t0 + Duration::from_secs(60)));
    let tasks = of_topic(&lines, Topic::Tasks);
    assert!(tasks.iter().any(|l| matches!(l, Server::Rows { order: Some(_), .. })), "the second task goes before the first: {tasks:?}");
    for l in &tasks {
        held.apply(l);
    }
    let want = fresh(&f, Topic::Tasks);
    assert_eq!(held.rows, want);
    assert_eq!(want.iter().map(|r| r.key.as_str()).collect::<Vec<_>>(), ["t2", "t1"]);
}

/// The app's Tasks panel is the project's work: a client of the data socket, in Main, is sent the tasks of every chat, not only
/// Main's.
#[test]
fn a_client_in_main_is_sent_the_tasks_of_every_chat() {
    let f = fx(vec![chatty(&["a", "b"])], |c| c.chats.on = true);
    let mut c = feed(&f);
    let t0 = Instant::now();
    run(&mut c, watch(Topic::Tasks, None), t0);
    run(&mut c, say_line(1, ":new say a"), t0);
    let rows = fresh(&f, Topic::Tasks);
    let threads: Vec<&str> = rows.iter().filter_map(|r| r.data.as_ref()?.get("thread")?.as_str()).collect();
    assert!(threads.contains(&"c1"), "the chat's task is listed: {rows:?} {}", f.rig.dump());
}

fn delta(text: &str) -> Ev {
    Ev { seq: 0, at_ms: 1, kind: "run.delta".into(), task: Some("t1".into()), thread: Some("main".into()), by: Actor::Doer("alpha".into()), cause: None, class: Default::default(), data: json!({ "text": text }) }
}

#[test]
fn a_lane_that_streams_a_hundred_words_a_second_is_at_most_twenty_changes_a_second() {
    let f = fx(vec![chatty(&["x"])], |_| {});
    // before: the screen half sends the whole chat for each word
    let mut s = Serve::new(f.front.clone());
    s.up(Up::Watch { bind: "chat:main".into() });
    let whole: Vec<usize> = (0..100).flat_map(|i| s.ev(&delta(&format!("w{i} ")))).filter_map(|d| if let Down::Rows { rows, .. } = d { Some(rows.len()) } else { None }).collect();
    assert_eq!(whole.len(), 100, "one whole chat a word");
    let mut c = feed(&f);
    let t0 = Instant::now();
    let mut held = Held::default();
    for l in run(&mut c, watch(Topic::Chat, None), t0) {
        held.apply(&l);
    }
    let mut lines = Vec::new();
    for i in 0..100u64 {
        lines.extend(c.ev(&delta(&format!("w{i} ")), t0 + Duration::from_millis(10 * i)));
    }
    let in_second = of_topic(&lines, Topic::Chat).len();
    lines.extend(c.flush(t0 + Duration::from_secs(2)));
    let changes = of_topic(&lines, Topic::Chat);
    assert!(in_second <= 20, "{in_second} changes in one second");
    assert!(changes.iter().all(|l| matches!(l, Server::Rows { reset: false, put, .. } if put.len() <= 2)), "a change puts the step and its lane, not the chat");
    for l in &changes {
        held.apply(l);
    }
    let words: String = (0..100).map(|i| format!("w{i} ")).collect();
    assert!(held.rows.iter().any(|r| r.cells.first().is_some_and(|c| c.text == words)), "the last change holds every word: {:?}", held.rows);
    println!("before: {} whole chats of {:?} rows for 100 words; after: {in_second} changes in the second, {} in all", whole.len(), whole.last(), changes.len());
    assert_eq!(c.due(), None, "nothing waits after the flush");
}

#[test]
fn a_reconnect_resumes_the_log_exactly_and_sends_every_other_topic_whole() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    f.say("one");
    f.rig.finished("t1");
    let head = f.rig.log.head();
    let now = Instant::now();
    let mut c = feed(&f);
    assert_eq!(run(&mut c, watch(Topic::Log, Some(head)), now), [Server::Same { topic: Topic::Log, seq: head }]);
    let mut c = feed(&f);
    let lines = run(&mut c, watch(Topic::Log, Some(head - 3)), now);
    let [Server::Events { seq, events, more: false }] = lines.as_slice() else { panic!("{lines:?}") };
    assert_eq!((*seq, events.iter().map(|e| e.seq).collect::<Vec<_>>()), (head, vec![head - 2, head - 1, head]));
    // written after: each once, in order
    f.rig.log.append(j4n_core::log::New::of("zz.later", Actor::Core, json!({ "n": 1 }))).unwrap();
    let late = f.rig.log.read(head + 1).next().unwrap();
    let mut got = c.ev(&late, now);
    got.extend(c.ev(&late, now + EVERY));
    got.extend(c.flush(now + EVERY * 3));
    let seqs: Vec<u64> = got.iter().flat_map(|l| if let Server::Events { events, .. } = l { events.iter().map(|e| e.seq).collect() } else { Vec::new() }).collect();
    assert_eq!(seqs, [head + 1]);
    // any other topic: whole, at the head as well
    let mut c = feed(&f);
    let lines = run(&mut c, watch(Topic::Chat, Some(head + 1)), now);
    assert!(matches!(of_topic(&lines, Topic::Chat).as_slice(), [Server::Rows { reset: true, .. }]), "{lines:?}");
}

#[test]
fn past_its_room_a_client_keeps_its_answers_and_is_sent_its_topics_again() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    run(&mut c, watch(Topic::Chat, None), now);
    let out = Outbox::new(OUTBOX);
    let note = || Server::Note { text: "n".into(), tone: j4n_proto::Tone::Dim };
    out.push((0..OUTBOX).map(|_| note()).collect());
    assert_eq!(out.len(), OUTBOX);
    assert!(out.recovered().is_none());
    out.push(vec![note(), Server::Ack { id: json!(3), said: Said::Nothing }, note()]);
    assert_eq!(out.len(), 1, "the 1025th line gives up all but the answers");
    assert!(matches!(out.take(Duration::ZERO), Some(Server::Ack { .. })));
    assert_eq!(out.recovered(), Some(None), "room again: the topics are sent again; no event was given up");
    out.push(c.resync(now));
    assert!(matches!(out.take(Duration::ZERO), Some(Server::Rows { topic: Topic::Chat, reset: true, .. })));
}

fn build(local: &str) -> j4n_core::ask::AskSpec {
    let mut spec = approval(local, "make build");
    spec.act = Some(Box::new(j4n_core::gate::Action::shell(Actor::Doer("alpha".into()), "make build")));
    spec
}

fn answer(ask: &str, reply: Reply, confirm: bool) -> Client {
    Client::Answer { id: json!(9), ask: ask.into(), reply, confirm }
}

#[test]
fn a_grant_for_the_session_needs_the_second_press_and_then_lets_the_same_effect_through() {
    let doer = Scripted::new("alpha", vec![vec![Beat::Session("s".into()), Beat::Ask(build("a")), Beat::Hold, end("one")], vec![Beat::Ask(build("b")), Beat::Hold, end("two")]]);
    let f = fx(vec![doer], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    let ask_of = |task: &str| match f.rig.until(task, "waiting", |r| matches!(r.state, State::Waiting { .. })).state {
        State::Waiting { ask } => ask,
        _ => unreachable!(),
    };
    run(&mut c, say_line(1, "one"), now);
    let ask = ask_of("t1");
    let refused = run(&mut c, answer(&ask, Reply::Grant { scope: "session".into() }, false), now);
    assert!(matches!(refused.as_slice(), [Server::Error { code: Code::SaidNo, .. }]), "{refused:?}");
    assert!(f.rig.tasks.book().open_asks().iter().any(|a| a.ask == ask), "the question is still open");
    assert!(f.rig.of_kind("grant").is_empty());
    let taken = run(&mut c, answer(&ask, Reply::Grant { scope: "session".into() }, true), now);
    assert_eq!(acks(&taken), [Said::Answered { ask }]);
    f.rig.finished("t1");
    let Some(Said::Started { task }) = acks(&run(&mut c, say_line(2, "two"), now)).pop() else { panic!("{}", f.rig.dump()) };
    assert_eq!(f.rig.finished(&task).answer.as_deref(), Some("two"), "the same effect again is let through by the grant: {}", f.rig.dump());
}

#[test]
fn a_plain_yes_needs_no_second_press() {
    let doer = Scripted::new("alpha", vec![vec![Beat::Session("s".into()), Beat::Ask(build("a")), Beat::Hold, end("one")]]);
    let f = fx(vec![doer], |_| {});
    let mut c = feed(&f);
    run(&mut c, say_line(1, "one"), Instant::now());
    let State::Waiting { ask } = f.rig.until("t1", "waiting", |r| matches!(r.state, State::Waiting { .. })).state else { unreachable!() };
    assert_eq!(acks(&run(&mut c, answer(&ask, Reply::Yes, false), Instant::now())), [Said::Answered { ask }]);
    assert_eq!(f.rig.finished("t1").answer.as_deref(), Some("one"));
}

#[test]
fn leaving_starting_again_and_a_key_are_refused_by_every_road() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    // before: the screen half takes `:quit` as the way out
    let mut s = Serve::new(f.front.clone());
    assert!(s.up(Up::Intent { intent: Intent::Say { text: ":quit".into(), with: Vec::new() } }).1);
    let mut c = feed(&f);
    let now = Instant::now();
    let head = f.rig.log.head();
    let refused = |lines: Vec<Server>| matches!(lines.as_slice(), [Server::Error { code: Code::NotHere, .. }]);
    for line in [":quit", ":restart", "@alpha :restart", ":key alpha abc123", ":key"] {
        assert!(refused(run(&mut c, say_line(1, line), now)), "{line}");
    }
    for command in ["quit", "restart", "key"] {
        assert!(refused(run(&mut c, Client::Run { id: json!(2), command: command.into(), args: Vec::new(), thread: String::new() }, now)), "{command}");
    }
    let key = Client::Set { id: json!(3), kind: "key".into(), name: "alpha".into(), field: "value".into(), value: Value::from("abc123") };
    assert!(refused(run(&mut c, key, now)));
    assert_eq!(f.rig.log.head(), head, "nothing was written");
    let (_, closed) = c.client(Client::Bye, now);
    assert!(closed, "bye closes this connection only");
}

#[test]
fn unknown_topics_and_bindings_and_a_newer_client_are_answered_with_their_code() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    assert!(matches!(run(&mut c, watch(Topic::Other, None), now).as_slice(), [Server::Error { code: Code::UnknownTopic, .. }]));
    let bind = Client::Watch { id: json!(4), topic: Topic::Bind, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: "nothing:here".into(), session: String::new() };
    assert!(matches!(run(&mut c, bind, now).as_slice(), [Server::Error { code: Code::NotBound, id, .. }] if *id == json!(4)));
    let bar = Client::Watch { id: json!(5), topic: Topic::Bind, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: "bar:status".into(), session: String::new() };
    assert!(matches!(run(&mut c, bar, now).as_slice(), [Server::Rows { topic: Topic::Bind, reset: true, .. }]));
    let (out, closed) = c.client(Client::Hello { api: 2, client: "newer".into(), key: String::new() }, now);
    assert!(closed && matches!(out.as_slice(), [Server::Error { code: Code::ApiNewer, .. }]));
}

/// The lines of `out` until `done` holds of them, for ten seconds at most.
fn until(out: &Outbox, done: impl Fn(&[Server]) -> bool) -> Vec<Server> {
    let (mut got, end) = (Vec::new(), Instant::now() + Duration::from_secs(10));
    while !done(&got) {
        assert!(Instant::now() < end, "never: {}", got.iter().map(|l| serde_json::to_string(l).unwrap()).collect::<Vec<_>>().join("\n"));
        got.extend(out.take(Duration::from_millis(50)));
    }
    got
}

#[test]
fn on_threads_of_its_own_a_feed_takes_a_line_and_closes_on_bye() {
    let f = fx(vec![chatty(&["it prints a greeting"])], |_| {});
    let (tx, out) = f.front.feed();
    tx.send(Client::Hello { api: 1, client: "test".into(), key: String::new() }).unwrap();
    tx.send(watch(Topic::Chat, None)).unwrap();
    tx.send(say_line(1, "what does main.rs do?")).unwrap();
    let words = |l: &Server| matches!(l, Server::Rows { put, rows, .. } if put.iter().chain(rows).any(|r| r.cells.first().is_some_and(|c| c.text == "it prints a greeting")));
    let got = until(&out, |g| g.iter().any(words) && !acks(g).is_empty());
    assert!(matches!(got[0], Server::Hello(_)));
    assert!(matches!(acks(&got).as_slice(), [Said::Started { .. }]));
    tx.send(Client::Bye).unwrap();
    until(&out, |_| out.done());
}

#[test]
fn a_slow_client_on_threads_of_its_own_is_sent_its_topics_again() {
    let f = fx(vec![chatty(&["a", "b"])], |_| {});
    let (tx, out) = f.front.feed_with(4);
    for topic in [Topic::Chat, Topic::Tasks, Topic::Usage] {
        tx.send(watch(topic, None)).unwrap();
    }
    tx.send(say_line(1, "one")).unwrap();
    f.rig.until_event("the answer", |e| e.kind == "task.settled");
    let end = Instant::now() + Duration::from_secs(10);
    while out.passed() == 0 {
        assert!(Instant::now() < end, "the room was never passed");
        std::thread::sleep(Duration::from_millis(20));
    }
    // the room was passed while nothing was read: once read, the chat comes whole again, with the answer
    let again = |l: &Server| matches!(l, Server::Rows { topic: Topic::Chat, reset: true, rows, .. } if rows.iter().any(|r| r.cells.first().is_some_and(|c| c.text == "a")));
    let got = until(&out, |g| g.iter().any(again));
    assert!(got.iter().any(|l| matches!(l, Server::Ack { .. })), "the answer was kept: {got:?}");
    assert!(out.passed() >= 1);
}

#[test]
fn events_given_up_for_want_of_room_are_read_again_in_order_and_the_open_list_is_said_again() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    f.say("one");
    f.rig.finished("t1");
    let now = Instant::now();
    let mut c = feed(&f);
    run(&mut c, watch(Topic::Asks, None), now);
    let start = f.rig.log.head();
    run(&mut c, watch(Topic::Log, Some(start)), now);
    let out = Outbox::new(4);
    let mut got = Vec::new();
    for i in 0..12 {
        f.rig.log.append(j4n_core::log::New::of("zz.later", Actor::Core, json!({ "n": i }))).unwrap();
        let e = f.rig.log.read(f.rig.log.head()).next().unwrap();
        out.push(c.ev(&e, now + EVERY * (2 * i + 1)));
        // one is taken now and then; the room is passed all the same
        if i % 4 == 0 {
            got.extend(out.take(Duration::ZERO));
        }
    }
    let pending = c.ev(&f.rig.log.read(f.rig.log.head()).next().unwrap(), now + EVERY * 25);
    out.push(pending);
    assert!(out.passed() >= 1);
    while let Some(l) = out.take(Duration::ZERO) {
        got.push(l);
    }
    let gap = out.recovered().expect("room again");
    c.rewind(gap.unwrap_or(u64::MAX));
    let again = c.resync(now + EVERY * 30);
    assert!(again.iter().any(|l| matches!(l, Server::Asks { open, .. } if open.is_empty())), "the empty list is said again: {again:?}");
    got.extend(again);
    // the core may still write (the task's last events): each written event reaches the client as it would on its subscription
    let end = f.rig.log.head();
    for e in f.rig.log.read(start + 1).take_while(|e| e.seq <= end) {
        got.extend(c.ev(&e, now + EVERY * 35));
    }
    got.extend(c.flush(now + EVERY * 40));
    let mut seqs: Vec<u64> = got.iter().flat_map(|l| if let Server::Events { events, .. } = l { events.iter().map(|e| e.seq).filter(|s| *s <= end).collect() } else { Vec::new() }).collect();
    let tail: Vec<u64> = ((start + 1)..=end).collect();
    // what was sent before the gap may come again, never out of order after it, and none is missing
    let from = seqs.iter().rposition(|s| *s == start + 1).unwrap_or(0);
    seqs.drain(..from);
    let mut uniq = seqs.clone();
    uniq.dedup();
    assert_eq!(uniq, tail, "{seqs:?}");
}

#[test]
fn the_log_topic_keeps_the_kinds_asked_for_and_says_no_data_of_a_secret_event() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let now = Instant::now();
    let mut c = feed(&f);
    let at = f.rig.log.head();
    let kinds = Client::Watch { id: json!(1), topic: Topic::Log, from: Some(at), thread: String::new(), view: String::new(), kinds: "zz.*".into(), bind: String::new(), session: String::new() };
    run(&mut c, kinds, now);
    for (kind, secret) in [("zz.one", false), ("other.two", false), ("zz.three", true)] {
        let mut n = j4n_core::log::New::of(kind, Actor::Core, json!({ "word": "plain" }));
        if secret {
            n = n.class(j4n_core::schema::DataClass::Secret);
        }
        f.rig.log.append(n).unwrap();
    }
    let mut got = Vec::new();
    for e in f.rig.log.read(at + 1) {
        got.extend(c.ev(&e, now));
    }
    got.extend(c.flush(now + EVERY));
    let evs: Vec<(String, bool)> = got.iter().flat_map(|l| if let Server::Events { events, .. } = l { events.iter().map(|e| (e.kind.clone(), e.data.is_some())).collect() } else { Vec::new() }).collect();
    assert_eq!(evs, [("zz.one".to_string(), true), ("zz.three".to_string(), false)]);
}

fn set_draft(form: &str, field: &str) -> Client {
    Client::Set { id: json!(5), kind: "draft".into(), name: form.into(), field: field.into(), value: json!("example") }
}

#[test]
fn a_field_of_a_form_is_acked_when_kept_and_answered_with_an_error_when_refused() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let now = Instant::now();
    let mut c = feed(&f);
    let kept = run(&mut c, set_draft("account", "name"), now);
    assert_eq!(acks(&kept), [Said::Command { name: "set".into() }], "{kept:?}");
    let refused = run(&mut c, set_draft("nowhere", "name"), now);
    assert!(acks(&refused).is_empty(), "a refused field is no ack: {refused:?}");
    assert!(refused.iter().any(|l| matches!(l, Server::Error { code: Code::SaidNo, why, .. } if why.contains("nowhere"))), "{refused:?}");
}

/// The seqs of the events in `lines`, in the order sent.
fn seqs_of(lines: &[Server]) -> Vec<u64> {
    lines.iter().flat_map(|l| if let Server::Events { events, .. } = l { events.iter().map(|e| e.seq).collect() } else { Vec::new() }).collect()
}

#[test]
fn a_log_longer_than_the_room_is_read_a_little_at_a_time_and_each_event_comes_once() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let start = f.rig.log.head();
    for i in 0..6000 {
        f.rig.log.append(j4n_core::log::New::of("zz.many", Actor::Core, json!({ "n": i }))).unwrap();
    }
    let head = f.rig.log.head();
    // one watch is answered with a few lines, not the whole range
    let mut c = feed(&f);
    let first = run(&mut c, watch(Topic::Log, Some(start)), Instant::now());
    assert!(!first.is_empty() && first.len() <= 8, "{} lines", first.len());
    assert!(first.iter().all(|l| matches!(l, Server::Events { more: true, .. })), "behind: each line says there is more");
    // on threads of its own, with a room of 8 lines that the range passes many times over
    let (tx, out) = f.front.feed_with(8);
    tx.send(watch(Topic::Log, Some(start))).unwrap();
    let mut got = Vec::new();
    let end = Instant::now() + Duration::from_secs(20);
    while seqs_of(&got).last().is_none_or(|s| *s < head) {
        assert!(Instant::now() < end, "never at the head: {} events of {}", seqs_of(&got).len(), head - start);
        got.extend(out.take(Duration::from_millis(50)));
    }
    assert_eq!(seqs_of(&got), ((start + 1)..=head).collect::<Vec<_>>());
    assert!(matches!(got.last(), Some(Server::Events { more: false, .. })), "at the head: no more");
    assert_eq!(out.passed(), 0, "the room was never passed");
    tx.send(Client::Bye).unwrap();
}

#[test]
fn a_long_read_of_a_few_kinds_ends_with_same_when_its_last_part_has_none_of_them() {
    let f = fx(vec![chatty(&["a"])], |_| {});
    let start = f.rig.log.head();
    for i in 0..4500 {
        let kind = if i < 10 { "zz.first" } else { "zz.other" };
        f.rig.log.append(j4n_core::log::New::of(kind, Actor::Core, json!({ "n": i }))).unwrap();
    }
    let head = f.rig.log.head();
    let mut c = feed(&f);
    let kinds = Client::Watch { id: json!(1), topic: Topic::Log, from: Some(start), thread: String::new(), view: String::new(), kinds: "zz.first".into(), bind: String::new(), session: String::new() };
    let mut got = run(&mut c, kinds, Instant::now());
    assert!(matches!(got.as_slice(), [Server::Events { more: true, .. }]), "{got:?}");
    while c.reading() {
        got.extend(c.more());
    }
    assert_eq!(seqs_of(&got), ((start + 1)..=(start + 10)).collect::<Vec<_>>());
    assert_eq!(got.last(), Some(&Server::Same { topic: Topic::Log, seq: head }), "the client hears the read is done");
}

fn busy_of(lines: &[Server]) -> Vec<Value> {
    lines.iter().filter_map(|l| if let Server::Value { topic: Topic::Busy, value, .. } = l { Some(value.clone()) } else { None }).collect()
}

/// How long the Decider takes over which chat a line goes to, as the speed bench's stand-in does.
const DECIDING: Duration = Duration::from_secs(1);

#[test]
fn a_line_typed_on_the_screen_is_busy_in_a_feed_from_its_first_moment_until_its_work_starts() {
    let f = crate::front_cases::fx_deciding(vec![crate::front_cases::chatty("claude", &["one", "two"])], Some("chats=new"), |c| c.chats.on = true);
    // a chat is open whose files the line does not name, so code cannot route it and the Decider is asked where it goes
    f.turn("fix trailing commas in parser.rs");
    let (tx, out) = f.front.feed();
    tx.send(watch(Topic::Busy, None)).unwrap();
    let first = until(&out, |g| !busy_of(g).is_empty());
    assert_eq!(busy_of(&first)[0]["taking"], Value::Null, "nothing is being taken yet");
    // the terminal screen's own road, beside the feed
    let (screen, _downs) = f.front.connect();
    screen.send(Up::Hello { api: j4n_proto::API }).unwrap();
    *f.lag.lock().unwrap() = DECIDING;
    let head = f.rig.log.head();
    let text = "explain how the tokenizer decides where a string literal ends";
    let began = Instant::now();
    screen.send(Up::Intent { intent: Intent::Say { text: text.into(), with: Vec::new() } }).unwrap();
    let taken = until(&out, |g| busy_of(g).iter().any(|v| v["taking"]["line"] == text));
    let set = began.elapsed();
    let since = busy_of(&taken).iter().find(|v| v["taking"]["line"] == text).map(|v| v["taking"]["since_ms"].as_u64()).unwrap_or_default();
    assert!(since.is_some_and(|ms| ms > 0), "{taken:?}");
    until(&out, |g| busy_of(g).iter().any(|v| v["taking"].is_null()));
    let cleared = began.elapsed();
    println!("busy: taking said {} ms after the line was sent, cleared after {} ms; the Decider takes {} ms", set.as_millis(), cleared.as_millis(), DECIDING.as_millis());
    assert!(set < Duration::from_millis(50), "taking came {} ms after the line", set.as_millis());
    assert!(cleared >= DECIDING * 9 / 10, "taking ended before the Decider did: {} ms", cleared.as_millis());
    assert!(f.asked.lock().unwrap().iter().any(|q| q.point == "chats"), "the Decider was asked where it goes");
    // it ends when the line's work has started: the task is there before the line is no longer taken
    assert!(f.rig.log.read(head + 1).any(|e| e.kind == "task.queued"), "{}", f.rig.dump());
    assert_eq!(f.front.taking("main"), None);
    tx.send(Client::Bye).unwrap();
}

#[test]
fn a_line_said_by_a_feed_on_threads_is_busy_until_its_ack_says_it_started() {
    let f = crate::front_cases::fx_deciding(vec![crate::front_cases::chatty("claude", &["one", "two"])], Some("chats=new"), |c| c.chats.on = true);
    f.turn("fix trailing commas in parser.rs");
    let (tx, out) = f.front.feed();
    tx.send(watch(Topic::Busy, None)).unwrap();
    until(&out, |g| !busy_of(g).is_empty());
    *f.lag.lock().unwrap() = DECIDING;
    let text = "explain how the tokenizer decides where a string literal ends";
    let began = Instant::now();
    tx.send(say_line(5, text)).unwrap();
    until(&out, |g| busy_of(g).iter().any(|v| v["taking"]["line"] == text));
    let set = began.elapsed();
    let got = until(&out, |g| !acks(g).is_empty() && busy_of(g).iter().any(|v| v["taking"].is_null()));
    let cleared = began.elapsed();
    println!("busy, a feed's own line: taking said {} ms after it was sent, cleared after {} ms", set.as_millis(), cleared.as_millis());
    assert!(matches!(acks(&got).as_slice(), [Said::Started { .. }]), "{got:?}");
    assert!(set < Duration::from_millis(50), "taking came {} ms after the line", set.as_millis());
    assert!(cleared >= DECIDING * 9 / 10, "taking ended before the Decider did: {} ms", cleared.as_millis());
    tx.send(Client::Bye).unwrap();
}

#[test]
fn busy_says_the_work_in_progress_and_the_open_questions_with_when_each_was_asked() {
    let doer = Scripted::new("alpha", vec![vec![Beat::Session("s".into()), Beat::Ask(build("a")), Beat::Hold, Beat::Forever]]);
    let f = fx(vec![doer], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    assert_eq!(busy_of(&run(&mut c, watch(Topic::Busy, None), now)), [json!({ "taking": null, "work": [], "asks": 0 })]);
    run(&mut c, say_line(1, "one"), now);
    let State::Waiting { ask } = f.rig.until("t1", "waiting", |r| matches!(r.state, State::Waiting { .. })).state else { unreachable!() };
    assert_eq!(busy_of(&c.busy()), [json!({ "taking": null, "work": [], "asks": 1 })], "a task that waits for the operator is no work in progress");
    assert!(c.busy().is_empty(), "the same value is not sent twice");
    let opened = f.rig.tasks.book().open_asks().iter().find(|a| a.ask == ask).map(|a| a.opened_ms).unwrap();
    let asks = run(&mut c, watch(Topic::Asks, None), now);
    let Some(Server::Asks { open, .. }) = asks.iter().find(|l| matches!(l, Server::Asks { .. })) else { panic!("{asks:?}") };
    assert_eq!(open.iter().map(|a| (a.view.ask.as_str(), a.asked_ms, a.task.as_str(), a.thread.as_str())).collect::<Vec<_>>(), [(ask.as_str(), opened, "t1", "main")]);
    assert!(opened > 0);
    run(&mut c, answer(&ask, Reply::Yes, false), now);
    let row = f.rig.until("t1", "running again", |r| r.state == State::Running);
    let since = row.started_ms.unwrap();
    assert_eq!(busy_of(&c.busy()), [json!({ "taking": null, "work": [{ "task": "t1", "label": "work", "since_ms": since }], "asks": 0 })]);
    run(&mut c, Client::Control { id: json!(3), task: "t1".into(), control: j4n_proto::Control::Abort }, now);
    f.rig.until("t1", "stopped", |r| r.state.is_terminal());
}

#[test]
fn a_data_client_is_told_what_each_chat_row_and_task_is_and_the_screen_is_sent_what_it_was() {
    let f = fx(vec![chatty(&["it prints a greeting"])], |_| {});
    f.say("what does main.rs do?");
    f.rig.finished("t1");
    let data = |r: &Row| r.data.clone().unwrap_or_default();
    let chat = fresh(&f, Topic::Chat);
    let turn = chat.iter().find(|r| r.parent.is_none()).unwrap();
    assert_eq!(data(turn)["kind"], "turn");
    let lane = chat.iter().find(|r| data(r)["kind"] == "lane").unwrap_or_else(|| panic!("{chat:?}"));
    let d = data(lane);
    assert_eq!((d["task"].as_str(), d["doer"].as_str(), d["state"].as_str()), (Some("t1"), Some("alpha"), Some("done")), "{d}");
    assert!(d["usd_micros"].is_i64() && d["model"].is_string() && d["lane"].is_object(), "what the data held stays: {d}");
    let words = chat.iter().find(|r| r.cells.first().is_some_and(|c| c.text == "it prints a greeting")).unwrap();
    assert_eq!((data(words)["kind"].as_str(), data(words)["task"].as_str()), (Some("step"), Some("t1")), "{words:?}");
    assert!(chat.iter().all(|r| data(r)["at_ms"].as_u64().is_some_and(|t| t > 0)), "{chat:?}");
    let tasks = fresh(&f, Topic::Tasks);
    let t = data(tasks.iter().find(|r| r.key == "t1").unwrap());
    assert_eq!((t["id"].as_str(), t["state"].as_str(), t["doer"].as_str()), (Some("t1"), Some("done"), Some("alpha")), "{t}");
    assert!(t["goal"].is_string() && t["spent_micros"].is_i64() && t["listed_micros"].is_i64() && t["started_ms"].is_u64() && t["ended_ms"].is_u64() && t["done"].is_null(), "{t}");
    // the chat a task is in, so a client opens a task on its chat
    assert_eq!(t["thread"].as_str(), Some("main"), "{t}");
    // the terminal screen is sent the rows as it was: their words, and no more data
    let mut s = Serve::new(f.front.clone());
    let mut rows = Vec::new();
    for bind in ["chat:main", "tasks:all"] {
        for d in s.up(Up::Watch { bind: bind.into() }).0 {
            if let Down::Rows { rows: r, .. } = d {
                rows.extend(r);
            }
        }
    }
    assert!(rows.len() > 2);
    assert!(rows.iter().all(|r| r.data.as_ref().is_none_or(|d| d.get("kind").is_none() && d.get("task").is_none() && d.get("id").is_none())), "{rows:?}");
}

#[test]
fn busy_counts_a_card_of_the_core_that_opens_and_goes_with_no_event_of_a_task() {
    use j4n_core::ask::Opt;
    use j4n_core::front::hand::Asking;
    let f = fx(vec![chatty(&["hello"])], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    assert_eq!(busy_of(&run(&mut c, watch(Topic::Busy, None), now)), [json!({ "taking": null, "work": [], "asks": 0 })]);
    // a pick row is put while a line is taken: no event is written for it, the clock tells the client
    let options = [Opt { id: "new".into(), label: "a new chat".into(), recommended: true, note: String::new() }];
    let hands = f.front.who().hands();
    let id = hands.put(&Asking { asker: "chats", question: "chats: you pick", why: "", line: "check the parser", options: &options, words: false, wait: Duration::from_secs(60) });
    assert_eq!(busy_of(&c.tick(now)), [json!({ "taking": null, "work": [], "asks": 1 })], "the open pick row is a question the core waits on");
    // a card of the core is written as an event of its own kind, not a task's: the event tells the client at once, before any tick
    let two = hands.put(&Asking { asker: "chats", question: "chats: you pick", why: "", line: "check the lexer", options: &options, words: false, wait: Duration::from_secs(60) });
    let need = Ev { seq: 0, at_ms: 1, kind: "need.asked".into(), task: None, thread: Some("main".into()), by: Actor::Core, cause: None, class: Default::default(), data: json!({}) };
    assert_eq!(busy_of(&c.ev(&need, now)), [json!({ "taking": null, "work": [], "asks": 2 })]);
    assert_eq!(hands.taken(&two, true), Some(None));
    assert_eq!(hands.taken(&id, true), Some(None), "the row is taken away unanswered");
    assert_eq!(busy_of(&c.tick(now)), [json!({ "taking": null, "work": [], "asks": 0 })], "the row that went is no question any more");
}

#[test]
fn a_pick_row_that_opens_with_no_event_reaches_a_client_that_watches_the_questions_at_the_next_tick() {
    use j4n_core::ask::Opt;
    use j4n_core::front::hand::Asking;
    let f = fx(vec![chatty(&["hello"])], |_| {});
    let mut c = feed(&f);
    let now = Instant::now();
    run(&mut c, watch(Topic::Asks, None), now);
    // what a first tick sends of its own (a probe that landed) is not the row's
    c.tick(now);
    let options = [Opt { id: "yes".into(), label: "yes".into(), recommended: false, note: String::new() }];
    let id = f.front.who().hands().put(&Asking { asker: "read", question: "run `:quit`?", why: "", line: "quit everything", options: &options, words: false, wait: Duration::from_secs(60) });
    let mut out = c.tick(now);
    out.extend(c.flush(now + Duration::from_secs(1)));
    assert!(out.iter().any(|l| matches!(l, Server::Asks { open, .. } if open.iter().any(|a| a.view.ask == id))), "{out:?}");
}

/// The model menu's buttons, as the app sends them: a typed command for a named chat, with no line written. One for another chat than
/// the connection is in is refused, never run where the connection happens to be.
#[test]
fn the_menus_pick_and_reset_come_as_typed_commands_for_their_own_chat() {
    let doers = vec![crate::front_cases::chatty("alpha", &["one", "two"]), crate::front_cases::chatty("beta", &["on beta"])];
    let f = crate::front_cases::fx_proposing(doers, crate::front_cases::pinned("alpha", None));
    let mut c = feed(&f);
    let now = Instant::now();
    let cmd = |id: u64, command: &str, args: &[&str], thread: &str| Client::Run { id: json!(id), command: command.into(), args: args.iter().map(|a| a.to_string()).collect(), thread: thread.into() };
    let says = f.count("chat.say");
    let other = run(&mut c, cmd(1, "reset", &[], "c9"), now);
    assert!(matches!(other.as_slice(), [Server::Error { code: Code::SaidNo, .. }]), "{other:?}");
    assert_eq!(f.count("thread.fresh"), 0, "nothing was reset for another chat");
    let picked = run(&mut c, cmd(2, "pick", &["beta", "", ""], "main"), now);
    assert!(acks(&picked).iter().any(|s| matches!(s, Said::Command { .. })), "{picked:?}");
    let reset = run(&mut c, cmd(3, "reset", &["clear"], ""), now);
    assert!(acks(&reset).iter().any(|s| matches!(s, Said::Command { .. })), "{reset:?}");
    assert_eq!(f.count("thread.fresh"), 1, "{}", f.rig.dump());
    assert_eq!(f.count("chat.say"), says, "a command from the menu writes no line: {}", f.rig.dump());
    assert_eq!(f.turn("go on").spec.doer, "beta", "{}", f.rig.dump());
}
