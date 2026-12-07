//! Tasks (with the marks of what the stop made of each), the Log and Ctrl+K.

use super::{Keyed, Mark, ModelLabel, Place, RunState, Store};
use j4n_wire::Event;
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TasksModel {
    pub list: Vec<Task>,
    /// The rows of the `tasks` topic that are not tasks: the one switch, the plan and the branches, drawn above the groups.
    pub plan: Vec<PlanRow>,
    /// What the Tasks view shows now; a fixture may set it to open on a given state.
    pub view: TasksView,
}

/// The Tasks view's own state.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TasksView {
    /// Done's rows are listed (its chip on).
    pub done: bool,
    /// The task in focus, by id: `x` stops it, Enter opens it.
    pub selected: Option<String>,
    /// J4n's own helper tasks (reads of a line, cards, checks) are listed too, one line each (their chip on).
    pub helpers: bool,
}

impl Default for TasksView {
    fn default() -> TasksView {
        TasksView { done: true, selected: None, helpers: false }
    }
}

/// One task row: state dot, goal, model label, place, time, cost, mark.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: String,
    pub goal: String,
    /// One line the list shows: the operator's line that started it, never a prompt J4n wrote around it.
    pub title: String,
    /// J4n's own help (`read`, `ask`, `check`, `compact`); empty: the operator's work.
    pub helper: String,
    pub state: RunState,
    /// New, §Data "Tasks": `effort` (in `by`) and `place` on task rows.
    pub by: ModelLabel,
    pub place: Place,
    pub started_ms: u64,
    pub ended_ms: u64,
    pub spent_micros: u64,
    /// New, §Data "Marks" (OP3, OP4).
    pub mark: Option<Mark>,
    /// New, §Data "Done when, open count": `done`, `plan_left`, `plan_seen`.
    pub done_when: String,
    pub plan_left: u32,
    pub plan_seen: bool,
    /// The chat it belongs to.
    pub chat: String,
}

impl TasksModel {
    /// Tasks in the three groups of TK1: Running, Waiting on you, Done. J4n's helper tasks only while they are asked for.
    pub fn group(&self, group: TaskGroup) -> impl Iterator<Item = &Task> {
        self.list.iter().filter(move |t| TaskGroup::of(t.state) == group && (self.view.helpers || t.helper.is_empty()))
    }

    /// The groups as listed: Done only while its chip is on.
    pub fn listed(&self, group: TaskGroup) -> impl Iterator<Item = &Task> {
        self.group(group).filter(move |_| group != TaskGroup::Done || self.view.done)
    }

    /// How many of the tasks are J4n's helpers.
    pub fn helpers(&self) -> usize {
        self.list.iter().filter(|t| !t.helper.is_empty()).count()
    }
}

impl Task {
    /// The row's words: the title, else the goal's first line.
    pub fn line(&self) -> &str {
        if self.title.is_empty() { self.goal.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default() } else { &self.title }
    }

    /// A helper's one line: `read · haiku · 2.5s · $0.0003`.
    pub fn helper_words(&self, ms: u64) -> String {
        let model = self.by.model.rsplit('/').next().unwrap_or_default();
        let model = if model.is_empty() { self.by.agent.as_str() } else { model.strip_prefix("claude-").unwrap_or(model) };
        [self.helper.as_str(), model, &crate::parts::age(ms), &crate::parts::usd(self.spent_micros)].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" · ")
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TaskGroup {
    Running,
    Waiting,
    Done,
}

impl TaskGroup {
    pub fn of(state: RunState) -> TaskGroup {
        match state {
            RunState::Running | RunState::Cooling | RunState::Idle => TaskGroup::Running,
            RunState::Waiting => TaskGroup::Waiting,
            RunState::Done | RunState::Failed | RunState::Stopped => TaskGroup::Done,
        }
    }
}

/// The Log: one line per event.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogModel {
    pub events: Vec<LogRow>,
    pub view: LogView,
}

/// The Log view's own state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogView {
    /// The kind chip that is on: a family (`gate`, the words before the first dot), or empty for all.
    pub kind: String,
    /// The words `/` finds: in the text, the kind, the task or the seq.
    pub find: String,
    /// The row in focus, by seq.
    pub selected: Option<u64>,
    /// The row whose raw `data` is open under it, by seq.
    pub open: Option<u64>,
}

impl LogRow {
    /// The kind's family, the chip it falls under: `gate.ask` → `gate`.
    pub fn family(&self) -> &str {
        self.kind.split('.').next().unwrap_or("")
    }

    /// Whether the row passes the chip and the find.
    pub fn shows(&self, view: &LogView) -> bool {
        if !view.kind.is_empty() && self.family() != view.kind {
            return false;
        }
        let find = view.find.trim().to_lowercase();
        find.is_empty()
            || find.split_whitespace().all(|w| {
                self.text.to_lowercase().contains(w) || self.kind.to_lowercase().contains(w) || self.task.to_lowercase() == w || self.seq.to_string() == w
            })
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LogRow {
    pub seq: u64,
    pub at_ms: u64,
    pub kind: String,
    pub text: String,
    pub task: String,
    /// The raw `data`, opened in mono under the row.
    pub data: Option<Json>,
}

/// Ctrl+K: K1 goes and does, K2 asks J4n in a sentence.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteModel {
    /// The commands of K1's Do group: a fixture's, or live the core's catalogue, the binding `commands:all`
    /// ([`commands_from_rows`], read on a connection of its own as a connection holds one `bind`).
    pub commands: Vec<Command>,
    /// Sentences J4n was asked before (K2), newest last.
    pub asked: Vec<String>,
    pub view: PaletteView,
}

/// Ctrl+K's own state.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PaletteView {
    /// K2 (ask J4n in a sentence) instead of K1 (go and do); Tab switches.
    pub ask: bool,
    /// The words in the field when it opens (a fixture's state).
    pub query: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Command {
    /// `go`, `do`, `chat`, `setting`.
    pub group: String,
    pub name: String,
    /// What it runs (a command name for `run`, a chat id, a setting key).
    pub run: String,
    pub keys: String,
}

/// The binding `commands:all`: a row per command of the packs that are on (key: its name; cells: `:name`, its arguments,
/// what it does, its stability). K1 names each by what it does, to its first clause, and runs it by name.
pub fn commands_from_rows(rows: &[j4n_proto::Row]) -> Vec<Command> {
    rows.iter()
        .filter(|r| !r.key.is_empty())
        .map(|r| {
            let doc = r.cells.get(2).map(|c| c.text.trim()).unwrap_or("");
            let cut = [": ", ". ", "; ", " (", " — "].iter().filter_map(|m| doc.find(m)).min().unwrap_or(doc.len());
            let name = doc[..cut].trim_end_matches('.').trim();
            Command { group: "do".into(), name: if name.is_empty() { r.key.clone() } else { name.to_string() }, run: r.key.clone(), keys: String::new() }
        })
        .collect()
}

/// A row of the `tasks` topic that is not a task: the one switch (`switch:lanes`), a plan item or a branch, which the core sends
/// keyed `<kind>:…` and with no `data`. Read as a task it was drawn as one running since 1970.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanRow {
    pub key: String,
    /// Its first cell: `switch`, `plan`, a branch's mark.
    pub head: String,
    /// The other cells with words: for the switch its word, then what it turns on and the needs.
    pub words: Vec<String>,
    pub actions: Vec<PlanAct>,
    pub parent: Option<String>,
}

/// An action the core offers on a [`PlanRow`]: its key (`enter`, `u`), what it does, and the intent it sends.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlanAct {
    pub key: String,
    pub label: String,
    pub intent: Json,
}

impl PlanRow {
    /// The row's words as drawn. The one switch's `1 unmet` names what is unmet, from the packs' needs, so the row says what
    /// to do without the needs card: `needs: lanes needs the quick look and Main · look crew envoys`.
    pub fn words_with(&self, needs: &[String]) -> String {
        let words = self.words.join(" · ");
        if self.head != "switch" || needs.is_empty() {
            return words;
        }
        let count = |w: &str| w.strip_suffix(" unmet").is_some_and(|n| n.parse::<usize>().is_ok());
        words.split(" · ").map(|w| if count(w) { format!("unmet: {}", needs.join("; ")) } else { w.to_string() }).collect::<Vec<_>>().join(" · ")
    }

    /// A row of the topic is a task when it carries `data` or a key with no kind before a colon.
    pub fn of(row: &j4n_proto::Row) -> Option<PlanRow> {
        if row.data.is_some() || !row.key.contains(':') {
            return None;
        }
        let mut cells = row.cells.iter().map(|c| c.text.trim().to_string()).filter(|t| !t.is_empty());
        let head = cells.next().unwrap_or_default();
        let actions = row
            .actions
            .iter()
            .map(|a| PlanAct { key: a.key.clone(), label: a.label.clone(), intent: serde_json::to_value(&a.intent).unwrap_or_default() })
            .collect();
        Some(PlanRow { key: row.key.clone(), head, words: cells.collect(), actions, parent: row.parent.clone() })
    }
}

/// The `tasks` topic: `data` id, state, doer, model, goal, thread, spent_micros, listed_micros, started_ms, ended_ms (4b-5); the
/// rows that are not tasks go to [`TasksModel::plan`].
pub fn from_task_rows(store: &mut Store) {
    store.tasks.plan = store.wire.tasks.rows.iter().filter_map(PlanRow::of).collect();
    store.tasks.list = store
        .wire
        .tasks
        .rows
        .iter()
        .filter(|row| PlanRow::of(row).is_none())
        .map(|row| {
            let d = row.data.clone().unwrap_or_default();
            let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
            let n = |k: &str| d.get(k).and_then(|v| v.as_u64()).unwrap_or(0);
            Task {
                id: if s("id").is_empty() { row.key.clone() } else { s("id") },
                goal: if s("goal").is_empty() { Keyed::first_cell(row).to_string() } else { s("goal") },
                title: s("title"),
                helper: s("helper"),
                state: RunState::of_word(&s("state")),
                chat: s("thread"),
                // New, §Data "Tasks": `place`, not sent yet.
                by: ModelLabel { agent: s("doer"), slot: 1, model: s("model"), effort: s("effort"), runs: super::Runs::of(&d["runs"]) },
                started_ms: n("started_ms"),
                ended_ms: n("ended_ms"),
                spent_micros: n("spent_micros"),
                ..Task::default()
            }
        })
        .collect();
    super::chat::join(store);
}

/// The most Log events the app keeps.
pub const LOG_CAP: usize = 2000;

/// The `log` topic's events, at most the last [`LOG_CAP`] kept. An event at or before the last one held is one the Log already
/// gave (a resent batch): it is not added twice.
/// How old an `app.open` may be and still open its panel.
const OPEN_FRESH_MS: u64 = 30_000;

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// The panel or the page a doer's `open` names.
pub fn opened(store: &mut Store, panel: &str) {
    use crate::model::panels::Panel;
    match panel {
        "terminal" => store.show_panel(Panel::Terminal),
        "browser" => store.show_panel(Panel::Browser),
        "tasks" => store.show_panel(Panel::Tasks),
        "log" => store.show_panel(Panel::Log),
        "usage" => store.ui.surface = crate::model::Surface::Usage,
        "settings" => store.ui.surface = crate::model::Surface::Settings,
        "logins" => store.ui.surface = crate::model::Surface::Connect,
        _ => {}
    }
}

pub fn from_events(store: &mut Store, events: &[Event]) {
    let mut last = store.log.events.last().map(|e| e.seq);
    for e in events {
        if last.is_some_and(|l| e.seq <= l) {
            continue;
        }
        last = Some(e.seq);
        // a doer opened a panel for the operator to see (J4n's tool `open`); one replayed after a reconnect is not opened again
        if e.kind == "app.open" && now_ms().saturating_sub(e.at_ms) < OPEN_FRESH_MS {
            opened(store, e.data.as_ref().and_then(|d| d["panel"].as_str()).unwrap_or_default());
        }
        let text = e.data.as_ref().and_then(|d| d.get("text").or_else(|| d.get("line"))).and_then(|v| v.as_str()).unwrap_or("");
        store.log.events.push(LogRow {
            seq: e.seq,
            at_ms: e.at_ms,
            kind: e.kind.clone(),
            text: text.to_string(),
            task: e.task.clone(),
            data: e.data.clone(),
        });
    }
    let over = store.log.events.len().saturating_sub(LOG_CAP);
    store.log.events.drain(..over);
}

#[cfg(test)]
mod tests {
    /// A doer's `open` shows its panel, and a page's `open` goes to the page.
    #[test]
    fn a_doers_open_shows_the_panel_it_names() {
        let mut s = crate::model::Store::default();
        super::opened(&mut s, "settings");
        assert_eq!(s.ui.surface, crate::model::Surface::Settings);
        super::opened(&mut s, "logins");
        assert_eq!(s.ui.surface, crate::model::Surface::Connect);
    }

    /// Live, K1's Do group is the core's commands: each named by what it does, to its first clause, and run by its name.
    #[test]
    fn the_cores_commands_fill_k1s_do_group() {
        let row = |key: &str, doc: &str| -> j4n_proto::Row {
            serde_json::from_value(serde_json::json!({"key": key, "cells": [{"text": format!(":{key}")}, {"text": ""}, {"text": doc}]})).expect("a row")
        };
        let got = super::commands_from_rows(&[row("accounts", "Show the accounts: whose login each is."), row("undo", "Undo the last change."), row("bare", "")]);
        let seen: Vec<(&str, &str, &str)> = got.iter().map(|c| (c.group.as_str(), c.name.as_str(), c.run.as_str())).collect();
        assert_eq!(seen, vec![("do", "Show the accounts", "accounts"), ("do", "Undo the last change", "undo"), ("do", "bare", "bare")]);
    }

    use super::*;

    /// The one switch comes on the `tasks` topic with no `data`: it is the switch, with its words and its keys, not a task.
    #[test]
    fn the_switch_row_is_not_a_task() {
        let mut s = Store::default();
        s.wire.tasks.rows = vec![
            serde_json::from_value(serde_json::json!({"key": "switch:lanes", "cells": [{"text": "switch"}, {"text": "orchestrate"}, {"text": ""}, {"text": "2 unmet · look crew envoys"}], "actions": [{"key": "enter", "label": "turn orchestrate off", "intent": {"intent": "set", "kind": "setting", "id": "lanes", "field": "value", "value": "single"}}, {"key": "u", "label": "undo", "intent": {"intent": "run", "command": "undo", "args": ["e3"]}}]})).expect("a row"),
            serde_json::from_value(serde_json::json!({"key": "t1", "cells": [], "data": {"id": "t1", "state": "running", "goal": "write it"}})).expect("a row"),
        ];
        from_task_rows(&mut s);
        assert_eq!(s.tasks.list.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(), ["t1"]);
        let p = &s.tasks.plan[0];
        assert_eq!((p.head.as_str(), p.words.clone()), ("switch", vec!["orchestrate".to_string(), "2 unmet · look crew envoys".to_string()]));
        // the count names what is unmet, from the packs' needs; with none known it stays the count
        let needs = ["lanes needs the quick look and Main".to_string(), "the key of light is not set".to_string()];
        assert_eq!(p.words_with(&needs), "orchestrate · unmet: lanes needs the quick look and Main; the key of light is not set · look crew envoys");
        assert_eq!(p.words_with(&[]), "orchestrate · 2 unmet · look crew envoys");
        assert_eq!(p.actions.iter().map(|a| (a.key.as_str(), a.label.as_str())).collect::<Vec<_>>(), [("enter", "turn orchestrate off"), ("u", "undo")]);
        let sent = crate::screens::tasks::client_of(&p.actions[0].intent);
        assert!(matches!(sent, Some(j4n_wire::Client::Set { ref name, ref value, .. }) if name == "lanes" && value == "single"), "{sent:?}");
    }

    /// J4n's own reads are not listed with the operator's work until asked for, and then as one line; a task is called by its title,
    /// never by the prompt J4n wrote around the line.
    #[test]
    fn helpers_are_counted_and_listed_on_request_and_a_row_is_its_title() {
        let mut s = Store::default();
        s.wire.tasks.rows = vec![
            serde_json::from_value(serde_json::json!({"key": "t1", "cells": [], "data": {"id": "t1", "state": "done", "goal": "You sort one line the operator typed into J4n…", "title": "run the script", "role": "look", "helper": "read", "doer": "claude", "model": "claude-haiku-5-5", "spent_micros": 300, "started_ms": 1000, "ended_ms": 3500}})).expect("a row"),
            serde_json::from_value(serde_json::json!({"key": "t2", "cells": [], "data": {"id": "t2", "state": "running", "goal": "## part\nwrite the board\n\n## checks\n…", "title": "part", "role": "work", "doer": "claude", "model": "sonnet", "effort": "high"}})).expect("a row"),
        ];
        from_task_rows(&mut s);
        let shown = |s: &Store| [TaskGroup::Running, TaskGroup::Waiting, TaskGroup::Done].iter().flat_map(|g| s.tasks.group(*g).map(|t| t.id.clone()).collect::<Vec<_>>()).collect::<Vec<_>>();
        assert_eq!((shown(&s), s.tasks.helpers()), (vec!["t2".to_string()], 1));
        s.tasks.view.helpers = true;
        assert_eq!(shown(&s), ["t2", "t1"]);
        let (read, work) = (&s.tasks.list[0], &s.tasks.list[1]);
        assert_eq!((read.line(), read.helper_words(2500).as_str()), ("run the script", "read · haiku-5-5 · 2s · <$0.01"));
        assert_eq!((work.line(), work.by.effort.as_str()), ("part", "high"));
    }

    fn ev(seq: u64) -> Event {
        Event { seq, kind: "task.note".into(), ..Event::default() }
    }

    /// A batch resent after a reconnect adds only the events not held yet.
    #[test]
    fn a_resent_batch_is_not_added_twice() {
        let mut store = Store::default();
        from_events(&mut store, &(1..=5).map(ev).collect::<Vec<_>>());
        from_events(&mut store, &(3..=8).map(ev).collect::<Vec<_>>());
        let seqs: Vec<u64> = store.log.events.iter().map(|e| e.seq).collect();
        assert_eq!(seqs, (1..=8).collect::<Vec<_>>());
    }
}
