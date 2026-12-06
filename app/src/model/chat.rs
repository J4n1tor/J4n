//! The chats: the tabs (title, state, place) and each chat's turns, with the OPERATOR plan's items, the done-when line, the
//! live strip and a hold at the stop.

use super::{Keyed, Mark, ModelLabel, Note, Place, RunState, Store, Surface};
use j4n_proto::{By, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatsModel {
    pub list: Vec<Chat>,
    /// The doers in the order first seen: each keeps its agent colour (slots 1–6) for the run.
    #[serde(skip)]
    pub doers: Vec<String>,
}

/// One chat: a tab, and the turns in it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Chat {
    pub id: String,
    pub title: String,
    pub state: RunState,
    /// How many questions of this chat wait on the operator.
    pub waiting: u32,
    /// New, §Data "Tabs" and "Shell header": `place` on `chats` rows.
    pub place: Place,
    pub touched_ms: u64,
    pub turns: Vec<Turn>,
    /// How many turns before the first one held J4n left out (the chat rows' `from`): Home past the first asks for them.
    pub older: u64,
    /// What runs now, under the last turn (`sunken`, `running` text), or the failure that ended it.
    pub live: Option<Live>,
    /// New, §Data "Held strip": `held {n, max, reason, since_ms}` (OP2). Shown in the live strip, never in Waiting on you.
    pub held: Option<Held>,
    /// The empty chat's one line: what to try.
    pub hint: String,
    /// New, §Data "Done when, open count": `say {done}` (OP1). What the next line's task must show to be done; empty is the
    /// default, the project check. Set by the message box's chip or `:done <text>`; kept here until the core takes it.
    pub next_done: String,
    /// New, §Data "Message box": the `say {place}` field. The place this chat's next line runs in, as Ctrl+P picked it; none
    /// is the chat's own place ([`ChatsModel::next_place`]). Kept here until the core takes it.
    pub next_place: Place,
    /// What the chat shows folded open when first drawn: `why:<turn>:<n>` (an item's why-this-model line), `steps:<turn>`.
    /// A fixture sets it to show those states; after that the view keeps its own.
    pub open: Vec<String>,
    /// What runs the chat in four parts, from its row in the list of chats (`data.runs`).
    pub runs: Option<super::Runs>,
    /// The same as `chat:here` says it on the chat's own feed, which knows a chat the list does not (the first, before a line).
    pub here_runs: Option<super::Runs>,
}

impl Chat {
    /// What the chat header names: `chat:here`'s, else the list's, else what ran the newest turn.
    pub fn runs(&self) -> Option<&super::Runs> {
        self.here_runs.as_ref().or(self.runs.as_ref()).or_else(|| self.turns.iter().rev().find_map(|t| t.by.runs.as_ref()))
    }
}

/// One turn: the operator's line, then the agent's answer.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Turn {
    pub key: String,
    /// The task the turn's lane runs (`data.task` on the lane), to find what it waits on in `busy`.
    pub task: String,
    /// The operator's line, right-aligned; none for a turn J4n began.
    pub you: Option<String>,
    /// Who answered. When J4n split the line, the agent is `J4n` and `split` holds the items.
    pub by: ModelLabel,
    /// New, §Data "Chat turn": `place` on `turn`/`lane`. The places the turn worked in.
    pub places: Vec<Place>,
    pub at_ms: u64,
    /// How long it took, in ms (0 while running).
    pub took_ms: u64,
    pub usd_micros: u64,
    pub state: RunState,
    /// The answer: prose paragraphs and tables.
    pub blocks: Vec<Block>,
    /// When its words last changed: a running turn whose words came within [`STREAMING_MS`] draws them as arriving.
    pub changed_ms: u64,
    /// The steps folded into chips: `▸ 9 steps`, `2 sites read`, `flights.csv in scratch`.
    pub chips: Vec<String>,
    /// The folded steps, one line each, shown when the `▸ n steps` chip is opened.
    pub steps: Vec<String>,
    /// The steps of a plan's parts that worked in this thread (a part sent back works again here), by task: its card draws them under the part, not the turn.
    pub part_steps: HashMap<String, Vec<Step>>,
    /// What J4n said on the turn after its plan's card: the card keeps it behind a fold under GATHER.
    pub plan_notes: Vec<String>,
    /// What the turn's agent does right now, while it works: the core's live row of the lane.
    pub tail: Option<Tail>,
    /// New, §Data "OPERATOR items" and "Done when, open count": a line split into items, each checked at the stop.
    pub split: Option<Split>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    Text { text: String },
    /// J4n's own words on the turn, read as they come and never folded: a command's answer, a refusal, the read of the line
    /// (`chat.note`, a core row with no icon).
    Note { text: String },
    /// A no of the Gate, an approval you answered, or a hold at the stop (`held`): what was said, about which line, and why.
    /// Said on the turn where it happened, never folded into the steps.
    Verdict {
        no: bool,
        said: String,
        line: String,
        why: String,
        #[serde(default)]
        held: bool,
    },
    Table { head: Vec<String>, rows: Vec<Vec<String>> },
    Code { text: String },
    /// A tool call, a shell line or a piece of reasoning, in its place among the words: the live feed draws it, the folded
    /// view leaves it to the `▸ n steps` chip.
    Step(Step),
    /// The plan of the line (a `plan` row): who planned it, the roadmap and tips, each part and who joins them. It stands in
    /// the place of the turn's header; the joined answer follows it as the turn's words.
    Plan(Box<PlanCard>),
}

/// A plan as its card draws it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanCard {
    pub planner: ModelLabel,
    pub took_ms: u64,
    pub usd_micros: u64,
    pub roadmap: Vec<String>,
    pub map: String,
    pub tips: Vec<String>,
    pub advice: String,
    pub risks: Vec<String>,
    /// The planner's questions and what each came to.
    pub questions: Vec<(String, String)>,
    pub parts: Vec<PlanPart>,
    /// Who joins the parts: the thread's own doer, and its task once the join started.
    pub join: ModelLabel,
    pub join_task: String,
    /// The parts' chats were started after J4n did: `tell` between them waits for a restart.
    pub tell_waits: bool,
    /// The operator stopped the plan: what was open in it was dropped.
    pub stopped: bool,
    /// Every part was stopped in its own chat and none was laid in: the join started nothing.
    pub nothing: bool,
}

/// One part of a plan: the chat it runs in and the tasks that worked it, the newest last.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanPart {
    pub id: String,
    pub goal: String,
    pub by: ModelLabel,
    pub chat: String,
    pub tasks: Vec<String>,
    /// Stopped, its work held and not laid in when the join began.
    pub held: bool,
}

impl PlanCard {
    fn of(data: &serde_json::Value) -> PlanCard {
        let w = |v: &serde_json::Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string();
        let words = |v: &serde_json::Value| v.as_array().into_iter().flatten().filter_map(|x| x.as_str()).map(String::from).collect::<Vec<_>>();
        let label = |v: &serde_json::Value| ModelLabel { agent: w(v, "doer"), slot: 0, model: w(v, "model"), effort: w(v, "effort"), runs: super::Runs::of(&v["runs"]) };
        let planner = &data["planner"];
        PlanCard {
            planner: label(planner),
            took_ms: planner["ms"].as_u64().unwrap_or(0),
            usd_micros: (planner["usd"].as_f64().unwrap_or(0.0) * 1e6).round() as u64,
            roadmap: words(&data["roadmap"]),
            map: w(data, "map"),
            tips: words(&data["tips"]),
            advice: w(data, "advice"),
            risks: words(&data["risks"]),
            questions: data["questions"].as_array().into_iter().flatten().map(|q| (w(q, "q"), w(q, "answer"))).collect(),
            parts: data["parts"].as_array().into_iter().flatten().map(|p| PlanPart { id: w(p, "id"), goal: w(p, "goal"), by: label(p), chat: w(p, "chat"), tasks: words(&p["tasks"]), held: p["held"].as_bool().unwrap_or(false) }).collect(),
            join: label(&data["join"]),
            join_task: w(&data["join"], "task"),
            tell_waits: data["tell_waits"].as_bool().unwrap_or(false),
            stopped: data["stopped"].as_bool().unwrap_or(false),
            nothing: data["join"]["nothing"].as_bool().unwrap_or(false),
        }
    }

    /// Every task of every part.
    pub fn part_tasks(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().flat_map(|p| p.tasks.iter().map(String::as_str))
    }
}

/// One step of the agent, as the live feed draws it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Step {
    /// The core's mark: `think`, `read`, `search`, `run`, `edit`, `new`, `fetch`, `todo`, `todo-done`, or `tool`.
    pub icon: String,
    /// What it is about: a path, a command, the reasoning's words. Reads in a row are one step with each path.
    pub targets: Vec<String>,
    /// A shell line's last lines of output, or why a call failed.
    pub out: Vec<String>,
    /// The shell line ran: its command, output and exit came (a call's step waits for them).
    pub ran: bool,
    pub failed: bool,
    /// A failed shell line's exit code.
    pub exit: String,
    /// An edit's lines added and taken away, when the core knows them.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// How long a shell line ran; 0: not known.
    pub took_ms: u64,
    /// The task whose step it is.
    pub task: String,
    /// Its row's key: what its output's fold is kept open by.
    pub key: String,
    /// What was said of it, at the line's end: let by a rule, by you, refused, or waiting on your ok.
    pub mark: Option<StepMark>,
}

/// The mark at the end of a step's line: the answer to the approval it needed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepMark {
    /// `✓`: let by the Gate or a rule (inside the project, a standing allow).
    Allowed,
    /// `✓ you`
    You,
    /// `✗`: a rule said no.
    Denied,
    /// `✗ you`
    YouRefused,
    /// `‖ needs your ok`: its question waits.
    Waits,
}

impl StepMark {
    /// The mark the core puts on a step's row (`rows.rs` `worded`): a cell `yes` with `allowed` or `you`, `no` with `denied`
    /// or `you`, or `wait` for an approval asked in the chat. A `no` cell with a number, or with nothing, is how the step ended, not a mark.
    fn of(cell: &j4n_proto::Cell) -> Option<StepMark> {
        match (cell.icon.as_str(), cell.text.trim()) {
            ("yes", "you") => Some(StepMark::You),
            ("yes", _) => Some(StepMark::Allowed),
            ("no", "you") => Some(StepMark::YouRefused),
            ("no", "denied") => Some(StepMark::Denied),
            ("wait", _) => Some(StepMark::Waits),
            _ => None,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            StepMark::Allowed => "✓",
            StepMark::You => "✓ you",
            StepMark::Denied => "✗",
            StepMark::YouRefused => "✗ you",
            StepMark::Waits => "‖ needs your ok",
        }
    }

    /// Why, on hover.
    pub fn why(self) -> &'static str {
        match self {
            StepMark::Allowed => "allowed by a rule",
            StepMark::You => "you allowed it",
            StepMark::Denied => "a rule refused it",
            StepMark::YouRefused => "you refused it",
            StepMark::Waits => "waits for your OK: say it in the chat",
        }
    }
}

/// The marks of the steps the live feed draws; the rest (the Gate's allows, a rule's answers, J4n's marks) fold.
const FEED_ICONS: [&str; 10] = ["think", "read", "search", "run", "edit", "new", "fetch", "tool", "todo", "todo-done"];

impl Step {
    /// The verb the feed says before the target.
    pub fn verb(&self) -> &str {
        match self.icon.as_str() {
            "think" => "thinking",
            "read" => "read",
            "search" => "search",
            "run" => "run",
            "edit" => "edit",
            "new" => "write",
            "fetch" => "fetch",
            "todo" | "todo-done" => "list",
            _ => "",
        }
    }
}

/// The core's live row of a working lane: its mark, its words (`replying`, `running cargo test`) and since when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Tail {
    pub icon: String,
    pub text: String,
    pub since_ms: u64,
}

impl Tail {
    /// The words the feed's last line says: what the agent writes or thinks; at a call, only its verb (`running…`), since the
    /// call's own step above already names what it runs.
    pub fn words(&self) -> String {
        match self.text.as_str() {
            "replying" => "writing the answer…".into(),
            t => format!("{}…", t.split_whitespace().next().unwrap_or("working")),
        }
    }
}

/// How a turn shows its steps: the setting `chat.steps`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Feed {
    /// Each step in its place as it comes, one line each.
    #[default]
    Live,
    /// Every step behind one `▸ n steps` chip.
    Folded,
}

impl Feed {
    pub const ALL: [Feed; 2] = [Feed::Live, Feed::Folded];

    pub fn name(self) -> &'static str {
        match self {
            Feed::Live => "live",
            Feed::Folded => "folded",
        }
    }

    pub fn by_name(name: &str) -> Option<Feed> {
        Feed::ALL.into_iter().find(|f| f.name() == name)
    }

    pub fn next(self) -> Feed {
        match self {
            Feed::Live => Feed::Folded,
            Feed::Folded => Feed::Live,
        }
    }
}

/// A piece of a turn as drawn.
#[derive(Debug, PartialEq)]
pub enum Shown<'a> {
    Block(&'a Block),
    /// Steps one after another, drawn as one column.
    Steps(Vec<&'a Step>),
}

/// What a turn draws, in order. `folded`: its words, no steps (the chip says them). `live`: every step too, in its place.
pub fn shown(turn: &Turn, feed: Feed) -> Vec<Shown<'_>> {
    let mut out: Vec<Shown<'_>> = Vec::new();
    if feed == Feed::Folded {
        return turn.blocks.iter().filter(|b| !matches!(b, Block::Step(_))).map(Shown::Block).collect();
    }
    for block in &turn.blocks {
        let Block::Step(step) = block else {
            out.push(Shown::Block(block));
            continue;
        };
        match out.last_mut() {
            Some(Shown::Steps(run)) => run.push(step),
            _ => out.push(Shown::Steps(vec![step])),
        }
    }
    out
}

/// A line J4n split into items, each on its own model.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Split {
    pub items: Vec<Item>,
    /// New, §Data "Done when": the task's `done` (OP1); `default` when it is the project check.
    pub done_when: String,
    pub done_default: bool,
    /// New, §Data "open count": `plan_left` and whether a plan was seen at all (`plan_seen`, OP3).
    pub left: u32,
    pub plan_seen: bool,
}

/// One item of a split: new, §Data "OPERATOR items": `kind`, `depends`, `mark`, `why` (OP6).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Item {
    pub n: u32,
    pub goal: String,
    pub by: ModelLabel,
    /// write · review · read · quick
    pub kind: String,
    /// The items it waits for (`after 1, 2`).
    pub depends: Vec<u32>,
    pub state: RunState,
    pub mark: Option<Mark>,
    /// Why this model: one line, opened from the item.
    pub why: String,
    pub took_ms: u64,
}

/// The live strip.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Live {
    pub text: String,
    /// The card letter it waits on (`waits on you → A`).
    pub waits_on: Option<char>,
    pub since_ms: u64,
    pub state: RunState,
}

/// Held at the stop (OP2).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Held {
    pub n: u32,
    pub max: u32,
    pub item: String,
    pub by: ModelLabel,
    pub reason: String,
    pub since_ms: u64,
}

impl ChatsModel {
    /// The chats with a tab: every chat but those closed with Ctrl+W.
    pub fn open<'a>(&'a self, closed: &'a [String]) -> impl Iterator<Item = &'a Chat> + 'a {
        self.list.iter().filter(move |c| !closed.contains(&c.id))
    }

    /// The place chat `id`'s next line runs in: the one picked for it, else the chat's own, else `default` (the place a chat
    /// with none runs in, `shell.next_place`).
    pub fn next_place(&self, id: &str, default: &Place) -> Place {
        let chat = self.list.iter().find(|c| c.id == id);
        [chat.map(|c| &c.next_place), chat.map(|c| &c.place)]
            .into_iter()
            .flatten()
            .find(|p| !p.label.is_empty())
            .unwrap_or(default)
            .clone()
    }

    /// The chats the parts of chat `id`'s plans run in, at most `max`: the card draws their last steps, so they are watched while it shows.
    pub fn part_chats(&self, id: &str, max: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let cards = self.list.iter().filter(|c| c.id == id).flat_map(|c| c.turns.iter().rev()).flat_map(|t| t.blocks.iter()).filter_map(|b| if let Block::Plan(p) = b { Some(p) } else { None });
        for part in cards.flat_map(|c| c.parts.iter()) {
            if out.len() < max && !part.chat.is_empty() && part.chat != id && !out.contains(&part.chat) {
                out.push(part.chat.clone());
            }
        }
        out
    }

    pub fn by_id_mut(&mut self, id: &str) -> &mut Chat {
        if let Some(at) = self.list.iter().position(|c| c.id == id) {
            return &mut self.list[at];
        }
        self.list.push(Chat { id: id.into(), title: id.into(), ..Chat::default() });
        self.list.last_mut().expect("just pushed")
    }
}

/// The `chats` topic: one row per chat. `data`: chat id, state, waiting, touched_ms (4b-5); `place` is new.
///
/// The tabs follow J4n's list: its order, and a chat it no longer lists (dropped, or missing from a snapshot after a
/// reconnect or a restart) loses its tab. The connection's own thread keeps its tab, first, if the list leaves it out. The tab
/// in front, and the split's other, stay on the chat they showed.
pub fn from_chats_rows(store: &mut Store) {
    let rows = store.wire.chats.rows.clone();
    let shown = |s: &Store, at: usize| s.chats.open(&s.ui.closed).nth(at).map(|c| c.id.clone());
    let (front, second) = (shown(store, store.ui.tab), shown(store, store.ui.split_tab));
    let mut old = std::mem::take(&mut store.chats.list);
    let mut take = |id: &str| match old.iter().position(|c| c.id == id) {
        Some(at) => old.remove(at),
        None => Chat { id: id.into(), title: id.into(), ..Chat::default() },
    };
    let mut list: Vec<Chat> = Vec::with_capacity(rows.len() + 1);
    for row in &rows {
        let data = row.data.clone().unwrap_or_default();
        let id = data.get("chat").and_then(|v| v.as_str()).unwrap_or(row.key.as_str()).to_string();
        if list.iter().any(|c| c.id == id) {
            continue;
        }
        let mut chat = take(&id);
        // The first cell is a mark and may be empty; the title is the first cell with words (the chat's name, `c1`).
        chat.title = row.cells.iter().map(|c| c.text.trim()).find(|t| !t.is_empty()).unwrap_or(&id).to_string();
        chat.state = RunState::of_word(data.get("state").and_then(|v| v.as_str()).unwrap_or(""));
        chat.waiting = data.get("waiting").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
        chat.touched_ms = data.get("touched_ms").and_then(|v| v.as_u64()).unwrap_or(0);
        chat.runs = super::Runs::of(&data["runs"]);
        // New, §Data "Tabs": `data.place` on chats rows; not sent by the core yet.
        if let Some(place) = data.get("place").and_then(|v| serde_json::from_value(v.clone()).ok()) {
            chat.place = place;
        }
        list.push(chat);
    }
    let own = store.shell.thread.clone();
    if !own.is_empty() && !list.iter().any(|c| c.id == own) {
        list.insert(0, take(&own));
    }
    store.chats.list = list;
    store.ui.closed.retain(|id| store.chats.list.iter().any(|c| c.id == *id));
    let index = |s: &Store, id: &Option<String>| id.as_ref().and_then(|id| s.chats.open(&s.ui.closed).position(|c| c.id == *id));
    let count = store.chats.open(&store.ui.closed).count();
    store.ui.tab = index(store, &front).unwrap_or(store.ui.tab).min(count.saturating_sub(1));
    store.ui.split_tab = index(store, &second).unwrap_or(store.ui.split_tab);
    store.ui.other_tab(count);
}

/// A turn's words count as arriving this long after they last changed.
pub const STREAMING_MS: u64 = 2_000;
/// The doer of the project check: a turn is named by the doer that answered, not by the check after it.
const CHECK: &str = "check";

/// The `chat` topic of one thread: turn › lane › step rows (4b-5 `data.kind`), folded into that chat's turns. A lane's words
/// may come in flashes (a put of the same row as it grows): a turn whose words changed is marked when.
pub fn from_chat_rows(store: &mut Store, thread: &str) {
    let rows = store.wire.chat.get(thread).map(|k| k.rows.clone()).unwrap_or_default();
    let now = crate::now_ms();
    // the connection's own thread is where a command run from Ctrl+K and a setting's change are answered
    let away = store.ui.surface != Surface::Chat && thread == store.shell.thread;
    let chat = store.chats.by_id_mut(thread);
    let mut turns = fold(&rows);
    let said = if away && !chat.turns.is_empty() { new_note(&chat.turns, &turns) } else { None };
    for turn in &mut turns {
        let words = words_of(turn);
        turn.changed_ms = match chat.turns.iter().find(|t| t.key == turn.key) {
            Some(old) if words_of(old) == words => old.changed_ms,
            Some(_) => now,
            None if !words.is_empty() && turn.state == RunState::Running => now,
            None => 0,
        };
    }
    chat.turns = turns;
    chat.state = chat.turns.last().map(|t| t.state).unwrap_or_default();
    // J4n's answer to what was done off the chat (a command run from Ctrl+K, a setting changed on its page) is said in the
    // status line too, where the operator is looking
    if let Some(text) = said {
        store.shell.note = Some(Note { text, bad: false });
    }
    join(store);
}

/// The newest of J4n's notes in `new` that `old` did not have, with its code marks dropped: a line, not prose.
fn new_note(old: &[Turn], new: &[Turn]) -> Option<String> {
    let notes = |turns: &[Turn]| -> Vec<(String, String)> {
        turns.iter().flat_map(|t| t.blocks.iter().filter_map(|b| if let Block::Note { text } = b { Some((t.key.clone(), text.clone())) } else { None })).collect()
    };
    let seen = notes(old);
    notes(new).into_iter().rev().find(|n| !seen.contains(n)).map(|(_, text)| super::flat(&text.replace('`', "")))
}

fn words_of(turn: &Turn) -> String {
    turn.blocks.iter().filter_map(|b| if let Block::Text { text } = b { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

/// What a turn takes from other topics: its time from its task's start and end (`tasks`), and its agent's colour, one slot
/// per doer in the order first seen. Run again when either side changes.
pub fn join(store: &mut Store) {
    let tasks = &store.tasks.list;
    let doers = &mut store.chats.doers;
    for turn in store.chats.list.iter_mut().flat_map(|c| c.turns.iter_mut()) {
        if let Some(task) = tasks.iter().find(|t| !turn.task.is_empty() && t.id == turn.task) {
            if turn.at_ms == 0 {
                turn.at_ms = task.started_ms;
            }
            if task.ended_ms > 0 && task.started_ms > 0 {
                turn.took_ms = task.ended_ms.saturating_sub(task.started_ms);
            }
        }
        if turn.by.slot == 0 && !turn.by.agent.is_empty() {
            let at = doers.iter().position(|d| *d == turn.by.agent).unwrap_or_else(|| {
                doers.push(turn.by.agent.clone());
                doers.len() - 1
            });
            turn.by.slot = (at % 6) as u8 + 1;
        }
    }
}

fn kind(row: &Row) -> &str {
    row.data.as_ref().and_then(|d| d.get("kind")).and_then(|v| v.as_str()).unwrap_or("")
}

/// What runs a lane, in four parts: `data.runs`, or `data.lane.runs` as the core puts it on a chat's lane rows.
fn lane_runs(row: &Row) -> Option<super::Runs> {
    let d = row.data.as_ref()?;
    super::Runs::of(&d["runs"]).or_else(|| super::Runs::of(&d["lane"]["runs"]))
}

fn num(row: &Row, key: &str) -> u64 {
    row.data.as_ref().and_then(|d| d.get(key)).and_then(|v| v.as_u64()).unwrap_or(0)
}

fn word<'a>(row: &'a Row, key: &str) -> &'a str {
    row.data.as_ref().and_then(|d| d.get(key)).and_then(|v| v.as_str()).unwrap_or("")
}

/// A row said on the turn as a verdict: the Gate's block (a core note whose data has `verdict: block`), the hold at a stop
/// (a core note `held at its stop: <reason>`), or a question the operator answered no or in words (data `via: human`; its
/// icon is the answer, its text the question). The Gate's allows and the answers of rules and models fold with the steps. The line is
/// one line: a commit message's paragraphs are joined with `⏎`.
fn verdict(row: &Row) -> Option<Block> {
    let first = row.cells.first()?;
    if kind(row) == "note" && word(row, "verdict") == "block" {
        return Some(Block::Verdict { no: true, said: "blocked".into(), line: super::flat(word(row, "target")), why: word(row, "why").to_string(), held: false });
    }
    if first.icon == "notice"
        && let Some(reason) = first.text.strip_prefix(HELD)
    {
        return Some(Block::Verdict { no: false, said: "held at its stop".into(), line: String::new(), why: reason.trim().to_string(), held: true });
    }
    if kind(row) != "step" || word(row, "via") != "human" {
        return None;
    }
    let answer = row.cells.get(1).map(|c| c.text.trim()).unwrap_or_default();
    let said = match first.icon.as_str() {
        // an approval's yes is the `✓ you` mark on its step and its row is gone; a yes still here answered a question
        "yes" => return Some(Block::Verdict { no: false, said: "you said yes".into(), line: super::flat(&first.text), why: String::new(), held: false }),
        "no" => "you refused".to_string(),
        _ => return Some(Block::Verdict { no: false, said: format!("you answered {answer}"), line: super::flat(&first.text), why: String::new(), held: false }),
    };
    Some(Block::Verdict { no: first.icon == "no", said, line: act_of(&first.text), why: String::new(), held: false })
}

/// How the core words the hold at a stop (`run.held`) on the turn.
const HELD: &str = "held at its stop:";

/// The act a yes or no was about, from the question as it was put: `allow Bash: ls?` is `Bash: ls`, so the row reads
/// `you refused Bash: ls`, not the question's words again.
fn act_of(question: &str) -> String {
    let line = super::flat(question);
    let line = line.strip_prefix("allow ").or_else(|| line.strip_prefix("Allow ")).unwrap_or(&line);
    line.strip_suffix('?').unwrap_or(line).trim_end().to_string()
}

/// Turn rows open a turn; a lane under it names the agent, model and state. The agent's own words (a doer's or a model's row
/// with no icon) are the prose; tool calls (a row with an icon: `edit`, `think`, `ask` …), J4n's notes and mail fold into the
/// step count, their lines kept for the `▸ n steps` chip. A row goes to the turn of its parent (turn › lane › step), not to the
/// turn last opened: a line typed while a task works (a steer, an answer) opens a turn of its own, and the task's later rows
/// still belong to the turn that started it. A row whose parent is not held goes to the last turn. J4n's words said before
/// the line of the turn they hang from (a setting changed on its page before the chat's first line: the first line takes the
/// place of the turn those words began) are J4n's turn of their own, just before it.
fn fold(rows: &[Row]) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    let mut before: Vec<Vec<Block>> = Vec::new();
    let mut steps: Vec<u32> = Vec::new();
    let mut owner: HashMap<&str, usize> = HashMap::new();
    // the tasks of a plan's parts: their rows are the card's, never the turn's own
    let cards: Vec<PlanCard> = rows.iter().filter(|r| kind(r) == "plan").filter_map(|r| r.data.as_ref().map(|d| PlanCard::of(&d["plan_card"]))).collect();
    let mut parts: std::collections::HashSet<String> = cards.iter().flat_map(|c| c.part_tasks().map(String::from)).collect();
    let joins: std::collections::HashSet<String> = cards.iter().map(|c| c.join_task.clone()).filter(|t| !t.is_empty()).collect();
    let mut cards = cards.into_iter();
    let mut part_turns: HashMap<(usize, String), Turn> = HashMap::new();
    for row in rows {
        if kind(row) == "turn" {
            owner.insert(row.key.as_str(), turns.len());
            turns.push(Turn {
                key: row.key.clone(),
                you: Some(Keyed::first_cell(row).to_string()).filter(|s| !s.is_empty()),
                at_ms: num(row, "at_ms"),
                ..Turn::default()
            });
            steps.push(0);
            before.push(Vec::new());
            continue;
        }
        let Some(at) = row.parent.as_deref().and_then(|p| owner.get(p).copied()).or(turns.len().checked_sub(1)) else { continue };
        let turn = &mut turns[at];
        if kind(row) == "plan" {
            if let Some(card) = cards.next() {
                turn.blocks.push(Block::Plan(Box::new(card)));
            }
            owner.insert(row.key.as_str(), at);
            continue;
        }
        let task = word(row, "task");
        // under a plan's card the turn is the join's: any other lane there (a part's check or review, a part sent back) is the parts' work
        let carded = turn.blocks.iter().any(|b| matches!(b, Block::Plan(_)));
        if kind(row) == "lane" && carded && !task.is_empty() && !joins.contains(task) {
            parts.insert(task.to_string());
        }
        if !task.is_empty() && parts.contains(task) {
            if kind(row) == "step" && matches!(row.by, By::Doer | By::Model) && !row.key.starts_with(LIVE_ROW) {
                place_step(part_turns.entry((at, task.to_string())).or_default(), row);
            }
            owner.insert(row.key.as_str(), at);
            continue;
        }
        // the core's live row of a working lane (`w:<lane>`): what the agent does now, not a step of its own
        if row.key.starts_with(LIVE_ROW) || row.data.as_ref().and_then(|d| d.get("live")).and_then(|v| v.as_bool()) == Some(true) {
            let first = row.cells.first();
            turn.tail = Some(Tail { icon: first.map(|c| c.icon.clone()).unwrap_or_default(), text: Keyed::first_cell(row).to_string(), since_ms: num(row, "at_ms") });
            continue;
        }
        // an approval still open waits on the call it is about: the last step, of the same task, not ended, whose words the
        // question names; the call says so at its end. Else the question's row says it alone.
        if let Some(q) = row.cells.first().filter(|c| c.icon == "ask")
            && let Some(Block::Step(call)) = turn.blocks.iter_mut().rev().find(|b| matches!(b, Block::Step(_)))
            && call.task == word(row, "task")
            && !call.ran
            && !call.failed
            && call.mark.is_none()
            && call.targets.last().is_some_and(|t| !t.is_empty() && q.text.contains(t.as_str()))
        {
            call.mark = Some(StepMark::Waits);
        }
        if let Some(verdict) = verdict(row) {
            turn.blocks.push(verdict);
            owner.insert(row.key.as_str(), at);
            continue;
        }
        match kind(row) {
            "lane" => {
                // New, §Data "Chat turn": `effort` and `place` on the lane; the core sends doer, model, state and cost. The
                // turn is named by its first lane that is not the check; its state is its latest lane's; its cost all of
                // theirs. The colour slot is given by `join`.
                let doer = word(row, "doer");
                if turn.by.agent.is_empty() || (turn.by.agent == CHECK && doer != CHECK) {
                    turn.by = ModelLabel { agent: doer.to_string(), slot: 0, model: word(row, "model").to_string(), effort: String::new(), runs: lane_runs(row) };
                    turn.task = word(row, "task").to_string();
                }
                turn.state = RunState::of_word(word(row, "state"));
                turn.usd_micros += num(row, "usd_micros");
            }
            "step" | "message" | "note" => {
                let text = Keyed::first_cell(row);
                let plain = row.cells.first().is_some_and(|c| c.icon.is_empty());
                // the read of a line under `orchestrate` is one row marked `decide`: `read`, who read it, what it found, the time, the cost
                let read = row.cells.first().is_some_and(|c| c.icon == "decide");
                let words = plain && kind(row) == "step";
                if words && matches!(row.by, By::Doer | By::Model) && !text.is_empty() {
                    turn.blocks.push(Block::Text { text: text.to_string() });
                } else if (plain || read) && kind(row) == "note" && row.by == By::Core && !text.is_empty() {
                    // what J4n says to the operator is read, not folded; its marks (a binding, a notice) carry an icon and fold
                    let text = if read {
                        row.cells.iter().map(|c| c.text.trim().trim_start_matches('·').trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join(" · ")
                    } else {
                        text.to_string()
                    };
                    let said_at = num(row, "at_ms");
                    if said_at > 0 && turn.you.is_some() && said_at < turn.at_ms {
                        before[at].push(Block::Note { text });
                    } else if carded {
                        // what J4n says of the parts while they work (sent back, held, reviewed) is the card's, behind its fold
                        turn.plan_notes.push(text);
                    } else {
                        turn.blocks.push(Block::Note { text });
                    }
                } else {
                    steps[at] += 1;
                    if !text.is_empty() {
                        turn.steps.push(text.to_string());
                    }
                    if matches!(row.by, By::Doer | By::Model) && kind(row) == "step" {
                        place_step(turn, row);
                    }
                }
            }
            _ => continue,
        }
        owner.insert(row.key.as_str(), at);
    }
    for ((at, task), part) in part_turns {
        let steps = part.blocks.into_iter().filter_map(|b| if let Block::Step(s) = b { Some(s) } else { None }).collect();
        turns[at].part_steps.insert(task, steps);
    }
    let mut out = Vec::with_capacity(turns.len());
    for ((mut turn, n), said) in turns.into_iter().zip(steps).zip(before) {
        if !said.is_empty() {
            out.push(Turn { key: format!("{}:before", turn.key), by: ModelLabel { agent: "J4n".into(), ..ModelLabel::default() }, state: RunState::Done, blocks: said, ..Turn::default() });
        }
        // No lane, yet something said: J4n answered the line itself (a command's note).
        if turn.by.agent.is_empty() && (n > 0 || !turn.blocks.is_empty()) {
            turn.by.agent = "J4n".into();
        }
        if n > 0 {
            turn.chips.insert(0, format!("▸ {} step{}", n, if n == 1 { "" } else { "s" }));
        }
        out.push(turn);
    }
    out
}

/// The key the core gives a working lane's live row: `w:` and the lane's key.
const LIVE_ROW: &str = "w:";

/// A doer's step row as a step of the feed, put in its place on the turn. A shell line fills in the call step that asked for it
/// (a call says what it is for, the shell line what ran and what it printed); reads one after another are one step.
fn place_step(turn: &mut Turn, row: &Row) {
    let Some(first) = row.cells.first() else { return };
    if !FEED_ICONS.contains(&first.icon.as_str()) {
        return;
    }
    // how it ended: `done`, or `no` with the exit code (a shell line) or nothing (a call that failed); a mark is not an end
    let ended = row.cells.iter().skip(1).find(|c| c.icon == "done" || (c.icon == "no" && StepMark::of(c).is_none()));
    let mark = row.cells.iter().skip(1).find_map(StepMark::of);
    let failed = ended.is_some_and(|c| c.icon == "no");
    let out: Vec<String> = row.detail.iter().map(|c| c.text.trim_end().to_string()).collect();
    let step = Step {
        icon: first.icon.clone(),
        targets: vec![first.text.trim().to_string()],
        // a mark takes the place of a shell line's bare `done`: a marked row with output is the shell line too
        ran: first.icon == "run" && (ended.is_some() || (mark.is_some() && !out.is_empty())),
        out,
        failed,
        exit: if failed { ended.map(|c| c.text.trim().to_string()).unwrap_or_default() } else { String::new() },
        added: row.data.as_ref().and_then(|d| d.get("added")).and_then(|v| v.as_u64()),
        removed: row.data.as_ref().and_then(|d| d.get("removed")).and_then(|v| v.as_u64()),
        took_ms: num(row, "took_ms"),
        task: word(row, "task").to_string(),
        key: row.key.clone(),
        mark,
    };
    let last_step = turn.blocks.iter().rposition(|b| matches!(b, Block::Step(_)));
    // the shell line fills in its call: one that ended, or a marked one after an unmarked call (the core marks the call itself
    // when it can, else holds the mark for the line that ran)
    let shell_line = |call: &Step| {
        step.icon == "run" && !matches!(call.mark, Some(StepMark::Denied | StepMark::YouRefused)) && (step.ran || (step.mark.is_some() && call.mark.is_none_or(|m| m == StepMark::Waits)))
    };
    if let Some(Block::Step(call)) = last_step.map(|at| &mut turn.blocks[at])
        && call.icon == "run"
        && !call.ran
        && shell_line(call)
    {
        let mark = step.mark.or(call.mark.filter(|m| *m != StepMark::Waits));
        *call = Step { ran: true, mark, ..step };
        return;
    }
    if row.merge
        && let Some(Block::Step(prev)) = turn.blocks.last_mut()
        && prev.icon == step.icon
        && !prev.failed
    {
        prev.targets.extend(step.targets);
        return;
    }
    turn.blocks.push(Block::Step(step));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn row(json: serde_json::Value) -> Row {
        serde_json::from_value(json).expect("a row")
    }

    /// The wire's turn › lane › step rows fold into one turn: the lane names the task, the doer's words are the prose, and its
    /// tool calls and J4n's notes are kept as the steps behind the `▸ n steps` chip.
    #[test]
    fn rows_fold_into_a_turn() {
        let rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "list the files"}], "data": {"kind": "turn", "at_ms": 5}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "test", "model": "m", "state": "working"}})),
            // As the core's `rows.rs` makes them: a tool call is a doer's row with an icon, the words a doer's row without.
            row(serde_json::json!({"key": "s1", "cells": [{"text": "ls", "icon": "run"}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "s2", "cells": [{"text": "gate ✓", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "s3", "cells": [{"text": "Two files."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ];
        let turns = fold(&rows);
        assert_eq!(turns.len(), 1);
        let t = &turns[0];
        assert_eq!((t.task.as_str(), t.state, t.you.as_deref()), ("t1", RunState::Running, Some("list the files")));
        assert_eq!(t.steps, vec!["ls".to_string(), "gate ✓".to_string()]);
        assert_eq!(t.chips, vec!["▸ 2 steps".to_string()]);
        assert!(matches!(&words(t)[..], [Block::Text { text }] if text == "Two files."));
        assert!(matches!(&t.blocks[0], Block::Step(s) if s.icon == "run" && s.targets == ["ls"]), "the call is a step in its place: {:?}", t.blocks);
    }

    /// A turn's blocks without its steps: what the folded view draws.
    fn words(t: &Turn) -> Vec<&Block> {
        t.blocks.iter().filter(|b| !matches!(b, Block::Step(_))).collect()
    }

    fn steps_of<'a>(shown: &[Shown<'a>]) -> Vec<Vec<&'a Step>> {
        shown.iter().filter_map(|s| if let Shown::Steps(run) = s { Some(run.clone()) } else { None }).collect()
    }

    /// A running claude turn as the core sends it: reasoning, three reads with the Gate's allow and a rule's yes between them,
    /// a Bash call and the shell line it ran, an edit, the words, and the lane's live row.
    fn claude_turn(state: &str) -> Vec<Row> {
        let step = |key: &str, icon: &str, text: &str| row(serde_json::json!({"key": key, "cells": [{"text": text, "icon": icon}, {"text": ""}], "parent": "l", "by": "doer", "data": {"kind": "step"}}));
        let read = |key: &str, path: &str| {
            let mut r = step(key, "read", path);
            r.merge = true;
            r
        };
        let mut shell = step("s21", "run", "sleep 1; cargo build 2>&1 | tail -3");
        shell.cells.push(serde_json::from_value(serde_json::json!({"text": "", "icon": "done"})).expect("a cell"));
        shell.detail = ["   Compiling demo v0.1.0", "    Finished `dev` profile", "", "built"].iter().map(|l| serde_json::from_value(serde_json::json!({"text": l})).expect("a cell")).collect();
        vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "read, build, edit"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": state}})),
            step("s1", "think", "The user wants three files read.\nThen a build."),
            read("s2", "/p/README.md"),
            row(serde_json::json!({"key": "s3", "cells": [{"text": "allow read /p/Cargo.toml", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note", "verdict": "allow"}})),
            read("s4", "/p/Cargo.toml"),
            row(serde_json::json!({"key": "s5", "cells": [{"text": "allow Read: /p/src/main.rs?", "icon": "yes"}, {"text": "yes"}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            read("s6", "/p/src/main.rs"),
            step("s10", "run", "Build the project quietly"),
            row(serde_json::json!({"key": "s11", "cells": [{"text": "allow shell sleep 1; cargo build", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note", "verdict": "allow"}})),
            shell,
            step("s30", "edit", "/p/README.md"),
            row(serde_json::json!({"key": "s40", "cells": [{"text": "Built it and added the line."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "w:l", "cells": [{"text": "replying", "icon": "think"}, {"text": ""}, {"text": ""}, {"text": "1.2k tok"}, {"text": "4s"}], "parent": "l", "by": "doer", "data": {"kind": "step", "at_ms": 77}})),
        ]
    }

    /// Live, the steps stay in their place: reads one after another (the Gate's and a rule's marks between them fold) are one
    /// step, a Bash call is the command it ran with its output, and the lane's live row is what it does now, not a step.
    #[test]
    fn steps_stay_in_their_place_live() {
        let turn = &fold(&claude_turn("working"))[0];
        assert_eq!(turn.chips, vec!["▸ 10 steps".to_string()], "folded, every row but the live one counts as before");
        let shown_live = shown(turn, Feed::Live);
        let runs = steps_of(&shown_live);
        assert_eq!(runs.len(), 1, "{shown_live:?}");
        let icons: Vec<&str> = runs[0].iter().map(|s| s.icon.as_str()).collect();
        assert_eq!(icons, ["think", "read", "run", "edit"]);
        assert_eq!(runs[0][1].targets, ["/p/README.md", "/p/Cargo.toml", "/p/src/main.rs"], "three reads, one line");
        let ran = runs[0][2];
        assert!(ran.ran && !ran.failed && ran.targets == ["sleep 1; cargo build 2>&1 | tail -3"], "the call took the command it ran: {ran:?}");
        assert_eq!(ran.out.last().map(String::as_str), Some("built"));
        assert!(matches!(shown_live.last(), Some(Shown::Block(Block::Text { text })) if text == "Built it and added the line."));
        let tail = turn.tail.as_ref().expect("the live row");
        assert_eq!((tail.words().as_str(), tail.since_ms), ("writing the answer…", 77));
        let at_call = Tail { icon: "run".into(), text: "running cargo build".into(), since_ms: 0 };
        assert_eq!(at_call.words(), "running…", "the call's step names what runs");
        // folded: the words alone, as before
        let folded = shown(turn, Feed::Folded);
        assert!(matches!(&folded[..], [Shown::Block(Block::Text { .. })]), "{folded:?}");
    }

    /// A finished turn shows every step in its place; a step after the words starts a column of its own.
    #[test]
    fn a_finished_turn_shows_all_its_steps() {
        let mut rows = claude_turn("done");
        rows.pop();
        let more = |key: &str, icon: &str, text: &str| row(serde_json::json!({"key": key, "cells": [{"text": text, "icon": icon}], "parent": "l", "by": "doer", "data": {"kind": "step"}}));
        rows.insert(12, more("s31", "search", "fn main"));
        rows.insert(13, more("s32", "new", "/p/NOTES.md"));
        let turn = &fold(&rows)[0];
        assert!(turn.tail.is_none());
        let all = shown(turn, Feed::Live);
        let icons: Vec<Vec<&str>> = steps_of(&all).iter().map(|r| r.iter().map(|s| s.icon.as_str()).collect()).collect();
        assert_eq!(icons, [["think", "read", "run", "edit", "search", "new"]], "{all:?}");
        let mut rows = claude_turn("done");
        rows.pop();
        rows.push(more("s50", "run", "git status"));
        let turn = &fold(&rows)[0];
        let all = shown(turn, Feed::Live);
        assert!(matches!(&all[..], [Shown::Steps(a), Shown::Block(Block::Text { .. }), Shown::Steps(b)] if a.len() == 4 && b.len() == 1), "{all:?}");
    }

    /// The core's mark on a step: on the call when it can tell which, else on the shell line that ran, which fills in the call.
    /// A `no` cell with a number is the exit, not a mark; a yes stands where the bare `done` was.
    #[test]
    fn an_approval_is_a_mark_on_its_step() {
        let head = || {
            vec![
                row(serde_json::json!({"key": "t", "cells": [{"text": "build it"}], "data": {"kind": "turn"}})),
                row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": "done"}})),
            ]
        };
        let step = |key: &str, cells: serde_json::Value, out: &[&str]| {
            let detail: Vec<serde_json::Value> = out.iter().map(|l| serde_json::json!({"text": l})).collect();
            row(serde_json::json!({"key": key, "cells": cells, "detail": detail, "parent": "l", "by": "doer", "data": {"kind": "step", "task": "t1"}}))
        };
        let steps = |rows: &[Row]| -> Vec<Step> { fold(rows)[0].blocks.iter().filter_map(|b| if let Block::Step(s) = b { Some(s.clone()) } else { None }).collect() };
        // marked on the call, then the shell line with its `done`
        let mut rows = head();
        rows.push(step("c", serde_json::json!([{"text": "cargo build", "icon": "run"}, {"text": ""}, {"text": "you", "icon": "yes"}]), &[]));
        rows.push(step("s", serde_json::json!([{"text": "cargo build", "icon": "run"}, {"text": ""}, {"text": "", "icon": "done"}]), &["built"]));
        let got = steps(&rows);
        assert_eq!(got.len(), 1, "{got:?}");
        assert!(got[0].ran && !got[0].failed && got[0].mark == Some(StepMark::You) && got[0].key == "s", "{got:?}");
        // held for the shell line: the mark stands where its `done` was, and the line fills in the call
        let mut rows = head();
        rows.push(step("c", serde_json::json!([{"text": "cargo build", "icon": "run"}, {"text": ""}]), &[]));
        rows.push(step("s", serde_json::json!([{"text": "cargo build", "icon": "run"}, {"text": ""}, {"text": "allowed", "icon": "yes"}]), &[]));
        let got = steps(&rows);
        assert!(got.len() == 1 && got[0].ran && got[0].mark == Some(StepMark::Allowed), "{got:?}");
        // a failed line keeps its exit beside the mark
        let mut rows = head();
        rows.push(step("s", serde_json::json!([{"text": "cargo test", "icon": "run"}, {"text": ""}, {"text": "101", "icon": "no"}, {"text": "you", "icon": "yes"}]), &["a", "test x ... FAILED"]));
        let got = steps(&rows);
        assert!(got[0].ran && got[0].failed && got[0].exit == "101" && got[0].mark == Some(StepMark::You), "{got:?}");
        // refused: by you, by a rule
        let mut rows = head();
        rows.push(step("c", serde_json::json!([{"text": "git push", "icon": "run"}, {"text": ""}, {"text": "you", "icon": "no"}]), &[]));
        rows.push(step("d", serde_json::json!([{"text": "/etc/x", "icon": "edit"}, {"text": ""}, {"text": "denied", "icon": "no"}]), &[]));
        let got = steps(&rows);
        assert_eq!(got.iter().map(|s| (s.mark, s.failed, s.ran)).collect::<Vec<_>>(), [(Some(StepMark::YouRefused), false, false), (Some(StepMark::Denied), false, false)]);
        // an approval still open is a mark on the call it waits on; your yes says nothing more on the turn
        let mut rows = head();
        rows.push(step("c", serde_json::json!([{"text": "cargo build", "icon": "run"}, {"text": ""}]), &[]));
        rows.push(row(serde_json::json!({"key": "q", "cells": [{"text": "allow Bash: cargo build?", "icon": "ask"}], "parent": "l", "by": "doer", "data": {"kind": "step", "task": "t1"}})));
        assert_eq!(steps(&rows)[0].mark, Some(StepMark::Waits));
        // a question after a step that ended, or about something else, marks nothing
        let mut rows = head();
        rows.push(step("r", serde_json::json!([{"text": "/p/a.rs", "icon": "read"}, {"text": ""}, {"text": "", "icon": "done"}]), &[]));
        rows.push(row(serde_json::json!({"key": "q", "cells": [{"text": "allow Bash: cargo build?", "icon": "ask"}], "parent": "l", "by": "doer", "data": {"kind": "step", "task": "t1"}})));
        assert_eq!(steps(&rows)[0].mark, None);
        // a shell line never fills in a call that was refused
        let mut rows = head();
        rows.push(step("c", serde_json::json!([{"text": "git push", "icon": "run"}, {"text": ""}, {"text": "you", "icon": "no"}]), &[]));
        rows.push(step("s", serde_json::json!([{"text": "git status", "icon": "run"}, {"text": ""}, {"text": "", "icon": "done"}]), &["clean"]));
        let got = steps(&rows);
        assert_eq!(got.iter().map(|s| (s.key.as_str(), s.mark)).collect::<Vec<_>>(), [("c", Some(StepMark::YouRefused)), ("s", None)]);
    }

    /// A shell line that failed says its exit; a failed read is not joined with the reads after it.
    #[test]
    fn a_failed_step_says_so() {
        let rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "test it"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "codex", "state": "done"}})),
            row(serde_json::json!({"key": "a", "cells": [{"text": "cargo test", "icon": "run"}, {"text": ""}, {"text": "101", "icon": "no"}], "detail": [{"text": "test x ... FAILED"}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "b", "cells": [{"text": "/p/gone.rs", "icon": "read"}, {"text": ""}, {"text": "", "icon": "no"}], "detail": [{"text": "failed: no such file"}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "c", "cells": [{"text": "/p/a.rs", "icon": "read"}], "merge": true, "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ];
        let turn = &fold(&rows)[0];
        let steps: Vec<&Step> = turn.blocks.iter().filter_map(|b| if let Block::Step(s) = b { Some(s) } else { None }).collect();
        assert_eq!(steps.len(), 3, "{steps:?}");
        assert!(steps[0].failed && steps[0].exit == "101" && steps[0].out == ["test x ... FAILED"]);
        assert!(steps[1].failed && steps[2].targets == ["/p/a.rs"]);
    }

    /// The Gate's block and a question you answered (one the core did not put as a mark on its step) are said on the turn,
    /// in their place among the words; the Gate's allow and a question a rule answered fold into the steps.
    #[test]
    fn a_block_and_your_answer_are_rows_of_the_turn() {
        let rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "add a flag and push"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": "done"}})),
            row(serde_json::json!({"key": "q1", "cells": [{"text": "shell: git add -A && git commit -m flag", "icon": "yes"}, {"text": "yes"}], "parent": "l", "by": "doer", "data": {"kind": "step", "via": "human"}})),
            row(serde_json::json!({"key": "q2", "cells": [{"text": "shell: git push", "icon": "no"}, {"text": "no"}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "v1", "cells": [{"text": "allow shell ls", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note", "verdict": "allow", "target": "ls"}})),
            row(serde_json::json!({"key": "v2", "cells": [{"text": "block shell git push", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note", "verdict": "block", "verb": "shell", "target": "git push", "why": "push-is-yours: pushing is yours"}})),
            row(serde_json::json!({"key": "w", "cells": [{"text": "The push was refused."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ];
        let t = &fold(&rows)[0];
        assert!(
            matches!(&t.blocks[..], [
                Block::Verdict { no: false, said: a, line: l1, .. },
                Block::Verdict { no: true, said: b, line: l2, why, .. },
                Block::Text { .. },
            ] if a == "you said yes" && l1.starts_with("shell: git add") && b == "blocked" && l2 == "git push" && why == "push-is-yours: pushing is yours"),
            "{:?}",
            t.blocks
        );
        assert_eq!(t.chips, vec!["▸ 2 steps".to_string()], "the Gate's allow and the question it answered fold");
    }

    /// A verdict's line is one line, a commit message's paragraphs joined with `⏎`; your answer names the act, not the
    /// question's words again; the hold at the stop is said on the turn with its reason, not folded.
    #[test]
    fn a_verdict_is_one_line_naming_the_act_and_the_hold_is_said() {
        let rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "commit and push"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": "done"}})),
            row(serde_json::json!({"key": "v", "cells": [{"text": "block shell git commit", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note", "verdict": "block", "target": "git commit -m \"Add a flag\n\nPrints it.\" && git push", "why": "push-is-yours"}})),
            row(serde_json::json!({"key": "q", "cells": [{"text": "allow Bash: python3 -m unittest\n\nand more?", "icon": "yes"}, {"text": "yes"}], "parent": "l", "by": "doer", "data": {"kind": "step", "via": "human"}})),
            row(serde_json::json!({"key": "r", "cells": [{"text": "run curl -sI https://example.com/?", "icon": "no"}, {"text": "no"}], "parent": "l", "by": "doer", "data": {"kind": "step", "via": "human"}})),
            row(serde_json::json!({"key": "h", "cells": [{"text": "held at its stop: no test run since your last change shows exit 0", "icon": "notice"}], "parent": "l", "by": "core", "data": {"kind": "note"}})),
        ];
        let t = &fold(&rows)[0];
        let lines: Vec<(&str, &str, &str, bool)> = t
            .blocks
            .iter()
            .filter_map(|b| if let Block::Verdict { said, line, why, held, .. } = b { Some((said.as_str(), line.as_str(), why.as_str(), *held)) } else { None })
            .collect();
        assert_eq!(
            lines,
            [
                ("blocked", "git commit -m \"Add a flag ⏎ Prints it.\" && git push", "push-is-yours", false),
                ("you said yes", "allow Bash: python3 -m unittest ⏎ and more?", "", false),
                ("you refused", "run curl -sI https://example.com/", "", false),
                ("held at its stop", "", "no test run since your last change shows exit 0", true),
            ]
        );
        assert!(t.chips.is_empty(), "nothing of these folds: {:?}", t.chips);
    }

    /// J4n's words said before the line of the turn they hang from (settings changed before the chat's first line) are a J4n
    /// turn of their own before it, not J4n's answer to that line; a note said after the line stays its answer.
    #[test]
    fn notes_said_before_a_line_are_not_its_answer() {
        let rows = vec![
            row(serde_json::json!({"key": "s11", "cells": [{"text": ":undo"}], "data": {"kind": "turn", "at_ms": 5000}})),
            row(serde_json::json!({"key": "s12", "cells": [{"text": "lanes is auto (`:undo e1` takes it back)"}], "parent": "s11", "by": "core", "data": {"kind": "note", "at_ms": 1000}})),
            row(serde_json::json!({"key": "s13", "cells": [{"text": "lanes is wide"}], "parent": "s11", "by": "core", "data": {"kind": "note", "at_ms": 2000}})),
            row(serde_json::json!({"key": "s26", "cells": [{"text": "took back 1 change(s)"}], "parent": "s11", "by": "core", "data": {"kind": "note", "at_ms": 5100}})),
        ];
        let turns = fold(&rows);
        assert_eq!(turns.len(), 2, "{turns:?}");
        let (own, line) = (&turns[0], &turns[1]);
        assert_eq!((own.you.as_deref(), own.by.agent.as_str(), own.blocks.len()), (None, "J4n", 2));
        assert!(matches!(&line.blocks[..], [Block::Note { text }] if text == "took back 1 change(s)"), "{:?}", line.blocks);
        assert_eq!(line.you.as_deref(), Some(":undo"));
        // before any line, the notes are J4n's turn with no line of yours
        let alone = fold(&[
            row(serde_json::json!({"key": "s11", "cells": [{"text": ""}], "data": {"kind": "turn", "at_ms": 900}})),
            rows[1].clone(),
        ]);
        assert_eq!((alone.len(), alone[0].you.as_deref(), alone[0].by.agent.as_str(), alone[0].blocks.len()), (1, None, "J4n", 1));
    }

    /// A note J4n says while the chat is not in front (`:undo` run from Ctrl+K on the Settings page) is said in the status
    /// line too; on the chat, or at the first rows of a chat, it is not.
    #[test]
    fn a_note_said_off_the_chat_reaches_the_status_line() {
        let mut store = Store::default();
        store.shell.thread = "main".into();
        let turn = row(serde_json::json!({"key": "u", "cells": [{"text": ":undo"}], "data": {"kind": "turn"}}));
        let note = row(serde_json::json!({"key": "n", "cells": [{"text": "took back 1 change(s) (`:undo e2`)"}], "parent": "u", "by": "core", "data": {"kind": "note"}}));
        store.ui.surface = Surface::Settings;
        store.wire.chat.entry("main".into()).or_default().rows = vec![turn.clone(), note.clone()];
        from_chat_rows(&mut store, "main");
        assert!(store.shell.note.is_none(), "the chat's first rows are not news");
        let later = row(serde_json::json!({"key": "n2", "cells": [{"text": "lanes is wide"}], "parent": "u", "by": "core", "data": {"kind": "note"}}));
        store.wire.chat.get_mut("main").expect("rows").rows = vec![turn, note, later];
        from_chat_rows(&mut store, "main");
        assert_eq!(store.shell.note.as_ref().map(|n| n.text.as_str()), Some("lanes is wide"));
    }

    /// A line typed while a task works opens a turn of its own; the task's later rows (parented to its lane) stay with the
    /// turn that started it, so the new turn does not take the task's words and steps with no agent named.
    #[test]
    fn a_tasks_rows_stay_with_its_turn_after_a_later_line() {
        let rows = vec![
            row(serde_json::json!({"key": "s30", "cells": [{"text": "write notes.txt hello"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "t4", "cells": [], "parent": "s30", "data": {"kind": "lane", "task": "t4", "doer": "test", "state": "done"}})),
            row(serde_json::json!({"key": "t5", "cells": [{"text": "write notes.txt?"}], "parent": "t4", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "s39", "cells": [{"text": "run rm -rf build"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "s40", "cells": [{"text": "steered: run rm -rf build"}], "parent": "t4", "data": {"kind": "step"}})),
            row(serde_json::json!({"key": "s46", "cells": [{"text": "wrote notes"}], "parent": "t4", "by": "doer", "data": {"kind": "step"}})),
        ];
        let turns = fold(&rows);
        assert_eq!(turns.len(), 2);
        let (first, second) = (&turns[0], &turns[1]);
        assert_eq!((first.by.agent.as_str(), first.chips.clone()), ("test", vec!["▸ 2 steps".to_string()]));
        assert!(matches!(&first.blocks[..], [Block::Text { text }] if text == "wrote notes"), "{:?}", first.blocks);
        assert!(second.blocks.is_empty() && second.chips.is_empty() && second.by.agent.is_empty(), "{second:?}");
        // a line J4n answered itself, with a note and no lane, is J4n's, and its answer is read, not folded
        let own = fold(&[
            row(serde_json::json!({"key": "s108", "cells": [{"text": ":accounts"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "s109", "cells": [{"text": "opening accounts"}], "parent": "s108", "by": "core", "data": {"kind": "note"}})),
        ]);
        assert_eq!(own[0].by.agent.as_str(), "J4n");
        assert!(own[0].chips.is_empty() && matches!(&own[0].blocks[..], [Block::Note { text }] if text == "opening accounts"), "{:?}", own[0]);
        // the read of a line is J4n's words on the turn, before the doer's answer; a mark with an icon still folds
        let read = fold(&[
            row(serde_json::json!({"key": "u", "cells": [{"text": "what does the README say?"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "r", "cells": [{"text": "read as one · model:haiku 5.5 · 5.4s"}], "parent": "u", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "b", "cells": [{"text": "bound to claude", "icon": "session"}], "parent": "u", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "u", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": "done"}})),
            row(serde_json::json!({"key": "w", "cells": [{"text": "It says hello."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ]);
        let r = &read[0];
        assert!(matches!(&r.blocks[..], [Block::Note { text }, Block::Text { .. }] if text.starts_with("read as one")), "{:?}", r.blocks);
        assert_eq!((r.by.agent.as_str(), r.chips.clone()), ("claude", vec!["▸ 1 step".to_string()]));
        // under `orchestrate` the read is one `decide` row of cells (dry take 26): its words are said, not folded
        let grouped = fold(&[
            row(serde_json::json!({"key": "u", "cells": [{"text": "what does the README say?"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "r", "cells": [{"text": "read", "icon": "decide"}, {"text": "· claude"}, {"text": "answer"}, {"text": "5.8s"}, {"text": "$0.0042"}], "parent": "u", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "u", "data": {"kind": "lane", "task": "t1", "doer": "claude", "state": "done"}})),
            row(serde_json::json!({"key": "w", "cells": [{"text": "It says hello."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ]);
        let g = &grouped[0];
        assert!(matches!(&g.blocks[..], [Block::Note { text }, Block::Text { .. }] if text == "read · claude · answer · 5.8s · $0.0042"), "{:?}", g.blocks);
        assert!(g.chips.is_empty(), "{:?}", g.chips);
    }

    /// A lane's words come as puts of the same row as it grows: the turn is marked as changing when its words change, and
    /// keeps that moment when a put brings the same words again.
    #[test]
    fn a_growing_reply_marks_its_turn_as_changing() {
        let mut store = Store::default();
        let put = |words: &str| {
            vec![
                row(serde_json::json!({"key": "t", "cells": [{"text": "plan the trip"}], "data": {"kind": "turn"}})),
                row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "test", "state": "working"}})),
                row(serde_json::json!({"key": "w", "cells": [{"text": words}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
            ]
        };
        store.wire.chat.entry("main".into()).or_default().rows = put("Day one");
        from_chat_rows(&mut store, "main");
        let first = store.chats.by_id_mut("main").turns[0].changed_ms;
        assert!(first > 0, "a running turn with words is arriving");
        store.chats.by_id_mut("main").turns[0].changed_ms = 1;
        store.wire.chat.get_mut("main").expect("rows").rows = put("Day one");
        from_chat_rows(&mut store, "main");
        assert_eq!(store.chats.by_id_mut("main").turns[0].changed_ms, 1, "the same words: not changed");
        store.wire.chat.get_mut("main").expect("rows").rows = put("Day one, then the coast");
        from_chat_rows(&mut store, "main");
        assert!(store.chats.by_id_mut("main").turns[0].changed_ms > 1, "more words: changed now");
    }

    /// A turn with a doer's lane and the check's lane is the doer's, whichever came first; its cost is both lanes'; it takes
    /// its time from its task, and each doer keeps one colour in the order first seen.
    #[test]
    fn a_two_lane_turn_is_named_by_its_doer_and_timed_by_its_task() {
        let mut store = Store::default();
        store.wire.chat.entry("main".into()).or_default().rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "fix the test"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "c", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "k1", "doer": "check", "state": "done", "usd_micros": 10}})),
            row(serde_json::json!({"key": "l", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t1", "doer": "claude", "model": "sonnet", "state": "done", "usd_micros": 200}})),
            row(serde_json::json!({"key": "u", "cells": [{"text": "and the next"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "l2", "cells": [], "parent": "u", "data": {"kind": "lane", "task": "t2", "doer": "codex", "state": "done"}})),
        ];
        store.wire.tasks.rows = vec![row(serde_json::json!({"key": "t1", "cells": [], "data": {"id": "t1", "state": "done", "started_ms": 1000, "ended_ms": 4000}}))];
        from_chat_rows(&mut store, "main");
        crate::model::tasks::from_task_rows(&mut store);
        let turns = &store.chats.by_id_mut("main").turns;
        let t = &turns[0];
        assert_eq!((t.by.agent.as_str(), t.task.as_str(), t.usd_micros), ("claude", "t1", 210));
        assert_eq!((t.at_ms, t.took_ms), (1000, 3000));
        assert_eq!((t.by.slot, turns[1].by.slot), (1, 2), "first seen, first colour");
    }

    fn chats_row(id: &str) -> Row {
        row(serde_json::json!({"key": id, "cells": [{"text": id}], "data": {"chat": id, "state": "idle"}}))
    }

    /// The tabs follow J4n's list: its order, a chat it drops loses its tab, and the tab in front stays on its chat.
    #[test]
    fn the_tabs_follow_the_chats_list() {
        let mut store = Store::default();
        store.shell.thread = "main".into();
        store.wire.chats.rows = ["main", "a", "b", "c"].map(chats_row).to_vec();
        from_chats_rows(&mut store);
        store.ui.tab = 3;
        store.chats.by_id_mut("c").hint = "kept".into();
        store.wire.chats.rows = ["main", "c", "a"].map(chats_row).to_vec();
        from_chats_rows(&mut store);
        let ids: Vec<&str> = store.chats.list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!(ids, ["main", "c", "a"]);
        assert_eq!((store.ui.tab, store.chats.list[1].hint.as_str()), (1, "kept"));
        // A snapshot that leaves the connection's own thread out keeps its tab, first.
        store.wire.chats.rows = vec![chats_row("a")];
        from_chats_rows(&mut store);
        let ids: Vec<&str> = store.chats.list.iter().map(|c| c.id.as_str()).collect();
        assert_eq!((ids, store.ui.tab), (vec!["main", "a"], 1));
    }

    /// Two chats split the chat area of a 1600 × 900 window: the chats list's first snapshot names main alone, and the
    /// split's other chat is still the next one when a second chat comes. The split's other chat, brought to the
    /// front, changes sides with the one there.
    #[test]
    fn a_second_chat_splits_the_window_after_a_list_of_one() {
        let mut store = Store::default();
        store.shell.thread = "main".into();
        store.ui.panels.waiting.shown = true;
        store.wire.chats.rows = vec![chats_row("main")];
        from_chats_rows(&mut store);
        let one = crate::shell::layout::of(&store, 1600.0, 900.0);
        assert_eq!(one.panes, 1, "one chat, one pane");
        store.wire.chats.rows = ["main", "c1"].map(chats_row).to_vec();
        from_chats_rows(&mut store);
        assert_eq!((store.ui.tab, store.ui.split_tab), (0, 1));
        let two = crate::shell::layout::of(&store, 1600.0, 900.0);
        assert_eq!((two.chat_w, two.panes), (1136.0, 2));
        store.ui.front(1);
        assert_eq!((store.ui.tab, store.ui.split_tab), (1, 0), "the two change sides");
        // A new chat first in the list keeps both chats where they are shown.
        store.wire.chats.rows = ["main", "c2", "c1"].map(chats_row).to_vec();
        from_chats_rows(&mut store);
        let ids: Vec<&str> = store.chats.open(&store.ui.closed).map(|c| c.id.as_str()).collect();
        assert_eq!((ids[store.ui.tab], ids[store.ui.split_tab]), ("c1", "main"));
        // Split turned on again from the tab it showed: the next tab joins it.
        store.ui.split_tab = store.ui.tab;
        store.ui.other_tab(3);
        assert_ne!(store.ui.split_tab, store.ui.tab);
    }

    /// Every chat fixture loads, so a shot never shows a half-read file.
    #[test]
    fn every_chat_fixture_loads() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        let mut seen = 0;
        for entry in std::fs::read_dir(&dir).expect("fixtures/") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name.starts_with("chat-") && name.ends_with(".json") {
                let store = crate::source::fixture::load(&path).unwrap_or_else(|e| panic!("{e}"));
                assert!(!store.chats.list.is_empty(), "{name} has chats");
                seen += 1;
            }
        }
        assert!(seen > 0, "chat fixtures in {}", dir.display());
    }

    /// A plan row is the turn's card, with each part's chat and tasks; the rows of a part's task that worked in this thread
    /// are the card's (its steps under the part), not the turn's; the turn is the join's.
    #[test]
    fn a_plan_row_is_the_card_and_the_parts_rows_go_under_it() {
        let card = serde_json::json!({ "planner": { "doer": "claude", "model": "opus", "effort": "high", "ms": 31000, "usd": 0.31 }, "roadmap": ["api", "cli"], "tips": ["schema first"],
            "parts": [{ "id": "api", "doer": "claude", "model": "sonnet", "effort": "medium", "chat": "c1", "tasks": ["t4"] }, { "id": "cli", "doer": "pi", "model": "flash", "chat": "c2", "tasks": ["t5", "t9"] }],
            "join": { "doer": "claude", "model": "sonnet", "task": "t12" } });
        let rows = vec![
            row(serde_json::json!({"key": "t", "cells": [{"text": "build an api and a cli"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "p", "cells": [{"text": "plan · claude · opus · high", "icon": "round"}], "parent": "t", "by": "core", "data": {"kind": "plan", "plan_card": card}})),
            // the cli part, sent back, works again in this thread
            row(serde_json::json!({"key": "l9", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t9", "doer": "pi", "state": "working"}})),
            row(serde_json::json!({"key": "s1", "cells": [{"text": "go build ./cli", "icon": "run"}], "parent": "l9", "by": "doer", "data": {"kind": "step", "task": "t9"}})),
            row(serde_json::json!({"key": "s2", "cells": [{"text": "Built it."}], "parent": "l9", "by": "doer", "data": {"kind": "step", "task": "t9"}})),
            // a review of a part works in this thread too: the parts' work, not the turn's
            row(serde_json::json!({"key": "l20", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t20", "doer": "opencode", "state": "done"}})),
            row(serde_json::json!({"key": "s20", "cells": [{"text": "Looks fine."}], "parent": "l20", "by": "doer", "data": {"kind": "step", "task": "t20"}})),
            row(serde_json::json!({"key": "n1", "cells": [{"text": "c2 goes back to its item"}], "parent": "t", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "l12", "cells": [], "parent": "t", "data": {"kind": "lane", "task": "t12", "doer": "claude", "model": "sonnet", "state": "done"}})),
            row(serde_json::json!({"key": "s3", "cells": [{"text": "Both parts run together."}], "parent": "l12", "by": "doer", "data": {"kind": "step", "task": "t12"}})),
        ];
        let turns = fold(&rows);
        let t = &turns[0];
        let Some(Block::Plan(p)) = t.blocks.first() else { panic!("the card first: {:?}", t.blocks) };
        assert_eq!((p.planner.model.as_str(), p.took_ms, p.usd_micros, p.join_task.as_str()), ("opus", 31000, 310_000, "t12"));
        assert_eq!(p.parts[1].tasks, ["t5", "t9"]);
        assert_eq!((t.by.agent.as_str(), t.task.as_str(), t.state), ("claude", "t12", RunState::Done), "the turn is the join's");
        assert!(matches!(&words(t)[1..], [Block::Text { text }] if text == "Both parts run together."), "the part's words are its chat's: {:?}", t.blocks);
        assert_eq!(t.plan_notes, ["c2 goes back to its item"], "J4n's words on the parts are the card's");
        assert_eq!(t.part_steps["t9"].iter().map(|s| s.targets[0].as_str()).collect::<Vec<_>>(), ["go build ./cli"]);
        assert!(!p.stopped && PlanCard::of(&serde_json::json!({ "stopped": true })).stopped, "a stopped plan says so");
        assert!(!p.nothing && PlanCard::of(&serde_json::json!({ "join": { "nothing": true } })).nothing, "a join left with nothing says so");
        let mut chats = ChatsModel::default();
        chats.list.push(Chat { id: "main".into(), turns, ..Chat::default() });
        assert_eq!(chats.part_chats("main", 6), ["c1", "c2"]);
        assert_eq!(chats.part_chats("main", 1), ["c1"]);
    }
}
