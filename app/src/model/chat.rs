//! The chats: the tabs (title, state, place) and each chat's turns, with the OPERATOR plan's items, the done-when line, the
//! live strip and a hold at the stop.

use super::{Keyed, Mark, ModelLabel, Place, RunState, Store};
use j4n_proto::{By, Row};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChatsModel {
    pub list: Vec<Chat>,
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
    /// The steps folded into chips: `▸ 9 steps`, `2 sites read`, `flights.csv in scratch`.
    pub chips: Vec<String>,
    /// The folded steps, one line each, shown when the `▸ n steps` chip is opened.
    pub steps: Vec<String>,
    /// New, §Data "OPERATOR items" and "Done when, open count": a line split into items, each checked at the stop.
    pub split: Option<Split>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Block {
    Text { text: String },
    Table { head: Vec<String>, rows: Vec<Vec<String>> },
    Code { text: String },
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
    store.ui.split_tab = index(store, &second).unwrap_or(store.ui.split_tab).min(count.saturating_sub(1));
}

/// The `chat` topic of one thread: turn › lane › step rows (4b-5 `data.kind`), folded into that chat's turns.
pub fn from_chat_rows(store: &mut Store, thread: &str) {
    let rows = store.wire.chat.get(thread).map(|k| k.rows.clone()).unwrap_or_default();
    let chat = store.chats.by_id_mut(thread);
    chat.turns = fold(&rows);
    chat.state = chat.turns.last().map(|t| t.state).unwrap_or_default();
}

fn kind(row: &Row) -> &str {
    row.data.as_ref().and_then(|d| d.get("kind")).and_then(|v| v.as_str()).unwrap_or("")
}

fn num(row: &Row, key: &str) -> u64 {
    row.data.as_ref().and_then(|d| d.get(key)).and_then(|v| v.as_u64()).unwrap_or(0)
}

fn word<'a>(row: &'a Row, key: &str) -> &'a str {
    row.data.as_ref().and_then(|d| d.get(key)).and_then(|v| v.as_str()).unwrap_or("")
}

/// Turn rows open a turn; a lane under it names the agent, model and state. The agent's own words (a doer's or a model's row
/// with no icon) are the prose; tool calls (a row with an icon: `edit`, `think`, `ask` …), J4n's notes and mail fold into the
/// step count, their lines kept for the `▸ n steps` chip. A row goes to the turn of its parent (turn › lane › step), not to the
/// turn last opened: a line typed while a task works (a steer, an answer) opens a turn of its own, and the task's later rows
/// still belong to the turn that started it. A row whose parent is not held goes to the last turn.
fn fold(rows: &[Row]) -> Vec<Turn> {
    let mut turns: Vec<Turn> = Vec::new();
    let mut steps: Vec<u32> = Vec::new();
    let mut owner: HashMap<&str, usize> = HashMap::new();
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
            continue;
        }
        let Some(at) = row.parent.as_deref().and_then(|p| owner.get(p).copied()).or(turns.len().checked_sub(1)) else { continue };
        let turn = &mut turns[at];
        match kind(row) {
            "lane" => {
                // New, §Data "Chat turn": `effort` and `place` on the lane; the core sends doer, model, state and cost.
                turn.by = ModelLabel { agent: word(row, "doer").to_string(), slot: 1, model: word(row, "model").to_string(), effort: String::new() };
                turn.task = word(row, "task").to_string();
                turn.state = RunState::of_word(word(row, "state"));
                turn.usd_micros = num(row, "usd_micros");
            }
            "step" | "message" | "note" => {
                let text = Keyed::first_cell(row);
                let words = row.cells.first().is_some_and(|c| c.icon.is_empty()) && kind(row) == "step";
                if words && matches!(row.by, By::Doer | By::Model) && !text.is_empty() {
                    turn.blocks.push(Block::Text { text: text.to_string() });
                } else {
                    steps[at] += 1;
                    if !text.is_empty() {
                        turn.steps.push(text.to_string());
                    }
                }
            }
            _ => continue,
        }
        owner.insert(row.key.as_str(), at);
    }
    for (turn, n) in turns.iter_mut().zip(steps) {
        // No lane, yet something said: J4n answered the line itself (a command's note).
        if turn.by.agent.is_empty() && (n > 0 || !turn.blocks.is_empty()) {
            turn.by.agent = "J4n".into();
        }
        if n > 0 {
            turn.chips.insert(0, format!("▸ {} step{}", n, if n == 1 { "" } else { "s" }));
        }
    }
    turns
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
            row(serde_json::json!({"key": "s2", "cells": [{"text": "gate ✓"}], "parent": "l", "by": "core", "data": {"kind": "note"}})),
            row(serde_json::json!({"key": "s3", "cells": [{"text": "Two files."}], "parent": "l", "by": "doer", "data": {"kind": "step"}})),
        ];
        let turns = fold(&rows);
        assert_eq!(turns.len(), 1);
        let t = &turns[0];
        assert_eq!((t.task.as_str(), t.state, t.you.as_deref()), ("t1", RunState::Running, Some("list the files")));
        assert_eq!(t.steps, vec!["ls".to_string(), "gate ✓".to_string()]);
        assert_eq!(t.chips, vec!["▸ 2 steps".to_string()]);
        assert!(matches!(&t.blocks[..], [Block::Text { text }] if text == "Two files."));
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
        // a line J4n answered itself, with a note and no lane, is J4n's
        let own = fold(&[
            row(serde_json::json!({"key": "s108", "cells": [{"text": ":accounts"}], "data": {"kind": "turn"}})),
            row(serde_json::json!({"key": "s109", "cells": [{"text": "opening accounts"}], "parent": "s108", "by": "core", "data": {"kind": "note"}})),
        ]);
        assert_eq!((own[0].by.agent.as_str(), own[0].chips.clone()), ("J4n", vec!["▸ 1 step".to_string()]));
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
}
