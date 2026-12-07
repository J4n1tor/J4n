//! How a project is checked, asked once. The setting `check.mode` (`auto`, `deploy`, `off`) is set for this project by nobody, and the
//! project's notes name a command that is not the one J4n's own rows would run: the check of a change then ends not run, saying so, and
//! the first such end puts one card, and while it waits no other; one left unanswered is put again at the next such end. Code made the
//! guess (`ProjectFacts::check_hint`), never a model; the notes are the project's words and only a suggestion: only a person's answer is
//! written, as an edit of this project's settings (`:undo` takes it back). The card's fallback, when no one answers, writes nothing. A run
//! with no one to ask runs J4n's own detection and asks nothing.

use super::Front;
use crate::ask::Opt;
use crate::change::{Actor, Where};
use crate::proposal::{Draft, Edited, Step, StepOp};
use serde_json::json;
use std::sync::atomic::Ordering;

/// The start of what a check says when it is not run for want of an answer.
pub const UNDECIDED: &str = "how this project is checked is not set";
/// What the card asks.
pub const QUESTION: &str = "how is this project checked?";
/// How long the card waits for a person: it holds nothing while it does, so a turn's end while the operator is away still finds it.
const WAIT: std::time::Duration = std::time::Duration::from_secs(12 * 3600);
/// The id of the row a picked command is saved as: it sorts before every row of the packs.
pub const ROW: &str = "0-project";

/// A command the project's notes name as its check, where, and whether they say it is checked by deploying it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub argv: Vec<String>,
    pub path: String,
    pub line: usize,
    pub deploy: bool,
}

impl Hint {
    pub fn cmd(&self) -> String {
        self.argv.join(" ")
    }
}

/// What a check that is not run says: the notes' command, and what J4n's own rows would run (`None`: none applies).
pub fn undecided(hint: &Hint, detected: Option<&str>) -> String {
    let would = detected.map_or_else(|| "J4n finds no check of its own here".to_string(), |d| format!("J4n would run `{d}`"));
    format!("{UNDECIDED}: the notes name `{}` ({}:{}), {would}", hint.cmd(), hint.path, hint.line)
}

/// The command J4n's rows would run, read back from what [`undecided`] said.
fn detected(said: &str) -> Option<String> {
    said.rsplit_once("would run `").and_then(|(_, d)| d.strip_suffix('`')).map(String::from)
}

impl Front {
    /// The card, put once in a run: when a check of this thread ended not run for want of the answer, and a person is there.
    pub(super) fn check_how_step(&self, thread: &str) {
        if self.0.who.headless() || self.0.who.approves_all() || self.0.how_asked.load(Ordering::SeqCst) {
            return;
        }
        let book = self.0.tasks.book();
        let found = book.rows().into_iter().find(|r| {
            r.spec.doer == "check" && r.spec.thread.as_deref() == Some(thread) && r.state.is_terminal() && r.ended_ms.is_some_and(|t| t >= self.0.since_ms) && r.answer.as_deref().is_some_and(|a| a.starts_with(UNDECIDED))
        });
        let Some(row) = found else { return };
        let Some(hint) = self.0.cfg().card.as_ref().and_then(|c| c.check_hint()) else { return };
        if self.0.how_asked.swap(true, Ordering::SeqCst) {
            return;
        }
        let would = row.answer.as_deref().and_then(detected);
        let options = vec![
            Opt { id: "cmd".into(), label: format!("`{}` (from {}:{}): this project's check from now on", hint.cmd(), hint.path, hint.line), recommended: !hint.deploy, note: String::new() },
            Opt { id: "auto".into(), label: would.as_ref().map_or_else(|| "auto: what J4n finds, none here now".to_string(), |d| format!("auto: `{d}`, what J4n finds")), recommended: false, note: String::new() },
            Opt { id: "deploy".into(), label: "deploy: it is checked by deploying it; nothing runs here".into(), recommended: hint.deploy, note: String::new() },
            Opt { id: "off".into(), label: "off: no check runs here".into(), recommended: false, note: String::new() },
        ];
        self.write(thread, "check.how", Actor::Core, json!({ "task": row.id, "notes": hint.cmd(), "at": format!("{}:{}", hint.path, hint.line), "would": would, "asked": true }));
        let why = format!("the project's notes name `{}`, which is not the check J4n would run; until you pick, a change is not checked", hint.cmd());
        let a = super::hand::Asking { asker: "check", question: QUESTION, why: &why, line: &row.spec.goal, options: &options, words: false, wait: WAIT };
        let id = self.0.who.hands().put(&a);
        // the row waits off the screen's thread, and holds the front only while it looks: a front that closed takes nothing with it
        let (core, thread, end) = (std::sync::Arc::downgrade(&self.0), thread.to_string(), std::time::Instant::now() + WAIT);
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_millis(100));
            let Some(core) = core.upgrade() else { return };
            let front = Front(core);
            match front.0.who.hands().taken(&id, std::time::Instant::now() >= end) {
                None => continue,
                Some(Some(super::hand::Picked::Id(pick))) => return front.check_how_take(&thread, &pick, &hint),
                Some(_) => {
                    // nothing is saved, and the next check that is not run puts the card again
                    front.0.how_asked.store(false, Ordering::SeqCst);
                    front.write(&thread, "check.how", Actor::Core, json!({ "pick": null, "by": "fallback" }));
                    front.note(&thread, "how this project is checked stays unset: nothing was saved, and the next check that is not run asks again (Settings › Features: check.mode)", "dim");
                    return;
                }
            }
        });
    }

    /// Write the person's pick as an edit of this project's settings: the command as its own check row and `auto`, or the mode.
    fn check_how_take(&self, thread: &str, pick: &str, hint: &Hint) {
        let mode = if pick == "cmd" { "auto" } else { pick };
        let mut setting = toml::Table::new();
        setting.insert("value".into(), toml::Value::String(mode.into()));
        let mut steps = vec![Step { to: Where::User, file: Some("check.toml".into()), kind: "setting".into(), id: "check.mode".into(), op: StepOp::Set(setting) }];
        if pick == "cmd" {
            let mut row = toml::Table::new();
            row.insert("doc".into(), toml::Value::String(format!("the check the project's notes name ({}:{}), picked by you", hint.path, hint.line)));
            row.insert("files".into(), toml::Value::Array(vec![toml::Value::String(hint.path.clone())]));
            row.insert("argv".into(), toml::Value::Array(hint.argv.iter().cloned().map(toml::Value::String).collect()));
            steps.push(Step { to: Where::User, file: Some("checks/project.toml".into()), kind: "check".into(), id: ROW.into(), op: StepOp::Set(row) });
        }
        let title = if pick == "cmd" { format!("this project is checked with `{}`", hint.cmd()) } else { format!("check.mode: {mode}") };
        let draft = Draft { key: "check:how".into(), title, why: "the operator's own pick".into(), evidence: 1, steps, widens: Vec::new() };
        self.write(thread, "check.how", Actor::Operator, json!({ "pick": pick, "by": "you" }));
        match self.edit(draft) {
            Ok(Edited::Done { id, .. }) => self.note(thread, &format!("saved for this project: {} (`:undo {id}` takes it back)", if pick == "cmd" { format!("`{}` is its check", hint.cmd()) } else { format!("check.mode is {mode}") }), "dim"),
            Ok(Edited::Proposed { .. }) => self.note(thread, "the pick waits for your yes under Grow", "dim"),
            Err(why) => self.note(thread, &format!("the pick was not saved: {why}"), "warn"),
        }
    }
}
