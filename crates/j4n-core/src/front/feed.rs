//! A client of another process (the desktop app), on the data protocol of `j4n-wire`: a [`Serve`] sent data only, whose rows are
//! sent as keyed changes, no oftener than every [`EVERY`] for a topic, each stamped with the Log's head. No threads here but in
//! [`Front::feed`]: a caller feeds it with a `now` of its own, so a test drives it and reads every line.

use super::serve::Serve;
use super::{Front, Said};
use crate::log::{Ev, actor_word};
use crate::schema::DataClass;
use j4n_proto::{Down, Intent, Reply, Row, Up};
use j4n_wire::{Asked, Client, Code, Event, Hello, Server, Topic};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// The least time between two changes of one topic: the changes in between are merged, the last of a row wins.
pub const EVERY: Duration = Duration::from_millis(50);
/// The most events in one line of the `log` topic.
pub const BATCH: usize = 500;
/// The most lines of the `log` read at once: a longer range is read a little at a time, as the client takes it.
pub const READ: usize = 8;
/// How many lines wait for a client before what is not an answer is given up and the topics are sent again.
pub const OUTBOX: usize = 1024;
/// How many of a client's lines wait while one is being taken.
const WAITING: usize = 64;
/// What a watch of `busy` is held as: the core has no binding of that name, the feed makes its value.
const BUSY: &str = "busy:";

/// What the client was last sent of a topic it watches.
struct Held {
    topic: Topic,
    bind: String,
    /// The next rows go as a whole snapshot (a watch, a window, a resync).
    reset: bool,
    keys: Vec<String>,
    rows: BTreeMap<String, Row>,
    from: u64,
    total: u64,
    value: Option<Json>,
    /// Rows the client is not sent yet: they wait for [`EVERY`] after the last change sent.
    pending: Option<(Vec<Row>, u64, u64)>,
    sent_at: Option<Instant>,
}

/// The `log` topic: the events of the kinds asked for, sent up to `at`.
struct Tail {
    kinds: String,
    at: u64,
    /// The Log is still read up to the head: the events written meanwhile are read with it, not sent as they come.
    reading: bool,
    pending: Vec<Event>,
    sent_at: Option<Instant>,
}

pub struct Feed {
    serve: Serve,
    front: Front,
    held: Vec<Held>,
    tail: Option<Tail>,
    /// The most lines of the `log` one read makes.
    read: usize,
    /// This connection's number, for the layout the app says on it ([`super::desk::Desk`]).
    conn: u64,
}

impl Drop for Feed {
    fn drop(&mut self) {
        if let Some(d) = &self.front.cfg().desk {
            d.gone(self.conn);
        }
    }
}

fn rows_line(topic: Topic, seq: u64) -> Server {
    Server::Rows { topic, seq, reset: false, rows: Vec::new(), total: 0, from: 0, put: Vec::new(), drop: Vec::new(), order: None }
}

/// The id a client's line carries, for the error that answers it.
fn id_of(c: &Client) -> Json {
    match c {
        Client::Watch { id, .. } | Client::Window { id, .. } | Client::Say { id, .. } | Client::Answer { id, .. } | Client::Control { id, .. } | Client::Set { id, .. } | Client::Run { id, .. } | Client::Enter { id, .. } | Client::Leave { id } => id.clone(),
        _ => Json::Null,
    }
}

fn error(id: Json, code: Code, why: impl Into<String>) -> Server {
    Server::Error { id, code, why: why.into() }
}

fn event(ev: &Ev) -> Event {
    let some = |s: &Option<String>| s.clone().unwrap_or_default();
    let data = (ev.class != DataClass::Secret && !ev.data.is_null()).then(|| ev.data.clone());
    Event { seq: ev.seq, at_ms: ev.at_ms, kind: ev.kind.clone(), task: some(&ev.task), thread: some(&ev.thread), by: actor_word(&ev.by), data }
}

/// What the core made of an action, as its answer.
fn ack(id: Json, said: Said, task: &str) -> Server {
    use j4n_wire::Said as W;
    let said = match said {
        Said::Refused(why) => return error(id, Code::SaidNo, why),
        Said::Quit => return error(id, Code::NotHere, "J4n is left where it was started"),
        Said::Command(name) if !task.is_empty() && matches!(name.as_str(), "stop" | "kill") => W::Stopped { task: task.into() },
        Said::Command(name) => W::Command { name },
        Said::Started { task } => W::Started { task },
        Said::Steered { task } => W::Steered { task },
        Said::Answered { ask } => W::Answered { ask },
        Said::Kept { id, .. } => W::Kept { id },
        Said::Asking { ask } => W::Asking { ask },
        Said::Open(node) => W::Open { node },
        Said::Chats => W::Open { node: "chats".into() },
        Said::Enter(chat) => W::Enter { chat },
        Said::Held => W::Held,
        // several questions could take the line: nothing was sent, and the chat asks which
        Said::Which(_) | Said::Nothing => W::Nothing,
    };
    Server::Ack { id, said }
}

impl Feed {
    /// `serve` is made a client of data.
    pub fn of(serve: Serve) -> Feed {
        let front = serve.front().clone();
        Feed { serve: serve.data(), front, held: Vec::new(), tail: None, read: READ, conn: super::desk::conn() }
    }

    fn seq(&self) -> u64 {
        self.front.log().head()
    }

    /// The command a line or a run names, when it is one only the place J4n was started may do: leave, start again, or take a key.
    fn not_here(&self, line: &str) -> Option<String> {
        // a line led by `@doer` is read past it, as the key's line is
        let bare = line.trim().strip_prefix('@').and_then(|l| l.split_once(char::is_whitespace)).map_or(line, |(_, rest)| rest);
        let name = [line, bare].iter().find_map(|l| self.front.phrases().parse(l.trim())).map(|c| c.name);
        let key = self.front.key_masked(line);
        (key || name.as_deref().is_some_and(|n| matches!(n, "quit" | "restart" | "key"))).then(|| format!("`{}` is done where J4n was started, not from here", if key { "key" } else { name.as_deref().unwrap_or_default() }))
    }

    /// A line taken on a thread of its own, as the terminal screen's is: its id and the work. `None`: it is taken in [`client`](Feed::client).
    pub fn say_job(&mut self, c: &Client) -> Option<(Json, Box<dyn FnOnce() -> Said + Send>)> {
        let Client::Say { id, text, with, thread } = c else { return None };
        if self.not_here(text).is_some() || !(thread.is_empty() || thread == self.serve.thread()) {
            return None;
        }
        let job = self.serve.say_job(&Up::Intent { intent: Intent::Say { text: text.clone(), with: with.clone() } })?;
        Some((id.clone(), job))
    }

    /// What came of a line taken on its own thread.
    pub fn said(&mut self, id: Json, said: Said, now: Instant) -> Vec<Server> {
        let mut out = vec![ack(id, said.clone(), "")];
        let (downs, _) = self.serve.after(said);
        out.extend(self.take(downs, now));
        out
    }

    /// What the client sent; true when the connection is to close.
    pub fn client(&mut self, c: Client, now: Instant) -> (Vec<Server>, bool) {
        let intent = match c {
            Client::Hello { api, .. } if api > j4n_wire::API => {
                return (vec![error(Json::Null, Code::ApiNewer, format!("this J4n speaks api {}; the client asked for {api}", j4n_wire::API))], true);
            }
            Client::Hello { .. } => return (vec![self.hello()], false),
            Client::Bye => return (Vec::new(), true),
            Client::Layout { chat, panels } => {
                if let Some(d) = &self.front.cfg().desk {
                    d.said(self.conn, chat, panels);
                }
                return (Vec::new(), false);
            }
            Client::Other => return (vec![error(Json::Null, Code::UnknownAction, "this J4n has no such action")], false),
            // served by the data socket beside the feed
            Client::TermInput { id, .. } | Client::TermResize { id, .. } | Client::TermOpen { id, .. } | Client::TermClose { id, .. } | Client::TermScroll { id, .. } | Client::TermLook { id, .. } => {
                return (vec![error(id, Code::UnknownAction, "the terminals are served on the data socket")], false);
            }
            Client::Watch { id, topic: Topic::Busy, thread, .. } => return (self.watch_busy(id, thread), false),
            Client::Watch { id, topic, from, thread: _, view, kinds, bind, session: _ } => return (self.watch(id, topic, from, (view, kinds, bind), now), false),
            Client::Unwatch { topic } => {
                self.unwatch(topic);
                return (Vec::new(), false);
            }
            Client::Window { id, topic, from, count, sort, find, older } => return (self.window(id, topic, (from, count, sort, find, older), now), false),
            Client::Say { id, text, with, thread } => {
                if let Some(why) = self.not_here(&text) {
                    return (vec![error(id, Code::NotHere, why)], false);
                }
                if !(thread.is_empty() || thread == self.serve.thread()) {
                    return (vec![error(id, Code::SaidNo, format!("the line goes to the chat in hand, {}: enter the chat of `{thread}` first", self.serve.thread()))], false);
                }
                (id, Intent::Say { text, with })
            }
            Client::Answer { id, ask, reply, confirm } => {
                if !confirm && self.widens(&ask, &reply) {
                    return (vec![error(id, Code::SaidNo, "this answer widens what is allowed: it is taken with `confirm`, once the operator pressed twice")], false);
                }
                (id, Intent::Answer { ask, reply })
            }
            Client::Control { id, task, control } => (id, Intent::Control { task, control }),
            Client::Set { id, kind, .. } if kind == "key" => return (vec![error(id, Code::NotHere, "a key is typed where J4n was started")], false),
            Client::Set { id, kind, name, field, value } => (id, Intent::Set { kind, id: name, field, value }),
            Client::Run { id, command, args, thread } => {
                if let Some(why) = self.not_here(&format!(":{command} {}", args.join(" "))) {
                    return (vec![error(id, Code::NotHere, why)], false);
                }
                if !(thread.is_empty() || thread == self.serve.thread()) {
                    return (vec![error(id, Code::SaidNo, format!("the command is for the chat in hand, {}: enter the chat of `{thread}` first", self.serve.thread()))], false);
                }
                (id, Intent::Run { command, args })
            }
            Client::Enter { id, chat } => (id, Intent::Enter { chat }),
            Client::Leave { id } => (id, Intent::Leave),
        };
        let (id, intent) = intent;
        let (task, moves) = match &intent {
            Intent::Control { task, .. } => (task.clone(), false),
            Intent::Enter { .. } | Intent::Leave => (String::new(), true),
            _ => (String::new(), false),
        };
        let was = self.serve.here().to_string();
        let mut out = Vec::new();
        match self.serve.said(intent) {
            Ok(said) => {
                out.push(ack(id, said.clone(), &task));
                let (downs, _) = self.serve.after(said);
                out.extend(self.take(downs, now));
            }
            Err((downs, _)) => {
                let note = downs.iter().find_map(|d| match d {
                    Down::Toast { text, .. } => Some(text.clone()),
                    _ => None,
                });
                let here = self.serve.here().to_string();
                out.push(match note {
                    Some(why) if moves && here == was => error(id, Code::SaidNo, why),
                    _ if moves => Server::Ack { id, said: j4n_wire::Said::Enter { chat: here } },
                    _ => Server::Ack { id, said: j4n_wire::Said::Command { name: "set".into() } },
                });
                out.extend(self.take(downs, now));
            }
        }
        (out, false)
    }

    /// Whether `reply` to `ask` widens what is allowed: a grant kept past this once, or an option the card says widens.
    fn widens(&self, ask: &str, reply: &Reply) -> bool {
        let word = match reply {
            Reply::Grant { scope } if scope != "once" => return true,
            Reply::Grant { scope } | Reply::Pick { id: scope } => scope.as_str(),
            Reply::Yes => "yes",
            Reply::No => "no",
            Reply::Text { .. } => return false,
        };
        self.serve.ask_views().iter().filter(|v| v.ask == ask).flat_map(|v| &v.options).any(|c| c.id == word && c.widens)
    }

    fn hello(&self) -> Server {
        let c = self.front.cfg();
        let words = |l: &[&str]| l.iter().map(|w| w.to_string()).collect();
        Server::Hello(Hello {
            api: j4n_wire::API,
            name: c.name.clone(),
            version: if c.build.is_empty() { c.version.clone() } else { c.build.clone() },
            project: c.project.clone(),
            thread: self.serve.home().to_string(),
            head: self.seq(),
            topics: words(&["chat", "chats", "asks", "tasks", "usage", "settings", "busy", "log", "bind"]),
            actions: words(&["say", "answer", "control", "set", "run", "enter", "leave", "window", "watch", "unwatch", "layout", "bye"]),
        })
    }

    /// A topic watched from now on (another watch of it takes its place): its snapshot, or for the `log` the events after `from`.
    fn watch(&mut self, id: Json, topic: Topic, from: Option<u64>, (view, kinds, bind): (String, String, String), now: Instant) -> Vec<Server> {
        let bind = match topic {
            Topic::Chat => super::page::chat(self.serve.home()),
            Topic::Chats => j4n_proto::CHATS.into(),
            Topic::Asks => super::page::ASKS.into(),
            Topic::Tasks => super::page::TASKS.into(),
            Topic::Usage => super::page::USAGE.into(),
            Topic::Settings => format!("view:{}", if view.is_empty() { "settings" } else { &view }),
            Topic::Bind if !bind.is_empty() => bind,
            Topic::Log => {
                let at = from.unwrap_or_else(|| self.seq());
                self.tail = Some(Tail { kinds: if kinds.is_empty() { "*".into() } else { kinds }, at, reading: false, pending: Vec::new(), sent_at: None });
                return self.tail_since(at);
            }
            _ => return vec![error(id, Code::UnknownTopic, "this J4n serves the topics its hello lists")],
        };
        self.unwatch(topic);
        self.held.push(Held { topic, bind: bind.clone(), reset: true, keys: Vec::new(), rows: BTreeMap::new(), from: 0, total: 0, value: None, pending: None, sent_at: None });
        let (downs, _) = self.serve.up(Up::Watch { bind: bind.clone() });
        let answered = downs.iter().any(|d| match d {
            Down::Rows { bind: b, .. } | Down::Value { bind: b, .. } => *b == bind,
            Down::Asks { .. } => bind == super::page::ASKS,
            _ => false,
        });
        if !answered && bind != super::page::ASKS {
            self.unwatch(topic);
            return vec![error(id, Code::NotBound, format!("nothing is bound as `{bind}`"))];
        }
        let mut out = self.take(downs, now);
        if !answered {
            // the list was the one this client's screen half last held: it is sent all the same, as a watch is answered
            out.push(self.asks(Vec::new()));
        }
        out
    }

    /// What the core waits on in `thread` (the chat in hand when none is named), from now on: sent whole each time it changes.
    fn watch_busy(&mut self, _id: Json, thread: String) -> Vec<Server> {
        self.unwatch(Topic::Busy);
        let thread = if thread.is_empty() { self.serve.thread().to_string() } else { thread };
        self.held.push(Held { topic: Topic::Busy, bind: format!("{BUSY}{thread}"), reset: true, keys: Vec::new(), rows: BTreeMap::new(), from: 0, total: 0, value: None, pending: None, sent_at: None });
        self.busy()
    }

    /// What the core waits on, again, when it is watched and is not what the client holds.
    pub fn busy(&mut self) -> Vec<Server> {
        let seq = self.seq();
        let Some(h) = self.held.iter().find(|h| h.topic == Topic::Busy) else { return Vec::new() };
        let value = self.serve.busy_value(h.bind.strip_prefix(BUSY).unwrap_or_default());
        let Some(h) = self.held.iter_mut().find(|h| h.topic == Topic::Busy && h.value.as_ref() != Some(&value)) else { return Vec::new() };
        h.value = Some(value.clone());
        vec![Server::Value { topic: Topic::Busy, seq, value }]
    }

    fn unwatch(&mut self, topic: Topic) {
        if topic == Topic::Log {
            self.tail = None;
            return;
        }
        let Some(at) = self.held.iter().position(|h| h.topic == topic) else { return };
        let gone = self.held.remove(at);
        if topic != Topic::Busy && !self.held.iter().any(|h| h.bind == gone.bind) {
            self.serve.up(Up::Unwatch { bind: gone.bind });
        }
    }

    fn window(&mut self, id: Json, topic: Topic, (from, count, sort, find, older): (u64, u64, String, String, bool), now: Instant) -> Vec<Server> {
        let Some(h) = self.held.iter_mut().find(|h| h.topic == topic) else { return vec![error(id, Code::UnknownTopic, "a window is of a topic that is watched")] };
        // the chat has turns, not a window: only the turns before it are asked for
        if topic == Topic::Chat && !older {
            return Vec::new();
        }
        h.reset = true;
        let bind = h.bind.clone();
        let downs = self.serve.up(Up::Window { bind, from, count, sort, find }).0;
        self.take(downs, now)
    }

    /// The written events after `at`, read from the Log in lines of [`BATCH`], no more of them than one read makes: the rest is read by
    /// [`more`](Feed::more) while [`reading`](Feed::reading) says so. `same` when the read is at the head with none to send, so a
    /// client that was told there was `more` hears that there is not.
    fn tail_since(&mut self, at: u64) -> Vec<Server> {
        let (head, log, most) = (self.seq(), self.front.log(), self.read * BATCH);
        let Some(tail) = self.tail.as_mut() else { return Vec::new() };
        if at >= head {
            (tail.at, tail.reading) = (head, false);
            return vec![Server::Same { topic: Topic::Log, seq: head }];
        }
        let (mut last, mut read, mut events) = (at, 0, Vec::new());
        for e in log.read(at + 1).take_while(|e| e.seq <= head).take(most) {
            (last, read) = (e.seq, read + 1);
            if crate::eval::glob_match(&tail.kinds, &e.kind) {
                events.push(event(&e));
            }
        }
        // an event is written before the head counts it: a read that stopped short of `most` is at the head
        (tail.at, tail.reading) = (last, read == most && last < head);
        if events.is_empty() && !tail.reading {
            return vec![Server::Same { topic: Topic::Log, seq: head }];
        }
        lines_of(events, head, tail.reading)
    }

    /// The `log` is not read up to the head yet.
    pub fn reading(&self) -> bool {
        self.tail.as_ref().is_some_and(|t| t.reading)
    }

    /// The next read of the `log`, while it is behind the head.
    pub fn more(&mut self) -> Vec<Server> {
        match self.tail.as_ref().filter(|t| t.reading).map(|t| t.at) {
            Some(at) => self.tail_since(at),
            None => Vec::new(),
        }
    }

    /// What an event changes for the client.
    pub fn ev(&mut self, ev: &Ev, now: Instant) -> Vec<Server> {
        if let Some(t) = self.tail.as_mut().filter(|t| !t.reading && ev.seq > t.at) {
            t.at = ev.seq;
            if crate::eval::glob_match(&t.kinds, &ev.kind) {
                t.pending.push(event(ev));
            }
        }
        let downs = self.serve.ev(ev);
        let asks = downs.iter().any(|d| matches!(d, Down::Asks { .. }));
        let mut out = self.take(downs, now);
        // the work and questions move with the tasks, the core's own cards with kinds of their own; a line being taken: [`Front::on_taking`]
        let k = ev.kind.as_str();
        if asks || ["task.", "thread.", "ask.", "gate.", "chat.", "need.", "setup.", "orchestrate."].iter().any(|p| k.starts_with(p)) {
            out.extend(self.busy());
        }
        out
    }

    /// The clock: the changes whose time has come, and what the core waits on (a pick row opens and goes with no event), when it differs.
    pub fn tick(&mut self, now: Instant) -> Vec<Server> {
        let downs = self.serve.tick();
        let mut out = self.take(downs, now);
        out.extend(self.busy());
        out
    }

    /// Everything that is watched, again, whole; the `log` from the last event sent.
    pub fn resync(&mut self, now: Instant) -> Vec<Server> {
        self.rewind(u64::MAX);
        for h in &mut self.held {
            (h.reset, h.value, h.pending) = (true, None, None);
        }
        let mut out = match self.tail.as_ref().map(|t| t.at) {
            Some(at) => self.tail_since(at),
            None => Vec::new(),
        };
        let downs = self.serve.resync();
        let asks = downs.iter().any(|d| matches!(d, Down::Asks { .. }));
        out.extend(self.take(downs, now));
        out.extend(self.busy());
        // the list the client holds may be the one it missed the emptying of
        if !asks && self.held.iter().any(|h| h.bind == super::page::ASKS) {
            out.push(self.asks(Vec::new()));
        }
        out
    }

    /// The `log` is read again after `at` (the client never had the events from it on), and from before the events not sent yet.
    pub fn rewind(&mut self, at: u64) {
        if let Some(t) = self.tail.as_mut() {
            let first = t.pending.first().map_or(u64::MAX, |e| e.seq - 1);
            t.at = t.at.min(at).min(first);
            t.pending.clear();
        }
    }

    /// When the next change waits to be sent, if one does.
    pub fn due(&self) -> Option<Instant> {
        let rows = self.held.iter().filter(|h| h.pending.is_some()).map(|h| h.sent_at);
        let log = self.tail.iter().filter(|t| !t.pending.is_empty()).map(|t| t.sent_at);
        rows.chain(log).map(|at| at.map_or_else(Instant::now, |t| t + EVERY)).min()
    }

    /// The screen half's messages as lines: a value or the questions at once, rows held for [`flush`](Feed::flush).
    fn take(&mut self, downs: Vec<Down>, now: Instant) -> Vec<Server> {
        let seq = self.seq();
        let mut out = Vec::new();
        for d in downs {
            match d {
                Down::Rows { bind, rows, total, from, .. } => {
                    for h in self.held.iter_mut().filter(|h| h.bind == bind) {
                        h.pending = Some((rows.clone(), from, total));
                    }
                }
                Down::Value { bind, value, .. } => {
                    for h in self.held.iter_mut().filter(|h| h.bind == bind && h.value.as_ref() != Some(&value)) {
                        h.value = Some(value.clone());
                        out.push(Server::Value { topic: h.topic, seq, value: value.clone() });
                    }
                }
                Down::Asks { open } if self.held.iter().any(|h| h.bind == super::page::ASKS) => out.push(self.asks(open)),
                Down::Toast { text, tone } => out.push(Server::Note { text, tone }),
                _ => {}
            }
        }
        out.extend(self.flush(now));
        out
    }

    /// The open questions with when each was asked (0 for a card of the core's own, which no task asked).
    fn asks(&self, open: Vec<j4n_proto::AskView>) -> Server {
        let book = self.front.tasks().book();
        let opened: BTreeMap<String, u64> = book.open_asks().into_iter().map(|o| (o.ask, o.opened_ms)).collect();
        let open = open
            .into_iter()
            .map(|view| {
                let thread = book.get(&view.asker).and_then(|r| r.spec.thread).unwrap_or_default();
                let asked_ms = opened.get(&view.ask).copied().unwrap_or_default();
                Asked { task: view.asker.clone(), thread, view, asked_ms }
            })
            .collect();
        Server::Asks { seq: self.seq(), open }
    }

    /// The changes held whose time has come ([`EVERY`] after the last of their topic), and a snapshot that is due at once.
    pub fn flush(&mut self, now: Instant) -> Vec<Server> {
        let seq = self.seq();
        let mut out = Vec::new();
        for h in &mut self.held {
            let ready = h.reset || h.sent_at.is_none_or(|t| now >= t + EVERY);
            let Some((rows, from, total)) = h.pending.take_if(|_| ready) else { continue };
            if let Some(line) = h.change(rows, from, total, seq) {
                h.sent_at = Some(now);
                out.push(line);
            }
        }
        if let Some(t) = self.tail.as_mut().filter(|t| !t.pending.is_empty() && t.sent_at.is_none_or(|s| now >= s + EVERY)) {
            t.sent_at = Some(now);
            out.extend(lines_of(std::mem::take(&mut t.pending), seq, false));
        }
        out
    }
}

/// Events in lines of [`BATCH`], each but the last saying there is `more`, and the last too when the Log is read further (`behind`).
fn lines_of(events: Vec<Event>, seq: u64, behind: bool) -> Vec<Server> {
    let n = events.len().div_ceil(BATCH);
    let mut it = events.into_iter();
    (0..n).map(|i| Server::Events { seq, events: it.by_ref().take(BATCH).collect(), more: behind || i + 1 < n }).collect()
}

impl Held {
    /// The line that brings the client from what it holds to `rows`: the whole of them after a reset, when the window moved or a key is
    /// there twice; else the rows put, the keys dropped, and the order only when it is not what those leave.
    fn change(&mut self, rows: Vec<Row>, from: u64, total: u64, seq: u64) -> Option<Server> {
        let keys: Vec<String> = rows.iter().map(|r| r.key.clone()).collect();
        let unique = keys.iter().collect::<BTreeSet<_>>().len() == keys.len();
        let mut line = rows_line(self.topic, seq);
        if self.reset || from != self.from || !unique {
            self.reset = false;
            let Server::Rows { reset, rows: all, total: t, from: f, .. } = &mut line else { unreachable!() };
            (*reset, *all, *t, *f) = (true, rows.clone(), total, from);
        } else {
            let now: BTreeSet<&String> = keys.iter().collect();
            let drop: Vec<String> = self.keys.iter().filter(|k| !now.contains(k)).cloned().collect();
            let put: Vec<Row> = rows.iter().filter(|r| self.rows.get(&r.key) != Some(*r)).cloned().collect();
            let mut left: Vec<String> = self.keys.iter().filter(|k| now.contains(k)).cloned().collect();
            left.extend(put.iter().filter(|r| !self.rows.contains_key(&r.key)).map(|r| r.key.clone()));
            let order = (left != keys).then(|| keys.clone());
            if put.is_empty() && drop.is_empty() && order.is_none() && total == self.total {
                return None;
            }
            let Server::Rows { put: p, drop: d, order: o, total: t, from: f, .. } = &mut line else { unreachable!() };
            (*p, *d, *o, *t, *f) = (put, drop, order, total, from);
        }
        (self.keys, self.from, self.total) = (keys, from, total);
        self.rows = rows.into_iter().map(|r| (r.key.clone(), r)).collect();
        Some(line)
    }
}

/// The lines waiting for a client. Past its room the lines that are not an answer to the client (an ack or an error) are given up, and
/// none but those is kept until half the room is free again: then [`recovered`](Outbox::recovered) says the topics are to be sent again.
#[derive(Default)]
pub struct Outbox {
    state: Mutex<Queue>,
    ready: Condvar,
    room: usize,
}

#[derive(Default)]
struct Queue {
    lines: VecDeque<Server>,
    lost: bool,
    closed: bool,
    /// How many times the room was passed.
    passed: u64,
    /// The seq before the first event given up, so the `log` is read again from there.
    gap: Option<u64>,
}

impl Queue {
    fn given_up(&mut self, line: &Server) {
        if let Server::Events { events, .. } = line
            && let Some(e) = events.first()
        {
            self.gap = Some(self.gap.map_or(e.seq - 1, |g| g.min(e.seq - 1)));
        }
    }
}

fn answers(s: &Server) -> bool {
    matches!(s, Server::Ack { .. } | Server::Error { .. })
}

impl Outbox {
    pub fn new(room: usize) -> Outbox {
        Outbox { room: room.max(1), ..Outbox::default() }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Queue> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn push(&self, lines: Vec<Server>) {
        let mut b = self.state();
        for line in lines {
            if !b.lost && b.lines.len() >= self.room && !answers(&line) {
                (b.lost, b.passed) = (true, b.passed + 1);
                let dropped: Vec<Server> = b.lines.drain(..).collect();
                for l in dropped {
                    if answers(&l) { b.lines.push_back(l) } else { b.given_up(&l) }
                }
            }
            if b.lost && !answers(&line) {
                b.given_up(&line);
                continue;
            }
            b.lines.push_back(line);
        }
        self.ready.notify_all();
    }

    /// How many times the lines were given up for want of room.
    pub fn passed(&self) -> u64 {
        self.state().passed
    }

    pub fn len(&self) -> usize {
        self.state().lines.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// `lines` more fit in half the room, and nothing is being given up.
    pub fn fits(&self, lines: usize) -> bool {
        let b = self.state();
        !b.lost && b.lines.len() + lines <= self.room.div_ceil(2)
    }

    /// Lines were given up, and half the room is free now: once it says so, the caller sends every topic again, and the `log` from the
    /// seq it gives (none: no event was given up).
    pub fn recovered(&self) -> Option<Option<u64>> {
        let mut b = self.state();
        let back = b.lost && b.lines.len() <= self.room / 2;
        b.lost &= !back;
        back.then(|| b.gap.take())
    }

    /// The next line, waiting `wait` at most; `None` when there is none, or when the feed is closed and nothing is left.
    pub fn take(&self, wait: Duration) -> Option<Server> {
        let b = self.state();
        let (mut b, _) = self.ready.wait_timeout_while(b, wait, |b| b.lines.is_empty() && !b.closed).unwrap_or_else(std::sync::PoisonError::into_inner);
        b.lines.pop_front()
    }

    pub fn close(&self) {
        self.state().closed = true;
        self.ready.notify_all();
    }

    /// The feed has ended and every line was taken.
    pub fn done(&self) -> bool {
        let b = self.state();
        b.closed && b.lines.is_empty()
    }
}

enum Msg {
    Client(Client),
    Said(Json, Said),
    Ev(Arc<Ev>),
    Lost,
    Tick,
    /// A line began or ended being taken, in any front.
    Taking,
    Closed,
}

impl Front {
    /// A client of the data protocol on threads of its own: it sends [`Client`] lines and takes [`Server`] lines from the outbox. It ends
    /// on `bye`, when its sender is dropped, or when the core's duties stop (J4n is leaving); the outbox is closed then.
    pub fn feed(&self) -> (Sender<Client>, Arc<Outbox>) {
        self.feed_with(OUTBOX)
    }

    /// [`feed`](Front::feed) with an outbox of `room` lines.
    pub fn feed_with(&self, room: usize) -> (Sender<Client>, Arc<Outbox>) {
        let (up_tx, up_rx) = mpsc::channel::<Client>();
        let (tx, rx) = mpsc::channel::<Msg>();
        let outbox = Arc::new(Outbox::new(room));
        let (events, lagged) = self.queue(super::serve::BACKLOG);
        let up = tx.clone();
        std::thread::spawn(move || {
            for c in up_rx {
                if up.send(Msg::Client(c)).is_err() {
                    return;
                }
            }
            let _ = up.send(Msg::Closed);
        });
        let nudge = tx.clone();
        self.on_taking(Box::new(move || nudge.send(Msg::Taking).is_ok()));
        let (evs, said_tx) = (tx.clone(), tx);
        std::thread::spawn(move || {
            let mut lost = 0;
            loop {
                let now = lagged.load(std::sync::atomic::Ordering::SeqCst);
                if now != lost {
                    lost = now;
                    if evs.send(Msg::Lost).is_err() {
                        return;
                    }
                }
                let sent = match events.recv_timeout(Duration::from_millis(100)) {
                    Ok(ev) => evs.send(Msg::Ev(ev)),
                    Err(RecvTimeoutError::Timeout) => evs.send(Msg::Tick),
                    Err(RecvTimeoutError::Disconnected) => return drop(evs.send(Msg::Closed)),
                };
                if sent.is_err() {
                    return;
                }
            }
        });
        let mut feed = Feed::of(Serve::client(self.clone()));
        // a read of the `log` is a quarter of the room at most, so the lines of one never pass it
        feed.read = (room / 4).clamp(1, READ);
        let out = outbox.clone();
        std::thread::spawn(move || {
            let (mut held, mut taking) = (VecDeque::<Client>::new(), false);
            loop {
                let mut wait = feed.due().map_or(Duration::from_secs(1), |d| d.saturating_duration_since(Instant::now()));
                // the `log` read a little at a time: the next read as soon as there is room for it, else when the client took some
                if feed.reading() {
                    wait = if out.fits(feed.read) { Duration::ZERO } else { wait.min(EVERY) };
                }
                let msg = match rx.recv_timeout(wait) {
                    Ok(m) => Some(m),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => break,
                };
                let now = Instant::now();
                let (mut lines, mut close) = (Vec::new(), false);
                match msg {
                    None => lines = feed.flush(now),
                    // a pick row's answer is what the line being taken waits for: it does not queue behind it
                    Some(Msg::Client(c @ Client::Answer { .. })) if matches!(&c, Client::Answer { ask, .. } if Front::is_hand_row(ask)) => (lines, close) = feed.client(c, now),
                    Some(Msg::Client(Client::Bye) | Msg::Closed) => close = true,
                    Some(Msg::Client(c)) if held.len() >= WAITING => lines.push(error(id_of(&c), Code::Busy, "too many lines wait on this connection")),
                    Some(Msg::Client(c)) => held.push_back(c),
                    Some(Msg::Said(id, said)) => {
                        taking = false;
                        lines = feed.said(id, said, now);
                    }
                    Some(Msg::Ev(ev)) => lines = feed.ev(&ev, now),
                    Some(Msg::Lost) => lines = feed.resync(now),
                    Some(Msg::Tick) => lines = feed.tick(now),
                    Some(Msg::Taking) => lines = feed.busy(),
                }
                while !taking && !close && let Some(c) = held.pop_front() {
                    match feed.say_job(&c) {
                        Some((id, job)) => {
                            taking = true;
                            let tx = said_tx.clone();
                            std::thread::spawn(move || {
                                let said = std::panic::catch_unwind(std::panic::AssertUnwindSafe(job)).unwrap_or_else(|_| Said::Refused("the core failed on that line".into()));
                                let _ = tx.send(Msg::Said(id, said));
                            });
                        }
                        None => {
                            let (more, ends) = feed.client(c, now);
                            lines.extend(more);
                            close |= ends;
                        }
                    }
                }
                out.push(lines);
                if let Some(gap) = out.recovered() {
                    feed.rewind(gap.unwrap_or(u64::MAX));
                    out.push(feed.resync(now));
                }
                for _ in 0..READ {
                    if !feed.reading() || !out.fits(feed.read) {
                        break;
                    }
                    out.push(feed.more());
                }
                if close {
                    break;
                }
            }
            out.close();
        });
        (up_tx, outbox)
    }
}
