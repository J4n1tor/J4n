//! Logins you can see: every login a doer runs as, the operator's own among them even when no account names it, with what its
//! program says of it and how it last fared, and the work that a login refuses going on once on another login of the same program.
//!
//! - **A login** is a program (a connector) and an account of it; the account empty is the operator's own login, which a row with
//!   `keeps = "yours"` only names. A key-paid program has one login, its key.
//! - **What it is** comes from the program's own check (`[connector.signin.check]`): only the facts it gave (e-mail, plan, org, how it signs
//!   in, when the sign-in ends). The check runs off this thread when the list is first asked for, and again on `:login check`; J4n reads no
//!   file of a login.
//! - **How it fared** is the Log's: `login.state` is written when a run is refused for its login (the failure row's `login` word, with the
//!   one line of why), when a run on it works again, and when its check says it is signed out; `login.named` is the operator's label.
//! - **Falling back** (`login.fallback`, on): a turn refused for its login goes on once as the next login of the same program that is not
//!   marked, the operator's own first; a chat pinned to a marked login runs on the next one too, and both are said in the chat.

use super::{Front, Said, thread::Binding};
use crate::change::Actor;
use crate::log::{Ev, New};
use crate::schema::DataClass;
use crate::task::{State, Why};
use crate::value::Value;
use serde_json::{Value as Json, json};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// What a login's program says of it, asked as that login: `(connector, account)` to the facts it gave.
pub type Whoami = std::sync::Arc<dyn Fn(&str, &str) -> Result<Json, String> + Send + Sync>;

/// A login: the program and its account (empty: the operator's own).
type Key = (String, String);

/// The state a run that worked leaves.
pub const WORKS: &str = "works";
/// The state a check that found it signed in leaves, when nothing else is known.
const SIGNED_IN: &str = "signed in";
/// The state a check that found it signed out leaves.
const SIGNED_OUT: &str = "signed out";
/// A login that worked is said to again no oftener than this.
const WORKS_EVERY_MS: u64 = 10 * 60 * 1000;

/// Whether a login in `state` cannot work: a state a failure row or a check gave, not one of a run that worked.
pub fn broken(state: &str) -> bool {
    !state.is_empty() && state != WORKS && state != SIGNED_IN
}

/// How a login in `state` is said in a sentence: `has no subscription`, `is signed out`.
pub fn says(state: &str) -> String {
    match state {
        "no subscription" => "has no subscription".into(),
        "token expired" => "has a sign-in that expired".into(),
        SIGNED_OUT => "is signed out".into(),
        w => format!("cannot work ({w})"),
    }
}

/// What the Log says of one login.
#[derive(Debug, Clone, Default)]
pub struct Fared {
    pub state: String,
    pub reason: String,
    pub at: u64,
    pub worked: Option<u64>,
    pub failed: Option<u64>,
    pub label: Option<String>,
    /// The e-mail and plan an account's sign-in or look learned (the pack `accounts`), when no check of this run said them.
    pub said: BTreeMap<String, String>,
}

/// The fold of the login events, kept as far as the last event read.
#[derive(Default)]
pub struct Book {
    last: u64,
    loaded: bool,
    logins: BTreeMap<Key, Fared>,
    /// The tasks refused for their login: the state word and the words of the failure.
    refused: BTreeMap<String, (String, String)>,
    /// The tasks whose refusal was marked.
    marked: BTreeSet<String>,
}

impl Book {
    fn count(&mut self, ev: &Ev, own: &dyn Fn(&str, &str) -> String) {
        self.last = self.last.max(ev.seq);
        let d = &ev.data;
        let s = |k: &str| d.get(k).and_then(Json::as_str).unwrap_or_default().to_string();
        match ev.kind.as_str() {
            "login.state" => {
                let key = (s("connector"), s("account"));
                let f = self.logins.entry(key).or_default();
                let state = s("state");
                if state == WORKS {
                    f.worked = Some(ev.at_ms);
                } else if broken(&state) {
                    f.failed = Some(ev.at_ms);
                }
                (f.state, f.reason, f.at) = (state, s("reason"), ev.at_ms);
                if let Some(t) = ev.task.as_ref().filter(|_| broken(&f.state)) {
                    self.marked.insert(t.clone());
                }
            }
            "login.named" => {
                let label = s("label");
                self.logins.entry((s("connector"), s("account"))).or_default().label = Some(label).filter(|l| !l.is_empty());
            }
            "run.error" => {
                if let (Some(t), Some(word)) = (ev.task.as_ref(), d.get("login").and_then(Json::as_str)) {
                    self.refused.insert(t.clone(), (word.to_string(), s("text")));
                }
            }
            "account.checked" | "account.signin" => {
                let account = s("account");
                let connector = own(&account, "");
                if connector.is_empty() {
                    return;
                }
                let f = self.logins.entry((connector, account)).or_default();
                for k in ["email", "plan"] {
                    if let Some(v) = d.get(k).and_then(Json::as_str).filter(|v| !v.is_empty()) {
                        f.said.insert(k.into(), v.into());
                    }
                }
            }
            "account.removed" => {
                let account = s("account");
                self.logins.retain(|(_, a), _| *a != account);
            }
            _ => {}
        }
    }
}

/// What the checks of this run found, asked off the thread the screen is drawn on.
#[derive(Default)]
pub struct Checks {
    found: Mutex<BTreeMap<Key, Json>>,
    asked: AtomicBool,
    busy: AtomicBool,
    landed: AtomicU64,
}

/// A login as the list shows it.
#[derive(Debug, Clone)]
struct Login {
    connector: String,
    account: String,
}

impl Login {
    fn id(&self) -> String {
        if self.account.is_empty() { self.connector.clone() } else { format!("{}/{}", self.connector, self.account) }
    }

    fn key(&self) -> Key {
        (self.connector.clone(), self.account.clone())
    }
}

fn text(s: impl AsRef<str>) -> Value {
    Value::text(s.as_ref())
}

fn field(m: &toml::Table, k: &str) -> String {
    m.get(k).and_then(toml::Value::as_str).unwrap_or_default().to_string()
}

impl Front {
    /// The fold of the login events, read as far as the Log's head.
    fn login_book(&self) -> std::sync::MutexGuard<'_, Book> {
        let mut b = self.0.logins.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let log = self.log();
        log.sync();
        if !b.loaded || b.last < log.head() {
            let from = if b.loaded { b.last + 1 } else { 0 };
            b.loaded = true;
            let rows = self.account_rows();
            let own = |account: &str, _: &str| rows.get(account).map(|(c, _)| c.clone()).unwrap_or_default();
            for ev in log.read(from) {
                b.count(&ev, &own);
            }
        }
        b
    }

    /// The account rows there are: id to `(connector, keeps)`.
    fn account_rows(&self) -> BTreeMap<String, (String, String)> {
        let screen = self.screen();
        let tables = &screen.tables;
        let mut rows: BTreeMap<String, (String, String)> = tables.ids("account").into_iter().filter_map(|id| tables.raw("account", id).map(|m| (id.to_string(), (field(&m.fields, "connector"), field(&m.fields, "keeps"))))).collect();
        // an account the book knows that no table of the screen holds (the screen's tables are read at start)
        for (c, a) in self.accounts_now() {
            rows.entry(a).or_insert((c, String::new()));
        }
        rows
    }

    /// The login a task of `doer` as `account` ran as: an account that names the operator's own login is that login.
    pub(super) fn login_key(&self, doer: &str, account: Option<&str>) -> (String, String) {
        let account = account.unwrap_or_default();
        let yours = !account.is_empty() && self.account_rows().get(account).is_some_and(|(_, keeps)| keeps == "yours");
        (doer.to_string(), if yours { String::new() } else { account.to_string() })
    }

    /// Where a login stands as the Log says (empty: nothing is known).
    pub(super) fn login_state(&self, doer: &str, account: &str) -> String {
        let key = self.login_key(doer, Some(account));
        self.login_book().logins.get(&key).map(|f| f.state.clone()).unwrap_or_default()
    }

    /// The program's name as the operator knows it: its row's `title`, else its id.
    pub fn program_title(&self, doer: &str) -> String {
        self.screen().tables.raw("connector", doer).map(|m| field(&m.fields, "title")).filter(|t| !t.is_empty()).unwrap_or_else(|| doer.to_string())
    }

    /// How a login is paid: `subscription` (a sign-in), `key` (a key paid per token), `unknown`.
    fn paid_kind(&self, doer: &str) -> &'static str {
        let Some(m) = self.screen().tables.raw("connector", doer).map(|m| m.fields.clone()) else { return "unknown" };
        let keyed = m.get("key").and_then(toml::Value::as_str).is_some_and(|k| !k.is_empty());
        // a key the operator gave a signed-in program (`doer.keys`) is what it runs on
        let keys = self.0.live.word("doer.keys", "");
        let given = keys.split([',', ' ']).any(|w| w.trim() == doer) && m.get("secrets").is_some();
        if keyed || given {
            "key"
        } else if m.get("signin").is_some_and(toml::Value::is_table) || m.get("login").is_some() {
            "subscription"
        } else {
            "unknown"
        }
    }

    /// The name a login is shown by: the operator's label, else its program with the plan its program gave (`Claude Code max`), else an
    /// account's id, else the program. Never its e-mail, which is the operator's and private: the app shows that only in an open menu. The
    /// bool is kept for the notes that carry a name, and is false.
    pub(super) fn login_label(&self, doer: &str, account: &str) -> (String, bool) {
        self.login_label_as(doer, account, true)
    }

    /// The label of a login; `fresh`: the Book catches up with the Log first. A row the screen is sent takes the Book as it stands,
    /// so sending a chat never reads the Log (the Book catches up at each settled turn and on each look at the list).
    fn login_label_as(&self, doer: &str, account: &str, fresh: bool) -> (String, bool) {
        let key = self.login_key(doer, Some(account));
        let fared = if fresh { self.login_book().logins.get(&key).cloned() } else { self.0.logins.lock().unwrap_or_else(std::sync::PoisonError::into_inner).logins.get(&key).cloned() }.unwrap_or_default();
        if let Some(l) = fared.label {
            return (l, false);
        }
        let checked = self.0.login_checks.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).get(&key).cloned();
        let plan = checked.as_ref().and_then(|c| c.get("plan")).and_then(Json::as_str).map(str::to_string).or_else(|| fared.said.get("plan").cloned()).filter(|p| !p.trim().is_empty());
        let program = self.program_title(doer);
        let name = match plan {
            // the plan may say the program's maker already (`Claude Max`): its words are not said twice
            Some(p) if !key.1.is_empty() => format!("{} · {p}", key.1),
            Some(p) if p.to_lowercase().split_whitespace().any(|w| program.to_lowercase().contains(w)) => p,
            Some(p) => format!("{program} {p}"),
            // a program paid per token runs on a key: that is its login
            None if key.1.is_empty() && self.paid_kind(doer) == "key" => format!("{program} key"),
            None if key.1.is_empty() => program,
            None => key.1,
        };
        (name, false)
    }

    /// What runs a task, in four parts: the program, the model, how it is paid and the login it runs as. Every doer has the four;
    /// a part not known is empty.
    pub fn runs_of(&self, doer: &str, model: &str, account: Option<&str>) -> Json {
        if doer.is_empty() || doer.starts_with("flow:") || doer == crate::task::HUMAN {
            return Json::Null;
        }
        let paid = self.paid_kind(doer);
        let login = self.login_label_as(doer, account.unwrap_or_default(), false).0;
        let paid_words = match paid {
            "subscription" => "subscription via login",
            "key" => "per-token key",
            _ => "unknown",
        };
        let key = self.login_key(doer, account);
        let id = if key.1.is_empty() { key.0 } else { format!("{}/{}", key.0, key.1) };
        json!({ "program": self.program_title(doer), "model": model, "paid": paid_words, "login": login, "login_id": id })
    }

    /// What runs each lane among `rows`, in four parts, under `data.lane.runs`: every chat row the screen is sent has it, live or read
    /// back.
    pub fn lane_runs(&self, rows: &mut [j4n_proto::Row]) {
        let book = self.tasks().book();
        for r in rows.iter_mut().filter(|r| r.data.as_ref().is_some_and(|d| d.get("lane").is_some())) {
            let Some(t) = book.get(&r.key) else { continue };
            let model = if t.model.is_empty() { t.spec.tune.model.clone().unwrap_or_default() } else { t.model.clone() };
            let runs = self.runs_of(&t.spec.doer, &model, t.spec.account.as_deref());
            if let (Some(d), false) = (r.data.as_mut(), runs.is_null()) {
                d["lane"]["runs"] = runs;
            }
        }
    }

    /// Write where a login stands, in the chat of `thread`.
    fn login_mark(&self, thread: Option<&str>, task: Option<&str>, key: &Key, state: &str, reason: &str) {
        let mut data = json!({ "connector": key.0, "account": key.1, "state": state });
        if !reason.is_empty() {
            data["reason"] = json!(reason);
        }
        let mut n = New::of("login.state", Actor::Core, data).class(DataClass::Private);
        if let Some(t) = thread {
            n = n.thread(t);
        }
        if let Some(t) = task {
            n = n.task(t);
        }
        let _ = self.log().append(n);
    }

    /// A note that may name a login by its e-mail: such a note is private, and never leaves for a provider.
    fn login_note(&self, thread: &str, words: &str, private: bool) {
        let n = New::of("chat.note", Actor::Core, json!({ "text": words, "tone": "warn" })).thread(thread);
        let _ = self.log().append(if private { n.class(DataClass::Private) } else { n });
    }

    /// The next login of `doer` that is not marked, other than `skip`: the operator's own first, then the accounts signed in here.
    pub(super) fn next_login(&self, doer: &str, skip: &str) -> Option<String> {
        let skip = self.login_key(doer, Some(skip)).1;
        let mut seen = BTreeSet::new();
        std::iter::once(String::new())
            .chain(self.logins_signed(doer))
            .filter(|a| seen.insert(self.login_key(doer, Some(a)).1))
            .find(|a| self.login_key(doer, Some(a)).1 != skip && !broken(&self.login_state(doer, a)))
    }

    /// The binding a turn runs under when its login is marked: the next login that is not, said in the chat. None: it is not marked, or
    /// no other login is there (it runs as it is, and its failure says why).
    pub(super) fn login_route(&self, thread: &str, b: &Binding) -> Option<Binding> {
        if !self.0.live.flag("login.fallback", true) {
            return None;
        }
        let from = b.account.clone().unwrap_or_default();
        let state = self.login_state(&b.doer, &from);
        if !broken(&state) {
            return None;
        }
        let to = self.next_login(&b.doer, &from)?;
        let (was, p1) = self.login_label(&b.doer, &from);
        let (now, p2) = self.login_label(&b.doer, &to);
        let pinned = if Self::login_pin(b).is_some() { " (the chat is pinned to it)" } else { "" };
        self.login_note(thread, &format!("{was}{pinned} {}; this turn runs on {now} · Agents › Logins signs it in again", says(&state)), p1 || p2);
        Some(Binding { account: Some(to).filter(|a| !a.is_empty()), ..b.clone() })
    }

    /// At a settled boundary of `thread`: a turn refused for its login marks it and goes on once as the next login that works; a turn that
    /// worked marks its login as working.
    pub(super) fn login_step(&self, thread: &str) {
        let Some(Some(last)) = self.settled(thread) else { return };
        if last.spec.doer.starts_with("flow:") || last.spec.doer == crate::task::HUMAN {
            return;
        }
        let key = self.login_key(&last.spec.doer, last.spec.account.as_deref());
        let now = self.log().clock().now_ms();
        match &last.state {
            State::Done { ok: true } => {
                let fared = self.login_book().logins.get(&key).cloned().unwrap_or_default();
                if fared.state != WORKS || fared.worked.is_none_or(|w| now.saturating_sub(w) >= WORKS_EVERY_MS) {
                    self.login_mark(Some(thread), Some(&last.id), &key, WORKS, "");
                }
            }
            State::Stopped { why: Why::Failed { .. } } => {
                let (refused, marked) = {
                    let b = self.login_book();
                    (b.refused.get(&last.id).cloned(), b.marked.contains(&last.id))
                };
                let Some((word, words)) = refused.filter(|_| !marked) else { return };
                let reason = crate::text::line(&words, 160);
                self.login_mark(Some(thread), Some(&last.id), &key, &word, &reason);
                self.login_fallback(thread, &last, &key, &word);
            }
            _ => {}
        }
    }

    /// The turn `last`, refused for its login, again as the next login that works: once, never for a turn that was itself a fallback.
    fn login_fallback(&self, thread: &str, last: &crate::task::Row, key: &Key, word: &str) {
        let (was, p1) = self.login_label(&key.0, &key.1);
        let again = last.spec.follows.as_deref().is_some_and(|f| self.login_book().refused.contains_key(f));
        let to = if !self.0.live.flag("login.fallback", true) || again { None } else { self.next_login(&key.0, &key.1) };
        let Some(to) = to else {
            let why = if again { "the turn already ran on another login" } else { "no other login of it works here" };
            return self.login_note(thread, &format!("{was} {}: {why} · Agents › Logins signs it in again", says(word)), p1);
        };
        let mut spec = last.spec.clone();
        (spec.account, spec.follows, spec.resume, spec.compact) = (Some(to.clone()).filter(|a| !a.is_empty()), Some(last.id.clone()), None, None);
        let (now, p2) = self.login_label(&key.0, &to);
        match self.0.tasks.spawn(spec, Actor::Core) {
            Ok(t) => {
                self.write(thread, "account.routed", Actor::Core, json!({ "doer": key.0, "task": t, "from": Some(key.1.clone()).filter(|f| !f.is_empty()), "to": Some(to).filter(|t| !t.is_empty()), "why": word, "login": true }));
                self.login_note(thread, &format!("{was} {}; ran on {now} instead ({t})", says(word)), p1 || p2);
            }
            Err(p) => self.login_note(thread, &format!("{was} {}, and the turn could not go on as {now}: {}", says(word), p.msg), p1 || p2),
        }
    }

    /// The accounts of `doer` signed in here (the Log says so and they were not removed).
    fn logins_signed(&self, doer: &str) -> Vec<String> {
        let rows: Vec<String> = self.accounts_now().into_iter().filter(|(d, _)| d == doer).map(|(_, a)| a).collect();
        let mut u = self.usage();
        u.catch_up(self.log());
        rows.into_iter().filter(|a| u.signed(a).is_some_and(|s| s.ok)).collect()
    }

    /// The logins there are: the operator's own of each program that is ready or keeps logins, each account, and any the Log knows.
    fn logins_all(&self) -> Vec<Login> {
        let screen = self.screen();
        let tables = &screen.tables;
        let shown = |id: &str| tables.raw("connector", id).is_some_and(|m| matches!(field(&m.fields, "is").as_str(), "agent" | "model") && field(&m.fields, "dialect") != "test");
        let mut keys: BTreeSet<Key> = BTreeSet::new();
        for o in self.0.who.ready_now("work", &[]).0 {
            keys.insert((o.id.clone(), String::new()));
        }
        let checks = self.0.login_checks.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        keys.extend(checks.iter().filter(|(_, f)| f.get("logged_in").and_then(Json::as_bool) == Some(true)).map(|(k, _)| k.clone()));
        for (id, (c, keeps)) in self.account_rows() {
            keys.insert((c, if keeps == "yours" { String::new() } else { id }));
        }
        keys.extend(self.login_book().logins.keys().cloned());
        // a program paid per token is a login too, its key set or not: the list says how it is paid and that it has no e-mail
        keys.extend(tables.ids("connector").into_iter().filter(|c| self.paid_kind(c) == "key").map(|c| (c.to_string(), String::new())));
        keys.into_iter().filter(|(c, _)| shown(c)).map(|(connector, account)| Login { connector, account }).collect()
    }

    /// Ask each login's program who it is, off this thread: once when the list is first asked for, and on `:login check`.
    fn login_check(&self, again: bool) {
        let checks = self.0.login_checks.clone();
        if (!again && checks.asked.swap(true, Ordering::SeqCst)) || checks.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        checks.asked.store(true, Ordering::SeqCst);
        let Some(whoami) = self.0.cfg().whoami.clone() else {
            checks.busy.store(false, Ordering::SeqCst);
            return;
        };
        let screen = self.screen();
        // the programs that can say who they are signed in as, and their accounts
        let asks = |c: &str| screen.tables.raw("connector", c).is_some_and(|m| m.fields.get("signin").and_then(|s| s.get("check")).is_some() || m.fields.get("probe").and_then(|p| p.get("auth")).is_some());
        let mut logins: Vec<Login> = self.logins_all();
        for (c, _) in screen.tables.ids("connector").into_iter().map(|c| (c.to_string(), ())) {
            if asks(&c) && !logins.iter().any(|l| l.connector == c && l.account.is_empty()) {
                logins.push(Login { connector: c, account: String::new() });
            }
        }
        logins.retain(|l| asks(&l.connector));
        let front = self.clone();
        std::thread::spawn(move || {
            for l in logins {
                let Ok(facts) = whoami(&l.connector, &l.account) else { continue };
                checks.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(l.key(), facts.clone());
                let state = front.login_book().logins.get(&l.key()).map(|f| f.state.clone()).unwrap_or_default();
                // a login its program says is signed out is marked so; one it says is signed in again loses a mark of signing out
                match facts.get("logged_in").and_then(Json::as_bool) {
                    Some(false) if state != SIGNED_OUT => front.login_mark(None, None, &l.key(), SIGNED_OUT, "its program says it is not signed in"),
                    Some(true) if broken(&state) && state == SIGNED_OUT => front.login_mark(None, None, &l.key(), SIGNED_IN, ""),
                    _ => {}
                }
            }
            checks.busy.store(false, Ordering::SeqCst);
            checks.landed.fetch_add(1, Ordering::SeqCst);
        });
    }

    /// How many checks of the logins have landed: a screen sends the views again when one did.
    pub fn logins_landed(&self) -> u64 {
        self.0.login_checks.landed.load(Ordering::SeqCst)
    }

    /// The rows of `fold:logins` (Agents › Logins, and the app's list): one per login, with only the facts its program gave.
    pub fn login_rows(&self) -> Vec<Value> {
        self.login_check(false);
        let checks = self.0.login_checks.found.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone();
        let book: BTreeMap<Key, Fared> = self.login_book().logins.clone();
        let pin = (self.main_pick().unwrap_or_default(), self.0.live.word("lane.account", ""));
        let binds: Vec<(String, Binding)> = self.0.binds.all();
        // what each program is known to send, the model-list cache's lists among them (a list read in an earlier run counts)
        let (known, _) = self.models_known();
        let rows = self.logins_all()
            .into_iter()
            .map(|l| {
                let key = l.key();
                let fared = book.get(&key).cloned().unwrap_or_default();
                let (label, _) = self.login_label(&l.connector, &l.account);
                let paid = self.paid_kind(&l.connector);
                let mut m = BTreeMap::from([
                    ("id".to_string(), text(l.id())),
                    ("connector".into(), text(&l.connector)),
                    ("account".into(), text(&l.account)),
                    ("own".into(), Value::Bool(l.account.is_empty())),
                    ("program".into(), text(self.program_title(&l.connector))),
                    ("paid".into(), text(paid)),
                    ("label".into(), text(&label)),
                    ("named".into(), Value::Bool(fared.label.is_some())),
                ]);
                let facts = checks.get(&key).cloned().unwrap_or(Json::Null);
                for k in ["email", "plan", "org", "method", "expires"] {
                    if let Some(v) = facts.get(k).and_then(Json::as_str).map(str::to_string).or_else(|| fared.said.get(k).cloned()) {
                        m.insert(k.into(), text(v));
                    }
                }
                if let Some(b) = facts.get("logged_in").and_then(Json::as_bool) {
                    m.insert("logged_in".into(), Value::Bool(b));
                }
                let state = if fared.state.is_empty() { facts.get("logged_in").and_then(Json::as_bool).map(|b| if b { SIGNED_IN } else { SIGNED_OUT }).unwrap_or_default().to_string() } else { fared.state.clone() };
                if !state.is_empty() {
                    m.insert("state".into(), text(&state));
                }
                if !fared.reason.is_empty() {
                    m.insert("reason".into(), text(&fared.reason));
                }
                if let Some(w) = fared.worked {
                    m.insert("worked_ms".into(), Value::num(w as f64));
                }
                if let Some(f) = fared.failed {
                    m.insert("failed_ms".into(), Value::num(f as f64));
                }
                let pinned = pin.0 == l.connector && self.login_key(&pin.0, Some(&pin.1)).1 == l.account;
                m.insert("pinned".into(), Value::Bool(pinned));
                let chats: Vec<Value> = binds.iter().filter(|(_, b)| b.doer == l.connector && self.login_key(&b.doer, b.account.as_deref()).1 == l.account).map(|(t, _)| text(t)).collect();
                m.insert("chats".into(), Value::List(chats));
                m.insert("tone".into(), text(if broken(&state) { "bad" } else if state == WORKS || state == SIGNED_IN { "good" } else { "dim" }));
                m.insert("shown_state".into(), text(if state.is_empty() { "not checked".to_string() } else { state.clone() }));
                (m, l)
            })
            .map(|(mut m, l)| {
                let id = l.id();
                let signin = if l.account.is_empty() { format!(":signin {}", l.connector) } else { format!(":account signin {}", l.account) };
                let forget = if l.account.is_empty() { String::new() } else { format!(":account remove {}", l.account) };
                m.insert("signin".into(), text(&signin));
                let acts = [("use", format!(":login use {id}")), ("unpin", ":login unpin".to_string()), ("signin", signin), ("rename", format!(":login name {id}")), ("forget", forget), ("check", ":login check".to_string())];
                m.insert("acts".into(), Value::Map(acts.into_iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), text(v))).collect()));
                // the models its program has as kept (none is asked for here), and the efforts its row declares, for the app's model menu
                let raw = self.screen().tables.raw("connector", &l.connector).map(|m| m.fields.clone()).unwrap_or_default();
                let words = |k: &str| raw.get(k).and_then(toml::Value::as_array).into_iter().flatten().filter_map(toml::Value::as_str).map(str::to_string).collect::<Vec<_>>();
                let mut models = known.get(&l.connector).cloned().unwrap_or_default();
                for w in words("models") {
                    if !models.contains(&w) {
                        models.insert(0, w);
                    }
                }
                m.insert("models".into(), Value::List(models.iter().map(text).collect()));
                m.insert("efforts".into(), Value::List(words("efforts").iter().map(text).collect()));
                (m, l)
            })
            .collect::<Vec<_>>();
        // the name a row is shown by: its label, and where two logins share one, the org its program gave, else a number
        let label_of = |m: &BTreeMap<String, Value>| match m.get("label") {
            Some(Value::Str(t)) => t.clone(),
            _ => String::new(),
        };
        let org_of = |m: &BTreeMap<String, Value>| match m.get("org") {
            Some(Value::Str(t)) => t.clone(),
            _ => String::new(),
        };
        let labels: Vec<String> = rows.iter().map(|(m, _)| label_of(m)).collect();
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        rows.into_iter()
            .map(|(mut m, _)| {
                let label = label_of(&m);
                let shared = labels.iter().filter(|l| **l == label).count() > 1;
                let n = seen.entry(label.clone()).or_insert(0);
                *n += 1;
                let org = org_of(&m);
                let name = match (shared, org.is_empty()) {
                    (false, _) => label,
                    (true, false) => format!("{label} · {org}"),
                    (true, true) if *n == 1 => label,
                    (true, true) => format!("{label} · {n}"),
                };
                m.insert("name".into(), text(&name));
                // the whole row as structure, for a screen that draws its own (the view's `data = "{login}"`)
                let whole = Value::Map(m.clone());
                m.insert("login".into(), whole);
                Value::Map(m)
            })
            .collect()
    }

    /// `:login use <id>`, `:login unpin`, `:login name <id> <label>`, `:login check`: what the list's keys and the app's buttons say.
    pub(super) fn login_said(&self, thread: &str, args: &[String]) -> Said {
        let parse = |id: &str| -> (String, String) {
            match id.split_once('/') {
                Some((c, a)) => (c.to_string(), a.to_string()),
                None => (id.to_string(), String::new()),
            }
        };
        let words: Vec<&str> = args.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["check"] => {
                self.login_check(true);
                self.note(thread, "asking each program who it is signed in as", "dim");
                Said::Nothing
            }
            ["use", id] => {
                let (c, a) = parse(id);
                let main = self.0.cfg().thread.clone();
                match self.setup_pick_account(&main, &c, Some(a.as_str()).filter(|a| !a.is_empty())) {
                    Ok(words) => {
                        self.note(thread, &words, "accent");
                        Said::Nothing
                    }
                    Err(why) => self.refuse(thread, why),
                }
            }
            ["unpin"] => {
                let Some(doer) = self.main_pick() else { return self.refuse(thread, "no login is pinned here".into()) };
                if self.0.live.word("lane.account", "").is_empty() {
                    return self.refuse(thread, format!("{doer} runs on its own login here already"));
                }
                let main = self.0.cfg().thread.clone();
                match self.setup_pick_account(&main, &doer, None) {
                    Ok(words) => {
                        self.note(thread, &words, "accent");
                        Said::Nothing
                    }
                    Err(why) => self.refuse(thread, why),
                }
            }
            ["name", id, label @ ..] => {
                let (c, a) = parse(id);
                let label = label.join(" ").trim().to_string();
                let n = New::of("login.named", Actor::Operator, json!({ "connector": c, "account": a, "label": label })).thread(thread).class(DataClass::Private);
                if let Err(p) = self.log().append(n) {
                    return self.refuse(thread, p.msg);
                }
                self.note(thread, if label.is_empty() { "the login is shown by its program and plan again" } else { "the login is named" }, "dim");
                Said::Nothing
            }
            _ => self.refuse(thread, "`:login` takes `use <login>`, `unpin`, `name <login> <label>` or `check`".into()),
        }
    }
}
