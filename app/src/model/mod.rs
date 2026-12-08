//! The view-models: everything a screen draws, as plain data. A fixture file is a [`Store`] written as JSON; the live source
//! builds the same [`Store`] from the wire. One file per screen group, so a screen step owns its model next to its view.
//!
//! A field the core does not send yet (the design's §Data rows marked **new**) is read from the fixture only; its comment
//! names the §Data row, so the core can send it later.

pub mod approval;
pub mod chat;
pub mod connect;
pub mod panels;
pub mod settings;
pub mod shell;
pub mod tasks;
pub mod term_browser;

use j4n_proto::Row;
use j4n_wire::{Server, Topic};
use serde::{Deserialize, Serialize};

/// Everything the app shows. Every field has a default, so a fixture names only what it needs.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Store {
    pub shell: shell::ShellModel,
    pub chats: chat::ChatsModel,
    pub asks: approval::AsksModel,
    pub tasks: tasks::TasksModel,
    pub log: tasks::LogModel,
    pub palette: tasks::PaletteModel,
    pub settings: settings::SettingsModel,
    pub usage: settings::UsageModel,
    pub connect: connect::ConnectModel,
    pub packs: connect::PacksModel,
    pub first_run: connect::FirstRunModel,
    pub term: term_browser::TermModel,
    pub browser: term_browser::BrowserModel,
    /// What the window shows now: the group, the tab, the panels.
    pub ui: Ui,
    /// The rows as the wire sent them, per topic (live only).
    #[serde(skip)]
    pub wire: Wire,
    /// What lives only for this run: the window's size, the notice, the asks seen.
    #[serde(skip)]
    pub run: panels::PanelsRun,
}

impl Store {
    /// One message from J4n, applied to the rows it carries and mapped into the screens' models.
    pub fn apply(&mut self, msg: Server) {
        // Chat rows on the main connection are the connection's own thread's (the feeds bring the others, `apply_chat`).
        if let Server::Rows { topic: Topic::Chat, .. } = &msg {
            let thread = self.shell.thread.clone();
            return self.apply_chat(&thread, msg);
        }
        match msg {
            Server::Hello(hello) => shell::hello(self, &hello),
            Server::Rows { topic, reset, rows, put, drop, order, .. } => {
                let Some(table) = self.wire.table(topic) else { return };
                table.apply(reset, rows, put, drop, order);
                match topic {
                    Topic::Chats => chat::from_chats_rows(self),
                    Topic::Tasks => tasks::from_task_rows(self),
                    Topic::Settings => settings::from_settings_rows(self),
                    _ => {}
                }
            }
            Server::Value { topic: Topic::Usage, value, .. } => settings::from_usage_value(self, &value),
            Server::Value { topic: Topic::Busy, value, .. } => shell::from_busy_value(self, &value),
            Server::Value { topic: Topic::Term, value, .. } => {
                term_browser::from_term_value(&mut self.term, &value);
                // a tab of the operator's that opened while the app watched (`:shell`, a doer's `j4n term run`) comes forward
                if let Some(new) = self.term.came() {
                    self.term.pick = Some(new);
                    self.show_panel(panels::Panel::Terminal);
                }
            }
            Server::Value { .. } | Server::Same { .. } => {}
            Server::Asks { open, .. } => {
                approval::from_asks(self, &open);
                term_browser::route_forms(&mut self.term, &open);
                self.announce(crate::now_ms());
            }
            Server::Events { events, .. } => tasks::from_events(self, &events),
            Server::Ack { said, .. } => shell::acked(self, &said),
            Server::Error { why, code, .. } => self.shell.note = Some(Note { text: format!("{code:?}: {why}"), bad: true }),
            Server::Note { text, .. } => self.shell.note = Some(Note { text, bad: false }),
            Server::Other => {}
        }
    }
}

impl Store {
    /// A message of the chat feed of `thread`: its rows, folded into that chat's turns. Rows do not name their thread
    /// (STAGE4B §2.4), so each feed watches one thread on a connection of its own and says which.
    pub fn apply_chat(&mut self, thread: &str, msg: Server) {
        // `chat:here` on the feed's connection: where that connection is, which is the feed's chat
        if let Server::Value { topic: Topic::Bind, value, .. } = &msg {
            let thread = if thread.is_empty() { "main" } else { thread };
            self.chats.by_id_mut(thread).here_runs = Runs::of(&value["runs"]);
            return;
        }
        let Server::Rows { reset, rows, put, drop, order, from, .. } = msg else { return };
        let thread = if thread.is_empty() { "main" } else { thread };
        self.wire.chat.entry(thread.to_string()).or_default().apply(reset, rows, put, drop, order);
        chat::from_chat_rows(self, thread);
        self.chats.by_id_mut(thread).older = from;
    }
}

/// The rows of each row topic, kept by key in the order J4n gave.
#[derive(Clone, Debug, Default)]
pub struct Wire {
    /// Each watched chat's rows, by thread.
    pub chat: std::collections::HashMap<String, Keyed>,
    pub chats: Keyed,
    pub tasks: Keyed,
    pub settings: Keyed,
}

impl Wire {
    fn table(&mut self, topic: Topic) -> Option<&mut Keyed> {
        match topic {
            Topic::Chats => Some(&mut self.chats),
            Topic::Tasks => Some(&mut self.tasks),
            Topic::Settings => Some(&mut self.settings),
            _ => None,
        }
    }
}

/// Words for one line: each run of line breaks becomes ` ⏎ `, so a shell line with a message of two paragraphs stays one
/// line (a row's height and the label beside it do not follow the line's breaks).
pub fn flat(text: &str) -> String {
    text.trim().lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).collect::<Vec<_>>().join(" ⏎ ")
}

/// Rows by key: a snapshot resets them, a delta puts and drops (STAGE4B §2.5).
#[derive(Clone, Debug, Default)]
pub struct Keyed {
    pub rows: Vec<Row>,
}

impl Keyed {
    pub fn apply(&mut self, reset: bool, rows: Vec<Row>, put: Vec<Row>, drop: Vec<String>, order: Option<Vec<String>>) {
        if reset {
            self.rows = rows;
        }
        for row in put {
            match self.rows.iter_mut().find(|r| r.key == row.key) {
                Some(at) => *at = row,
                None => self.rows.push(row),
            }
        }
        if !drop.is_empty() {
            self.rows.retain(|r| !drop.contains(&r.key));
        }
        if let Some(order) = order {
            self.rows.sort_by_key(|r| order.iter().position(|k| *k == r.key).unwrap_or(usize::MAX));
        }
    }

    pub fn first_cell(row: &Row) -> &str {
        row.cells.first().map(|c| c.text.as_str()).unwrap_or("")
    }
}

/// Where a chat or a task works: a folder, a scratch folder, a browser account or a host.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    pub kind: PlaceKind,
    /// As shown: `~/code/shop`, `scratch`, `browser · personal`, `build-host`.
    pub label: String,
    /// For a browser account: the account's colour slot (1–6), drawn as a dot in the tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaceKind {
    #[default]
    Folder,
    Scratch,
    Browser,
    Host,
}

/// `agent · model · effort`, always all three where a model is shown, so two runs of one model are told apart.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelLabel {
    pub agent: String,
    /// The agent's colour slot, 1–6.
    pub slot: u8,
    pub model: String,
    /// New, §Data "Chat turn" / "Tasks": `effort` on `turn`/`lane` and task rows. The core does not send it yet.
    pub effort: String,
    /// What runs it in four parts, where the core says so (`runs` on task, lane and chat rows): drawn in place of the bare doer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub runs: Option<Runs>,
}

/// What runs a chat, a task or a lane: the program, the model, how it is paid and the login, as the core words them
/// (`runs {program, model, paid, login}`). A part the core left empty is not drawn.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Runs {
    pub program: String,
    pub model: String,
    pub paid: String,
    pub login: String,
    /// The login's id (`claude`, `claude/work`): what the model menu marks.
    pub login_id: String,
}

impl Runs {
    /// The core's `runs`; none for null or one that names no program (a flow, the operator).
    pub fn of(v: &serde_json::Value) -> Option<Runs> {
        let w = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let runs = Runs { program: w("program"), model: w("model"), paid: w("paid"), login: w("login"), login_id: w("login_id") };
        (!runs.program.is_empty()).then_some(runs)
    }

    /// The parts after the program, as drawn: `model · paid · login`, the login as `app.private` lets it show.
    pub fn rest(&self, p: crate::private::Private) -> String {
        let login = crate::private::runs_login(&self.login, p);
        let model = short_model(&self.model);
        [model.as_str(), self.paid.as_str(), login.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    }
}

/// A model as the card says it: `claude-opus-5-5` is `opus 5.5`; a short name stays as it is.
pub fn short_model(model: &str) -> String {
    let m = model.strip_prefix("claude-").unwrap_or(model);
    let mut words: Vec<&str> = m.split('-').collect();
    let digits = |w: &str| !w.is_empty() && w.chars().all(|c| c.is_ascii_digit());
    if words.len() >= 3 && digits(words[words.len() - 1]) && digits(words[words.len() - 2]) {
        let minor = words.pop().unwrap_or_default();
        let major = words.pop().unwrap_or_default();
        return format!("{} {major}.{minor}", words.join("-"));
    }
    m.to_string()
}

/// What the stop made of a task or an item.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Mark {
    pub kind: MarkKind,
    /// The words after the kind: `2 asserts gone`, `same call 4×`, `3 holds`.
    pub detail: String,
}

/// New, §Data "Marks": proved / held-proved / unproven / tampered / stuck (OP3, OP4).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkKind {
    #[default]
    Proved,
    HeldProved,
    Unproven,
    Tampered,
    Stuck,
    NoPlan,
}

/// How a chat, a task or an item stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunState {
    #[default]
    Idle,
    Running,
    /// Still a run, waiting out a limit window: it counts as running but nothing moves.
    Cooling,
    Waiting,
    Done,
    Failed,
    Stopped,
}

impl RunState {
    /// Running or cooling: a run that has not ended and does not wait on the operator.
    pub fn runs(self) -> bool {
        matches!(self, RunState::Running | RunState::Cooling)
    }

    /// The state as the core words it in a row's `data.state`.
    pub fn of_word(word: &str) -> RunState {
        match word {
            "running" | "working" | "starting" => RunState::Running,
            "cooling" => RunState::Cooling,
            "waiting" | "asking" | "held" => RunState::Waiting,
            "done" | "settled" | "ok" => RunState::Done,
            "failed" | "error" => RunState::Failed,
            "stopped" | "aborted" | "killed" => RunState::Stopped,
            _ => RunState::Idle,
        }
    }
}

/// A notice from J4n (a toast in the TUI) or from the app itself.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Note {
    pub text: String,
    pub bad: bool,
}

/// The view groups the rail switches between; each has its tabs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    #[default]
    Chats,
    Settings,
    Connect,
}

/// A main surface: what a tab of a group shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Surface {
    #[default]
    Chat,
    Settings,
    Usage,
    Connect,
    Packs,
    FirstRun,
}

impl Surface {
    pub fn group(self) -> Group {
        match self {
            Surface::Chat => Group::Chats,
            Surface::Settings | Surface::Usage => Group::Settings,
            Surface::Connect | Surface::Packs | Surface::FirstRun => Group::Connect,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Surface::Chat => "Chat",
            Surface::Settings => "Settings",
            Surface::Usage => "Usage",
            Surface::Connect => "Connect",
            Surface::Packs => "Packs",
            Surface::FirstRun => "First run",
        }
    }
}

impl Group {
    pub const ALL: [Group; 3] = [Group::Chats, Group::Settings, Group::Connect];

    /// The surfaces of the group's tab strip (the chats group's tabs are its chats).
    pub fn surfaces(self) -> &'static [Surface] {
        match self {
            Group::Chats => &[Surface::Chat],
            Group::Settings => &[Surface::Settings, Surface::Usage],
            Group::Connect => &[Surface::Connect, Surface::Packs, Surface::FirstRun],
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Group::Chats => "Chats",
            Group::Settings => "Settings",
            Group::Connect => "Connect",
        }
    }
}

/// The window's own state. A fixture may set it to open on a given view.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Ui {
    pub surface: Surface,
    /// The chat tab in front, by index into the open chats.
    pub tab: usize,
    /// The chat in the right pane when the main area is split (wide windows, Ctrl+\).
    pub split_tab: usize,
    /// Split the main area into two chats when the window is wide; Ctrl+\ turns it off and on.
    pub split: bool,
    /// Chat ids closed with Ctrl+W.
    pub closed: Vec<String>,
    pub palette_open: bool,
    /// The place picker of the message box (Ctrl+P).
    pub place_open: bool,
    /// The chat whose header's login picker is open, by id.
    pub runs_open: Option<String>,
    /// The picker opens in the right pane of a split (its message box had the keys); else in the left.
    #[serde(skip)]
    pub place_right: bool,
    /// The waiting card in focus, by its letter (A–Z), and whether it is open (Tab).
    pub card: Option<char>,
    pub card_open: bool,
    /// Counts each ask for a card to take the keys (Tab, a letter): the card already in focus takes them back too.
    #[serde(skip)]
    pub card_asked: u32,
    /// Which panels are shown, their sides and the docks' sizes.
    pub panels: panels::Panels,
    /// The one panel drawn as an overlay drawer, opened by its button or key when the window has no room to dock it. Not
    /// remembered across runs.
    pub drawer: Option<panels::Panel>,
}

impl Default for Ui {
    fn default() -> Ui {
        Ui {
            surface: Surface::Chat,
            tab: 0,
            split_tab: 1,
            split: true,
            closed: Vec::new(),
            palette_open: false,
            place_open: false,
            runs_open: None,
            place_right: false,
            card: None,
            card_open: false,
            card_asked: 0,
            panels: panels::Panels::default(),
            drawer: None,
        }
    }
}

impl Ui {
    /// The split's other chat: kept while it is open and not the chat in front, else the tab after the front one (the one
    /// before it when the front is the last). `count`: the open chats. Clamping the two to one index left the split showing
    /// one pane for good once a list of one chat had come.
    pub fn other_tab(&mut self, count: usize) {
        if self.split_tab != self.tab && self.split_tab < count {
            return;
        }
        self.split_tab = if self.tab + 1 < count { self.tab + 1 } else { self.tab.saturating_sub(1) };
    }

    /// A chat tab to the front; the split's other chat, brought to the front, changes sides with the one that was there.
    pub fn front(&mut self, n: usize) {
        if n == self.split_tab {
            self.split_tab = self.tab;
        }
        self.tab = n;
    }
}
