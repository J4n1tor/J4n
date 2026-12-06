//! The one switch: the setting `lanes`, which the start reads and `:lanes` says while J4n runs.
//! `:lanes auto` is a view of the setting as `:look` is of the theme: the operator's edit in their folder for this project, applied at
//! once and taken back by `:undo`. The switch changes at once.

use super::{Front, Said};
use crate::branch::{Class, Switch};
use crate::change::{Actor, Change};
use serde_json::json;

impl Front {
    /// What acts on its own now: the word `:lanes` last said, or the setting at the start.
    pub fn lanes_now(&self) -> Switch {
        self.0.lane.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or(self.0.cfg().lanes)
    }

    fn set_switch(&self, to: Switch) {
        *self.0.lane.lock().unwrap_or_else(|e| e.into_inner()) = Some(to);
    }

    /// `:lanes` says what each word does and which is on; `:lanes auto` turns it to that word.
    pub(super) fn lanes_said(&self, thread: &str, args: &[String]) -> Said {
        let (said, now) = (Said::Command("lanes".into()), self.lanes_now());
        let Some(word) = args.first() else {
            let all: Vec<String> = Switch::ALL.iter().map(|s| if *s == now { format!("[{}]", s.word()) } else { s.word().to_string() }).collect();
            let what = match now {
                Switch::Single => "a line is a task: no plan keeper, no branches",
                Switch::Auto => "the plan keeper is on; scouts and reviewers branch; the main lane is the only writer",
                Switch::Wide => "also pieces, written in held worktrees and merged one at a time",
                Switch::Orchestrate => "Main has a doer session of its own and works each line itself; a cheap look at each plain line can open chats (`orchestrate.look`), and the crew's seats, the envoys, the plan keeper and the messenger are on; each of those is `auto` and a value you set for it wins",
            };
            self.note(thread, &format!("lanes {} — {what}", all.join(" · ")), "dim");
            return said;
        };
        if super::lanewords::is_words(&args.join(" ")) {
            return self.lanes_words(thread, &args.join(" "), now);
        }
        let Some(to) = Switch::from_word(word) else {
            let words: Vec<&str> = Switch::ALL.iter().map(|s| s.word()).collect();
            return self.refuse(thread, format!("`{word}` is not a word of lanes: it is one of {}", words.join(", ")));
        };
        if to == now {
            return self.refuse(thread, format!("lanes is {word} already"));
        }
        match self.edit_setting("lanes", "lanes.toml", toml::Value::String(word.clone()), &format!("Lanes: {word}")) {
            Ok(back) => self.lanes_moved(thread, now, to, &format!("lanes is {word}{back}")),
            Err(why) => return self.refuse(thread, why),
        }
        said
    }

    /// What follows a change of the word, however it was said: the switch at once, the Log's `lanes.set` (the screen's chat list
    /// follows it), and what waits for a start or for the pack.
    fn lanes_moved(&self, thread: &str, from: Switch, to: Switch, words: &str) {
        self.set_switch(to);
        self.write(thread, "lanes.set", Actor::Operator, json!({ "from": from.word(), "to": to.word() }));
        // the Decider's chat point and the doers' tool `tell` are wired when J4n starts
        let wired = if to == Switch::Orchestrate && self.0.cfg().chats.screen && !self.0.cfg().chats.wired { " · ↻ the tools `tell`, `chat` and the envoy's, and the chat point of the Decider, wait for the next start" } else { "" };
        self.said_edit(thread, &format!("{words}{wired}"), "dim");
        if to != Switch::Single && !self.0.cfg().branches.allows(Class::Scout, to) {
            self.note(thread, "the pack `lanes` is off: the plan is kept, but no scout, reviewer or piece starts · Settings › Packs › lanes: ⏎ turns it on, from the next start", "warn");
        }
    }

    /// `:lanes orchestrate on claude sonnet`: the words compiled into the rows they say, written as one edit that one `:undo` takes
    /// back. Nothing runs to check them: the doers and their models are read from the tables.
    fn lanes_words(&self, thread: &str, text: &str, now: Switch) -> Said {
        use super::lanewords::{Catalog, Doer, Now, compile};
        use crate::change::Where;
        use crate::proposal::{Draft, Edited, Step, StepOp};
        let said = Said::Command("lanes".into());
        let screen = self.screen();
        let field = |id: &str, f: &str| screen.tables.raw("connector", id).and_then(|m| m.fields.get(f).cloned());
        let doers = self
            .0
            .doers
            .iter()
            .map(|d| d.id())
            .filter(|id| field(id, "is").and_then(|v| v.as_str().map(|s| s == "agent")).unwrap_or(false))
            .map(|id| {
                let roles: Vec<String> = field(id, "roles").and_then(|v| v.as_array().map(|a| a.iter().filter_map(|r| r.as_str().map(String::from)).collect())).unwrap_or_default();
                let mut models = self.setup_models(Some(id)).1;
                models.dedup();
                Doer { id: id.to_string(), work: roles.is_empty() || roles.iter().any(|r| r == "work"), models }
            })
            .collect();
        let live = |id: &str| self.0.live.word(id, "");
        let was = Now { lanes: now.word().into(), doer: live("lane.doer"), model: live("lane.model"), account: live("lane.account") };
        let c = match compile(text, &Catalog { doers }, &was) {
            Ok(c) => c,
            Err(why) => return self.refuse(thread, why),
        };
        let steps = c
            .changes
            .iter()
            .map(|(id, v)| {
                let op = if v.is_empty() { StepOp::Unset(vec!["value".into()]) } else { StepOp::Set(toml::Table::from_iter([("value".to_string(), toml::Value::String(v.clone()))])) };
                Step { to: Where::User, file: Some(if *id == "lanes" { "lanes.toml" } else { "lane.toml" }.into()), kind: "setting".into(), id: (*id).into(), op }
            })
            .collect();
        let title = format!("Lanes: {}", text.split_whitespace().collect::<Vec<_>>().join(" "));
        let draft = Draft { key: format!("setting:lanes:{text}"), title: title.clone(), why: "the operator's own edit".into(), evidence: 1, steps, widens: Vec::new() };
        let back = match self.edit(draft) {
            Ok(Edited::Done { id, .. }) => self.undo_words(&id, "lanes"),
            Ok(Edited::Proposed { id, .. }) => {
                self.note(thread, &format!("{title}: it widens what J4n may do · `:accept {id}`"), "dim");
                return said;
            }
            Err(why) => return self.refuse(thread, why),
        };
        let lane = |id: &str, empty: &str| c.to(id).map(|v| if v.is_empty() { empty.to_string() } else { v.to_string() });
        let mut words: Vec<String> = Vec::new();
        words.extend(lane("lanes", "single").map(|w| format!("lanes is {w}")));
        words.extend(lane("lane.doer", "none: the election chooses").map(|d| format!("the main lane's doer is {d}")));
        words.extend(lane("lane.model", "its default").map(|m| format!("its model {m}")));
        words.extend(c.notes.iter().cloned());
        let words = format!("{}{back}", words.join(" · "));
        match c.to("lanes").and_then(Switch::from_word) {
            Some(to) => self.lanes_moved(thread, now, to, &words),
            None => self.said_edit(thread, &words, "dim"),
        }
        if let Some(d) = c.to("lane.doer") {
            self.pick_said(d);
        }
        // a doer or a model said for the lane holds for a thread not bound yet; a bound Main keeps its session, as `:setup doer` leaves it
        let main = self.0.cfg().thread.clone();
        if (c.to("lane.doer").is_some() || c.to("lane.model").is_some()) && self.binding(&main).is_some() {
            let to = [live("lane.doer"), live("lane.model")].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
            if !to.is_empty() {
                self.note(thread, &format!("this chat keeps the doer it is on · `:switch {to}` moves it"), "dim");
            }
        }
        said
    }

    /// Changes taken back that were of the switch: it is what the layers below say again.
    pub(super) fn lanes_undone(&self, undone: &[Change]) {
        let screen = self.screen();
        let tables = &screen.tables;
        for c in undone.iter().filter(|c| c.target.kind == "setting" && c.target.id == "lanes") {
            let below = |f: &str| tables.field_below(c.target.layer, "setting", "lanes", f);
            if let Some(to) = c.after.as_ref().and_then(|t| t.get("value")).or_else(|| below("value")).or_else(|| below("default")).and_then(toml::Value::as_str).and_then(Switch::from_word) {
                self.set_switch(to);
            }
        }
    }
}
