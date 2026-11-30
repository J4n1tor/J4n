//! What the last handle of the loop and of the Log wait for as the process leaves: each joins its thread for a few seconds at most, so a
//! loop held in a doer's start, or a writer held by a sink, does not hold the exit for good.

use crate::scripted::{Beat, Rig, Scripted, end};
use crate::world::{Scratch, open_log};
use j4n_core::doer::{Caps, Doer, Probe, Run, StartCx};
use j4n_core::log::{Ev, Sink};
use j4n_core::table::Problem;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Longer than a join waits, shorter than a hold: a drop that returns in this time was not held to the end of the hold.
const HELD_MS: u128 = 2_500;
const WAITED: Duration = Duration::from_secs(10);

/// A doer whose first start is the scripted one's, and whose every later start holds until it is freed (or half a minute has passed).
struct Stuck {
    inner: Arc<Scripted>,
    held: Mutex<Option<Sender<()>>>,
    free: Mutex<Receiver<()>>,
    /// Told when the doer goes, with the loop that held it.
    gone: Mutex<Option<Sender<()>>>,
}

impl Drop for Stuck {
    fn drop(&mut self) {
        if let Some(tx) = self.gone.lock().unwrap().take() {
            let _ = tx.send(());
        }
    }
}

impl Doer for Stuck {
    fn id(&self) -> &str {
        self.inner.id()
    }
    fn probe(&self) -> Probe {
        self.inner.probe()
    }
    fn caps(&self) -> Caps {
        self.inner.caps()
    }
    fn start(&self, cx: StartCx) -> Result<Box<dyn Run>, Problem> {
        if !self.inner.starts().is_empty() {
            if let Some(tx) = self.held.lock().unwrap().take() {
                let _ = tx.send(());
            }
            let _ = self.free.lock().unwrap().recv_timeout(Duration::from_secs(30));
        }
        self.inner.start(cx)
    }
}

/// `drop` run on a thread of its own: how long it took, or `None` when it had not returned in [`WAITED`].
fn timed_drop<T: Send + 'static>(last: T) -> (Option<u128>, u128) {
    let (done, gone) = channel();
    let at = Instant::now();
    std::thread::spawn(move || {
        drop(last);
        let _ = done.send(());
    });
    let ok = gone.recv_timeout(WAITED).is_ok();
    let ms = at.elapsed().as_millis();
    (ok.then_some(ms), ms)
}

/// The loop carries a task on by itself, and the doer's start of that turn never comes back: the last handle of the loop does not wait
/// for it past its few seconds, and returns.
#[test]
fn the_last_handle_of_a_loop_held_in_a_start_returns_within_seconds() {
    let (held_tx, held_rx) = channel();
    let (free_tx, free_rx) = channel();
    let leaving = vec![Beat::Session("s".into()), Beat::Window(0.0), Beat::End(Some("turn".into()), 1)];
    let inner = Scripted::new("script", vec![leaving, vec![end("again")]]);
    let (gone_tx, gone_rx) = channel();
    let doer: Arc<dyn Doer> = Arc::new(Stuck { inner, held: Mutex::new(Some(held_tx)), free: Mutex::new(free_rx), gone: Mutex::new(Some(gone_tx)) });
    let rig = Rig::based(vec![Scripted::new("idle", vec![vec![end("ok")]])], "", |c| c.doers.push(doer));
    rig.spawn("go", "script");
    held_rx.recv_timeout(Duration::from_secs(20)).expect("the loop carried the task on, and is held in its start");
    let Rig { tasks, timers, folds, log, clock, project, home } = rig;
    let (returned, ms) = timed_drop(tasks);
    let _ = free_tx.send(());
    // the freed loop ends before the folders it works in go
    let _ = gone_rx.recv_timeout(WAITED);
    eprintln!("the last handle of the loop returned after {ms} ms");
    let ms = returned.unwrap_or_else(|| panic!("the last handle of the loop held in a start was still waiting after {ms} ms"));
    assert!(ms >= HELD_MS, "the drop took {ms} ms: something else held the loop, so it was not the last handle");
    drop((timers, folds, log, clock, project, home));
}

/// A sink that holds the writer when it is told to settle, as it is once more when the writer stops; told when it goes, with the writer.
struct Holds(Mutex<Receiver<()>>, Option<Sender<()>>);

impl Drop for Holds {
    fn drop(&mut self) {
        if let Some(tx) = self.1.take() {
            let _ = tx.send(());
        }
    }
}

impl Sink for Holds {
    fn event(&mut self, _: &Ev) {}
    fn settle(&mut self) {
        let _ = self.0.lock().unwrap().recv_timeout(Duration::from_secs(30));
    }
}

/// The writer of the Log is held by a sink as it stops: the last handle of the Log does not wait for it past its few seconds, and
/// returns.
#[test]
fn the_last_handle_of_a_log_whose_writer_is_held_returns_within_seconds() {
    let s = Scratch::new("exit-log-held");
    let (log, _clock) = open_log(&s);
    let (free_tx, free_rx) = channel();
    let (gone_tx, gone_rx) = channel();
    log.attach(Box::new(Holds(Mutex::new(free_rx), Some(gone_tx))), 0).expect("attaches");
    let (returned, ms) = timed_drop(log);
    let _ = free_tx.send(());
    // the freed writer ends before its folder goes
    let _ = gone_rx.recv_timeout(WAITED);
    eprintln!("the last handle of the Log returned after {ms} ms");
    let ms = returned.unwrap_or_else(|| panic!("the last handle of a Log whose writer is held was still waiting after {ms} ms"));
    assert!(ms >= HELD_MS, "the drop took {ms} ms: the writer was not held, or something else held the Log");
}
