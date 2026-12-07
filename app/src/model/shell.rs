//! The shell's model: the connection, what J4n waits on, the places a line can run in, and the header's numbers.

use super::{Note, Place, Store};
use j4n_wire::{Hello, Said};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShellModel {
    pub conn: Conn,
    pub busy: Busy,
    /// New, §Data "Message box": a place list (`bind` or topic `places`). The places a line can be sent to.
    pub places: Vec<Place>,
    /// New, §Data "Message box": the place a chat's next line runs in when the chat names none of its own (each chat keeps
    /// its own pick, `Chat::next_place`).
    pub next_place: Place,
    /// The last notice, shown in the status line until the next.
    pub note: Option<Note>,
    /// The thread a line goes to when none is named (from J4n's hello).
    pub thread: String,
    /// The topics this J4n serves (from its hello): a panel whose topic is not among them says so.
    #[serde(skip)]
    pub topics: Vec<String>,
    /// A fixture's topics J4n would not serve, so a fixture shows the panels' unserved states.
    pub unserved: Vec<String>,
}

/// How the app is connected.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Conn {
    pub state: ConnState,
    /// `j4n 0.1.1`, from the hello.
    pub server: String,
    /// What went wrong, in words the operator can read.
    pub why: String,
    pub head: u64,
    /// The served projects' folders while the window is on none (no `--project`, and none serves the app's folder).
    pub served: Vec<String>,
    /// The served J4n is another build than the app: what to do about it, in a line.
    pub build: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnState {
    /// Data from a fixture file: nothing is sent anywhere.
    #[default]
    Fixture,
    Connecting,
    Live,
    /// No J4n serves a socket in the run folder.
    NoServer,
    /// The connection ended (J4n ended, or it was lost).
    Ended,
}

/// What the core waits on (`busy`, STAGE4B §2.9): a line being taken, the work in progress, the open asks.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Busy {
    pub taking: Option<Taking>,
    pub work: Vec<Work>,
    pub asks: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Taking {
    pub line: String,
    pub since_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Work {
    pub task: String,
    pub label: String,
    pub since_ms: u64,
}

pub fn hello(store: &mut Store, hello: &Hello) {
    store.shell.conn.state = ConnState::Live;
    store.shell.conn.server = format!("{} {}", hello.name, hello.version);
    store.shell.conn.served.clear();
    store.shell.conn.build = crate::source::live::build_note(&hello.version, crate::source::live::app_build());
    store.shell.conn.head = hello.head;
    store.shell.thread = hello.thread.clone();
    store.shell.topics = hello.topics.clone();
    // A head behind the last event held is another Log (J4n's folder was made anew): what is held is of the old one.
    if store.log.events.last().is_some_and(|e| e.seq > hello.head) {
        store.log.events.clear();
    }
}

pub fn from_busy_value(store: &mut Store, value: &Json) {
    if let Ok(busy) = serde_json::from_value::<Busy>(value.clone()) {
        store.shell.busy = busy;
    }
}

/// The words Ctrl+K opens with for `:chats`: its rows `Chat · <name>`.
pub const CHATS_QUERY: &str = "chat · ";

pub fn acked(store: &mut Store, said: &Said) {
    // J4n's answer to `:chats` is the list of the chats: Ctrl+K opens on them.
    if let Said::Open { node } = said {
        if node == "chats" {
            store.palette.view.query = CHATS_QUERY.into();
            store.ui.palette_open = true;
        }
        // `:shell` opened a terminal: the panel shows it, the newest of the operator's
        if node == "terminal" {
            store.term.pick = None;
            store.show_panel(crate::model::panels::Panel::Terminal);
        }
        return;
    }
    // a terminal the panel's `+` opened: the panel shows it
    if let Said::Term { task, session } = said {
        store.term.pick = Some(format!("{task}/{session}"));
        store.show_panel(crate::model::panels::Panel::Terminal);
        return;
    }
    let text = match said {
        Said::Started { task } => format!("started {task}"),
        Said::Steered { task } => format!("sent to {task}"),
        Said::Stopped { task } => format!("stopped {task}"),
        Said::Held => "a judge looks at the line first".into(),
        Said::Kept { .. } => "kept for later".into(),
        _ => return,
    };
    store.shell.note = Some(Note { text, bad: false });
}

impl Busy {
    /// The status line's right side: what J4n waits on and for how long, or nothing. `first_ask`: the first open card's
    /// letter, when it was asked (0: not known) and its kind's word (`approval`, `question`).
    pub fn words(&self, now_ms: u64, first_ask: Option<(char, u64, &str)>) -> String {
        let waited = |since: u64| crate::parts::age(now_ms.saturating_sub(since));
        if let Some(taking) = &self.taking {
            return format!("J4n is taking a line ({})", waited(taking.since_ms));
        }
        if self.asks > 0 {
            return match first_ask {
                Some((letter, at, kind)) if at > 0 => format!("J4n waits on: {kind} {letter} ({})", waited(at)),
                Some((letter, _, kind)) => format!("J4n waits on: {kind} {letter}"),
                None => "J4n waits on you".into(),
            };
        }
        match self.work.first() {
            Some(w) => format!("J4n waits on: {} ({})", w.label, crate::parts::age(now_ms.saturating_sub(w.since_ms))),
            None => String::new(),
        }
    }
}
