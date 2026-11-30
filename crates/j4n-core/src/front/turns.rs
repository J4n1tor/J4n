//! The fold `turns`: where each turn of a thread's chat begins in the Log, the `:clear` that still holds, and the thread's bindings. With
//! it the chat a screen is sent is read from the start of its last turns, not from the first event of the Log; older turns are read when
//! the screen scrolls back to them.

use crate::fold::Fold;
use crate::log::Ev;
use crate::value::{Key, Value};
use j4n_proto::Json;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

/// The most turn starts kept of a thread, and the most bindings: a window that reaches past what is kept is read from the thread's cut.
const STARTS: usize = 4_096;
const BOUND: usize = 8;

/// What is kept of one thread.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Thread {
    /// The `seq` of the last `chat.cleared` that no `chat.history` has brought back since; 0 when none.
    cut: u64,
    /// Where each turn begins, oldest first: the `seq` of its line, or of an earlier turn whose task had not ended when the line came, so
    /// that a turn read from its start holds every lane that hangs in it.
    starts: Vec<u64>,
    /// The start of the turn the thread is in (0: before its first line).
    at: u64,
    /// The tasks of the thread that have not ended, with the start of the turn each was queued in.
    open: BTreeMap<String, u64>,
    /// The newest bindings, oldest first: their `seq`, doer and model, as the chat's rows read a `thread.bound`.
    bound: Vec<(u64, String, String)>,
    /// Turn starts or bindings were let go from the front of the lists.
    dropped: bool,
}

/// Where the chat of a thread is read from for its last turns.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Window {
    /// The first `seq` to read.
    pub from: u64,
    /// How many of the thread's turns are before it, left out (0: none, or the cut is the start).
    pub older: u64,
    /// The binding the rows are to know from before `from`: the doer and the model of the last `thread.bound` after the cut.
    pub bound: Option<(String, String)>,
}

/// The fold `turns`, kept by the fold host and saved with the other folds. A clone is a second handle on the same state; one that no host
/// feeds knows no thread, and every window it gives is the whole chat.
#[derive(Clone, Default)]
pub struct Turns(Arc<Mutex<BTreeMap<String, Thread>>>);

impl Turns {
    pub fn new() -> Turns {
        Turns::default()
    }

    fn lock(&self) -> MutexGuard<'_, BTreeMap<String, Thread>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Where to read the chat of `thread` from to hold its last `turns` turns (at least one).
    pub fn window(&self, thread: &str, turns: usize) -> Window {
        let held = self.lock();
        let Some(t) = held.get(thread) else { return Window::default() };
        // the whole chat since the cut: what a thread of few turns, or a window past what is kept, is read as
        let whole = Window { from: if t.cut == 0 { 0 } else { t.cut + 1 }, older: 0, bound: None };
        let n = t.starts.len();
        if n <= turns.max(1) {
            return whole;
        }
        let start = t.starts[n - turns.max(1)];
        // the turns that begin before it (a turn whose task ran on begins where that task's turn did, so they may be fewer)
        let older = t.starts.partition_point(|s| *s < start);
        if start <= t.cut || (older == 0 && !t.dropped) {
            return whole;
        }
        // the binding the rows hold as they come to `start`: the last one after the cut and before it
        let before: Vec<&(u64, String, String)> = t.bound.iter().filter(|b| b.0 < start).collect();
        if before.is_empty() && t.dropped && t.bound.first().is_some_and(|b| b.0 >= start) {
            return whole;
        }
        let bound = before.last().filter(|b| b.0 > t.cut).map(|b| (b.1.clone(), b.2.clone()));
        Window { from: start, older: older.max(1) as u64, bound }
    }
}

impl Thread {
    fn take(&mut self, ev: &Ev) {
        let task = ev.task.clone();
        match ev.kind.as_str() {
            "chat.cleared" => self.cut = ev.seq,
            "chat.history" => self.cut = 0,
            "chat.say" => {
                let start = self.open.values().copied().min().map_or(ev.seq, |o| o.min(ev.seq));
                self.at = start;
                self.starts.push(start);
                if self.starts.len() > STARTS {
                    self.starts.remove(0);
                    self.dropped = true;
                }
            }
            "task.queued" => {
                if let Some(t) = task {
                    self.open.insert(t, self.at);
                }
            }
            "thread.bound" => {
                let s = |k: &str| ev.data.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
                self.bound.push((ev.seq, s("doer"), s("model")));
                if self.bound.len() > BOUND {
                    self.bound.remove(0);
                    self.dropped = true;
                }
            }
            _ => {}
        }
    }
}

impl Fold for Turns {
    fn id(&self) -> &str {
        "turns"
    }

    fn version(&self) -> u64 {
        1
    }

    fn wants(&self, kind: &str) -> bool {
        matches!(kind, "chat.say" | "chat.cleared" | "chat.history" | "task.queued" | "task.settled" | "task.stopped" | "thread.bound")
    }

    fn apply(&mut self, ev: &Ev) {
        let mut held = self.lock();
        // a task that ended is open in no thread, also one it was moved out of
        if matches!(ev.kind.as_str(), "task.settled" | "task.stopped")
            && let Some(task) = &ev.task
        {
            for t in held.values_mut() {
                t.open.remove(task);
            }
        }
        if let Some(thread) = &ev.thread {
            held.entry(thread.clone()).or_default().take(ev);
        }
    }

    /// How many turns each thread has, and where its cut is: never what was said.
    fn read(&self, path: &[Key], _now_ms: u64) -> Value {
        let held = self.lock();
        let all = held.iter().map(|(id, t)| {
            let n = |v: u64| Value::num(v as f64);
            (id.clone(), Value::Map(BTreeMap::from([("turns".to_string(), n(t.starts.len() as u64)), ("cut".to_string(), n(t.cut))])))
        });
        Value::Map(all.collect()).at(path)
    }

    fn save(&self) -> Json {
        serde_json::to_value(&*self.lock()).unwrap_or(Json::Null)
    }

    fn load(&mut self, state: Json) -> Result<(), String> {
        *self.lock() = serde_json::from_value(state).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn reset(&mut self) {
        self.lock().clear();
    }
}

impl super::Front {
    /// The same front, the chats it sends read from `turns`, a fold the host keeps.
    pub fn with_turns(self, turns: Turns) -> super::Front {
        match Arc::try_unwrap(self.0) {
            Ok(mut core) => {
                core.turns = turns;
                super::Front(Arc::new(core))
            }
            Err(shared) => super::Front(shared),
        }
    }

    /// Where to read the chat of `thread` from to hold its last `turns` turns.
    pub fn turns_window(&self, thread: &str, turns: usize) -> Window {
        self.0.turns.window(thread, turns)
    }
}
