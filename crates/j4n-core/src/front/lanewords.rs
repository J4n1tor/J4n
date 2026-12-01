//! The lane written as words: `orchestrate on claude sonnet` is the rows `lanes`, `lane.doer` and `lane.model`, compiled by
//! exact grammar over the tables. Pure: no model, no Decider, no probe and no program runs; a line that cannot be mapped is
//! refused with the reason, and the rows stay the truth.

use super::models::{Resolved, resolve};
use crate::branch::Switch;

/// The kinds the read of a line gives: what a `when` part could name.
pub const KINDS: [&str; 3] = ["answer", "one", "split"];

/// A doer the words may name: its id, whether it is for work, and the models it is known to have (none: no list kept).
#[derive(Debug, Clone, Default)]
pub struct Doer {
    pub id: String,
    pub work: bool,
    pub models: Vec<String>,
}

/// What the words are checked against, read from the tables beforehand.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub doers: Vec<Doer>,
}

/// The rows as they hold now (empty: unset).
#[derive(Debug, Clone, Default)]
pub struct Now {
    pub lanes: String,
    pub doer: String,
    pub model: String,
    pub account: String,
}

/// The rows the words change, each to its new value (empty: unset), in the order `lanes`, `lane.doer`, `lane.model`,
/// `lane.account`, and what the compile has to say beside them.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Compiled {
    pub changes: Vec<(&'static str, String)>,
    pub notes: Vec<String>,
}

impl Compiled {
    /// The new value of `id`, when the words change it.
    pub fn to(&self, id: &str) -> Option<&str> {
        self.changes.iter().find(|(k, _)| *k == id).map(|(_, v)| v.as_str())
    }
}

/// Whether `text` is more than one mode word: what `:lanes` compiles rather than sets.
pub fn is_words(text: &str) -> bool {
    text.contains(';') || text.split_whitespace().nth(1).is_some()
}

/// `<mode> [on <doer> [<model words>]]` as the rows it says; a part after `;` is recognised only to be refused.
pub fn compile(text: &str, cat: &Catalog, now: &Now) -> Result<Compiled, String> {
    let parts: Vec<Vec<&str>> = text.split(';').map(|p| p.split_whitespace().collect()).collect();
    // a `when`, after `;` or not, is refused before anything else is read: it would otherwise pass for a model's words
    if let Some((ws, at)) = parts.iter().find_map(|ws| ws.iter().position(|w| *w == "when").map(|at| (ws, at))) {
        let kind = ws[at + 1..].join(" ");
        return Err(match kind.as_str() {
            "" => format!("`when` names no kind: the read gives {}", KINDS.join(", ")),
            k if !KINDS.contains(&k) => format!("`{k}` is not a kind the read gives: it gives {}", KINDS.join(", ")),
            _ => NOT_BUILT.into(),
        });
    }
    if let Some(part) = parts.iter().skip(1).find(|ws| !ws.is_empty()) {
        return Err(format!("`{}`: a part after `;` is `<doer> [model] when <kind>`", part.join(" ")));
    }
    let modes = Switch::ALL.map(|s| s.word()).join(", ");
    let Some((mode, rest)) = parts[0].split_first() else { return Err(format!("say the mode first: one of {modes}")) };
    let Some(switch) = Switch::from_word(mode) else { return Err(format!("`{mode}` is not a mode: the words start with one of {modes}")) };
    let (doer, model, mut notes) = match rest {
        [] => (String::new(), String::new(), Vec::new()),
        ["on", named @ ..] => doer_and_model(named, cat)?,
        _ => return Err(format!("after `{mode}` comes `on <doer> [model]`, not `{}`", rest.join(" "))),
    };
    let mut changes = Vec::new();
    if switch.word() != now.lanes {
        changes.push(("lanes", switch.word().to_string()));
    }
    if doer != now.doer {
        changes.push(("lane.doer", doer.clone()));
    }
    if model != now.model {
        changes.push(("lane.model", model));
    }
    // an account is one doer's: a lane on another doer runs as that doer's own sign-in
    if doer != now.doer && !now.account.is_empty() {
        changes.push(("lane.account", String::new()));
        notes.push(format!("lane.account {} was {}'s: it is unset", now.account, if now.doer.is_empty() { "the doer before" } else { &now.doer }));
    }
    if changes.is_empty() {
        return Err("the lane is that already: nothing changes".into());
    }
    Ok(Compiled { changes, notes })
}

/// Why every `when` part is refused.
pub const NOT_BUILT: &str = "`when` is not built: the read has no closed answer that says a line needs none of Main's session (`answer` also covers questions about the session)";

fn doer_and_model(named: &[&str], cat: &Catalog) -> Result<(String, String, Vec<String>), String> {
    let work: Vec<&str> = cat.doers.iter().filter(|d| d.work).map(|d| d.id.as_str()).collect();
    let Some((id, words)) = named.split_first() else { return Err(format!("`on` names no doer: one of {}", work.join(", "))) };
    let Some(d) = cat.doers.iter().find(|d| d.id == *id && d.work) else {
        let known = cat.doers.iter().any(|d| d.id == *id);
        return Err(format!("`{id}` is {}: the doers for work are {}", if known { "a doer, but not for work" } else { "not a doer J4n has" }, work.join(", ")));
    };
    let typed = words.join(" ");
    if typed.is_empty() {
        return Ok((d.id.clone(), typed, Vec::new()));
    }
    if d.models.is_empty() {
        let note = format!("{typed} is not checked: {} keeps no list of its models yet", d.id);
        return Ok((d.id.clone(), typed, vec![note]));
    }
    match resolve(&typed, &d.models) {
        Resolved::One(_) => Ok((d.id.clone(), typed, Vec::new())),
        Resolved::Many(all) => Err(format!("`{typed}` names more than one model of {}: {}", d.id, all.join(", "))),
        Resolved::None(_) => Err(format!("`{typed}` is not a model of {}: it has {}", d.id, d.models.join(", "))),
    }
}
