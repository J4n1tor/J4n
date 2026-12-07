//! What a plan is made of (`Looked`, its `Decision` and chats), what `orchestrate.*` sets, and the look's model step: a read-only task on the
//! cheap tier, waited for, whose answer text comes back (the consent read asks it). A plain line is not read before it goes: the chat's doer
//! reads it and plans with J4n's tools (`toolbox`).

use super::{Front, Lead};
use crate::change::Actor;
use crate::setting::Settings;
use crate::task::Mode;
use serde_json::{Value as Json, json};
use std::time::Duration;

/// What the look may spend, and how long a line waits for it: for its first reply (a slow service holds the request before any word comes), then for
/// its answer from that reply on.
const LOOK_USD: f64 = 0.05;
pub const LOOK_FIRST: Duration = Duration::from_secs(120);
pub const LOOK_WAIT: Duration = Duration::from_secs(45);
/// The events that say the model has begun to answer (not `run.served`, said before the model is asked, nor `run.tokens`, said as 0 by a request asked again).
const REPLY: [&str; 7] = ["run.delta", "run.reasoning_delta", "run.open", "run.message", "run.reasoning", "run.tool_call", "run.metrics"];
/// The most chats a look may name before the rest are ignored (the same as the most that run at once).
const MAX_CHATS: usize = 4;

/// The questions of the read the quick model answers when `orchestrate.read_model` is not set.
pub const READ_MODEL: [&str; 1] = ["kind"];

/// What the quick look is set to (`orchestrate.*`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orchestrate {
    pub look: bool,
    pub read_big: u64,
    /// The doer and model word of the look; empty: the cheap tier's.
    pub doer: String,
    pub model: String,
    /// The most tokens the catalogue may take.
    pub catalogue: usize,
    /// The most chats a split starts, the most that write at once, and which wait for a yes (`writes`, `always`, `never`).
    pub chats: usize,
    pub writers: usize,
    pub ask: String,
    /// The most tokens a digest of a chat may take, and how many of the newest ones Main's Brief holds.
    pub digest: usize,
    pub digests: usize,
    /// The doers the post's tools reach (the tool `chat`, the envoy's and `access`): the start sets them, as the librarian's are. A program is among them only where the kit gives it the bridge.
    pub scouts: Vec<String>,
    /// The questions of the read the quick model may answer (`kind`, `goes_on`, `chat`, `asked`): the ones cleared for it. A question left out is settled by a Decider
    /// or not at all, and the line goes as typed.
    pub read_model: Vec<String>,
    /// A lane Main worked itself is reviewed on another doer, and concerns go back to Main (`orchestrate.review`, on).
    pub review: bool,
    /// The dearest model a chat is briefed on, as a model word priced by `tiers.prices` (`orchestrate.chat_top`; empty: no ceiling).
    pub chat_top: String,
    /// Main's word acts on a chat's stopped part under `--approval full` (`orchestrate.held` `main`); `operator`: it is always the operator's.
    pub held_main: bool,
    /// The chats of a split are given read-only copies of the other parts' files and the folder's (`orchestrate.access`).
    pub access: bool,
    /// When the read is unsure of the way of working, the operator is asked (`orchestrate.way` `ask`), or the read's way is taken (`decide`).
    pub way_ask: bool,
}

impl Default for Orchestrate {
    fn default() -> Orchestrate {
        Orchestrate { look: false, read_big: 200_000, doer: String::new(), model: String::new(), catalogue: 1500, chats: 3, writers: 2, ask: "writes".into(), digest: 400, digests: 3, scouts: Vec::new(), read_model: READ_MODEL.iter().map(|w| w.to_string()).collect(), review: true, chat_top: String::new(), held_main: true, access: false, way_ask: true }
    }
}

impl Orchestrate {
    pub fn from(s: &Settings) -> Orchestrate {
        let d = Orchestrate::default();
        Orchestrate {
            look: s.flag("orchestrate.look", d.look),
            read_big: s.num("orchestrate.read_big", d.read_big as f64).max(0.0) as u64,
            doer: s.word("orchestrate.look_doer", "").trim().to_string(),
            model: s.word("orchestrate.look_model", "").trim().to_string(),
            catalogue: s.num("orchestrate.catalogue", d.catalogue as f64).max(1.0) as usize,
            chats: s.num("orchestrate.chats", d.chats as f64).max(1.0) as usize,
            writers: s.num("orchestrate.writers", d.writers as f64).max(0.0) as usize,
            digest: s.num("orchestrate.digest", d.digest as f64).max(50.0) as usize,
            digests: s.num("orchestrate.digests", d.digests as f64).max(0.0) as usize,
            ask: Some(s.word("orchestrate.ask", "writes")).filter(|w| ["writes", "always", "never"].contains(w)).unwrap_or("writes").to_string(),
            scouts: Vec::new(),
            read_model: s.word("orchestrate.read_model", &READ_MODEL.join(" ")).split_whitespace().map(String::from).collect(),
            review: s.flag("orchestrate.review", d.review),
            chat_top: s.word("orchestrate.chat_top", "").trim().to_string(),
            held_main: s.word("orchestrate.held", "main") != "operator",
            access: s.flag("orchestrate.access", d.access),
            way_ask: s.word("orchestrate.way", "ask") != "decide",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Answer,
    One,
    Split,
    /// The line asks J4n for one of its own commands, in plain words.
    Action,
    /// Too vague to act on: the operator is asked which way.
    Unsure,
}

impl Decision {
    /// The word the Log keeps (`one` and `split` as before).
    pub fn word(self) -> &'static str {
        match self {
            Decision::Answer => "answer",
            Decision::One => "one",
            Decision::Split => "split",
            Decision::Action => "action",
            Decision::Unsure => "unsure",
        }
    }

    /// The word the intake's row says: `direct` and `plan` for one lane and a split.
    pub fn said(self) -> &'static str {
        match self {
            Decision::One => "direct",
            Decision::Split => "plan",
            d => d.word(),
        }
    }

    pub fn from_word(w: &str) -> Option<Decision> {
        match w {
            "direct" => Some(Decision::One),
            "plan" => Some(Decision::Split),
            _ => [Decision::Answer, Decision::One, Decision::Split, Decision::Action, Decision::Unsure].into_iter().find(|d| d.word() == w),
        }
    }
}

/// A chat the look would start.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LookChat {
    pub goal: String,
    pub writes: bool,
    pub doer: String,
    pub model: String,
}

/// What a look answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Looked {
    pub decision: Decision,
    pub chats: Vec<LookChat>,
    pub features: Vec<String>,
    pub why: String,
}

/// The answer of the look, from the text the model sent: the first JSON object in it (a fence around it is no harm). A decision that is none of the three
/// is an error, not a guess; a chat or a feature that is not well formed is left out.
pub fn parse(text: &str) -> Result<Looked, String> {
    let (from, to) = (text.find('{'), text.rfind('}'));
    let (Some(from), Some(to)) = (from, to) else { return Err("the answer holds no JSON object".into()) };
    if from >= to {
        return Err("the answer holds no JSON object".into());
    }
    let v: Json = serde_json::from_str(&text[from..=to]).map_err(|e| format!("the answer is not JSON: {e}"))?;
    let word = v.get("decision").and_then(Json::as_str).unwrap_or_default();
    let decision = Decision::from_word(word).ok_or_else(|| format!("`{word}` is not answer, one or split"))?;
    let chats = chats_of(&v);
    let features = v.get("features").and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).map(String::from).collect()).unwrap_or_default();
    Ok(Looked { decision, chats, features, why: crate::text::line(v.get("why").and_then(Json::as_str).unwrap_or_default(), 300) })
}

/// The chats an answer names, at most [`MAX_CHATS`]; one that is not an object is left out.
pub(super) fn chats_of(v: &Json) -> Vec<LookChat> {
    let text_of = |c: &Json, k: &str| c.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
    v.get("chats").and_then(Json::as_array).map(|a| a.iter().filter(|c| c.is_object()).take(MAX_CHATS).map(|c| LookChat { goal: text_of(c, "goal"), writes: c.get("writes").and_then(Json::as_bool).unwrap_or(true), doer: text_of(c, "doer"), model: text_of(c, "model") }).collect()).unwrap_or_default()
}

/// The bytes under `root/path`: a file's size, or a folder's files in all (`left` counts the entries still to be walked); a path that is not there holds nothing.
fn weigh(root: &std::path::Path, path: &str, left: &mut usize) -> u64 {
    fn walk(p: &std::path::Path, left: &mut usize) -> u64 {
        let Ok(meta) = std::fs::symlink_metadata(p) else { return 0 };
        if meta.is_file() {
            return meta.len();
        }
        if !meta.is_dir() || *left == 0 {
            return 0;
        }
        std::fs::read_dir(p).map(|d| d.flatten().map(|e| { *left = left.saturating_sub(1); walk(&e.path(), left) }).sum()).unwrap_or(0)
    }
    if path.starts_with('/') || path.contains("..") { 0 } else { walk(&root.join(path), left) }
}

/// The bytes the paths of a brief hold (a folder is counted to a few thousand files in all; a path that is not there holds nothing).
pub fn bytes_of(root: &std::path::Path, paths: &[String]) -> u64 {
    let mut left = 5000;
    paths.iter().map(|p| weigh(root, p, &mut left)).sum()
}

impl Front {
    /// The model step of the read and of the look: a task of the role `look` on the cheap tier (or the pin `over`) in a mode that only reads, waited for, with `goal`
    /// as its whole request. Its answer text comes back; what it cost and served goes into `event`.
    pub(super) fn look_task(&self, thread: &str, (goal, line): (String, &str), over: &super::Pin, wait: Option<Duration>, event: &mut Json) -> Result<String, String> {
        let cfg = self.0.cfg();
        let (o, cheap) = (&cfg.orchestrate, &cfg.cheap);
        let pick = |first: &Option<String>, own: &str, tier: &Option<String>| first.clone().or_else(|| Some(own.to_string()).filter(|w| !w.is_empty())).or_else(|| tier.clone());
        let set = super::Pin { doer: pick(&over.doer, &o.doer, &cheap.doer), model: pick(&over.model, &o.model, &cheap.model) };
        // nothing named: the cheap tier of a ready doer, unless the operator went on without it
        let waived = self.waived(super::needs::ORCHESTRATE);
        self.need_check(thread);
        let pin = if set.doer.is_none() && set.model.is_none() && !waived { self.tier_pin(super::tiers::Tier::Cheap, thread) } else { set };
        if pin.doer.is_none() && pin.model.is_none() {
            return Err(if waived { "no cheap tier is named, and you went on without one (`orchestrate.look_doer`, `plan.cheap_doer`)" } else { "no cheap tier is named (`orchestrate.look_doer`, `plan.cheap_doer`), and no ready doer has a model with a price (`tiers.prices`)" }.into());
        }
        // a model named and no doer, on a line that binds nothing yet: the doer is the one that has the cheap tier
        let pin = if pin.doer.is_none() && self.binding(thread).is_none() { super::Pin { doer: self.tier_pin(super::tiers::Tier::Cheap, thread).doer, ..pin } } else { pin };
        let base = match (self.binding(thread), &pin.doer) {
            (Some(b), _) => b,
            (None, Some(d)) if self.knows_doer(d) => self.bind_to(d.clone(), None, "look").0,
            (None, Some(d)) => return Err(format!("the doer `{d}` is not one J4n has")),
            (None, None) => return Err("Main has no doer yet, and the cheap tier names none".into()),
        };
        let b = self.pinned(&pin, &base, "look")?;
        if !self.0.who.ready("scout", &[]).iter().any(|r| r.id == b.doer) {
            return Err(format!("{} is not ready for a read: it is not installed or not signed in", b.doer));
        }
        let mut spec = self.spec(thread, &goal, &b.doer).map_err(|e| e.to_string())?;
        spec.role = Some("look".into());
        spec.input = json!({ "title": line });
        spec.tune.mode = Mode::Read;
        (spec.tune.model, spec.tune.endpoint, spec.account) = (b.model.clone(), b.endpoint.clone(), b.account.clone());
        self.login_for(thread, &mut spec);
        spec.limits.usd_soft = Some(LOOK_USD);
        // a caller's one deadline bounds the first reply and the answer together
        let [first, answer] = wait.map_or(cfg.look_wait, |w| [w, w]);
        let began = std::time::Instant::now();
        spec.limits.wall_ms = Some((first + answer).as_millis() as u64);
        // the first reply is waited for apart from the answer: a look that ran out before any word came lost the split of the whole line
        let replies = self.0.log.subscribe("run.*", 64);
        let task = self.0.tasks.spawn(spec, Actor::Core).map_err(|p| p.msg)?;
        event["task"] = json!(task);
        let (book, end, over) = (self.0.tasks.book(), std::time::Instant::now() + first, |r: &crate::task::Row| r.state.is_terminal());
        let replied = loop {
            if book.get(&task).is_some_and(|r| over(&r)) {
                break true;
            }
            let Some(left) = end.checked_duration_since(std::time::Instant::now()) else { break false };
            if replies.recv_timeout(left.min(Duration::from_millis(100))).is_some_and(|e| e.task.as_deref() == Some(task.as_str()) && REPLY.contains(&e.kind.as_str())) {
                break true;
            }
        };
        drop(replies);
        let answer = if wait.is_some() { answer.saturating_sub(began.elapsed()) } else { answer };
        let Some(row) = book.wait(&task, over, if replied { answer } else { Duration::ZERO }) else {
            let _ = self.0.tasks.ctl(&task, crate::task::Ctl::Abort, Actor::Core);
            return Err(if replied { "it did not answer in time".into() } else { format!("no reply came in {}", crate::fmt::duration(first.as_millis() as u64)) });
        };
        event["doer"] = json!(b.doer);
        event["model"] = json!(if row.model.is_empty() { b.model.clone().unwrap_or_default() } else { row.model.clone() });
        event["usd"] = json!(row.spent as f64 / 1e6);
        if !matches!(row.state, crate::task::State::Done { ok: true }) {
            return Err("its task did not end well".into());
        }
        Ok(row.answer.unwrap_or_default())
    }

    /// A feature the look named that is off is proposed, never switched on: the row's `⏎` turns the pack on, which is the operator's act.
    pub(super) fn quick_look_features(&self, thread: &str, features: &[String], rule: bool) {
        let packs = self.screen().packs.clone();
        let wanted: Vec<&str> = features.iter().map(String::as_str).chain(rule.then_some("reflexes").filter(|r| !features.iter().any(|f| f == r))).collect();
        for id in wanted {
            if let Some(p) = packs.iter().find(|p| p.id == id && !p.on && p.note.is_empty()) {
                let lead = Lead::run(&format!("turn on {id}"), "pack", &["on", id]);
                self.note_to(thread, &format!("this line is for the feature `{id}` ({}), which is off · ⏎ turns it on", crate::text::line(&p.use_when, 70)), "accent", lead);
            }
        }
    }
}
