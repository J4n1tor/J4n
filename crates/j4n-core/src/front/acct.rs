//! Which login a turn runs as: a doer may have several, the operator's own and the accounts signed in
//! here. A turn goes to one that is not limited; a chat that waits out a limit goes on at once when another is open, and an account signed in
//! meanwhile is one of them. What a login has said of its limit is the Log's (`Usage::limited_until`); the pick is pure ([`choose`]).

use super::{Front, Said};
use super::thread::Binding;
use super::usage::hm;
use crate::change::Actor;
use crate::task::{Ctl, Row, State, TaskSpec};
use serde_json::json;

/// A login a turn may run as: `account` empty is the doer's own.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    pub account: String,
    /// When it is let in again (ms), if it is shut now.
    pub shut: Option<u64>,
    /// How full its tightest window stands (0 to 1), or 0 when none is known.
    pub load: f64,
}

/// What a pick came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Chosen {
    /// An open login.
    Open(String),
    /// Every login is shut: the one that is let in first, and when (ms).
    Shut(String, u64),
}

/// An open login: the one the chat ran as last while it is open (its session is there), else the doer's own, else the one with the most room.
/// With none open, the one that is let in first, so the chat waits the shortest. None: no login at all.
pub fn choose(cands: &[Candidate], stay: Option<&str>) -> Option<Chosen> {
    let mut open: Vec<&Candidate> = cands.iter().filter(|c| c.shut.is_none()).collect();
    open.sort_by(|a, b| (!a.account.is_empty()).cmp(&!b.account.is_empty()).then(a.load.total_cmp(&b.load)).then(a.account.cmp(&b.account)));
    if let Some(c) = stay.and_then(|s| open.iter().find(|c| c.account == s)).or(open.first()) {
        return Some(Chosen::Open(c.account.clone()));
    }
    cands.iter().filter_map(|c| c.shut.map(|at| (at, &c.account))).min().map(|(at, a)| Chosen::Shut(a.clone(), at))
}

/// How a login is called to the operator.
fn name(account: &str) -> &str {
    if account.is_empty() { "default" } else { account }
}

impl Front {
    /// The logins of `doer` that are signed in here, besides its own: the accounts of the project (a row accepted a moment ago is in it) that
    /// the Log says signed in and have not been removed.
    fn logins_of(&self, doer: &str) -> Vec<String> {
        let rows: Vec<String> = self.accounts_now().into_iter().filter(|(d, _)| d == doer).map(|(_, a)| a).collect();
        let mut u = self.usage();
        u.catch_up(self.log());
        rows.into_iter().filter(|a| u.signed(a).is_some_and(|s| s.ok)).collect()
    }

    /// The doer's own login and each signed-in one, with what is known of each.
    fn candidates(&self, doer: &str, model: &str, logins: &[String], skip: Option<&str>) -> Vec<Candidate> {
        let now = self.log().clock().now_ms();
        let mut u = self.usage();
        u.catch_up(self.log());
        std::iter::once(String::new()).chain(logins.iter().cloned()).filter(|a| Some(a.as_str()) != skip).map(|a| Candidate { shut: u.limited_until(doer, &a, model, now), load: u.tightest(doer, &a, now).unwrap_or(0.0), account: a }).collect()
    }

    /// The account the operator picked in Agents › Setup for `doer` (`lane.account` beside `lane.doer`); none: its own sign-in.
    pub(super) fn picked_account(&self, doer: &str) -> Option<String> {
        Some(self.0.live.word("lane.account", "")).filter(|a| !a.is_empty() && self.main_pick().as_deref() == Some(doer))
    }

    /// A chat is pinned to a login by `:switch <doer> account=<name>` or by the operator's pick in Agents › Setup (`lane.account`); a login a
    /// turn was sent to for its limit is not a pin.
    pub(super) fn login_pin(b: &Binding) -> Option<&str> {
        b.account.as_deref().filter(|a| !a.is_empty() && matches!(b.how.as_str(), "switch" | "picked"))
    }

    /// The binding a turn runs under: the login that is open. Nothing changes for a doer that has no account signed in, nor for a
    /// pinned chat, which says why it waits when its login is shut. A pick that is not where the chat ran last is said, in the chat and in the Log.
    pub(super) fn account_route(&self, thread: &str, b: &Binding) -> Binding {
        self.route_as(thread, b, "work")
    }

    /// [`account_route`](Front::account_route) for a task of another role of the chat (the planner, the reviewer, a branch, a chore, a light
    /// answer): the main chat's own work runs as a login the same way. The task's own account is what it would have run as.
    pub fn login_for(&self, thread: &str, spec: &mut TaskSpec) {
        let Some(b) = self.binding(thread) else { return };
        let how = if Self::login_pin(&b).is_some() && b.account == spec.account { "switch" } else { "routed" };
        let was = Binding { doer: spec.doer.clone(), model: spec.tune.model.clone(), endpoint: None, account: spec.account.clone(), how: how.into(), answer: None, lines: 0, tasks: 0 };
        spec.account = self.route_as(thread, &was, spec.role.as_deref().unwrap_or("work")).account;
    }

    fn route_as(&self, thread: &str, b: &Binding, role: &str) -> Binding {
        // a login marked as one that cannot work is not run on, pinned or not: the next one that works takes the turn, and the chat says so
        if let Some(moved) = self.login_route(thread, b) {
            return moved;
        }
        let logins = self.logins_of(&b.doer);
        if logins.is_empty() {
            return b.clone();
        }
        let now = self.log().clock().now_ms();
        if let Some(pin) = Self::login_pin(b) {
            let shut = self.usage().limited_until(&b.doer, pin, b.model.as_deref().unwrap_or_default(), now);
            if let Some(at) = shut {
                self.note(thread, &format!("{} is pinned to {pin}, which is limited, back in {}: it waits (`:switch {}` lets any login take it)", thread, hm(at - now), b.doer), "warn");
            }
            return b.clone();
        }
        let last = self.last_task(thread).filter(|r| r.spec.doer == b.doer);
        let from = last.as_ref().map(|r| r.spec.account.clone().unwrap_or_default());
        let cands = self.candidates(&b.doer, b.model.as_deref().unwrap_or_default(), &logins, None);
        let Some(chosen) = choose(&cands, from.as_deref()) else { return b.clone() };
        let (to, waits) = match &chosen {
            Chosen::Open(a) => (a.clone(), None),
            Chosen::Shut(a, at) => (a.clone(), Some(*at)),
        };
        let shut: Vec<String> = cands.iter().filter(|c| c.shut.is_some() && c.account != to).map(|c| name(&c.account).to_string()).collect();
        let was = name(from.as_deref().unwrap_or_default());
        let why = match (waits, shut.is_empty()) {
            (Some(at), _) => format!("every {} login is limited: the first is back in {}", b.doer, hm(at - now)),
            (None, false) => format!("{} limited", shut.join(" and ")),
            (None, true) => format!("{was} is not open"),
        };
        if from.as_deref().is_some_and(|f| f != to) || (from.is_none() && !to.is_empty()) || waits.is_some() {
            let carry = if last.as_ref().is_some_and(|r| r.session.is_some()) && from.as_deref().is_some_and(|f| f != to) { " · a new session" } else { "" };
            self.write(thread, "account.routed", Actor::Core, json!({ "doer": b.doer, "role": role, "from": from.clone().filter(|f| !f.is_empty()), "to": Some(to.clone()).filter(|t| !t.is_empty()), "why": why }));
            self.note(thread, &format!("{} · {}: {why}{carry}", b.doer, name(&to)), if role == "work" { "warn" } else { "dim" });
        }
        Binding { account: Some(to).filter(|a| !a.is_empty()), ..b.clone() }
    }

    /// What waits out a limit in the chat (its turn, its planner, a branch, a chore) goes on at once as a login that is open, when it is not
    /// pinned.
    pub fn limits_step(&self, thread: &str) {
        let cooling: Vec<Row> = self.0.tasks.book().open().into_iter().filter(|r| r.spec.thread.as_deref() == Some(thread) && matches!(r.state, State::Cooling { .. })).collect();
        cooling.iter().for_each(|r| self.move_cooling(thread, r));
        self.cool_stale(Some(thread));
    }

    /// Every chat that waits out a limit, as [`limits_step`](Front::limits_step) does one: a limit was said, or an account was signed in.
    pub fn limits_sweep(&self) {
        let mut threads: Vec<String> = self.0.tasks.book().open().into_iter().filter(|r| matches!(r.state, State::Cooling { .. })).filter_map(|r| r.spec.thread).collect();
        threads.sort();
        threads.dedup();
        threads.iter().for_each(|t| self.limits_step(t));
        self.cool_stale(None);
    }

    fn move_cooling(&self, thread: &str, row: &Row) {
        // a wait that was over when J4n started again goes on only on the operator's word, never as a turn made late by itself
        if self.0.tasks.late(&row.id) {
            return;
        }
        let Some(b) = self.binding(thread).filter(|b| !(b.doer == row.spec.doer && Self::login_pin(b).is_some() && b.account == row.spec.account)) else { return };
        let b = Binding { doer: row.spec.doer.clone(), model: row.spec.tune.model.clone(), ..b };
        let logins = self.logins_of(&b.doer);
        let from = row.spec.account.clone().unwrap_or_default();
        let now = self.log().clock().now_ms();
        let Some(back) = self.usage().limited_until(&b.doer, &from, b.model.as_deref().unwrap_or_default(), now) else { return };
        let cands: Vec<Candidate> = self.candidates(&b.doer, b.model.as_deref().unwrap_or_default(), &logins, Some(&from));
        let Some(Chosen::Open(to)) = choose(&cands, None) else { return };
        let why = format!("{} is limited, back in {}", name(&from), hm(back - now));
        let order = Ctl::Move { account: Some(to.clone()).filter(|t| !t.is_empty()), why: why.clone() };
        match self.0.tasks.ctl(&row.id, order, Actor::Core) {
            Ok(()) => {
                self.write(thread, "account.routed", Actor::Core, json!({ "doer": b.doer, "task": row.id, "from": Some(from).filter(|f| !f.is_empty()), "to": Some(to.clone()).filter(|t| !t.is_empty()), "why": why, "moved": true }));
                self.note(thread, &format!("{} · {}: {why} · a new session", b.doer, name(&to)), "warn");
            }
            Err(p) => self.note(thread, &format!("{} could not go on as {}: {}", row.id, name(&to), p.msg), "dim"),
        }
    }
}

/// A line typed in a chat whose work waits out a limit: it is held on a card until the operator says what becomes of it. It is never sent
/// to the task that waits, which would leave it waiting too, for as long as `cool.max`; nor is it started beside that task, in its session.
#[derive(Debug, Clone)]
pub(super) struct Cooled {
    /// `cool:<task>`.
    pub id: String,
    pub task: String,
    pub line: String,
    pub keys: Vec<String>,
    pub question: String,
    /// `(id, label)`: `move`, when a login is open to go on as now, `stop` and `leave`.
    pub options: Vec<(String, String)>,
    /// The login `move` goes on as (empty: the doer's own).
    pub to: Option<String>,
}

/// What a card's `move` is: the task goes on now as the open login, and takes the line.
const MOVE: &str = "move";
/// What a card's `stop` is: the task stops, and the line is the chat's next turn.
const STOP: &str = "stop";
/// What a card's `leave` is: the line is not sent, and the task waits on. It is an option of its own, as every screen numbers it: `esc`
/// only puts a question off.
const LEAVE: &str = "leave";

impl Front {
    /// The work of the thread that waits out a limit, the newest first: a command run since (a flow of `:account`) is newer, and does not hide it.
    pub(super) fn cooling(&self, thread: &str) -> Option<Row> {
        self.0.tasks.book().open().into_iter().rev().find(|r| r.spec.thread.as_deref() == Some(thread) && r.spec.doer != crate::task::HUMAN && r.spec.parent.is_none() && matches!(r.state, State::Cooling { .. }))
    }

    /// A login `row` could go on as now: one that is open, the one it waits for left out. A pin does not hide it: the card says so and the
    /// operator picks. For a wait that was over when J4n started again ([`Tasks::late`](crate::task::Tasks::late)) the routing chooses
    /// among them all, its own login first when it is open: then it goes on in its own session.
    fn open_login(&self, row: &Row) -> Option<String> {
        let from = row.spec.account.clone().unwrap_or_default();
        let model = row.spec.tune.model.clone().unwrap_or_default();
        let logins = self.logins_of(&row.spec.doer);
        let late = self.0.tasks.late(&row.id);
        let cands = self.candidates(&row.spec.doer, &model, &logins, (!late).then_some(from.as_str()));
        match choose(&cands, late.then_some(from.as_str())) {
            Some(Chosen::Open(to)) => Some(to),
            _ => None,
        }
    }

    /// The card of a task of `thread` that waits out a limit (`row`): with the line held on it, or, with none (`line` empty), the card a
    /// start gives a wait that was over before it. It takes the thread's card.
    fn cool_card(&self, thread: &str, row: &Row, line: &str, keys: &[String]) -> Said {
        let Some(State::Cooling { until_ms }) = self.0.tasks.book().get(&row.id).map(|r| r.state) else { return Said::Nothing };
        let now = self.log().clock().now_ms();
        let from = name(row.spec.account.as_deref().unwrap_or_default()).to_string();
        let id = &row.id;
        let to = self.open_login(row);
        let mut options = Vec::new();
        if let Some(to) = &to {
            let how = if to.as_str() == row.spec.account.as_deref().unwrap_or_default() { "in its own session" } else { "in a new session" };
            let takes = if line.is_empty() { String::new() } else { ", and takes this line".to_string() };
            options.push((MOVE.to_string(), format!("go on now as {}: {id} carries on there, {how}{takes}", name(to))));
        }
        let (stop, leave) = if line.is_empty() { (format!("stop {id}"), format!("leave it: {id} waits on, and nothing of it goes on by itself")) } else { (format!("stop {id} and start this line"), format!("leave the line unsent: {id} waits on")) };
        options.push((STOP.to_string(), stop));
        options.push((LEAVE.to_string(), leave));
        let question = match (self.0.tasks.late(id), line.is_empty()) {
            (true, true) => format!("{id} waited out a limit of {from} that ended {} ago, while J4n was not running. It does not go on by itself: what becomes of it?", hm(now.saturating_sub(until_ms))),
            (true, false) => format!("{id} waited out a limit of {from} that is over, and does not go on by itself. What becomes of this line?"),
            (false, _) => format!("{id} waits out a limit of {from}, back in {}. What becomes of this line?", hm(until_ms.saturating_sub(now))),
        };
        let card = Cooled { id: format!("cool:{id}"), task: id.clone(), line: line.to_string(), keys: keys.to_vec(), question: question.clone(), options, to };
        let was = self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).insert(thread.to_string(), card.clone());
        if let Some(was) = was.filter(|w| !w.line.is_empty()) {
            self.note(thread, &format!("the line \"{}\" was not sent: a newer line took its card", crate::text::line(&was.line, 60)), "dim");
        }
        let menu: Vec<String> = card.options.iter().enumerate().map(|(i, o)| format!("{} {}", i + 1, o.1)).collect();
        self.note(thread, &format!("{question} · {}", menu.join(" · ")), "warn");
        Said::Asking { ask: card.id }
    }

    /// The cards a start gives: one for each chat whose turn waited out a limit that was over before J4n started again. Nothing of it goes
    /// on until the operator answers. A chat that has its card already is left as it is.
    pub fn cool_start(&self) {
        for id in self.0.tasks.kept_at_start().into_iter().filter(|id| self.0.tasks.late(id)) {
            let Some(row) = self.0.tasks.book().get(&id) else { continue };
            let Some(thread) = row.spec.thread.clone() else { continue };
            if !self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&thread) {
                self.cool_card(&thread, &row, "", &[]);
            }
        }
    }

    /// A line typed while `row` waits out a limit. A login that is open takes the task first, as at a limit; one it could not take (a pin)
    /// is offered on a card, beside stopping the task for the line. The card says how long the wait is; the line is held on it.
    pub(super) fn cool_line(&self, thread: &str, text: &str, keys: &[String], row: &Row) -> Said {
        self.limits_step(thread);
        // it went on, or ended, meanwhile: the line goes as a line does
        if !self.0.tasks.book().get(&row.id).is_some_and(|r| matches!(r.state, State::Cooling { .. })) {
            return self.carry_on(thread, text, keys);
        }
        self.cool_card(thread, row, text, keys)
    }

    /// Whether the task of card `c` still waits out its limit.
    fn cool_open(&self, c: &Cooled) -> bool {
        self.0.tasks.book().get(&c.task).is_some_and(|r| matches!(r.state, State::Cooling { .. }))
    }

    /// The cards whose task no longer waits (it was moved, its timer fired, it was stopped) are dropped, of `thread` or of every chat, and each
    /// says its line was not sent: a line typed for a wait is not sent hours later, nor does a dead card take a number meant for another question.
    /// The screen's event path runs it on each event that takes a task out of its wait, and `:stop` after its order, so the note comes then.
    pub(super) fn cool_stale(&self, thread: Option<&str>) {
        let held: Vec<(String, Cooled)> = self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(t, _)| thread.is_none_or(|x| x == t.as_str())).map(|(t, c)| (t.clone(), c.clone())).collect();
        for (t, c) in held.into_iter().filter(|(_, c)| !self.cool_open(c)) {
            let gone = {
                let mut cools = self.0.cools.lock().unwrap_or_else(|e| e.into_inner());
                cools.get(&t).is_some_and(|now| now.id == c.id) && cools.remove(&t).is_some()
            };
            if gone {
                self.cool_gone(&t, &c);
            }
        }
    }

    /// What a card whose task no longer waits says of its line.
    fn cool_gone(&self, thread: &str, c: &Cooled) {
        if c.line.is_empty() {
            return;
        }
        let ended = self.0.tasks.book().get(&c.task).is_none_or(|r| r.state.is_terminal());
        let went = if ended { "ended" } else { "went on" };
        self.note(thread, &format!("the line \"{}\" was not sent: {} {went} before the card was answered · type it again if it still stands", crate::text::line(&c.line, 60), c.task), "dim");
    }

    /// What a restart does to the tasks that wait out a limit, said before it, by the rule the start takes them back with: one is kept and
    /// waits on after it, and goes on by itself when its wait ends (one whose wait was over before is asked about again), when the task it
    /// is part of is kept too and its doer can carry on in its session; any other is stopped by it. A line held on a card is not sent.
    pub(super) fn cool_restart(&self, thread: &str) {
        let now = self.log().clock().now_ms();
        let (mut kept, mut stopped): (Vec<(String, u64)>, Vec<String>) = (Vec::new(), Vec::new());
        // the rows go by their numbers, so a task comes before its parts
        for r in self.0.tasks.book().open() {
            let State::Cooling { until_ms } = r.state else { continue };
            if r.spec.doer == crate::task::HUMAN {
                continue;
            }
            let whole = r.spec.parent.as_ref().is_none_or(|p| kept.iter().any(|(k, _)| k == p));
            let asked = until_ms > now || (r.spec.parent.is_none() && r.spec.thread.is_some());
            let resumes = r.session.is_some() && self.0.doers.iter().any(|d| d.id() == r.spec.doer && d.caps().resume);
            let why = if !whole {
                "as part of a task the restart does not keep"
            } else if !asked {
                "with its wait over and no chat to ask about it"
            } else if !resumes {
                "with no session its doer can carry on in"
            } else {
                kept.push((r.id, until_ms));
                continue;
            };
            stopped.push(format!("{}, which waits out a limit {why}", r.id));
        }
        if kept.is_empty() && stopped.is_empty() {
            return;
        }
        let held = if self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).values().any(|c| !c.line.is_empty()) { " · the line held on its card is not sent" } else { "" };
        let mut said = Vec::new();
        if !kept.is_empty() {
            let kept: Vec<String> = kept.iter().map(|(id, until_ms)| format!("{id}, which waits out a limit (back in {})", hm(until_ms.saturating_sub(now)))).collect();
            said.push(format!("the restart keeps {}: it waits on after the restart, and goes on by itself when the wait ends", kept.join(" and ")));
        }
        if !stopped.is_empty() {
            said.push(format!("the restart stops {}: nothing of it goes on after the restart", stopped.join(" and ")));
        }
        self.note(thread, &format!("{}{held}", said.join(" · ")), "warn");
    }

    /// A line the inbox keeps while `row` waits out a limit: the receipt says how long that is, and the way to end it now.
    pub(super) fn cool_kept(&self, thread: &str, row: &Row) {
        if let State::Cooling { until_ms } = row.state {
            let left = hm(until_ms.saturating_sub(self.log().clock().now_ms()));
            self.note(thread, &format!("{} waits out a limit, back in {left}: the inbox keeps the line for when it ends · `:stop` ends it now", row.id), "dim");
        }
    }

    /// The cards of lines held while a task waits out a limit, as the operator is shown them (`Down::Asks`); one whose task went on is not shown.
    pub fn cool_asks(&self) -> Vec<j4n_proto::AskView> {
        use j4n_proto::{AskView, By, Cell, Choice, Shape, Tone};
        let held: Vec<Cooled> = self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).values().cloned().collect();
        held.into_iter()
            .filter(|c| self.cool_open(c))
            .map(|c| AskView {
                ask: c.id.clone(),
                asker: "j4n".into(),
                question: c.question.clone(),
                shape: Shape::Choice,
                options: c.options.iter().map(|(id, label)| Choice { id: id.clone(), label: label.clone(), by: By::Operator, ..Choice::default() }).collect(),
                facts: vec![Cell::new(crate::text::line(&c.line, 60), Tone::Dim)],
                why: format!("{} waits for its login to be let in again: a line is not left to wait behind it", c.task),
                ..AskView::default()
            })
            .collect()
    }

    /// The answer to a card of this module (`cool:<task>`), from a button or a key: `None` when `ask` is not one.
    pub(super) fn cool_reply(&self, ask: &str, reply: &j4n_proto::Reply) -> Option<Said> {
        if !ask.starts_with("cool:") {
            return None;
        }
        let thread = self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(_, c)| c.id == ask).map(|(t, _)| t.clone());
        let Some(thread) = thread else { return Some(Said::Refused("that question is not open any more".into())) };
        self.cool_stale(Some(&thread));
        if !self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&thread) {
            return Some(Said::Nothing);
        }
        Some(match reply {
            j4n_proto::Reply::Pick { id } => self.cool_answer(&thread, id),
            // a screen that answers a choice with a no means what `leave` does
            j4n_proto::Reply::No => self.cool_answer(&thread, LEAVE),
            _ => self.refuse(&thread, "answer with one of the options".into()),
        })
    }

    /// A line that answers the card of `thread`: its number or an option's id. It is asked only while no question of a task is answered
    /// from the chat (`say_with` reads them as the binder does, a sub-chat's from Main included): a number is then that question's. Any other
    /// line is a new line, and takes the card.
    pub(super) fn cool_picked(&self, thread: &str, text: &str) -> Option<Said> {
        self.cool_stale(Some(thread));
        let id = {
            let cools = self.0.cools.lock().unwrap_or_else(|e| e.into_inner());
            let c = cools.get(thread)?;
            let text = text.trim();
            match text.parse::<usize>() {
                Ok(n) => c.options.get(n.wrapping_sub(1)).map(|o| o.0.clone()),
                Err(_) => c.options.iter().find(|o| o.0.eq_ignore_ascii_case(text)).map(|o| o.0.clone()),
            }?
        };
        Some(self.cool_answer(thread, &id))
    }

    /// The pick `id` on the card of `thread`. The task is read again first: one that went on or ended meanwhile is neither stopped nor moved,
    /// and the line is said not sent.
    fn cool_answer(&self, thread: &str, id: &str) -> Said {
        let Some(c) = self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).remove(thread) else { return self.refuse(thread, "no question waits for an answer".into()) };
        let Some(row) = self.0.tasks.book().get(&c.task).filter(|r| matches!(r.state, State::Cooling { .. })) else {
            self.cool_gone(thread, &c);
            return Said::Nothing;
        };
        match id {
            MOVE => {
                let to = c.to.clone().unwrap_or_default();
                let from = row.spec.account.clone().unwrap_or_default();
                let why = if to == from { format!("the wait for {} is over: you chose to go on", name(&from)) } else { format!("{} is limited: you chose to go on as {}", name(&from), name(&to)) };
                let order = Ctl::Move { account: Some(to.clone()).filter(|t| !t.is_empty()), why: why.clone() };
                if let Err(p) = self.0.tasks.ctl(&c.task, order, Actor::Operator) {
                    return self.refuse(thread, format!("{} could not go on as {}: {}", c.task, name(&to), p.msg));
                }
                let session = if to == from { "its own session" } else { "a new session" };
                self.write(thread, "account.routed", Actor::Operator, json!({ "doer": row.spec.doer, "task": c.task, "from": Some(from).filter(|f| !f.is_empty()), "to": Some(to.clone()).filter(|t| !t.is_empty()), "why": why, "moved": true }));
                self.note(thread, &format!("{} · {}: {why} · {session}", row.spec.doer, name(&to)), "warn");
            }
            STOP => {
                if let Err(p) = self.0.tasks.ctl(&c.task, Ctl::Abort, Actor::Operator) {
                    return self.refuse(thread, p.msg);
                }
            }
            LEAVE => {
                let said = if c.line.is_empty() { format!("{} waits on: type a line in this chat to be asked again, or `:stop` it", c.task) } else { format!("the line was not sent: {} waits on", c.task) };
                self.note(thread, &said, "dim");
                return Said::Nothing;
            }
            other => {
                self.0.cools.lock().unwrap_or_else(|e| e.into_inner()).insert(thread.to_string(), c.clone());
                return self.refuse(thread, format!("`{other}` is not an option of the card"));
            }
        }
        if c.line.is_empty() {
            return Said::Nothing;
        }
        self.carry_on(thread, &c.line, &c.keys)
    }
}
