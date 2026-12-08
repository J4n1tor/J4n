//! The data protocol between a running J4n and a client of another process (the desktop app): JSON lines on a Unix socket.
//!
//! One JSON object per `\n`-ended line, both ways; `t` names the message and every other field is the message's. A reader skips
//! what it does not know: an unknown `t` is [`Client::Other`] or [`Server::Other`], an unknown field is ignored, an unknown enum word
//! reads as `other`, and a row or an ask that carries a word of the screen protocol this build does not know loses only that word.
//! So adding a topic, an action, a field or a `data` key does not change [`API`]; a field removed or changed does.
//!
//! The rows, the asks, the replies and the orders are the screen protocol's own types ([`j4n_proto`]): one fold serves the terminal
//! screen and every client.

mod link;

pub use link::{IN_TASK, Link, line};

use j4n_proto::{AskView, Control, Reply, Row, Tone};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value as Json;
use std::path::{Path, PathBuf};

/// The protocol's version: raised only for a break (a field removed or its meaning changed, a message gone).
pub const API: u32 = 1;

/// The longest line a client may send; a longer one closes the connection with [`Code::TooLong`].
pub const MAX_LINE: u64 = 4_000_000;

/// What a client subscribes to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    /// The rows of a chat: turn, lane and step rows by key, `parent` for the tree.
    #[default]
    Chat,
    /// The list of the chats.
    Chats,
    /// The open questions, always whole.
    Asks,
    Tasks,
    /// The usage and limits value.
    Usage,
    /// The rows of a settings view.
    Settings,
    /// What the core waits on: a line being taken, the work in progress, the open asks.
    Busy,
    /// The written events from a seq.
    Log,
    /// Any binding the terminal screen can watch, by its name.
    Bind,
    /// The terminals J4n holds: the operator's own (`term.open`) and a task's (the pack `drive`, while it is on). One session's screen
    /// as one value: rows with their colour runs (an index of the 256 or `#rrggbb`), the cursor, the scroll, the last move with who
    /// chose it, and `sessions`, every session there is. `watch`'s `session` (`you/1`) picks it; none: the operator's newest, else a task's.
    Term,
    #[serde(other)] Other,
}

/// Client → J4n.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Client {
    /// The first line: the client's api, its name and version, and the key from the socket's key file.
    Hello { #[serde(default)] api: u32, #[serde(default)] client: String, #[serde(default)] key: String },
    /// `from`: the last seq the client applied (a reconnect). `thread`, `view`, `kinds`, `bind` are the topic's arguments.
    Watch {
        #[serde(default)] id: Json,
        #[serde(default)] topic: Topic,
        #[serde(default, skip_serializing_if = "Option::is_none")] from: Option<u64>,
        #[serde(default, skip_serializing_if = "String::is_empty")] thread: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] view: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] kinds: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] bind: String,
        /// The `term` topic's session, `task/name`.
        #[serde(default, skip_serializing_if = "String::is_empty")] session: String,
    },
    Unwatch { #[serde(default)] topic: Topic },
    /// Which rows of a watched topic the client shows; `older` asks for the turns before the chat's window.
    Window {
        #[serde(default)] id: Json,
        #[serde(default)] topic: Topic,
        #[serde(default)] from: u64,
        #[serde(default)] count: u64,
        #[serde(default, skip_serializing_if = "String::is_empty")] sort: String,
        #[serde(default, skip_serializing_if = "String::is_empty")] find: String,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] older: bool,
    },
    /// A typed line, as the composer sends it; `with` holds the keys of rows kept with it.
    Say {
        #[serde(default)] id: Json,
        #[serde(default)] text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] with: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")] thread: String,
    },
    /// `confirm`: the operator pressed twice, which a choice that widens what is allowed needs.
    Answer {
        #[serde(default)] id: Json,
        #[serde(default)] ask: String,
        reply: Reply,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] confirm: bool,
    },
    Control { #[serde(default)] id: Json, #[serde(default)] task: String, control: Control },
    /// One field of a thing: `kind` and `name` say which thing (the `id` is the action's own).
    Set {
        #[serde(default)] id: Json,
        #[serde(default)] kind: String,
        #[serde(default)] name: String,
        #[serde(default)] field: String,
        #[serde(default)] value: Json,
    },
    /// A command by name, as the palette runs it. With `thread`, it is for that chat, and the connection enters it first, as for a
    /// `say`: a command of the model menu (pick, reset) never lands on another chat than the one it was pressed for.
    Run {
        #[serde(default)] id: Json,
        #[serde(default)] command: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] args: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")] thread: String,
    },
    /// The connection's chat in hand; empty is the orchestrator.
    Enter { #[serde(default)] id: Json, #[serde(default)] chat: String },
    Leave { #[serde(default)] id: Json },
    /// The operator's typing into a terminal session (the `term` topic's): key names or text. It is not gated, as in any terminal, and
    /// it takes the keys: code sends no more moves to that session, and a wait in flight returns `interrupted_by_user`.
    #[serde(rename = "term.input")]
    TermInput {
        #[serde(default)] id: Json,
        #[serde(default)] task: String,
        #[serde(default)] session: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] keys: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")] text: String,
    },
    /// The pane's size, for the session's PTY.
    #[serde(rename = "term.resize")]
    TermResize {
        #[serde(default)] id: Json,
        #[serde(default)] task: String,
        #[serde(default)] session: String,
        #[serde(default)] cols: u16,
        #[serde(default)] rows: u16,
    },
    /// A terminal of the operator's own: `argv` (none: the operator's login shell) in `cwd` (none: the project's folder), in the
    /// operator's environment, with no walls. The ack says the new session ([`Said::Term`]).
    #[serde(rename = "term.open")]
    TermOpen {
        #[serde(default)] id: Json,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] argv: Vec<String>,
        #[serde(default, skip_serializing_if = "String::is_empty")] cwd: String,
    },
    /// End a session's program and let it go.
    #[serde(rename = "term.close")]
    TermClose {
        #[serde(default)] id: Json,
        #[serde(default)] task: String,
        #[serde(default)] session: String,
    },
    /// Scroll an operator's session back `lines` (forward when negative); 0 brings it to the program's screen.
    #[serde(rename = "term.scroll")]
    TermScroll {
        #[serde(default)] id: Json,
        #[serde(default)] task: String,
        #[serde(default)] session: String,
        #[serde(default)] lines: i32,
    },
    /// Draw a session as `raw`, `blocks` or `compact` (the last two from the shell's prompt marks); the session keeps it.
    #[serde(rename = "term.look")]
    TermLook {
        #[serde(default)] id: Json,
        #[serde(default)] task: String,
        #[serde(default)] session: String,
        #[serde(default)] look: String,
    },
    /// Where the app shows its panels now, sent when it connects and when they move: J4n tells its doers and its read of a line, while
    /// the connection that said it is open.
    Layout {
        #[serde(default)] chat: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] panels: Vec<PanelAt>,
    },
    /// Close this connection only.
    Bye,
    #[serde(other)] Other,
}

/// A panel of the app's layout: its id (`terminal`), its place (`bottom`, `right`, `window`, `hidden`) and whether it is open.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PanelAt {
    #[serde(default)] pub id: String,
    #[serde(default)] pub place: String,
    #[serde(default)] pub open: bool,
}

/// What a line a client sent could not be, with the id it carried.
#[derive(Debug, Clone, PartialEq)]
pub struct Fault {
    pub id: Json,
    pub code: Code,
    pub why: String,
}

impl Client {
    /// A client's line, or the error to answer it with: an unknown `t` is [`Code::UnknownAction`], with the line's id.
    pub fn read(text: &str) -> Result<Client, Fault> {
        let json: Json = serde_json::from_str(text)
            .map_err(|e| Fault { id: Json::Null, code: Code::BadJson, why: format!("not JSON: {e}") })?;
        let id = json.get("id").filter(|v| v.is_string() || v.is_number()).cloned().unwrap_or(Json::Null);
        if !json.is_object() {
            return Err(Fault { id, code: Code::BadJson, why: "a line is a JSON object".into() });
        }
        match Client::deserialize(json) {
            Ok(Client::Other) => Err(Fault { id, code: Code::UnknownAction, why: "this J4n has no such action".into() }),
            Ok(done) => Ok(done),
            Err(e) => Err(Fault { id, code: Code::BadJson, why: e.to_string() }),
        }
    }
}

/// J4n's first line.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Hello {
    pub api: u32,
    pub name: String,
    pub version: String,
    pub project: String,
    /// The thread a topic means when none is named.
    pub thread: String,
    /// The Log's head when the connection began.
    pub head: u64,
    /// What this J4n serves; a client uses only these.
    pub topics: Vec<String>,
    pub actions: Vec<String>,
}

/// J4n → client. Every message that carries state has `seq`: the Log's head when it was made.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "t", rename_all = "snake_case")]
pub enum Server {
    Hello(Hello),
    /// A snapshot (`reset`: the client drops what it holds of the topic and takes `rows`, the `from`-th of `total` on) or a delta:
    /// `put` replaces the row of each key or adds it at the end, `drop` removes keys, `order` (all keys) comes only when rows moved.
    Rows {
        #[serde(default)] topic: Topic,
        #[serde(default)] seq: u64,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] reset: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "forgiving")] rows: Vec<Row>,
        #[serde(default, skip_serializing_if = "is_zero")] total: u64,
        #[serde(default, skip_serializing_if = "is_zero")] from: u64,
        #[serde(default, skip_serializing_if = "Vec::is_empty", deserialize_with = "forgiving")] put: Vec<Row>,
        #[serde(default, skip_serializing_if = "Vec::is_empty")] drop: Vec<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")] order: Option<Vec<String>>,
    },
    /// The whole value of a value topic (`usage`, `busy`, a `bind` to a value).
    Value { #[serde(default)] topic: Topic, #[serde(default)] seq: u64, #[serde(default)] value: Json },
    /// A reconnect to the `log` at its head: nothing was missed.
    Same { #[serde(default)] topic: Topic, #[serde(default)] seq: u64 },
    /// Written events of the `log` topic, at most 500 a line; `more` while behind the head.
    Events {
        #[serde(default)] seq: u64,
        #[serde(default)] events: Vec<Event>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")] more: bool,
    },
    /// The open questions, always the whole list.
    Asks { #[serde(default)] seq: u64, #[serde(default, deserialize_with = "forgiving")] open: Vec<Asked> },
    /// What the core made of an action.
    Ack { #[serde(default)] id: Json, #[serde(default)] said: Said },
    Error {
        #[serde(default)] id: Json,
        #[serde(default)] code: Code,
        #[serde(default)] why: String,
    },
    /// A notice the terminal screen would show as a toast.
    Note { #[serde(default)] text: String, #[serde(default, deserialize_with = "word")] tone: Tone },
    #[serde(other)] Other,
}

impl Server {
    /// A line from J4n; an unknown `t` is [`Server::Other`].
    pub fn read(text: &str) -> serde_json::Result<Server> {
        serde_json::from_str(text)
    }
}

/// One written event of the Log. An event of the secret class comes with no `data`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Event {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: String,
    #[serde(skip_serializing_if = "String::is_empty")] pub task: String,
    #[serde(skip_serializing_if = "String::is_empty")] pub thread: String,
    #[serde(skip_serializing_if = "String::is_empty")] pub by: String,
    #[serde(skip_serializing_if = "Option::is_none")] pub data: Option<Json>,
}

/// One open question: the card as the terminal screen shows it, when it was asked, and where.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Asked {
    pub view: AskView,
    pub asked_ms: u64,
    pub thread: String,
    pub task: String,
}

/// What an action came to.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum Said {
    /// The first turn of a task, or the next one.
    Started { #[serde(default)] task: String },
    /// It went to the task that is working.
    Steered { #[serde(default)] task: String },
    /// The task was told to stop.
    Stopped { #[serde(default)] task: String },
    Answered { #[serde(default)] ask: String },
    Command { #[serde(default)] name: String },
    /// The inbox kept it for the right boundary.
    Kept { #[serde(default)] id: String },
    /// A question was put first (which chat takes the line, or what becomes of it while the work cools).
    Asking { #[serde(default)] ask: String },
    Open { #[serde(default)] node: String },
    /// A terminal was opened: its task and name, as `term.input` takes them.
    Term { #[serde(default)] task: String, #[serde(default)] session: String },
    Enter { #[serde(default)] chat: String },
    /// A judge looks at the line first.
    Held,
    #[default]
    Nothing,
    #[serde(other)] Other,
}

/// Why an action or a line was not taken.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Code {
    BadJson,
    TooLong,
    ApiNewer,
    /// A wrong key, or a peer the server does not serve.
    Refused,
    UnknownTopic,
    UnknownAction,
    /// A `bind` the core has nothing for.
    NotBound,
    /// The core said no; `why` says why.
    SaidNo,
    /// Done only where J4n was started (quit, restart, a key).
    NotHere,
    /// Too many lines wait on this connection.
    Busy,
    #[default]
    #[serde(other)] Other,
}

/// What the file beside a socket says: which project it serves, the process, its api and when it began.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub project: String,
    pub pid: u32,
    pub api: u32,
    pub started_ms: u64,
}

impl Place {
    /// The served projects of a run folder: each `p-<id>.json` that reads, with its socket and key file beside it.
    pub fn list(run: &Path) -> Vec<(Place, PathBuf, PathBuf)> {
        let mut found: Vec<(Place, PathBuf, PathBuf)> = std::fs::read_dir(run)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let stem = name.strip_prefix("p-")?.strip_suffix(".json")?.to_owned();
                let place = serde_json::from_slice(&std::fs::read(entry.path()).ok()?).ok()?;
                Some((place, run.join(format!("p-{stem}.sock")), run.join(format!("p-{stem}.key"))))
            })
            .collect();
        found.sort_by(|a, b| a.0.project.cmp(&b.0.project));
        found
    }
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

/// An enum word this build does not know reads as the default.
fn word<'de, D: Deserializer<'de>, T: DeserializeOwned + Default>(d: D) -> Result<T, D::Error> {
    Ok(T::deserialize(Json::deserialize(d)?).unwrap_or_default())
}

/// A list of the screen protocol's types (rows, asks), read so that a newer word costs only itself: a `tone`, `by`, `fold` or
/// `shape` this build does not know becomes its default (a `fold`, none), an act whose order it does not know is left out, and an item
/// that still does not read is skipped. A row's `data` is the topic's own and is not touched.
fn forgiving<'de, D: Deserializer<'de>, T: DeserializeOwned>(d: D) -> Result<Vec<T>, D::Error> {
    let items = Vec::<Json>::deserialize(d)?;
    Ok(items
        .into_iter()
        .filter_map(|mut item| match T::deserialize(&item) {
            Ok(done) => Some(done),
            Err(_) => {
                scrub(&mut item);
                T::deserialize(item).ok()
            }
        })
        .collect())
}

/// A word of `T` this build does not know becomes `T`'s default.
fn known<T: DeserializeOwned + Default + Serialize>(value: &mut Json) {
    if T::deserialize(&*value).is_err() {
        *value = serde_json::to_value(T::default()).unwrap_or_default();
    }
}

fn scrub(json: &mut Json) {
    match json {
        Json::Array(items) => items.iter_mut().for_each(scrub),
        Json::Object(map) => {
            map.retain(|key, value| key != "fold" || value.is_null() || j4n_proto::Fold::deserialize(&*value).is_ok());
            for (key, value) in map.iter_mut() {
                match key.as_str() {
                    "data" => continue,
                    "tone" => known::<Tone>(value),
                    "by" => known::<j4n_proto::By>(value),
                    "shape" => known::<j4n_proto::Shape>(value),
                    _ => {}
                }
                scrub(value);
                if key == "actions"
                    && let Json::Array(acts) = value
                {
                    acts.retain(|act| j4n_proto::Act::deserialize(act).is_ok());
                }
            }
        }
        _ => {}
    }
}
