//! The live source: a running J4n's data socket (STAGE4B), found in `$J4N_HOME/run/p-*.json` (else `~/.j4n/run`).
//!
//! Connections, each on a thread of its own, so the window never waits on a socket:
//! - the reader watches every topic but `chat` and hands each message to the window; a reconnect asks the Log from the last
//!   event it holds, so nothing comes twice;
//! - a chat feed per chat on screen (the tab in front, and the split's second) watches that chat: a connection shows the chat
//!   it is in, so a feed of another chat than the one J4n opened on `enter`s it first; a feed whose chat leaves the screen is
//!   stopped and its connection closed;
//! - the terminal feed watches the `term` topic for the session the operator picked, and on a new pick watches again on the same
//!   connection (a watch ends the one before it), so one connection alone shows the terminal;
//! - the sender takes the screens' actions from [`super::Outbox`] and writes each; a line for another chat than the one the
//!   sender's connection is in `enter`s that chat first, as J4n takes a line only for the chat in hand. J4n's acks are read
//!   on a thread of their own, so a slow ack never reads as a failure.
//!
//! Every connection goes to the same J4n: the one named with `--project`, else the one that serves the folder the app was
//! started in, kept from then on. With neither, the window attaches to none on its own: it says which projects are served and
//! the operator picks one ([`choose`]).

use super::conn::{Conn, Stop, Writer};
use crate::model::Store;
use crate::model::shell::ConnState;
use futures::StreamExt;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{App, Entity};
use j4n_wire::{Client, Link, Place, Server, Topic};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLIENT: &str = concat!("j4n-app ", env!("CARGO_PKG_VERSION"));
const RETRY: Duration = Duration::from_secs(2);

/// What the threads tell the window.
enum Incoming {
    Msg(Server),
    /// A message of the chat feed of this thread.
    Chat(String, Server),
    Conn(ConnState, String),
}

/// The run folder J4n's sockets are in.
pub fn run_dir() -> PathBuf {
    let home = std::env::var_os("J4N_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".j4n")))
        .unwrap_or_else(|| PathBuf::from(".j4n"));
    home.join("run")
}

/// The served projects, by name (4b-8: the app lists `run/p-*.json`).
pub fn servers() -> Vec<(Place, PathBuf, PathBuf)> {
    Place::list(&run_dir())
}

/// The J4n every connection goes to: `--project`, else the one serving the app's folder, else the operator's pick, kept once found.
/// Each thread connects and reconnects on its own; without this, two J4ns serving would let a `say` reach another J4n than the one
/// the window shows.
static ATTACHED: Mutex<Option<String>> = Mutex::new(None);

/// The project the window is attached to: its folder once found (`--project` gives its name until then); none on a fixture.
pub fn attached() -> Option<String> {
    ATTACHED.lock().ok().and_then(|a| a.clone())
}

/// The operator picked the served project `folder`: every connection goes there from the next try on.
pub fn choose(folder: &str) {
    if let Ok(mut attached) = ATTACHED.lock() {
        *attached = Some(folder.to_string());
    }
}

/// The folder the app was started in, as the served places name theirs (canonical).
fn here() -> Option<PathBuf> {
    std::env::current_dir().ok().and_then(|d| d.canonicalize().ok())
}

/// Which of the served `all` the window goes to: the one `want` names (its folder, or its last part); with none named, the one whose
/// folder is `here` or holds it (the nearest). Never another: a window opened in one folder that showed another project's chats would
/// send the operator's lines there. The index, or why none, naming what is served.
pub fn pick(all: &[Place], want: Option<&str>, here: Option<&Path>) -> Result<usize, String> {
    if let Some(name) = want {
        return all.iter().position(|p| p.project == name || p.project.ends_with(&format!("/{name}"))).ok_or_else(|| {
            format!("the J4n this window shows serves no data socket in {} now (start `j4n serve` with wire.on)", run_dir().display())
        });
    }
    if all.is_empty() {
        return Err(format!("no J4n serves a data socket in {} (start `j4n serve` with wire.on)", run_dir().display()));
    }
    let holds = |p: &Place| here.is_some_and(|h| h.starts_with(Path::new(&p.project)));
    let nearest = all.iter().enumerate().filter(|(_, p)| holds(p)).max_by_key(|(_, p)| p.project.len()).map(|(i, _)| i);
    nearest.ok_or_else(|| {
        let folder = here.map_or_else(|| "this folder".to_string(), |h| h.display().to_string());
        let names: Vec<String> = all.iter().map(|p| short(&p.project).to_string()).collect();
        format!("no J4n serves {folder} · served: {} · pick one in the header", names.join(", "))
    })
}

/// A project's folder by its last part, as the header names it.
pub fn short(folder: &str) -> &str {
    folder.trim_end_matches('/').rsplit('/').next().unwrap_or(folder)
}

/// The projects the window could attach to while it is on none: their folders; empty once attached.
pub fn unpicked() -> Vec<String> {
    if attached().is_some() {
        return Vec::new();
    }
    servers().into_iter().map(|(p, _, _)| p.project).collect()
}

/// The socket and its key of the attached J4n (attaching to the one of the app's folder when none is yet).
fn find() -> Result<(PathBuf, String), String> {
    let want = ATTACHED.lock().map(|a| a.clone()).unwrap_or_default();
    let all = servers();
    let places: Vec<Place> = all.iter().map(|(p, _, _)| p.clone()).collect();
    let at = pick(&places, want.as_deref(), here().as_deref())?;
    let (place, sock, key) = all.into_iter().nth(at).ok_or("the served projects changed while they were read")?;
    let key = std::fs::read_to_string(&key).map_err(|e| format!("{}: {e}", key.display()))?;
    if want.is_none()
        && let Ok(mut attached) = ATTACHED.lock()
    {
        attached.get_or_insert(place.project);
    }
    Ok((sock, key.trim().to_string()))
}

/// The words of a served J4n whose build is not the app's: its version line (`0.1.1 (0123abcd 2026-12-06)`, from the hello) against
/// the app's commit and date. None when either does not say its build, or both are one.
pub fn build_note(server: &str, app: Option<(&str, &str)>) -> Option<String> {
    let (commit, date) = app?;
    let stamp = server.split_once('(')?.1.trim_end_matches(')');
    let (theirs, their_date) = stamp.split_once(' ')?;
    if theirs == commit {
        return None;
    }
    Some(if their_date <= date {
        format!("this project's J4n runs an older build ({their_date}) — restart it to update")
    } else {
        format!("this project's J4n runs a newer build ({their_date}) than this app ({date})")
    })
}

/// The app's own build, when it was built in git.
pub fn app_build() -> Option<(&'static str, &'static str)> {
    Some((option_env!("J4N_COMMIT")?, option_env!("J4N_DATE")?))
}

fn connect() -> Result<(Link, j4n_wire::Hello), String> {
    let (sock, key) = find()?;
    Link::connect(&sock, &key, CLIENT).map_err(|e| e.to_string())
}

fn connect_conn() -> Result<(Conn, j4n_wire::Hello), String> {
    let (sock, key) = find()?;
    Conn::connect(&sock, &key, CLIENT).map_err(|e| e.to_string())
}

/// A connection of its own to the attached J4n, for a screen that watches a `bind` (a connection holds one).
pub fn link() -> Result<(Link, j4n_wire::Hello), String> {
    connect()
}

/// Starts the reader, the sender and the chat feeds, and the window's side of them.
pub fn start(store: Entity<Store>, project: Option<String>, cx: &mut App) {
    if let Ok(mut attached) = ATTACHED.lock() {
        *attached = project;
    }
    let (to_window, mut incoming) = unbounded::<Incoming>();
    let (outbox, actions) = channel::<Client>();
    let writers = super::Feeds::default();
    cx.set_global(super::Outbox::live(outbox, writers.clone()));
    {
        let tx = to_window.clone();
        std::thread::Builder::new().name("j4n-app read".into()).spawn(move || read(tx)).ok();
    }
    {
        let tx = to_window.clone();
        std::thread::Builder::new().name("j4n-app send".into()).spawn(move || send(actions, tx)).ok();
    }
    // The terminal feed: the pick is read by its thread at each (re)connect, and a new pick is watched at once on its connection.
    let term = TermFeed::default();
    {
        let (tx, term) = (to_window.clone(), term.clone());
        std::thread::Builder::new().name("j4n-app term".into()).spawn(move || term_feed(&term, &tx)).ok();
    }
    // The chat feeds follow the chats on screen.
    let mut feeds = Feeds { writers, ..Feeds::default() };
    cx.observe(&store, move |store, cx| {
        let s = store.read(cx);
        term.follow(s.term.pick.as_deref().unwrap_or_default());
        term.layout(s.layout_said());
        feeds.follow(s, &to_window);
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Some(event) = incoming.next().await {
            let ok = store.update(cx, |s, cx| {
                match event {
                    Incoming::Msg(msg) => s.apply(msg),
                    Incoming::Chat(thread, msg) => s.apply_chat(&thread, msg),
                    Incoming::Conn(state, why) => {
                        s.shell.conn.state = state;
                        s.shell.conn.why = why;
                        // on no project yet: what the operator may pick from
                        s.shell.conn.served = if state == ConnState::NoServer { unpicked() } else { Vec::new() };
                    }
                }
                cx.notify();
            });
            if ok.is_err() {
                break;
            }
        }
    })
    .detach();
}

fn watch(topic: Topic, thread: &str, from: Option<u64>) -> Client {
    Client::Watch {
        id: super::next_id(),
        topic,
        from,
        thread: thread.to_string(),
        view: String::new(),
        kinds: String::new(),
        bind: String::new(),
        session: String::new(),
    }
}

/// The watch of `chat:here`, a `bind`.
fn here_watch() -> Client {
    let mut w = watch(Topic::Bind, "", None);
    if let Client::Watch { bind, .. } = &mut w {
        j4n_proto::CHAT_HERE.clone_into(bind);
    }
    w
}

/// The reader: connect, watch every topic the app shows but the chats' own, pass each message on; on an end or an error, say
/// so and connect again. The Log is asked from the last event held (a reconnect gets only what it missed, STAGE4B §2.5), the
/// first time from 500 back.
fn read(tx: UnboundedSender<Incoming>) {
    let mut last_log: Option<u64> = None;
    loop {
        let _ = tx.unbounded_send(Incoming::Conn(ConnState::Connecting, String::new()));
        let (mut link, hello) = match connect() {
            Ok(done) => done,
            Err(why) => {
                if tx.unbounded_send(Incoming::Conn(ConnState::NoServer, why)).is_err() {
                    return;
                }
                std::thread::sleep(RETRY);
                continue;
            }
        };
        let thread = hello.thread.clone();
        let head = hello.head;
        let offered = hello.topics.clone();
        if tx.unbounded_send(Incoming::Msg(Server::Hello(hello))).is_err() {
            return;
        }
        // the terminal has a connection of its own (the terminal feed)
        let topics = [Topic::Chats, Topic::Asks, Topic::Tasks, Topic::Usage, Topic::Settings, Topic::Busy, Topic::Log];
        let mut sent = Ok(());
        for topic in topics {
            let name = serde_json::to_value(topic).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
            if !offered.contains(&name) {
                continue;
            }
            let from = (topic == Topic::Log).then(|| log_from(last_log, head));
            sent = sent.and(link.send(&watch(topic, &thread, from)));
        }
        let why = match sent.and_then(|()| pump(&mut link, &tx, &mut last_log)) {
            Ok(Pumped::Ended) => "J4n ended".to_string(),
            Ok(Pumped::WindowGone) => return,
            Err(e) => format!("the connection was lost: {e}"),
        };
        if tx.unbounded_send(Incoming::Conn(ConnState::Ended, why)).is_err() {
            return;
        }
        std::thread::sleep(RETRY);
    }
}

/// Where the Log is watched from: the last event held, unless that is past J4n's head (another Log), else 500 back.
fn log_from(last: Option<u64>, head: u64) -> u64 {
    match last {
        Some(seq) if seq <= head => seq,
        _ => head.saturating_sub(500),
    }
}

enum Pumped {
    /// J4n closed the connection.
    Ended,
    /// The window is gone: nobody reads any more.
    WindowGone,
}

/// Every message until J4n closes, the window goes, or a line is bad (an error). Notes the Log's last seq passed on.
fn pump(link: &mut Link, tx: &UnboundedSender<Incoming>, last_log: &mut Option<u64>) -> io::Result<Pumped> {
    while let Some(msg) = link.take()? {
        match &msg {
            Server::Events { events, .. } => {
                if let Some(e) = events.last() {
                    *last_log = Some(last_log.map_or(e.seq, |l| l.max(e.seq)));
                }
            }
            Server::Same { topic: Topic::Log, seq } => *last_log = Some(*seq),
            _ => {}
        }
        if tx.unbounded_send(Incoming::Msg(msg)).is_err() {
            return Ok(Pumped::WindowGone);
        }
    }
    Ok(Pumped::Ended)
}

/// The terminal feed's shared state: the session picked (`you/2`; empty: the operator's newest), and the writing half of its
/// connection while it is connected.
#[derive(Clone, Default)]
struct TermFeed {
    pick: Arc<Mutex<String>>,
    writer: Arc<Mutex<Option<Writer>>>,
    /// Where the panels are, as J4n was last told (`layout`): said on this connection, at each connect and when it changes, so J4n
    /// knows the app is there while the connection lasts.
    layout: Arc<Mutex<Option<Client>>>,
    /// The J4n on the connection takes `layout` (an older one has no such action).
    takes_layout: Arc<AtomicBool>,
}

impl TermFeed {
    /// A new pick is watched at once on the feed's connection; the same pick sends nothing.
    fn follow(&self, pick: &str) {
        let Ok(mut now) = self.pick.lock() else { return };
        if *now == pick {
            return;
        }
        pick.clone_into(&mut now);
        if let Ok(mut w) = self.writer.lock()
            && let Some(writer) = w.as_mut()
            && writer.send(&term_watch(pick)).is_err()
        {
            *w = None;
        }
    }
}

impl TermFeed {
    /// A layout unlike the last is said at once on the feed's connection.
    fn layout(&self, now: Client) {
        let Ok(mut last) = self.layout.lock() else { return };
        if last.as_ref() == Some(&now) {
            return;
        }
        if self.takes_layout.load(Ordering::SeqCst)
            && let Ok(mut w) = self.writer.lock()
            && let Some(writer) = w.as_mut()
            && writer.send(&now).is_err()
        {
            *w = None;
        }
        *last = Some(now);
    }
}

fn term_watch(session: &str) -> Client {
    let mut w = watch(Topic::Term, "", None);
    if let Client::Watch { session: s, .. } = &mut w {
        session.clone_into(s);
    }
    w
}

/// The terminal feed: connect, watch the picked session, pass its values on; reconnect after an end, until the window is gone.
fn term_feed(feed: &TermFeed, tx: &UnboundedSender<Incoming>) {
    loop {
        if let Ok((mut conn, hello)) = connect_conn()
            && hello.topics.iter().any(|t| t == "term")
        {
            let pick = feed.pick.lock().map(|p| p.clone()).unwrap_or_default();
            // an older J4n has no `layout`: it is not said there
            let takes = hello.actions.iter().any(|a| a == "layout");
            feed.takes_layout.store(takes, Ordering::SeqCst);
            let layout = feed.layout.lock().ok().and_then(|l| l.clone()).filter(|_| takes);
            if conn.send(&term_watch(&pick)).is_ok() && layout.is_none_or(|l| conn.send(&l).is_ok()) {
                if let (Ok(writer), Ok(mut slot)) = (conn.writer(), feed.writer.lock()) {
                    *slot = Some(writer);
                }
                while let Ok(Some(msg)) = conn.take() {
                    if matches!(msg, Server::Value { topic: Topic::Term, .. }) && tx.unbounded_send(Incoming::Msg(msg)).is_err() {
                        return;
                    }
                }
                if let Ok(mut slot) = feed.writer.lock() {
                    *slot = None;
                }
            }
        }
        if tx.is_closed() {
            return;
        }
        std::thread::sleep(RETRY);
    }
}

/// At most this many chats of a plan's parts are watched at once.
const PART_FEEDS: usize = 6;

/// The chat feeds: one per chat on screen, by pane.
#[derive(Default)]
struct Feeds {
    left: Option<Feed>,
    right: Option<Feed>,
    /// The chats of the parts of the plans on screen: their cards draw each part's last steps.
    parts: Vec<Feed>,
    /// Each feed's writing half, shared with the [`super::Outbox`].
    writers: super::Feeds,
}

/// A chat feed's thread: the chat it watches, and how to end it.
struct Feed {
    thread: String,
    ended: Arc<AtomicBool>,
    stop: Arc<Mutex<Option<Stop>>>,
    writers: super::Feeds,
}

impl Feed {
    fn start(thread: String, tx: UnboundedSender<Incoming>, writers: super::Feeds) -> Feed {
        let (ended, stop) = (Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(None)));
        let (t, e, s, w) = (thread.clone(), ended.clone(), stop.clone(), writers.clone());
        std::thread::Builder::new().name("j4n-app chat".into()).spawn(move || chat_feed(&t, &e, &s, &tx, &w)).ok();
        Feed { thread, ended, stop, writers }
    }

    fn end(self) {
        self.ended.store(true, Ordering::SeqCst);
        if let Ok(mut writers) = self.writers.lock() {
            writers.remove(&self.thread);
        }
        if let Some(stop) = self.stop.lock().ok().and_then(|mut s| s.take()) {
            stop.stop();
        }
    }
}

impl Feeds {
    /// The chats on screen now: the tab in front, and the split's other chat when the main area may be split.
    fn follow(&mut self, s: &Store, tx: &UnboundedSender<Incoming>) {
        let open: Vec<&str> = s.chats.open(&s.ui.closed).map(|c| c.id.as_str()).collect();
        let left = open.get(s.ui.tab).copied().unwrap_or(s.shell.thread.as_str());
        let right = (s.ui.split && s.ui.split_tab != s.ui.tab).then(|| open.get(s.ui.split_tab).copied()).flatten().filter(|r| *r != left);
        // a part's feed that is no longer wanted ends first: a pane's new feed of the same chat keeps its writing half
        let mut want: Vec<String> = Vec::new();
        for chat in [Some(left), right].into_iter().flatten() {
            for c in s.chats.part_chats(chat, PART_FEEDS) {
                if c.as_str() != left && Some(c.as_str()) != right && !want.contains(&c) {
                    want.push(c);
                }
            }
        }
        want.truncate(PART_FEEDS);
        let (kept, gone): (Vec<Feed>, Vec<Feed>) = std::mem::take(&mut self.parts).into_iter().partition(|f| want.contains(&f.thread));
        gone.into_iter().for_each(Feed::end);
        self.parts = kept;
        Self::keep(&mut self.left, Some(left).filter(|l| !l.is_empty()), tx, &self.writers);
        Self::keep(&mut self.right, right, tx, &self.writers);
        for chat in want {
            if !self.parts.iter().any(|f| f.thread == chat) {
                self.parts.push(Feed::start(chat, tx.clone(), self.writers.clone()));
            }
        }
    }

    fn keep(feed: &mut Option<Feed>, want: Option<&str>, tx: &UnboundedSender<Incoming>, writers: &super::Feeds) {
        if feed.as_ref().map(|f| f.thread.as_str()) == want {
            return;
        }
        if let Some(old) = feed.take() {
            old.end();
        }
        *feed = want.map(|thread| Feed::start(thread.to_string(), tx.clone(), writers.clone()));
    }
}

/// One chat feed: connect, watch the chat of `thread`, pass its rows on; reconnect after an end, until the feed is ended.
/// While it watches, its writing half is in `writers`, so the window can ask the chat's older turns on this connection.
fn chat_feed(thread: &str, ended: &AtomicBool, stop: &Mutex<Option<Stop>>, tx: &UnboundedSender<Incoming>, writers: &super::Feeds) {
    while !ended.load(Ordering::SeqCst) {
        if let Ok((mut conn, hello)) = connect_conn() {
            if let (Ok(handle), Ok(mut slot)) = (conn.stopper(), stop.lock()) {
                *slot = Some(handle);
            }
            // Ended while it connected: the window took no stop then, so the feed ends here.
            if ended.load(Ordering::SeqCst) {
                return;
            }
            // The chat J4n opened on is the connection's own; any other is entered (the top, `""`, is never a tab).
            let entered = thread == hello.thread || conn.send(&Client::Enter { id: super::next_id(), chat: thread.to_string() }).is_ok();
            if entered && conn.send(&watch(Topic::Chat, thread, None)).is_ok() {
                if let (Ok(writer), Ok(mut all)) = (conn.writer(), writers.lock()) {
                    all.insert(thread.to_string(), writer);
                }
                // `chat:here` is where this connection is, the feed's chat: what runs it, in four parts, for the chat header. A J4n
                // with the chats off sends null, and one that binds no `chat:here` an error this feed leaves unread.
                let _ = conn.send(&here_watch());
                while let Ok(Some(msg)) = conn.take() {
                    let ours = matches!(msg, Server::Rows { topic: Topic::Chat, .. } | Server::Value { topic: Topic::Bind, .. });
                    if ours && tx.unbounded_send(Incoming::Chat(thread.to_string(), msg)).is_err() {
                        return;
                    }
                }
            }
        }
        if ended.load(Ordering::SeqCst) || tx.is_closed() {
            return;
        }
        std::thread::sleep(RETRY);
    }
}

/// The sender: writes each action as it comes, on a connection whose answers (acks, errors, notes) a thread of its own reads
/// and hands to the window. No answer is waited for, so a line J4n takes a long time over is never reported as not sent.
fn send(actions: Receiver<Client>, tx: UnboundedSender<Incoming>) {
    let mut out: Option<Sender> = None;
    for action in actions {
        // The answers' reader saw the connection end: the next action connects again.
        if out.as_ref().is_some_and(|o| o.gone.load(Ordering::SeqCst)) {
            out = None;
        }
        if out.is_none() {
            match open_sender(&tx) {
                Ok(o) => out = Some(o),
                Err(why) => {
                    let _ = tx.unbounded_send(Incoming::Msg(Server::Note { text: format!("not sent: {why}"), tone: Default::default() }));
                    continue;
                }
            }
        }
        let Some(o) = out.as_mut() else { continue };
        let sent = match enter_for(&action, &o.home, &o.here) {
            Some(enter) => o.writer.send(&enter).map(|()| o.here = said_in(&action)),
            None => Ok(()),
        };
        let sent = sent.and_then(|()| o.writer.send(&action));
        o.here = here_after(&action, std::mem::take(&mut o.here));
        if let Err(e) = sent {
            o.stop.stop();
            out = None;
            let _ = tx.unbounded_send(Incoming::Msg(Server::Note { text: format!("not sent: {e}"), tone: Default::default() }));
        }
    }
}

/// The sender's connection: its writer, the flag its reader sets when it ends, its stop, and the chats it is in.
struct Sender {
    writer: Writer,
    gone: Arc<AtomicBool>,
    stop: Stop,
    /// The chat J4n opened the connection on.
    home: String,
    /// The chat the connection is in now: a line is taken only for it.
    here: String,
}

/// The chat a line names (`say {thread}`); none for any other action.
fn said_in(action: &Client) -> String {
    match action {
        Client::Say { thread, .. } | Client::Run { thread, .. } => thread.clone(),
        _ => String::new(),
    }
}

/// Not a chat: where the connection is after a command J4n may have moved it with (`:new`, `:top`).
const MOVED: &str = "\u{1}moved";

/// Where the connection is after `action`: unknown after a command (a line starting with `:`, or a command Ctrl+K runs), since
/// J4n may have moved it into another chat (`:new` enters the new chat), so the next line enters its own chat first; else where
/// it was. A line sent after a bare `:new` on the chat that stayed in front was dropped.
fn here_after(action: &Client, here: String) -> String {
    match action {
        Client::Say { text, .. } if text.trim_start().starts_with(':') => MOVED.into(),
        Client::Run { .. } => MOVED.into(),
        _ => here,
    }
}

/// The `enter` a line needs first: one for another chat than the connection is in (the chat J4n opened on is entered as the
/// top, `""`). None for a line with no chat named, for one in the chat the connection is in, and for any other action.
fn enter_for(action: &Client, home: &str, here: &str) -> Option<Client> {
    let chat = said_in(action);
    if chat.is_empty() || chat == here {
        return None;
    }
    Some(Client::Enter { id: super::next_id(), chat: if chat == home { String::new() } else { chat } })
}

fn open_sender(tx: &UnboundedSender<Incoming>) -> Result<Sender, String> {
    let (mut conn, hello) = connect_conn()?;
    let writer = conn.writer().map_err(|e| e.to_string())?;
    let stop = conn.stopper().map_err(|e| e.to_string())?;
    let gone = Arc::new(AtomicBool::new(false));
    let (flag, tx) = (gone.clone(), tx.clone());
    std::thread::Builder::new()
        .name("j4n-app answers".into())
        .spawn(move || {
            while let Ok(Some(msg)) = conn.take() {
                if tx.unbounded_send(Incoming::Msg(msg)).is_err() {
                    break;
                }
            }
            flag.store(true, Ordering::SeqCst);
        })
        .map_err(|e| e.to_string())?;
    Ok(Sender { writer, gone, stop, here: hello.thread.clone(), home: hello.thread })
}

#[cfg(test)]
mod tests {
    use super::{MOVED, build_note, enter_for, here_after, log_from, pick};
    use j4n_wire::{Client, Place};
    use std::path::Path;

    fn place(project: &str) -> Place {
        Place { project: project.into(), pid: 1, api: 1, started_ms: 0 }
    }

    /// With no `--project` the window goes to the J4n of its own folder (or the nearest one holding it), never to the first served.
    #[test]
    fn the_window_attaches_to_the_project_of_its_folder_and_never_to_another_on_its_own() {
        let all = [place("/home/user/other"), place("/home/user/proj"), place("/home/user/proj/sub")];
        assert_eq!(pick(&all, None, Some(Path::new("/home/user/proj"))), Ok(1));
        assert_eq!(pick(&all, None, Some(Path::new("/home/user/proj/src"))), Ok(1), "a folder inside a project is that project's");
        assert_eq!(pick(&all, None, Some(Path::new("/home/user/proj/sub/x"))), Ok(2), "the nearest one holding the folder");
        assert_eq!(pick(&all, None, Some(Path::new("/home/user/projects"))).ok(), None, "a name that only starts the same is another folder");
        let why = pick(&all, None, Some(Path::new("/home/user/elsewhere"))).unwrap_err();
        assert!(why.contains("/home/user/elsewhere") && why.contains("other, proj, sub") && why.contains("pick one"), "{why}");
        assert!(pick(&all, None, None).is_err(), "no folder known: none is taken");
        // `--project` names one by its folder or its last part, wherever the app was started
        assert_eq!(pick(&all, Some("other"), Some(Path::new("/home/user/proj"))), Ok(0));
        assert_eq!(pick(&all, Some("/home/user/proj/sub"), None), Ok(2));
        assert!(pick(&[], None, Some(Path::new("/home/user/proj"))).is_err());
    }

    #[test]
    fn a_served_build_that_is_not_the_apps_is_said_in_a_line() {
        let app = Some(("0123abcd", "2026-12-06"));
        assert_eq!(build_note("0.1.1 (0123abcd 2026-12-06)", app), None);
        assert_eq!(build_note("0.1.1 (99999999 2026-12-05)", app).as_deref(), Some("this project's J4n runs an older build (2026-12-05) — restart it to update"));
        assert!(build_note("0.1.1 (99999999 2026-12-07)", app).is_some_and(|n| n.contains("newer")));
        assert_eq!(build_note("0.1.1", app), None, "a J4n that does not say its build is not guessed at");
        assert_eq!(build_note("0.1.1 (99999999 2026-12-05)", None), None);
    }

    fn say(thread: &str) -> Client {
        Client::Say { id: serde_json::json!(1), text: "hi".into(), with: Vec::new(), thread: thread.into() }
    }

    /// J4n takes a line only for the chat in hand: a line for another chat enters it first, the chat J4n opened on is the top.
    #[test]
    fn a_line_for_another_chat_enters_it_first() {
        let chat = |c: Option<Client>| match c {
            Some(Client::Enter { chat, .. }) => Some(chat),
            _ => None,
        };
        assert_eq!(chat(enter_for(&say("c1"), "main", "main")), Some("c1".to_string()));
        assert_eq!(chat(enter_for(&say("main"), "main", "c1")), Some(String::new()));
        assert_eq!(chat(enter_for(&say("c1"), "main", "c1")), None);
        assert_eq!(chat(enter_for(&say(""), "main", "c1")), None);
        assert_eq!(chat(enter_for(&Client::Bye, "main", "c1")), None);
    }

    /// A command may move the connection (`:new` enters the new chat): the next line, in the chat still in front, enters that
    /// chat first.
    #[test]
    fn a_line_after_a_command_enters_its_chat_first() {
        let new = Client::Say { id: serde_json::json!(1), text: ":new".into(), with: Vec::new(), thread: "main".into() };
        let here = here_after(&new, "main".into());
        match enter_for(&say("main"), "main", &here) {
            Some(Client::Enter { chat, .. }) => assert_eq!(chat, ""),
            other => panic!("an enter first, got {other:?}"),
        }
        let run = Client::Run { id: serde_json::json!(2), command: "new".into(), args: Vec::new(), thread: String::new() };
        assert_eq!(here_after(&run, "main".into()), MOVED, "`:new` from Ctrl+K moves it too");
        assert_eq!(here_after(&say("main"), "main".into()), "main", "a plain line leaves it where it was");
    }

    /// A reconnect asks the Log from the last event held; the first connect, and a Log whose head is behind it, from 500 back.
    #[test]
    fn the_log_resumes_from_the_last_event_held() {
        assert_eq!(log_from(None, 4127), 3627);
        assert_eq!(log_from(Some(4100), 4127), 4100);
        assert_eq!(log_from(Some(5000), 4127), 3627);
        assert_eq!(log_from(None, 20), 0);
    }
}
