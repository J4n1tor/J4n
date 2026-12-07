//! The core's duties: what runs for the events of the Log and on the clock whatever screen is connected (the usage count, the look
//! file's misses, the limits and the cards held through one, the plan's step, the envoys' watch, the archive sweep). One driver per
//! process runs them on a thread of its own and owns the one subscription to the Log; each screen is handed an event after the duties
//! have seen it, so what a screen is sent is never behind them, and no duty runs once per screen.

use super::{Core, Front};
use crate::log::Ev;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

/// How long the driver waits for an event before its clock ticks.
const TICK: Duration = Duration::from_millis(100);

/// The duties' own state: when the archive was last swept.
pub struct Duty {
    swept: Instant,
}

impl Duty {
    /// The start's duties: what was held when J4n last stopped is asked about again, and the archive is swept.
    pub fn begin(front: &Front) -> Duty {
        front.mail_resume(None);
        front.route_resume();
        front.archive_sweep();
        Duty { swept: Instant::now() }
    }

    /// What an event asks of the core, before any screen is told of it.
    pub fn ev(&mut self, front: &Front, ev: &Ev) {
        front.usage_see(ev);
        if !ev.is_flash() {
            front.look_see(ev);
            front.look_soon();
        }
        let k = ev.kind.as_str();
        // a limit was said, or a login was signed in: what waits out a limit goes to a login that is open
        if matches!(k, "task.cooling" | "account.signin" | "account.checked") {
            front.limits_sweep();
        }
        // a task left its wait (its timer fired, it was moved or stopped): a card held for a line while it waited goes, and says so, now
        if matches!(k, "task.resumed" | "task.moved" | "task.stopped" | "task.settled") {
            front.cool_stale(None);
        }
        if matches!(k, "task.settled" | "task.stopped") {
            // the plan of the thread the task is of (a chat has its own), else the project's
            let home = front.cfg().thread.clone();
            let of = ev.thread.clone().filter(|_| front.chats_on()).unwrap_or_else(|| home.clone());
            front.plan_step(&of);
            // a chat Main started ends in Main's plan; a chat a plan of the tool `plan` started, in the plan of the thread the line was typed in
            if front.main_works() && of != home {
                front.plan_step(&home);
            } else if let Some(parent) = ev.task.as_deref().and_then(|t| front.0.tasks.book().get(t)).and_then(|r| r.spec.input.get("parent").and_then(serde_json::Value::as_str).map(String::from)).filter(|p| *p != of && front.planned(p)) {
                front.plan_step(&parent);
            }
        }
    }

    /// The clock: the envoys' watch, and the archive swept a minute apart.
    pub fn tick(&mut self, front: &Front) {
        front.watch_step();
        if self.swept.elapsed() >= Duration::from_secs(60) {
            self.swept = Instant::now();
            front.archive_sweep();
        }
    }
}

/// The screens the driver hands the events to, and whether it runs.
#[derive(Default)]
pub(super) struct Hub {
    slots: Mutex<Vec<Slot>>,
    started: AtomicBool,
    stopped: Arc<AtomicBool>,
}

struct Slot {
    tx: SyncSender<Arc<Ev>>,
    lagged: Arc<AtomicU64>,
}

impl Hub {
    fn slots(&self) -> std::sync::MutexGuard<'_, Vec<Slot>> {
        self.slots.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Hand `ev` to every screen; one whose room is full loses it and is told so (it is sent what it watches again).
    fn deliver(&self, ev: &Arc<Ev>) {
        self.slots().retain(|s| match s.tx.try_send(ev.clone()) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                s.lagged.fetch_add(1, Ordering::SeqCst);
                true
            }
            Err(TrySendError::Disconnected(_)) => false,
        });
    }

    /// The driver lost events: every screen is sent what it watches again.
    fn lose(&self) {
        for s in self.slots().iter() {
            s.lagged.fetch_add(1, Ordering::SeqCst);
        }
    }
}

/// The driver's loop: each event to the duties, then to the screens; the clock when none comes. `front` is the front while it is there
/// and the duties are not stopped: it is held only while a duty runs, so the driver never keeps the core, and so the Log, open.
fn run(hub: &Hub, sub: &crate::log::Sub, duty: &mut Duty, front: impl Fn() -> Option<Front>) {
    let mut lost = 0;
    loop {
        if sub.lagged() != lost {
            lost = sub.lagged();
            hub.lose();
        }
        match sub.recv_timeout(TICK) {
            Some(ev) => {
                let Some(f) = front() else { return };
                duty.ev(&f, &ev);
                drop(f);
                hub.deliver(&ev);
            }
            None if sub.closed() => return,
            None => match front() {
                Some(f) => duty.tick(&f),
                None => return,
            },
        }
    }
}

impl Front {
    /// Run the duties on a thread of their own, once per process: what calls it again finds them running. The start's duties are done
    /// before it returns. The thread ends when the front is gone or [`stop_duties`](Front::stop_duties) is called.
    pub fn drive(&self) {
        let hub = self.0.duty.clone();
        if hub.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let sub = self.log().subscribe("*", super::serve::BACKLOG);
        let mut duty = Duty::begin(self);
        let core: Weak<Core> = Arc::downgrade(&self.0);
        let stopped = hub.stopped.clone();
        let spawned = std::thread::Builder::new().name("j4n-duty".into()).spawn(move || {
            run(&hub, &sub, &mut duty, || core.upgrade().map(Front).filter(|_| !stopped.load(Ordering::SeqCst)));
            // the screens' queues close behind it
            hub.slots().clear();
        });
        if spawned.is_err() {
            self.0.duty.started.store(false, Ordering::SeqCst);
        }
    }

    /// The process is leaving: no duty runs from now on (one running ends as it would have), and the screens' queues close.
    pub fn stop_duties(&self) {
        self.0.duty.stopped.store(true, Ordering::SeqCst);
    }

    /// A screen's queue of the events after the duties saw them, with room for `cap`, and how many it lost; the duties run from now on.
    pub(super) fn queue(&self, cap: usize) -> (Receiver<Arc<Ev>>, Arc<AtomicU64>) {
        let (tx, rx) = mpsc::sync_channel(cap.max(1));
        let lagged = Arc::new(AtomicU64::new(0));
        // once the duties have stopped no event comes: the queue is closed at once
        if !self.0.duty.stopped.load(Ordering::SeqCst) {
            self.0.duty.slots().push(Slot { tx, lagged: lagged.clone() });
        }
        // the queue is there before the driver starts: what the start's duties write reaches the first screen too
        self.drive();
        (rx, lagged)
    }
}
