//! The fold `runs`: each run of J4n on a project's Log, from `j4n.started {pid, build}`, written once its world is open, to
//! `j4n.ended {how, stopped}`, written as it closes. A start that finds the run before it with no end (killed, crashed, or a way out
//! that ran out of time), or ended by a signal or a terminal that went away and not by the operator's own way out, says so once; the
//! doctor counts both. A Log written before these markers has none, so it says nothing.

use crate::change::Actor;
use crate::fold::Fold;
use crate::log::{Ev, Log, New};
use crate::table::Problem;
use crate::value::{Key, Value};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};

pub const STARTED: &str = "j4n.started";
pub const ENDED: &str = "j4n.ended";

/// The ways a run ends that the operator chose: `:q`, ⌃c or a run with no screen that finished (`quit`), and `:restart`. Any other word
/// of `j4n.ended` (`term`, `hup`, `gone`) is an end the next start tells.
pub const QUIT: &str = "quit";
pub const RESTART: &str = "restart";

fn chosen(how: &str) -> bool {
    how == QUIT || how == RESTART
}

/// One run's start, as its `j4n.started` says it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Start {
    pub seq: u64,
    pub at_ms: u64,
    pub pid: u64,
    pub build: String,
}

/// The run before this one, when it did not end the way the operator ends it.
#[derive(Debug, Clone, PartialEq)]
pub struct Left {
    pub start: Start,
    /// The word of its `j4n.ended`; none: it has no end.
    pub how: Option<String>,
    /// The tasks its way out stopped as interrupted.
    pub stopped: Vec<String>,
}

/// What the doctor says of the runs: how many there were, how many had no end, and how many a signal or a terminal that went away ended.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ends {
    pub runs: u64,
    pub unclean: u64,
    pub signal: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct State {
    /// The newest start with no end after it.
    open: Option<Start>,
    /// The newest run that ended and the start after it has not been seen: its start, the word of its end and what it stopped.
    last: Option<(Start, String, Vec<String>)>,
    ends: Ends,
}

/// The fold; clones share it.
#[derive(Clone, Default)]
pub struct Runs(Arc<Mutex<State>>);

/// The words of `stopped` in `ev`'s data.
fn words(d: &Json, key: &str) -> Vec<String> {
    d.get(key).and_then(Json::as_array).map(|a| a.iter().filter_map(Json::as_str).map(String::from).collect()).unwrap_or_default()
}

impl Runs {
    pub const ID: &'static str = "runs";
    pub const VERSION: u64 = 1;

    pub fn new() -> Runs {
        Runs::default()
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The run before, when the operator did not end it: read before this run's own start is written.
    pub fn left(&self) -> Option<Left> {
        let s = self.lock();
        if let Some(start) = &s.open {
            return Some(Left { start: start.clone(), how: None, stopped: Vec::new() });
        }
        s.last.as_ref().filter(|(_, how, _)| !chosen(how)).map(|(start, how, stopped)| Left { start: start.clone(), how: Some(how.clone()), stopped: stopped.clone() })
    }

    pub fn ends(&self) -> Ends {
        self.lock().ends
    }

    /// The counts as the saved snapshot under `folds` holds them, read without opening the Log: none before any run was saved.
    pub fn saved(folds: &Path) -> Option<Ends> {
        let state: State = serde_json::from_value(crate::fold::saved_state(folds, Runs::ID, Runs::VERSION)?).ok()?;
        Some(state.ends)
    }

    /// Write this run's start.
    pub fn start(log: &Log, pid: u32, build: &str) -> Result<(), Problem> {
        log.append(New::of(STARTED, Actor::Core, json!({ "pid": pid, "build": build }))).map(drop)
    }

    /// Write this run's end: `how` it ended, and the tasks its way out stopped.
    pub fn end(log: &Log, how: &str, stopped: &[String]) -> Result<(), Problem> {
        log.append(New::of(ENDED, Actor::Core, json!({ "how": how, "stopped": stopped }))).map(drop)
    }
}

impl Left {
    /// The one note of the start: how the last run ended, and the tasks stopped as interrupted, by its way out or (`now`) by this start.
    pub fn note(&self, now: &[String]) -> String {
        let s = &self.start;
        let build = if s.build.is_empty() { String::new() } else { format!(" {}", s.build) };
        let how = match self.how.as_deref() {
            None => format!("the last run of J4n{build} ended without `:q`: it was killed, or it crashed"),
            Some("term") => format!("the last run of J4n{build} was ended by a SIGTERM, not by `:q`"),
            Some("hup") => format!("the last run of J4n{build} ended when its terminal hung up, not by `:q`"),
            Some("gone") => format!("the last run of J4n{build} ended when its terminal went away, not by `:q`"),
            Some(other) => format!("the last run of J4n{build} ended by `{other}`, not by `:q`"),
        };
        // a task the way out wrote as stopped that the loop had not reached is stopped again by the start: it is named once
        let mut seen = std::collections::BTreeSet::new();
        let stopped: Vec<&str> = self.stopped.iter().chain(now).map(String::as_str).filter(|t| seen.insert(*t)).collect();
        match stopped.as_slice() {
            [] => how,
            [one] => format!("{how}; {one} was stopped as interrupted, and its menu offers to carry on"),
            many => format!("{how}; {} were stopped as interrupted, and their menus offer to carry on", many.join(", ")),
        }
    }
}

impl Fold for Runs {
    fn id(&self) -> &str {
        Runs::ID
    }

    fn version(&self) -> u64 {
        Runs::VERSION
    }

    fn wants(&self, kind: &str) -> bool {
        kind == STARTED || kind == ENDED
    }

    fn apply(&mut self, ev: &Ev) {
        let mut s = self.lock();
        let d = &ev.data;
        if ev.kind == STARTED {
            if s.open.is_some() {
                s.ends.unclean += 1;
            }
            s.ends.runs += 1;
            let build = d.get("build").and_then(Json::as_str).unwrap_or_default().to_string();
            s.open = Some(Start { seq: ev.seq, at_ms: ev.at_ms, pid: d.get("pid").and_then(Json::as_u64).unwrap_or(0), build });
            s.last = None;
        } else {
            let how = d.get("how").and_then(Json::as_str).unwrap_or(QUIT).to_string();
            if !chosen(&how) {
                s.ends.signal += 1;
            }
            let start = s.open.take().unwrap_or_default();
            s.last = Some((start, how, words(d, "stopped")));
        }
    }

    fn read(&self, path: &[Key], _now_ms: u64) -> Value {
        let e = self.ends();
        let n = |v: u64| Value::num(v as f64);
        Value::Map(BTreeMap::from([("runs".to_string(), n(e.runs)), ("unclean".to_string(), n(e.unclean)), ("signal".to_string(), n(e.signal))])).at(path)
    }

    fn save(&self) -> Json {
        serde_json::to_value(&*self.lock()).unwrap_or(Json::Null)
    }

    fn load(&mut self, state: Json) -> Result<(), String> {
        *self.lock() = serde_json::from_value(state).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn reset(&mut self) {
        *self.lock() = State::default();
    }
}
