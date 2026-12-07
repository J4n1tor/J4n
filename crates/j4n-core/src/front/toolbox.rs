//! The front's side of J4n's toolbox ([`crate::toolbox`]): each call names its task, the task its chat, and the call acts on that chat
//! only. A plan is the intake's plan with the doer's parts in place of a planner's answer, clamped and started as one; a switch is the
//! operator's `:switch` of the chat; a setting is an edit the operator can undo; a panel is opened in the app that shows the chat.

use super::look::{Decision, Looked};
use super::{Binding, Front};
use crate::change::Actor;
use crate::toolbox::Toolbox;
use serde_json::{Value as Json, json};
use std::collections::BTreeSet;

/// The most characters of one turn `history_read` gives back, and of a part's result.
const TURN_MAX: usize = 1200;
const RESULT_MAX: usize = 4000;
/// The settings, by their first word, that decide what J4n may do, where it reaches or what it may spend: never set by a doer.
const PERMITS: [&str; 16] = ["approval", "trust", "box", "wall", "keys", "doer", "tamper", "gate", "guard", "web", "kit", "offload", "reflexes", "route", "lane", "term"];
/// The same, one setting each: what leaves the machine, who may write, how much runs unattended.
const FENCED: [&str; 6] = ["qc.jev", "orchestrate.access", "orchestrate.writers", "parts.max", "plan.usd_line", "crew.envoys"];

/// A switch for one turn: the binding to go back to, and the tasks the chat had when it was made.
#[derive(Clone)]
pub(super) struct Once {
    back: Binding,
    to: String,
    before: BTreeSet<String>,
}

impl Toolbox for Front {
    fn call(&self, task: &str, name: &str, args: &Json, read_only: bool) -> Result<String, String> {
        let row = self.tasks().book().get(task).ok_or_else(|| format!("task {task} is not running"))?;
        let thread = row.spec.thread.clone().ok_or("this task is of no chat")?;
        if let Some(why) = crate::toolbox::refused(name, read_only || row.spec.tune.mode == crate::task::Mode::Read) {
            return Err(why);
        }
        let text = |k: &str| args.get(k).and_then(Json::as_str).map(str::trim).unwrap_or_default().to_string();
        match name {
            "history_search" => {
                let q = text("query");
                if q.is_empty() {
                    return Err("`history_search` needs a `query`".into());
                }
                let limit = args.get("limit").and_then(Json::as_u64).unwrap_or(8).clamp(1, 30) as usize;
                let search = self.0.cfg().search.clone().ok_or("the history is not searched here (no memory index)")?;
                let hits = search.search(&q, limit)?;
                Ok(if hits.is_empty() { format!("nothing in the history matches `{q}`") } else { hits.join("\n") })
            }
            "history_read" => {
                let of = Some(text("thread")).filter(|t| !t.is_empty()).unwrap_or_else(|| thread.clone());
                if of != thread && (self.chat(&of).is_none() || !self.reaches(task, &of)) {
                    return Err(format!("chat `{of}` is not one this task may read"));
                }
                let turns = args.get("turns").and_then(Json::as_u64).unwrap_or(4).clamp(1, 20) as usize;
                Ok(self.history_read(&of, turns))
            }
            "plan" => self.plan_call(&thread, &row.spec.goal, args),
            "part_status" => {
                let plan = self.0.keeper.as_ref().and_then(|k| k.plan(&thread)).unwrap_or_default();
                let parts: Vec<String> = plan.items.iter().filter(|i| i.chat).map(|i| format!("{}  {}  {}", i.id, i.state, crate::text::line(&i.goal, 120))).collect();
                Ok(if parts.is_empty() { "this chat has no plan of parts".into() } else { parts.join("\n") })
            }
            "part_result" => {
                let id = text("part");
                let plan = self.0.keeper.as_ref().and_then(|k| k.plan(&thread)).unwrap_or_default();
                let item = plan.items.iter().find(|i| i.id == id).ok_or_else(|| format!("this chat's plan has no part `{id}`"))?;
                let answer = (!item.task.is_empty()).then(|| self.tasks().book().get(&item.task).and_then(|r| r.answer)).flatten().unwrap_or_default();
                let result = if item.result.is_empty() { answer } else { item.result.clone() };
                Ok(format!("{} is {}\n{}", item.id, item.state, crate::text::clip(if result.is_empty() { "(no result yet)" } else { &result }, RESULT_MAX)))
            }
            "open" => {
                let panel = text("panel");
                if !["terminal", "browser", "tasks", "log", "usage", "settings", "logins"].contains(&panel.as_str()) {
                    return Err(format!("`{panel}` is no panel of the app"));
                }
                if !self.write(&thread, "app.open", Actor::Core, json!({ "panel": panel, "task": task })) {
                    return Err("the Log did not take it".into());
                }
                Ok(format!("the app shows the {panel} panel, where one is attached"))
            }
            "setting" => {
                let id = text("id");
                let value = args.get("value").cloned().unwrap_or(Json::Null);
                self.setting_call(&id, &value)
            }
            "switch" => self.switch_call(&thread, &text("doer"), &text("model"), &text("scope"), &row.spec.doer),
            other => Err(format!("`{other}` is not answered by the front")),
        }
    }
}

impl Front {
    /// The last `turns` turns of `thread` as the Log keeps them: the operator's lines, the answers, the notes; nothing private.
    fn history_read(&self, thread: &str, turns: usize) -> String {
        let from = self.turns_window(thread, turns).from;
        let mut out = Vec::new();
        for ev in self.0.log.read(from).filter(|e| e.thread.as_deref() == Some(thread) && e.class <= crate::schema::DataClass::Project) {
            let s = |k: &str| ev.data.get(k).and_then(Json::as_str).unwrap_or_default().trim().to_string();
            let line = match ev.kind.as_str() {
                "chat.say" => format!("operator: {}", s("text")),
                "task.settled" if !s("answer").is_empty() => format!("{} answered: {}", ev.task.as_deref().unwrap_or("a task"), s("answer")),
                "thread.bound" => format!("(runs on {} {})", s("doer"), s("model")),
                _ => continue,
            };
            out.push(crate::text::clip(&line, TURN_MAX));
        }
        if out.is_empty() { format!("chat {thread} has no turns yet") } else { out.join("\n") }
    }

    /// `plan`: the parts as a planner's answer, taken, clamped, shown and started as a planning turn's are. `line` is what the operator asked of the
    /// calling turn: the clamps read a brief against it (a destructive step only quoted text asked for is refused). A part of a plan plans no parts.
    fn plan_call(&self, thread: &str, line: &str, args: &Json) -> Result<String, String> {
        if self.chat(thread).is_some_and(|c| c.parent.is_some()) {
            return Err("this chat is a part of a plan: a part does its own work and starts no parts".into());
        }
        let parts = args.get("parts").and_then(Json::as_array).filter(|p| !p.is_empty()).ok_or("`plan` needs `parts`")?;
        let answer = json!({ "chats": parts, "main": args.get("keep").cloned().unwrap_or(json!("")) }).to_string();
        let by = self.binding(thread).map(|b| json!({ "doer": b.doer, "model": b.model.unwrap_or_default(), "by": "tool" })).unwrap_or(json!({ "by": "tool" }));
        self.write(thread, "intake.decided", Actor::Core, json!({ "pick": "plan", "by": "tool", "why": "the chat's doer planned the line with the tool plan" }));
        let looked = Looked { decision: Decision::Split, chats: Vec::new(), features: Vec::new(), why: String::new() };
        let after = self.split_with(thread, line, &looked, &self.catalogue(), true, Some((answer, by)));
        let plan = self.0.keeper.as_ref().and_then(|k| k.plan(thread)).unwrap_or_default();
        let started: Vec<String> = plan.items.iter().filter(|i| i.chat).map(|i| format!("{} ({})", i.id, i.state)).collect();
        let yours = match after {
            super::split::After::Send(Some(text)) => format!("\nYours to do now:\n{}", crate::text::clip(&text, 2000)),
            _ => String::new(),
        };
        // parts that write wait for the operator's yes under the word `orchestrate`: on a no they come back to this chat as its own work
        let (waits, writes): (Vec<String>, BTreeSet<String>) = self.0.splits.lock().unwrap_or_else(|e| e.into_inner()).get(thread).map(|h| (h.go.iter().map(|g| g.brief.id.clone()).collect(), h.go.iter().flat_map(|g| g.brief.writes.iter().cloned()).collect())).unwrap_or_default();
        // a file this doer makes that a waiting chat writes would keep that chat's work out of the folder once it starts
        let theirs = if writes.is_empty() { String::new() } else { format!(" Do not write the files they would write ({}) until the operator answers.", writes.into_iter().collect::<Vec<_>>().join(", ")) };
        let waiting = if waits.is_empty() { String::new() } else { format!(" Waiting for the operator's yes: {} (on a no they are yours).{theirs}", waits.join(", ")) };
        if started.is_empty() && waits.is_empty() {
            return Err(format!("no part started (the chat says why){yours}"));
        }
        let head = if started.is_empty() { "nothing started yet.".to_string() } else { format!("started: {}.", started.join(", ")) };
        Ok(format!("{head}{waiting} Their ends gather in this chat; ask part_status and part_result.{yours}"))
    }

    /// `setting`: as the app's Set, never a key, a secret or what decides what J4n may do; an edit that still widens is a proposal the operator accepts.
    fn setting_call(&self, id: &str, value: &Json) -> Result<String, String> {
        if id.split('.').any(|p| matches!(p, "key" | "keys" | "secret" | "secrets")) {
            return Err(format!("`{id}` holds or hands out a key: the operator sets it"));
        }
        // what decides what J4n may do, where it reaches or what it spends is never a doer's to change, in whatever pack it is
        if PERMITS.contains(&id.split('.').next().unwrap_or_default()) || FENCED.contains(&id) || id.split(['.', '_']).any(|w| w == "usd" || w == "cap") {
            return Err(format!("`{id}` decides what J4n may do: only the operator sets it (ask them with ask_operator)"));
        }
        if self.screen().tables.get::<crate::setting::SettingRow>(id).is_err() {
            return Err(format!("there is no setting `{id}`"));
        }
        self.set_setting_by(id, value, "the chat's doer, with the tool setting")
    }

    /// `switch`: the operator's `:switch` of the chat; `once` goes back after the next turn of the doer it switched to.
    fn switch_call(&self, thread: &str, doer: &str, model: &str, scope: &str, by: &str) -> Result<String, String> {
        if !matches!(scope, "chat" | "once") {
            return Err("the scope is `chat` or `once`".into());
        }
        if !self.0.doers.iter().any(|d| d.id() == doer) {
            return Err(format!("there is no doer `{doer}` ({})", self.0.doers.iter().map(|d| d.id().to_string()).collect::<Vec<_>>().join(", ")));
        }
        let back = self.binding(thread);
        let args: Vec<String> = [doer.to_string(), model.to_string()].into_iter().filter(|w| !w.is_empty()).collect();
        self.switch_by(thread, &args, Actor::Doer(by.to_string()))?;
        let now = self.binding(thread).map(|b| format!("{} {}", b.doer, b.model.unwrap_or_default())).unwrap_or_default();
        let mut once = self.0.once.lock().unwrap_or_else(|e| e.into_inner());
        match (scope, back) {
            ("once", Some(back)) => {
                let before = self.tasks().book().rows().into_iter().filter(|r| r.spec.thread.as_deref() == Some(thread)).map(|r| r.id).collect();
                let was = format!("{} {}", back.doer, back.model.clone().unwrap_or_default());
                once.insert(thread.to_string(), Once { back, to: doer.to_string(), before });
                Ok(format!("this chat's next turn runs on {}; then it goes back to {}", now.trim(), was.trim()))
            }
            _ => {
                once.remove(thread);
                Ok(format!("this chat runs on {} from its next turn", now.trim()))
            }
        }
    }

    /// A switch for one turn goes back once a turn of the doer it switched to has ended and nothing of the chat runs.
    pub(super) fn once_step(&self, thread: &str) {
        let Some(o) = self.0.once.lock().unwrap_or_else(|e| e.into_inner()).get(thread).cloned() else { return };
        let rows: Vec<_> = self.tasks().book().rows().into_iter().filter(|r| r.spec.thread.as_deref() == Some(thread)).collect();
        let open = self.tasks().book().open().iter().any(|r| r.spec.thread.as_deref() == Some(thread));
        let ran = rows.iter().any(|r| !o.before.contains(&r.id) && r.spec.doer == o.to && r.spec.role.as_deref() == Some("work"));
        if open || !ran {
            return;
        }
        self.0.once.lock().unwrap_or_else(|e| e.into_inner()).remove(thread);
        let args: Vec<String> = [Some(o.back.doer.clone()), o.back.model.clone()].into_iter().flatten().collect();
        if let Err(why) = self.switch(thread, &args) {
            self.note(thread, &format!("the one-turn switch could not go back: {why}"), "warn");
        }
    }
}

/// The front as the toolbox: a weak hold, so the doers that call it do not keep the front alive.
struct Weakly(std::sync::Weak<super::Core>);

impl Toolbox for Weakly {
    fn call(&self, task: &str, name: &str, args: &Json, read_only: bool) -> Result<String, String> {
        Toolbox::call(&Front(self.0.upgrade().ok_or("the front is gone")?), task, name, args, read_only)
    }
}

impl Front {
    /// The toolbox's calls are answered by this front from now on.
    pub fn with_toolbox(self, slot: &crate::toolbox::Slot) -> Front {
        slot.put(std::sync::Arc::new(Weakly(std::sync::Arc::downgrade(&self.0))));
        self
    }
}
