//! The way of working, asked when the read is unsure. Under `orchestrate` a plain line is read once (`look`); when the read is unsure which way fits
//! (today one case, read in the code: it said `split` and its model step named no parts, so no part was seen and Main would plan from nothing), one
//! short choice is put before any work starts: one lane, or split into chats, the read's way marked recommended with its reason, and the row
//! `custom` for the operator's own words. The question is the ask point `way` shown as a pick row (`hand`); its options are the point's.
//!
//! `orchestrate.way` `decide` takes the read's way with no question. A run with nobody to ask (no keyboard, `--approval full`) takes it too, and
//! the Log says so (`orchestrate.way`, `by`). No cost is shown: none of these ways has a measured price per line.

use super::{Front, Said};
use super::look::{Decision, Looked};
use super::phrase::{Cmd, Phrases};
use super::read::Read;
use super::split::After;
use crate::ask::Opt;
use crate::change::Actor;
use serde_json::json;

/// The ask point of the question.
pub const POINT: &str = "way";
/// The ways, as the point's options name them.
pub const ONE: &str = "one";
pub const SPLIT: &str = "split";
/// The ways the intake adds when it is unsure: a reply, or the action it proposed.
pub const ANSWER: &str = "answer";
pub const ACTION: &str = "action";
/// The ids of the readings the strong read offers for an unsure line (`meant1` …).
pub const MEANT: &str = "meant";

/// The commands the intake runs with no card: they only show, open or move between chats, and change nothing (with no words after them, but for these two).
const SAFE: [&str; 19] = ["shell", "usage", "context", "chats", "top", "config", "help", "new", "clear", "history", "pack", "status", "proposals", "plans", "library", "accounts", "roster", "providers", "chart"];
const SAFE_WITH_WORDS: [&str; 2] = ["help", "chart"];

/// Whether a command the intake read may run with no yes: one of [`SAFE`], with no words after it unless it is one of [`SAFE_WITH_WORDS`].
pub fn safe(cmd: &Cmd) -> bool {
    SAFE.contains(&cmd.name.as_str()) && (cmd.args.is_empty() || SAFE_WITH_WORDS.contains(&cmd.name.as_str()))
}

impl Front {
    /// The read is unsure of the way for `text` (`why`): the operator picks it, or the read's way (one lane) stands. Returns what goes to Main.
    pub(super) fn way(&self, thread: &str, text: &str, looked: Looked, why: &str) -> After {
        let reason = if looked.why.is_empty() { why.to_string() } else { format!("{why}: {}", looked.why) };
        let says = self.0.who.says().get(POINT).cloned().unwrap_or_default();
        let options: Vec<Opt> = [ONE, SPLIT].iter().map(|id| Opt { id: (*id).into(), label: says.get(*id).cloned().unwrap_or_else(|| (*id).into()), recommended: *id == ONE }).collect();
        let point = self.0.who.point(POINT).cloned();
        let nobody = self.0.who.headless() || self.0.who.approves_all();
        let (picked, by) = match point {
            _ if !self.0.cfg().orchestrate.way_ask => (None, "decide"),
            None => (None, "no question"),
            Some(_) if nobody => (None, "no operator"),
            Some(p) => {
                let wait = p.chain.iter().find_map(|s| s.after_ms).map_or(super::hand::WAIT, std::time::Duration::from_millis);
                let why = format!("unsure: {reason} · ⏎ takes the recommended, a digit picks, or type your own way");
                let a = super::hand::Asking { asker: "read", question: "how should this line be worked?", why: &why, line: text, options: &options, words: true, wait };
                match self.0.who.hands().ask_as(&a) {
                    Some(p) => (Some(p), "you"),
                    None => (None, "fallback"),
                }
            }
        };
        use super::hand::Picked;
        let (pick, words) = match &picked {
            Some(Picked::Id(id)) => (id.as_str(), None),
            Some(Picked::Words(w)) => (ONE, Some(w.as_str())),
            None => (ONE, None),
        };
        self.write(thread, "orchestrate.way", if by == "you" { Actor::Operator } else { Actor::Core }, json!({ "line": crate::text::clip(text, super::thread::CHAT_LINE), "ways": [ONE, SPLIT], "recommended": ONE, "pick": pick, "by": by, "why": reason, "words": words }));
        let head = match (pick, words) {
            (SPLIT, _) => "split into chats",
            (_, Some(_)) => "one lane, in your words",
            _ => "one lane",
        };
        let who = match by {
            "you" => "you picked it",
            "decide" => "the read's way (`orchestrate.way` decide)",
            "no operator" => "the read's way: nobody to ask",
            _ => "the read's way",
        };
        self.note(thread, &format!("way: {head} · {who}"), "dim");
        match (pick, words) {
            (SPLIT, _) => self.split(thread, text, &Looked { decision: Decision::Split, ..looked }, &self.catalogue()),
            (_, Some(w)) => After::Send(Some(format!("{text}\n\nHow to work it, in the operator's words: {w}"))),
            _ => After::Send(None),
        }
    }
}

impl Front {
    /// The command the intake read named, as code takes it: a command of this J4n with words it takes, never `:ask`. `None`: it is no such command.
    fn read_command(&self, read: &Read) -> Option<Cmd> {
        let (name, args) = read.action.as_ref()?;
        let line = format!(":{} {args}", name.trim().trim_start_matches([':', '/']));
        let cmd = self.0.phrases.parse(line.trim()).filter(|c| c.name != "ask")?;
        self.0.phrases.misuse(line.trim()).is_none().then_some(cmd)
    }

    /// A line the intake read as one of J4n's own commands: code checks the command; one that only shows runs at once, any other runs only on the
    /// operator's yes on a card that shows it, and a command that is none goes on as typed.
    pub(super) fn read_action(&self, thread: &str, text: &str, read: &Read) -> After {
        let Some(cmd) = self.read_command(read) else {
            let named = read.action.as_ref().map_or("none".to_string(), |(c, a)| format!("`:{}`", format!("{c} {a}").trim()));
            self.write(thread, "intake.decided", Actor::Core, json!({ "pick": "task", "by": "read", "why": format!("the read named {named}, which is no command here") }));
            self.note(thread, &format!("the read named {named}, which is no command of J4n here: it goes on as typed"), "dim");
            return After::Send(None);
        };
        let said = Phrases::said(&cmd);
        if safe(&cmd) {
            self.write(thread, "intake.decided", Actor::Core, json!({ "pick": "command", "by": "read", "command": said, "safe": true, "why": read.why }));
            self.note(thread, &format!("took this as `{said}`; to send it to the model as it is: `:ask {text}`"), "dim");
            return After::Done(self.command(thread, cmd));
        }
        // a command that changes something is the operator's to say: nobody here, nothing runs
        if self.0.who.headless() {
            self.write(thread, "intake.decided", Actor::Core, json!({ "pick": "command", "by": "read", "command": said, "safe": false, "answer": "nobody" }));
            self.note(thread, &format!("read as `{said}`, which changes things: not run, nobody is here to say yes · type `{said}` to run it"), "warn");
            return After::Done(Said::Nothing);
        }
        let (question, why) = (format!("run `{said}`?"), format!("the read took your line for this command, which changes things: it runs only on your yes · `:ask {text}` sends the line to the model as it is"));
        let a = super::hand::Asking { asker: "read", question: &question, why: &why, line: text, options: &[], words: false, wait: super::hand::WAIT };
        let yes = self.0.who.hands().ask_yes(&a);
        self.write(thread, "intake.decided", if yes { Actor::Operator } else { Actor::Core }, json!({ "pick": "command", "by": "read", "command": said, "safe": false, "answer": if yes { "yes" } else { "no" } }));
        if !yes {
            self.note(thread, &format!("not run: `{said}` · the line was not sent"), "dim");
            return After::Done(Said::Nothing);
        }
        self.note(thread, &format!("ran `{said}` on your yes"), "dim");
        After::Done(self.command(thread, cmd))
    }

    /// A line the intake read as too vague: one pick row before any work. Do it directly (recommended), plan it first, just answer, the action the read
    /// proposed, or the operator's own words. Nobody to ask, Esc, or no key: directly.
    pub(super) fn unsure(&self, thread: &str, text: &str, read: &Read) -> After {
        let cmd = self.read_command(read);
        // the strong read's own readings of the line, when it gave them, in place of the three ways
        let mut options: Vec<Opt> = if read.options.is_empty() {
            [(ONE, "do it directly"), (SPLIT, "plan it first"), (ANSWER, "just answer")].iter().map(|(id, label)| Opt { id: (*id).into(), label: (*label).into(), recommended: *id == ONE }).collect()
        } else {
            read.options.iter().enumerate().map(|(n, o)| Opt { id: format!("{MEANT}{}", n + 1), label: o.clone(), recommended: n == 0 }).collect()
        };
        if let Some(c) = &cmd {
            options.push(Opt { id: ACTION.into(), label: format!("run `{}`", Phrases::said(c)), recommended: false });
        }
        let (picked, by) = if self.0.who.headless() || self.0.who.approves_all() {
            (None, "no operator")
        } else {
            let why = format!("unsure: {} · ⏎ takes the first, a digit picks, or type what you mean", if read.why.is_empty() { "the read could not tell what the line asks" } else { &read.why });
            let a = super::hand::Asking { asker: "read", question: "what should J4n do with this line?", why: &why, line: text, options: &options, words: true, wait: super::hand::WAIT };
            match self.0.who.hands().ask_as(&a) {
                Some(p) => (Some(p), "you"),
                None => (None, "fallback"),
            }
        };
        use super::hand::Picked;
        let (pick, words) = match &picked {
            // a reading the strong read offered is the operator's words for the line
            Some(Picked::Id(id)) if id.starts_with(MEANT) => (ONE, options.iter().find(|o| &o.id == id).map(|o| o.label.as_str())),
            Some(Picked::Id(id)) => (id.as_str(), None),
            Some(Picked::Words(w)) => (ONE, Some(w.as_str())),
            None => (ONE, options.first().filter(|o| o.id.starts_with(MEANT)).map(|o| o.label.as_str())),
        };
        let ways: Vec<&str> = options.iter().map(|o| o.id.as_str()).collect();
        self.write(thread, "orchestrate.way", if by == "you" { Actor::Operator } else { Actor::Core }, json!({ "line": crate::text::clip(text, super::thread::CHAT_LINE), "ways": ways, "recommended": ONE, "pick": pick, "by": by, "why": read.why, "words": words, "intake": true }));
        match (pick, words, cmd) {
            (SPLIT, ..) => self.read_plan(thread, text, read),
            (ACTION, _, Some(c)) => {
                self.note(thread, &format!("ran `{}`: you picked it", Phrases::said(&c)), "dim");
                After::Done(self.command(thread, c))
            }
            (_, Some(w), _) => After::Send(Some(format!("{text}\n\nWhat the operator means, in their words: {w}"))),
            _ => After::Send(None),
        }
    }
}
