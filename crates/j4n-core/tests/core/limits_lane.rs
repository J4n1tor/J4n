//! The lane for accounts, limits and routing. Tier 0, a doer that hits its limit on cue as the login it is run as.
//! The case: the default login is at its limit, a second account is signed in, and every new chat must not still run as the
//! default, find the limit again and wait for its reset; nor may `/usage` say of the new account to run something first.

use crate::front_cases::{Fx, fx_trusting};
use crate::scripted::{Beat, Scripted, base_tables, choice, end, say};
use j4n_core::change::Actor;
use j4n_core::clock::Clock;
use j4n_core::failure::{Class, Failures};
use j4n_core::front::acct::{Candidate, Chosen, choose};
use j4n_core::front::serve::Serve;
use j4n_core::front::usage::{Usage, plain, view_with};
use j4n_core::front::Said;
use j4n_core::log::{Ev, New};
use j4n_core::schema::DataClass;
use j4n_core::task::{Row, State, TaskSpec};
use j4n_proto::{Reply, Up};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;

const H: u64 = 3_600_000;
/// The clock of every case: a real day, so a limit that says `resets at <seconds>` is read as one.
const T0: u64 = 1_800_000_000_000;

fn secs(ms: u64) -> i64 {
    (ms / 1000) as i64
}

/// A run that is told not now: the window says `rejected`, and the run fails with the words the connector gives it.
fn shut(resets_ms: u64) -> Vec<Beat> {
    vec![Beat::Session("old".into()), Beat::Shut("five_hour", secs(resets_ms)), Beat::Fail(format!("rate limit: claude window rejected (resets at {})", secs(resets_ms)))]
}

/// A run that works, and says its window has room.
fn works(account: &str) -> Vec<Beat> {
    vec![Beat::Session(format!("{account}-session")), Beat::Limits(vec![("five_hour", 0.1, secs(T0 + 5 * H))]), say("done"), end("done")]
}

/// A run that is stopped by the limit after it did some work.
fn midway(resets_ms: u64) -> Vec<Beat> {
    vec![Beat::Session("old".into()), say("half way"), Beat::Changed(vec!["a.txt".into()]), Beat::Shut("five_hour", secs(resets_ms)), Beat::Fail(format!("rate limit: claude window rejected (resets at {})", secs(resets_ms)))]
}

struct Lane {
    f: Fx,
    claude: Arc<Scripted>,
}

/// claude as several logins: `rows` are the accounts of the project, `signed` the ones the Log says are signed in (each as a MAX account).
fn lane(logins: Vec<(&str, Vec<Vec<Beat>>)>, rows: &[&str], signed: &[&str]) -> Lane {
    let claude = Scripted::by_account("claude", logins);
    let rows: Vec<(String, String)> = rows.iter().map(|a| ("claude".to_string(), a.to_string())).collect();
    let f = fx_trusting(vec![claude.clone()], None, |c| {
        c.doer = Some("claude".into());
        c.accounts = Some(Arc::new(move || rows.clone()));
    });
    f.rig.clock.set(T0);
    let lane = Lane { f, claude };
    signed.iter().for_each(|a| {
        lane.sign_in(a);
    });
    lane
}

impl Lane {
    fn sign_in(&self, account: &str) -> u64 {
        self.f.rig.log.append(New::of("account.checked", Actor::Core, json!({ "account": account, "ok": true, "plan": "max", "state": "signed in", "email": "a@b.c" }))).unwrap().seq
    }

    /// What a run said earlier: the window of `account` (empty: the doer's own login) is shut until `resets_ms`.
    fn was_shut(&self, account: &str, resets_ms: u64) {
        let mut data = json!({ "window": "five_hour", "utilization": 1.0, "resets_at": secs(resets_ms), "status": "rejected" });
        if !account.is_empty() {
            data["account"] = json!(account);
        }
        self.f.rig.log.append(New::of("run.window", Actor::Doer("claude".into()), data).task("t90").thread("old")).unwrap();
    }

    /// The logins each run was started as, in order.
    fn ran_as(&self) -> Vec<Option<String>> {
        self.claude.starts().into_iter().map(|s| s.account).collect()
    }

    fn start(&self, line: &str) -> String {
        match self.f.front.say("main", line) {
            Said::Started { task } => task,
            other => panic!("{line:?} did not start a task: {other:?}\n{}", self.f.rig.dump()),
        }
    }

    fn cooled(&self, id: &str) -> Row {
        self.f.rig.until(id, "cooled", |r| matches!(r.state, State::Cooling { .. }))
    }

    fn done(&self, id: &str) -> Row {
        self.f.rig.until(id, "done", |r| matches!(r.state, State::Done { .. }))
    }

    fn notes(&self) -> String {
        self.f.notes().join("\n")
    }
}

fn some(a: &str) -> Option<String> {
    Some(a.to_string())
}

// ---- (a) (b) (d): where a new chat goes ----

/// The case: the default login is shut and a MAX account is signed in. A new chat goes to the account and does not run as the default.
#[test]
fn a_new_chat_runs_as_the_signed_in_account_while_the_default_login_is_shut() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    l.was_shut("", T0 + 2 * H);
    let id = l.start("add a --verbose flag to main.rs");
    let row = l.done(&id);
    assert_eq!(l.ran_as(), [some("claude-1")], "the default is not tried again: {}", l.f.rig.dump());
    assert_eq!(row.spec.account.as_deref(), Some("claude-1"));
    assert!(row.who().ends_with("· claude-1"), "the task row says the login: {}", row.who());
    let routed = l.f.rig.of_kind("account.routed");
    assert_eq!((routed.len(), routed[0].data["to"].as_str(), routed[0].data["from"].is_null()), (1, Some("claude-1"), true), "{routed:?}");
    assert!(routed[0].data["why"].as_str().unwrap().contains("default limited"), "{}", routed[0].data);
    assert!(l.notes().contains("claude · claude-1: default limited"), "{}", l.notes());
}

/// Nothing is shut as far as the Log knows: the default login is tried first, as it always was (no change for one who has accounts and no limit).
#[test]
fn nothing_is_changed_while_no_login_is_shut() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    let id = l.start("add a --verbose flag to main.rs");
    l.done(&id);
    assert_eq!(l.ran_as(), [None], "{}", l.f.rig.dump());
    assert!(l.f.rig.of_kind("account.routed").is_empty() && !l.notes().contains("limited"));
}

/// An account that is a row and was never signed in is not a login a turn can run as: it would fail on a login, which is worse than a limit.
#[test]
fn an_account_that_was_never_signed_in_is_not_chosen() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &[]);
    l.was_shut("", T0 + 2 * H);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    assert_eq!(l.ran_as(), [None], "{}", l.f.rig.dump());
    l.f.front.limits_sweep();
    assert_eq!(l.ran_as(), [None], "the sweep has nowhere to go either");
    // one signed out later is not one either
    l.f.rig.log.append(New::of("account.removed", Actor::Core, json!({ "account": "claude-1", "state": "removed" }))).unwrap();
    l.sign_in("claude-1");
    l.f.rig.log.append(New::of("account.signin", Actor::Core, json!({ "account": "claude-1", "ok": false, "reason": "timed out" }))).unwrap();
    l.f.front.limits_sweep();
    assert_eq!(l.ran_as(), [None], "{}", l.f.rig.dump());
}

/// Three logins: the default and the first account are shut, the third has room, and the one that is fullest is passed over.
#[test]
fn three_logins_the_open_one_with_the_most_room_takes_it() {
    let l = lane(vec![("", vec![works("")]), ("a", vec![works("a")]), ("b", vec![works("b")]), ("c", vec![works("c")])], &["a", "b", "c"], &["a", "b", "c"]);
    l.was_shut("", T0 + 2 * H);
    l.was_shut("a", T0 + H);
    l.f.rig.log.append(New::of("run.window", Actor::Doer("claude".into()), json!({ "account": "b", "window": "five_hour", "utilization": 0.8, "resets_at": secs(T0 + 4 * H), "status": "allowed" }))).unwrap();
    let id = l.start("add a --verbose flag to main.rs");
    l.done(&id);
    assert_eq!(l.ran_as(), [some("c")], "{}", l.f.rig.dump());
    assert!(l.notes().contains("default and a limited"), "{}", l.notes());
}

// ---- (c) (d): the limit is the login's, and a chat that waits is moved ----

/// Nothing says the default is shut: the first chat runs as it, finds the limit, and goes on as the open account at once instead of waiting for the
/// reset; the next chat does not run as the default at all.
#[test]
fn a_chat_that_finds_the_limit_goes_on_as_the_open_account_in_a_new_session() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    l.f.front.limits_sweep();
    let row = l.done(&id);
    assert_eq!(l.ran_as(), [None, some("claude-1")], "{}", l.f.rig.dump());
    assert_eq!(l.claude.starts()[1].resume, None, "the old session is the old login's");
    assert_eq!(row.spec.account.as_deref(), Some("claude-1"));
    let moved = l.f.rig.of_kind("task.moved");
    assert_eq!((moved.len(), moved[0].data["to"].as_str(), moved[0].data["from"].is_null()), (1, Some("claude-1"), true), "{}", l.f.rig.dump());
    assert!(moved[0].data["why"].as_str().unwrap().starts_with("default is limited, back in 2:00"), "{}", moved[0].data);
    assert!(l.notes().contains("claude · claude-1: default is limited, back in 2:00 · a new session"), "{}", l.notes());
    // the limit says whose it is: the error row names the login that said it, so the next turn knows
    let said = l.f.rig.of_kind("run.error");
    assert!(said[0].data.get("account").is_none(), "the default login says no account: {}", said[0].data);
    // and the next chat does not find it again
    let again = l.f.front.say("main", "and a --quiet flag too");
    assert!(matches!(again, Said::Started { .. }), "{again:?}");
    assert_eq!(l.ran_as(), [None, some("claude-1"), some("claude-1")], "stays where it works, in its session: {}", l.f.rig.dump());
    assert_eq!(l.claude.starts()[2].resume.as_deref(), Some("claude-1-session"), "the next turn carries on in the session of the login it runs as");
}

/// The limit is said by the account a chat runs as, and it is that account's: the doer's own login is not shut by it.
#[test]
fn a_limit_is_the_logins_not_the_doers() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![shut(T0 + H)])], &["claude-1"], &["claude-1"]);
    l.was_shut("", T0 + 2 * H);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let said = l.f.rig.of_kind("run.error");
    assert_eq!(said[0].data["account"], "claude-1", "{}", said[0].data);
    let mut u = Usage::default();
    l.f.rig.log.read(0).for_each(|e| u.count(&e));
    let now = l.f.rig.clock.now_ms();
    assert_eq!((u.limited_until("claude", "claude-1", "", now).is_some(), u.limited_until("claude", "", "", now)), (true, Some(T0 + 2 * H)));
    assert_eq!(u.limited_until("claude", "other", "", now), None);
}

/// Mid-task: it did some work as the default and the limit stopped it. It goes on as the account from its goal (the folder keeps what it changed).
#[test]
fn a_limit_in_the_middle_of_a_task_moves_it_with_its_goal_and_no_old_session() {
    let l = lane(vec![("", vec![midway(T0 + 2 * H)]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    l.f.front.limits_sweep();
    l.done(&id);
    let starts = l.claude.starts();
    assert_eq!((starts.len(), starts[1].account.as_deref(), starts[1].resume.clone()), (2, Some("claude-1"), None));
    assert!(starts[1].goal.contains("--verbose"), "{:?}", starts[1]);
    assert!(l.f.rig.of_kind("task.moved").len() == 1 && l.f.rig.of_kind("task.cooling").len() == 1);
}

/// A limit during the retry: the account it was moved to is shut too. Every login is shut now: it waits, for the earliest reset, and nothing runs
/// in a loop.
#[test]
fn a_limit_after_the_move_waits_for_the_earliest_reset_and_nothing_loops() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![shut(T0 + H)])], &["claude-1"], &["claude-1"]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    l.f.front.limits_sweep();
    let row = l.until_cooled_twice(&id);
    for _ in 0..3 {
        l.f.front.limits_sweep();
    }
    assert_eq!(l.ran_as(), [None, some("claude-1")], "no third run: {}", l.f.rig.dump());
    let State::Cooling { until_ms } = row.state else { panic!("{row:?}") };
    assert!((T0 + H..T0 + H + 60_000).contains(&until_ms), "it waits for the account that is let in first, not the default's two hours: {until_ms}");
}

impl Lane {
    fn until_cooled_twice(&self, id: &str) -> Row {
        self.f.rig.until(id, "cooled again", |r| matches!(r.state, State::Cooling { .. }) && self.f.rig.of_kind("task.cooling").len() >= 2)
    }
}

/// Every login is shut as far as the Log knows, so a new chat is sent to the one that is let in first and waits there for that reset.
#[test]
fn with_every_login_shut_a_new_chat_waits_on_the_one_that_is_let_in_first() {
    let l = lane(vec![("", vec![shut(T0 + 3 * H)]), ("a", vec![shut(T0 + 2 * H)]), ("b", vec![shut(T0 + H)])], &["a", "b"], &["a", "b"]);
    l.was_shut("", T0 + 3 * H);
    l.was_shut("a", T0 + 2 * H);
    l.was_shut("b", T0 + H);
    let id = l.start("add a --verbose flag to main.rs");
    let row = l.cooled(&id);
    assert_eq!(l.ran_as(), [some("b")], "{}", l.f.rig.dump());
    let State::Cooling { until_ms } = row.state else { panic!() };
    assert!((T0 + H..T0 + H + 60_000).contains(&until_ms), "{until_ms}");
    assert!(l.notes().contains("every claude login is limited: the first is back in 1:00"), "{}", l.notes());
}

/// An account is signed in while chats wait (the same case, through the screen's own path): the events that say it take the chats that wait.
#[test]
fn a_sign_in_while_a_chat_waits_takes_the_chat_at_once() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &[]);
    let mut s = Serve::new(l.f.front.clone());
    s.up(Up::Hello { api: j4n_proto::API });
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    for e in l.f.rig.log.read(0).collect::<Vec<_>>() {
        s.ev(&e);
    }
    assert_eq!(l.ran_as(), [None], "not signed in yet: nothing to move to");
    l.sign_in("claude-1");
    for e in l.f.rig.log.read(0).filter(|e| e.kind == "account.checked").collect::<Vec<Ev>>() {
        s.ev(&e);
    }
    let row = l.done(&id);
    assert_eq!((row.spec.account.as_deref(), l.ran_as()), (Some("claude-1"), vec![None, some("claude-1")]), "{}", l.f.rig.dump());
}

/// A reset passes: what was shut is open again, and a chat that works as an account stays there while it is open (its session is there).
#[test]
fn a_reset_opens_the_login_again() {
    let mut u = Usage::default();
    fn w(u: &mut Usage, status: &str, at: u64, seq: u64, resets: u64) {
        let ev = Ev { seq, at_ms: at, kind: "run.window".into(), task: None, thread: None, by: Actor::Doer("claude".into()), cause: None, class: DataClass::default(), data: json!({ "window": "five_hour", "utilization": 1.0, "resets_at": secs(resets), "status": status }) };
        u.count(&ev);
    }
    w(&mut u, "rejected", T0, 1, T0 + 2 * H);
    assert_eq!((u.limited_until("claude", "", "", T0 + H), u.limited_until("claude", "", "", T0 + 2 * H)), (Some(T0 + 2 * H), None), "the reset time passes");
    w(&mut u, "allowed", T0 + 3 * H, 2, T0 + 7 * H);
    w(&mut u, "rejected", T0 + 3 * H, 3, T0 + 8 * H);
    assert_eq!(u.limited_until("claude", "", "", T0 + 4 * H), Some(T0 + 8 * H));
    w(&mut u, "allowed", T0 + 4 * H, 4, T0 + 9 * H);
    assert_eq!(u.limited_until("claude", "", "", T0 + 4 * H), None, "a window that says allowed again is open before its time");
}

/// The words of a limit, with the time it lasts, shut the login until then, and a reading that comes after takes it back.
#[test]
fn a_limit_said_in_words_shuts_the_login_until_a_later_reading_says_otherwise() {
    let mut u = Usage::default();
    let ev = |seq: u64, kind: &str, by: &str, data: serde_json::Value| Ev { seq, at_ms: T0 + seq, kind: kind.into(), task: None, thread: None, by: Actor::Doer(by.into()), cause: None, class: DataClass::default(), data };
    u.count(&ev(1, "run.error", "claude", json!({ "class": "rate-limit", "row": "limit", "wait_ms": 2 * H, "account": "work" })));
    assert_eq!((u.limited_until("claude", "work", "", T0 + H), u.limited_until("claude", "", "", T0 + H)), (Some(T0 + 1 + 2 * H), None));
    // the provider being busy is not the login being out
    u.count(&ev(2, "run.error", "claude", json!({ "class": "rate-limit", "row": "overloaded", "wait_ms": 2 * 60_000 })));
    assert_eq!(u.limited_until("claude", "", "", T0 + 3), None);
    u.count(&ev(3, "run.window", "claude", json!({ "account": "work", "window": "five_hour", "utilization": 0.1, "resets_at": secs(T0 + 5 * H), "status": "allowed" })));
    assert_eq!(u.limited_until("claude", "work", "", T0 + H), None, "it worked again");
}

// ---- the pin ----

/// The operator's pin is theirs: a pinned chat stays on its account when that is shut, says it waits because of the pin, and is not moved.
#[test]
fn a_pinned_account_is_kept_and_the_chat_says_it_waits_because_of_the_pin() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![shut(T0 + H)]), ("claude-2", vec![works("claude-2")])], &["claude-1", "claude-2"], &["claude-1", "claude-2"]);
    l.was_shut("claude-1", T0 + H);
    let said = l.f.say(":switch claude account=claude-1");
    assert!(matches!(said, Said::Command(_)), "{said:?}\n{}", l.notes());
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    l.f.front.limits_sweep();
    assert_eq!(l.ran_as(), [some("claude-1")], "never moved off the pin: {}", l.f.rig.dump());
    assert!(l.notes().contains("is pinned to claude-1, which is limited, back in 1:00: it waits"), "{}", l.notes());
    assert!(l.f.rig.of_kind("account.routed").is_empty() && l.f.rig.of_kind("task.moved").is_empty());
}

// ---- the pick, pure ----

fn cand(account: &str, shut: Option<u64>, load: f64) -> Candidate {
    Candidate { account: account.into(), shut, load }
}

#[test]
fn the_pick_stays_on_an_open_login_else_the_doers_own_else_the_most_room_else_the_first_to_reopen() {
    let all = [cand("", None, 0.6), cand("a", None, 0.5), cand("b", None, 0.1)];
    assert_eq!(choose(&all, None), Some(Chosen::Open(String::new())), "the doer's own login first, as it always was");
    assert_eq!(choose(&all, Some("a")), Some(Chosen::Open("a".into())), "where the chat works, while it is open");
    let some_shut = [cand("", Some(9), 0.6), cand("a", None, 0.5), cand("b", None, 0.1)];
    assert_eq!(choose(&some_shut, Some("")), Some(Chosen::Open("b".into())), "its own is shut: the one with the most room");
    let none_open = [cand("", Some(30), 1.0), cand("a", Some(10), 1.0), cand("b", Some(20), 1.0)];
    assert_eq!(choose(&none_open, None), Some(Chosen::Shut("a".into(), 10)));
    assert_eq!(choose(&[], None), None);
}

// ---- (e) `/usage` ----

fn usage_of(events: &[(&str, serde_json::Value)], accounts: &[&str]) -> String {
    let mut u = Usage::default();
    for (n, (kind, data)) in events.iter().enumerate() {
        u.count(&Ev { seq: n as u64 + 1, at_ms: T0, kind: (*kind).into(), task: None, thread: None, by: Actor::Core, cause: None, class: DataClass::default(), data: data.clone() });
    }
    let (plans, problems) = j4n_core::cost::Plans::load(&base_tables(""));
    assert!(problems.is_empty(), "{problems:?}");
    let accounts: Vec<(String, String)> = accounts.iter().map(|a| ("claude".to_string(), a.to_string())).collect();
    plain(&view_with(&u, &plans, &[], &[], &accounts, &BTreeMap::new(), T0))
}

/// The operator's `/usage`: an account that has not run is a signed-in account with its plan and no runs, and nothing is told to run first.
#[test]
fn usage_shows_a_signed_in_account_with_its_plan_and_no_runs_yet() {
    let text = usage_of(&[("account.checked", json!({ "account": "claude-1", "ok": true, "plan": "max", "state": "signed in" }))], &["claude-1"]);
    assert!(text.contains("claude · claude-1 · max\n  signed in · no reading yet"), "{text}");
    assert!(!text.contains("it shows after"), "{text}");
}

#[test]
fn a_later_sign_in_without_a_plan_keeps_the_plan_and_a_failed_one_says_it_needs_a_sign_in() {
    let text = usage_of(&[("account.checked", json!({ "account": "w", "ok": true, "plan": "pro" })), ("account.signin", json!({ "account": "w", "ok": true })), ("account.signin", json!({ "account": "x", "ok": false, "reason": "timed out" }))], &["w", "x", "y"]);
    assert!(text.contains("claude · w · pro\n  signed in · no reading yet"), "{text}");
    assert!(text.contains("claude · x\n  needs sign-in · no reading yet") && text.contains("claude · y\n  no reading yet · the next task"), "{text}");
}

/// A shut login says so in its title.
#[test]
fn usage_says_which_login_is_limited_and_for_how_long() {
    let mut u = Usage::default();
    let ev = Ev { seq: 1, at_ms: T0, kind: "run.window".into(), task: None, thread: None, by: Actor::Doer("claude".into()), cause: None, class: DataClass::default(), data: json!({ "window": "five_hour", "utilization": 1.0, "resets_at": secs(T0 + 75 * 60_000), "status": "rejected" }) };
    u.count(&ev);
    let (plans, _) = j4n_core::cost::Plans::load(&base_tables(""));
    let text = plain(&view_with(&u, &plans, &[], &[], &[], &BTreeMap::new(), T0));
    assert!(text.contains("claude · limited, back in 1:15"), "{text}");
}

// ---- the words of a limit, in each form claude prints ----

/// Every form a limit comes in is a rate limit (it is waited out, never asked about or retried into); the one that names its time gives the wait.
#[test]
fn every_form_of_a_limit_text_is_a_rate_limit_and_one_that_names_its_time_says_how_long() {
    let (failures, problems) = Failures::load(&base_tables(""));
    assert!(problems.is_empty(), "{problems:?}");
    let forms = [
        "rate limit: claude window rejected (resets at 1800007200)",
        "rate limit: claude window blocked",
        "Claude AI usage limit reached|1800007200",
        "Claude usage limit reached. Your limit will reset at 3pm (UTC).",
        "5-hour limit reached ∙ resets 3pm",
        "Weekly limit reached ∙ resets Nov 20, 1pm",
        "Session limit reached ∙ resets 5pm",
        "You've hit your limit · resets 8pm (UTC)",
        "API Error: 429 {\"type\":\"error\",\"error\":{\"type\":\"rate_limit_error\",\"message\":\"This request would exceed your account's rate limit.\"}}",
        "Your organization has reached its monthly usage limit",
        "You've hit your session limit",
        "Opus weekly limit reached ∙ resets Nov 20, 1pm",
    ];
    for text in forms {
        let seen = failures.classify(text, T0);
        assert_eq!(seen.class, Class::RateLimit, "{text}: {seen:?}");
        assert!(seen.wait_ms.is_some(), "{text}: a limit is waited for a time: {seen:?}");
    }
    let named = failures.classify("rate limit: claude window rejected (resets at 1800007200)", T0);
    assert_eq!(named.wait_ms, Some(7_200_000 + 2_000), "the time it names, and a little more");
    let words = failures.classify("5-hour limit reached ∙ resets 3pm", T0);
    assert_eq!(words.wait_ms, Some(30 * 60_000), "a time in words, not in seconds, is the row's wait, tried again after it");
}


// ---- the main chat's own roles: the planner, the reviewer, a branch, a chore, a light answer ----

/// A window of one family shuts that family only (`seven_day_opus`): the planner on Opus goes to the account while the doers on Sonnet stay where they
/// are, and the other way round. A window of the whole login shuts both.
fn family(l: &Lane, window: &str, account: &str) {
    let mut data = json!({ "window": window, "utilization": 1.0, "resets_at": secs(T0 + 2 * H), "status": "rejected" });
    if !account.is_empty() {
        data["account"] = json!(account);
    }
    l.f.rig.log.append(New::of("run.window", Actor::Doer("claude".into()), data).task("t91").thread("old")).unwrap();
}

/// A task of a role of the chat's, as the front starts it: the role and the model it asked for, and the login it ends up with.
fn login_of(l: &Lane, role: &str, model: &str) -> Option<String> {
    let mut spec = TaskSpec::new("a role of the chat", "claude");
    spec.thread = Some("main".into());
    (spec.role, spec.tune.model) = (Some(role.into()), Some(model.into()));
    // as every start of the front takes it: the binding's account, which only a pin sets
    spec.account = l.f.front.binding("main").and_then(|b| b.account);
    l.f.front.login_for("main", &mut spec);
    spec.account
}

fn started(role_lane: &Lane) {
    let id = role_lane.start("add a --verbose flag to main.rs");
    role_lane.done(&id);
}

#[test]
fn the_planner_on_opus_is_limited_while_the_doers_on_sonnet_are_fine() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    started(&l);
    family(&l, "seven_day_opus", "");
    assert_eq!(login_of(&l, "plan", "opus-x"), some("claude-1"), "the planner moves by itself: {}", l.notes());
    assert_eq!(login_of(&l, "review", "opus-x"), some("claude-1"));
    assert_eq!(login_of(&l, "work", "sonnet-x"), None, "the doers stay on the login that has room for them");
    assert!(l.f.rig.of_kind("account.routed").iter().any(|e| e.data["role"] == "plan"), "{}", l.f.rig.dump());
}

#[test]
fn the_doers_on_sonnet_are_limited_while_the_planner_on_opus_is_fine() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    started(&l);
    family(&l, "seven_day_sonnet", "");
    assert_eq!((login_of(&l, "work", "sonnet-x"), login_of(&l, "chore", "sonnet-x")), (some("claude-1"), some("claude-1")));
    assert_eq!(login_of(&l, "plan", "opus-x"), None);
}

#[test]
fn when_the_whole_login_is_shut_every_role_goes_to_the_account() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    started(&l);
    l.was_shut("", T0 + 2 * H);
    for (role, model) in [("plan", "opus-x"), ("review", "opus-x"), ("work", "sonnet-x"), ("light", "haiku"), ("chore", "haiku"), ("piece", "sonnet-x")] {
        assert_eq!(login_of(&l, role, model), some("claude-1"), "{role}: {}", l.notes());
    }
}

#[test]
fn a_pin_holds_for_every_role_and_is_said_as_the_reason_to_wait() {
    let l = lane(vec![("", vec![works("")]), ("claude-1", vec![works("claude-1")])], &["claude-1"], &["claude-1"]);
    l.f.say(":switch claude account=claude-1");
    l.was_shut("claude-1", T0 + H);
    assert_eq!((login_of(&l, "plan", "opus-x"), login_of(&l, "work", "sonnet-x")), (some("claude-1"), some("claude-1")));
    assert!(l.notes().contains("pinned to claude-1"), "{}", l.notes());
}

/// An account is signed in while the main chat's turn and its planner both wait: the sign-in takes both.
#[test]
fn a_sign_in_while_the_turn_and_the_planner_wait_takes_both() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H), shut(T0 + 2 * H)]), ("claude-1", vec![works("claude-1"), works("claude-1")])], &["claude-1"], &[]);
    let work = l.start("add a --verbose flag to main.rs");
    l.cooled(&work);
    let mut spec = TaskSpec::new("plan it", "claude");
    (spec.thread, spec.role) = (Some("main".into()), Some("plan".into()));
    let plan = l.f.rig.tasks.spawn(spec, Actor::Core).unwrap();
    l.cooled(&plan);
    l.f.front.limits_sweep();
    assert_eq!(l.ran_as(), [None, None], "nothing signed in: both wait");
    l.sign_in("claude-1");
    l.f.front.limits_sweep();
    let (a, b) = (l.done(&work), l.done(&plan));
    assert_eq!((a.spec.account.as_deref(), b.spec.account.as_deref()), (Some("claude-1"), Some("claude-1")), "{}", l.f.rig.dump());
}

/// A window of one family is not a limit of the models it does not name, and one of the whole login is a limit of all.
#[test]
fn a_limit_of_a_login_is_not_a_limit_of_a_family_it_does_not_name() {
    let mut u = Usage::default();
    let ev = |seq: u64, window: &str| Ev { seq, at_ms: T0, kind: "run.window".into(), task: None, thread: None, by: Actor::Doer("claude".into()), cause: None, class: DataClass::default(), data: json!({ "window": window, "utilization": 1.0, "resets_at": secs(T0 + H), "status": "rejected" }) };
    u.count(&ev(1, "seven_day_opus"));
    assert_eq!((u.limited_until("claude", "", "claude-opus-4", T0), u.limited_until("claude", "", "sonnet", T0), u.limited_until("claude", "", "", T0)), (Some(T0 + H), None, None));
    u.count(&ev(2, "five_hour"));
    assert_eq!(u.limited_until("claude", "", "sonnet", T0), Some(T0 + H), "the whole login");
}

/// A run with no screen asks for `/usage` twice, and the second holds what a run read in between (the screen's event path is not there to count it).
#[test]
fn a_second_usage_holds_what_was_read_since_the_first() {
    let l = lane(vec![("", vec![works("")])], &["claude-1"], &["claude-1"]);
    let first = l.f.front.view_value("usage").expect("the view").to_string();
    assert!(!first.contains("\"f\""), "no window yet: {first}");
    let data = json!({ "window": "five_hour", "utilization": 0.3, "resets_at": secs(T0 + 4 * H), "status": "allowed" });
    l.f.rig.log.append(New::of("run.window", Actor::Doer("claude".into()), data).task("t9").thread("other")).unwrap();
    let second = l.f.front.view_value("usage").expect("the view").to_string();
    assert!(second.contains("0.3"), "{second}");
}

// ---- a chat that waits out a limit is never locked ----

impl Lane {
    /// The card a line typed while a task cools is held on: its options, by id.
    fn card(&self) -> (String, Vec<String>, String) {
        let asks = self.f.front.cool_asks();
        let [a] = asks.as_slice() else { panic!("one card: {asks:?}\n{}", self.notes()) };
        (a.ask.clone(), a.options.iter().map(|o| o.id.clone()).collect(), format!("{} {}", a.question, a.options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>().join(" · ")))
    }
}

/// The case of a field Log: the only task of the chat waits out a limit and no other login is open. A line is held on a card, not refused, and
/// says how long the wait is; the commands that get out of a limit, and the restart, run, the restart saying it keeps the task that waits;
/// `leave` on the card leaves the line unsent and the task waiting.
#[test]
fn a_line_while_the_chat_cools_is_held_on_a_card_and_the_commands_run() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let said = l.f.say("and a --quiet flag");
    assert_eq!(said, Said::Asking { ask: format!("cool:{id}") }, "{}", l.notes());
    let (ask, options, words) = l.card();
    assert_eq!(options, ["stop", "leave"], "no login is open, so there is nothing to go on as");
    assert!(words.contains("back in 2:00") && words.contains(&format!("stop {id} and start this line")), "{words}");
    assert!(!l.notes().contains("still going"), "{}", l.notes());
    assert!(matches!(l.f.say(":fresh"), Said::Command(_)), "{}", l.notes());
    assert!(matches!(l.f.say(":switch claude"), Said::Command(_)), "{}", l.notes());
    assert_eq!(l.f.say(":restart"), Said::Quit, "{}", l.notes());
    assert!(l.notes().contains(&format!("the restart keeps {id}, which waits out a limit")), "the restart says what becomes of it: {}", l.notes());
    assert!(!l.notes().contains("still going"), "{}", l.notes());
    assert_eq!(l.f.front.reply("main", &ask, Reply::Pick { id: "leave".into() }), Said::Nothing);
    assert!(l.f.front.cool_asks().is_empty());
    assert!(l.notes().contains(&format!("the line was not sent: {id} waits on")), "{}", l.notes());
    assert!(matches!(l.f.rig.tasks.book().get(&id).unwrap().state, State::Cooling { .. }), "`leave` leaves the task waiting");
}

/// `stop` on the card stops the task that waits and starts the line as the chat's next turn.
#[test]
fn stop_on_the_card_stops_the_task_that_cools_and_starts_the_line() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H), works("")])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let Said::Asking { ask } = l.f.say("and a --quiet flag") else { panic!("{}", l.notes()) };
    let Said::Started { task } = l.f.front.reply("main", &ask, Reply::Pick { id: "stop".into() }) else { panic!("{}", l.f.rig.dump()) };
    assert_ne!(task, id);
    assert!(matches!(l.f.rig.tasks.book().get(&id).unwrap().state, State::Stopped { .. }), "{}", l.f.rig.dump());
    l.done(&task);
    assert_eq!(l.claude.starts().len(), 2);
    assert!(l.claude.starts()[1].goal.contains("and a --quiet flag"), "{}", l.claude.starts()[1].goal);
    assert!(l.f.front.cool_asks().is_empty());
}

/// A chat pinned to a login that is shut waits; another login is open, so the card offers to go on as it now. `1` takes it: the task moves.
#[test]
fn a_pinned_chat_that_cools_is_offered_the_open_login_and_moves_on_its_pick() {
    // the moved run is still at work when the held line reaches it: a run that ends at once on a quiet machine would be over before the line
    // is steered into it (the scripted run then refuses with "the run is over")
    let mut moved = works("claude-2");
    moved.insert(1, Beat::Pause(1500));
    let l = lane(vec![("", vec![]), ("claude-1", vec![shut(T0 + H)]), ("claude-2", vec![moved, works("claude-2")])], &["claude-1", "claude-2"], &["claude-1", "claude-2"]);
    l.was_shut("", T0 + 2 * H);
    l.was_shut("claude-1", T0 + H);
    assert!(matches!(l.f.say(":switch claude account=claude-1"), Said::Command(_)));
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    assert!(matches!(l.f.say("and a --quiet flag"), Said::Asking { .. }), "{}", l.notes());
    let (_, options, words) = l.card();
    assert_eq!(options, ["move", "stop", "leave"]);
    assert!(words.contains("go on now as claude-2") && words.contains("back in 1:00"), "{words}");
    let said = l.f.say("1");
    assert!(matches!(said, Said::Steered { .. } | Said::Started { .. }), "{said:?}\n{}", l.notes());
    let row = l.done(&id);
    assert_eq!(row.spec.account.as_deref(), Some("claude-2"));
    assert_eq!(l.ran_as()[..2], [some("claude-1"), some("claude-2")], "{}", l.f.rig.dump());
    let moved = l.f.rig.of_kind("task.moved");
    assert_eq!(moved.len(), 1, "{}", l.f.rig.dump());
}

/// The card can go stale: a sign-in moves the task before the operator answers. The card is dropped and says its line was not sent; a `1`
/// typed then is not taken by it, and nothing is stopped.
#[test]
fn a_card_whose_task_moved_on_is_dropped_and_takes_no_number() {
    // the moved run is still at work when the card is dropped: one that ended first would make the note say "ended", not "went on"
    let mut moved = works("claude-1");
    moved.insert(1, Beat::Pause(1500));
    let l = lane(vec![("", vec![shut(T0 + 2 * H)]), ("claude-1", vec![moved, works("claude-1")])], &["claude-1"], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let Said::Asking { ask } = l.f.say("and a --quiet flag") else { panic!("{}", l.notes()) };
    let mut s = l.screen();
    let from = l.sign_in("claude-1");
    l.feed(&mut s, from);
    assert!(l.f.front.cool_asks().is_empty(), "{:?}", l.f.front.cool_asks());
    assert!(l.notes().contains(&format!("the line \"and a --quiet flag\" was not sent: {id} went on before the card was answered")), "{}", l.notes());
    assert_eq!(l.f.front.reply("main", &ask, Reply::Pick { id: "stop".into() }), Said::Refused("that question is not open any more".into()));
    let row = l.done(&id);
    assert_eq!((row.state, row.spec.account.as_deref()), (State::Done { ok: true }, Some("claude-1")), "{}", l.f.rig.dump());
    let said = l.f.say("1");
    assert!(matches!(said, Said::Started { .. }), "a line of its own: {said:?}\n{}", l.notes());
    assert!(l.f.rig.of_kind("task.stopped").is_empty(), "{}", l.f.rig.dump());
}

/// `:stop` while the card is up ends the task: the card goes with it at once, and says its line was not sent.
#[test]
fn a_stop_while_the_card_is_up_takes_the_card_with_the_task() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    assert!(matches!(l.f.say("and a --quiet flag"), Said::Asking { .. }), "{}", l.notes());
    assert_eq!(l.f.say(":stop"), Said::Command("stop".into()), "{}", l.notes());
    assert!(matches!(l.f.rig.tasks.book().get(&id).unwrap().state, State::Stopped { .. }));
    assert!(l.f.front.cool_asks().is_empty());
    assert!(l.notes().contains(&format!("the line \"and a --quiet flag\" was not sent: {id} ended before the card was answered")), "{}", l.notes());
}

impl Lane {
    /// A screen of the case, said hello to: the events of the Log reach it only through [`Lane::feed`].
    fn screen(&self) -> Serve {
        let mut s = Serve::new(self.f.front.clone());
        s.up(Up::Hello { api: j4n_proto::API });
        s
    }

    /// The events the Log holds from `from` on, sent to the screen as its server thread sends them.
    fn feed(&self, s: &mut Serve, from: u64) {
        self.f.rig.log.read(from).for_each(|e| drop(s.ev(&e)));
    }
}

/// The wait runs out while the card is up: the task goes on by itself, and the card goes on the event that says so, with its line said
/// unsent, before the operator types anything and while the task still works (nothing settles to sweep it).
#[test]
fn when_the_wait_runs_out_the_card_goes_and_says_its_line_was_not_sent() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H), vec![Beat::Session("again".into()), Beat::Forever]])], &[], &[]);
    let mut s = l.screen();
    let id = l.start("add a --verbose flag to main.rs");
    let State::Cooling { until_ms } = l.cooled(&id).state else { unreachable!() };
    assert!(matches!(l.f.say("and a --quiet flag"), Said::Asking { .. }), "{}", l.notes());
    let from = l.f.rig.log.head() + 1;
    l.f.rig.clock.set(until_ms + 1);
    l.f.rig.timers.poke();
    l.f.rig.until_event("the task goes on", |e| e.kind == "task.resumed");
    l.feed(&mut s, from);
    assert!(l.f.front.cool_asks().is_empty(), "{:?}", l.f.front.cool_asks());
    assert!(l.notes().contains(&format!("the line \"and a --quiet flag\" was not sent: {id} went on before the card was answered")), "{}", l.notes());
    assert_eq!(l.f.rig.tasks.book().get(&id).unwrap().state, State::Running, "{}", l.f.rig.dump());
    l.f.rig.tasks.ctl(&id, j4n_core::task::Ctl::Abort, Actor::Operator).unwrap();
}

/// A number typed while a task of the chat waits for an answer is that question's: the card, its line and the wait stay as they were.
#[test]
fn a_number_typed_while_a_task_asks_answers_the_question_not_the_card() {
    let asks = vec![Beat::Session("q".into()), Beat::Ask(choice("q", "keep the tabs?", &[("yes", true), ("no", false)])), Beat::Hold, end("kept")];
    let l = lane(vec![("", vec![shut(T0 + 2 * H), asks])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let Said::Asking { ask: card } = l.f.say("and a --quiet flag") else { panic!("{}", l.notes()) };
    let mut spec = TaskSpec::new("check the tabs", "claude");
    spec.thread = Some("main".into());
    let asker = l.f.rig.tasks.spawn(spec, Actor::Core).unwrap();
    l.f.rig.until(&asker, "asks", |r| matches!(r.state, State::Waiting { .. }));
    let said = l.f.say("1");
    assert!(matches!(said, Said::Answered { .. }), "{said:?}\n{}", l.notes());
    l.f.rig.until(&asker, "answered", |r| r.state.is_terminal());
    assert!(matches!(l.f.rig.tasks.book().get(&id).unwrap().state, State::Cooling { .. }), "{}", l.f.rig.dump());
    assert_eq!(l.f.front.cool_asks().iter().map(|a| a.ask.clone()).collect::<Vec<_>>(), [card], "{}", l.notes());
}

/// On a screen that watches the questions, the card is sent with the answer to the line itself, not with some later event.
#[test]
fn the_card_is_sent_to_a_screen_that_watches_the_questions_with_the_line() {
    use j4n_proto::{Down, Intent};
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let mut s = Serve::new(l.f.front.clone());
    s.up(Up::Hello { api: j4n_proto::API });
    s.up(Up::Watch { bind: j4n_core::front::page::ASKS.into() });
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    let (downs, _) = s.up(Up::Intent { intent: Intent::Say { text: "and a --quiet flag".into(), with: Vec::new() } });
    let open: Vec<String> = downs.iter().filter_map(|d| if let Down::Asks { open } = d { Some(open.iter().map(|a| a.ask.clone())) } else { None }).flatten().collect();
    assert_eq!(open, [format!("cool:{id}")], "{downs:?}");
}

// ---- a task that waits out a limit is kept across a restart ----

impl Lane {
    /// J4n leaves by the way out of `:q` and starts again over the same Log and clock, its `claude` run as `logins` say: nothing of the
    /// front's or the loop's memory is left. The old lane stays alive, as its folders hold the Log.
    fn restart(&self, logins: Vec<(&str, Vec<Vec<Beat>>)>) -> Lane {
        self.f.rig.tasks.close(std::time::Duration::from_secs(5)).unwrap();
        let claude = Scripted::by_account("claude", logins);
        let f = crate::front_cases::fx_trusting_again(&self.f, vec![claude.clone()], |c| {
            c.doer = Some("claude".into());
            c.accounts = Some(Arc::new(Vec::new));
        });
        Lane { f, claude }
    }

    /// [`Lane::restart`] over the same project and home, as J4n starts again on the folders it left.
    fn restart_in_place(&self, logins: Vec<(&str, Vec<Vec<Beat>>)>) -> Lane {
        self.f.rig.tasks.close(std::time::Duration::from_secs(5)).unwrap();
        let claude = Scripted::by_account("claude", logins);
        let f = crate::front_cases::fx_trusting_again_in_place(&self.f, vec![claude.clone()], |c| {
            c.doer = Some("claude".into());
            c.accounts = Some(Arc::new(Vec::new));
        });
        Lane { f, claude }
    }

    /// Nothing of `id` is started for a while, the clock at `at` and the timers told.
    fn still(&self, id: &str, at: u64) {
        self.f.rig.clock.set(at);
        self.f.rig.timers.poke();
        std::thread::sleep(std::time::Duration::from_millis(200));
        self.f.rig.tasks.sync().unwrap();
        assert!(self.claude.starts().is_empty(), "{:?}\n{}", self.claude.starts().iter().map(|s| &s.task).collect::<Vec<_>>(), self.f.rig.dump());
        assert!(matches!(self.f.rig.tasks.book().get(id).unwrap().state, State::Cooling { .. }), "{}", self.f.rig.dump());
    }
}

/// The case of a field Log: a chat's turn waits out a limit, and J4n restarts before the wait is over. The task is not stopped: the start
/// takes it back, asks nothing, and when the wait ends it goes on by itself in its own session, as the login it had.
#[test]
fn a_wait_still_running_at_a_restart_is_kept_and_goes_on_in_its_own_session_when_it_ends() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    let State::Cooling { until_ms } = l.cooled(&id).state else { unreachable!() };
    l.f.rig.clock.set(T0 + H);
    let again = l.restart(vec![("", vec![works("")])]);
    assert_eq!(again.f.rig.tasks.book().get(&id).unwrap().state, State::Cooling { until_ms }, "{}", again.f.rig.dump());
    assert!(again.f.rig.of_kind("task.stopped").is_empty(), "{}", again.f.rig.dump());
    assert_eq!(again.f.rig.tasks.kept_at_start(), std::slice::from_ref(&id));
    again.f.front.cool_start();
    assert!(again.f.front.cool_asks().is_empty(), "a wait still running asks nothing: {:?}", again.f.front.cool_asks());
    again.still(&id, until_ms - 1);
    again.f.rig.clock.set(until_ms);
    again.f.rig.timers.poke();
    let row = again.done(&id);
    assert_eq!(row.state, State::Done { ok: true }, "{}", again.f.rig.dump());
    let starts = again.claude.starts();
    assert_eq!(starts.len(), 1, "{}", again.f.rig.dump());
    assert_eq!((starts[0].task.as_str(), starts[0].resume.as_deref(), starts[0].text.as_deref(), starts[0].account.as_deref()), (id.as_str(), Some("old"), Some(j4n_core::task::CONTINUE), None));
    assert!(again.f.rig.of_kind("task.resumed").iter().any(|e| e.task.as_deref() == Some(&id) && e.data["cooled"] == true), "{}", again.f.rig.dump());
    assert!(again.f.rig.of_kind("task.stopped").is_empty(), "{}", again.f.rig.dump());
}

/// The wait was over before J4n started again: nothing of the task goes on by itself, hours late. The start gives one card, whose login is
/// the routing's (its own, open again: so its own session); a second ask makes no second card; the pick goes on in its session.
#[test]
fn a_wait_that_ended_while_j4n_was_not_running_asks_with_one_card_and_makes_no_turn_by_itself() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    let State::Cooling { until_ms } = l.cooled(&id).state else { unreachable!() };
    l.f.rig.clock.set(until_ms + 3 * H);
    let again = l.restart(vec![("", vec![works("")])]);
    again.still(&id, until_ms + 3 * H + 1);
    assert!(again.f.rig.tasks.late(&id));
    again.f.front.cool_start();
    again.f.front.cool_start();
    let (ask, options, words) = again.card();
    assert_eq!(options, ["move", "stop", "leave"], "{words}");
    assert!(words.contains("ended 3:00 ago") && words.contains("go on now as default") && words.contains("in its own session"), "{words}");
    // a sweep (a sign-in, a limit said) does not take it either
    again.f.front.limits_sweep();
    again.still(&id, until_ms + 3 * H + 2);
    assert_eq!(again.f.front.reply("main", &ask, Reply::Pick { id: "move".into() }), Said::Nothing, "{}", again.notes());
    let row = again.done(&id);
    assert_eq!(row.state, State::Done { ok: true }, "{}", again.f.rig.dump());
    let starts = again.claude.starts();
    assert_eq!((starts.len(), starts[0].resume.as_deref(), starts[0].account.as_deref()), (1, Some("old"), None), "{}", again.f.rig.dump());
    assert!(again.f.rig.of_kind("task.moved").is_empty(), "{}", again.f.rig.dump());
    assert!(again.f.front.cool_asks().is_empty());
}

/// A Log 0.1.x left with a chat's turn waiting out a limit (it was killed): its `task.cooling` says nothing of what the run read, nor here
/// when the wait ends. The start takes it back as a wait that is over, with one card, and stops nothing.
#[test]
fn a_wait_a_log_of_0_1_left_open_is_taken_back_with_one_card() {
    let l = lane(vec![], &[], &[]);
    let mut spec = TaskSpec::new("add a --verbose flag to main.rs", "claude");
    spec.thread = Some("main".into());
    let log = &l.f.rig.log;
    log.append(New::of("task.queued", Actor::Operator, json!({ "spec": spec })).task("t7").thread("main")).unwrap();
    log.append(New::of("task.started", Actor::Core, json!({ "doer": "claude", "place": "here", "resumed": false, "session": null, "parent": null })).task("t7").thread("main")).unwrap();
    log.append(New::of("run.session", Actor::Doer("claude".into()), json!({ "doer": "claude", "id": "old" })).task("t7").thread("main")).unwrap();
    log.append(New::of("task.cooling", Actor::Core, json!({ "ms": H, "why": "rate limit" })).task("t7").thread("main")).unwrap();
    l.f.rig.clock.set(T0 + H);
    let again = l.restart(vec![("", vec![works("")])]);
    again.still("t7", T0 + H);
    assert!(again.f.rig.of_kind("task.stopped").is_empty(), "{}", again.f.rig.dump());
    assert!(again.f.front.asks().gate.as_ref().expect("a gate").tainted("t7").is_some(), "a row that does not say what its run read is held as having read it");
    again.f.front.cool_start();
    let (_, options, words) = again.card();
    assert_eq!(options, ["move", "stop", "leave"], "{words}");
    assert_eq!(again.f.say("2"), Said::Nothing, "{}", again.notes());
    assert!(matches!(again.f.rig.tasks.book().get("t7").unwrap().state, State::Stopped { .. }), "{}", again.f.rig.dump());
    assert!(again.claude.starts().is_empty());
}

/// The restart says what becomes of a task that waits: it is kept, and goes on by itself when its wait ends.
#[test]
fn the_restart_says_it_keeps_the_task_that_waits() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let id = l.start("add a --verbose flag to main.rs");
    l.cooled(&id);
    assert_eq!(l.f.say(":restart"), Said::Quit, "{}", l.notes());
    assert!(l.notes().contains(&format!("the restart keeps {id}, which waits out a limit (back in 2:00): it waits on after the restart")), "{}", l.notes());
}

/// A part of a task waits out a limit while the task it is part of runs on: the start does not take back a part without its task, so the
/// restart says it stops it, not that it goes on by itself; and the start does stop it.
#[test]
fn the_restart_says_it_stops_a_part_whose_task_does_not_wait() {
    let l = lane(vec![("", vec![vec![Beat::Session("whole".into()), Beat::Forever], shut(T0 + 2 * H)])], &[], &[]);
    let whole = l.f.rig.tasks.spawn(TaskSpec::new("look over the project", "claude"), Actor::Operator).unwrap();
    l.f.rig.until(&whole, "running", |r| r.state == State::Running);
    let mut spec = TaskSpec::new("add a --verbose flag to main.rs", "claude");
    spec.parent = Some(whole.clone());
    let part = l.f.rig.tasks.spawn(spec, Actor::Operator).unwrap();
    l.cooled(&part);
    assert_eq!(l.f.say(":restart"), Said::Quit, "{}", l.notes());
    assert!(l.notes().contains(&format!("the restart stops {part}, which waits out a limit as part of a task the restart does not keep: nothing of it goes on")), "{}", l.notes());
    assert!(!l.notes().contains("the restart keeps"), "{}", l.notes());
    let again = l.restart(vec![]);
    assert!(matches!(again.f.rig.tasks.book().get(&part).unwrap().state, State::Stopped { .. }), "{}", again.f.rig.dump());
    assert!(again.f.rig.tasks.kept_at_start().is_empty(), "{}", again.f.rig.dump());
}

/// A task that writes is taken back with the checkpoint its first start made, left in the home by the run before: a rewind after it ends
/// puts the folder back as it was before its work began, the work done before the restart included.
#[test]
fn a_task_taken_back_keeps_the_checkpoint_of_its_first_start() {
    use j4n_core::place::checkpoint;
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    l.f.rig.project.put("main.rs", "fn main() {}\n");
    let id = l.start("add a --verbose flag to main.rs");
    let State::Cooling { until_ms } = l.cooled(&id).state else { unreachable!() };
    // what the run wrote before its limit, and what it writes after the restart
    l.f.rig.project.put("main.rs", "fn main() { verbose(); }\n");
    l.f.rig.clock.set(T0 + H);
    let again = l.restart_in_place(vec![("", vec![works("")])]);
    assert_eq!(again.f.rig.tasks.kept_at_start(), std::slice::from_ref(&id), "{}", again.f.rig.dump());
    let notices: Vec<String> = again.f.rig.of_kind("run.notice").iter().map(|e| e.data["text"].to_string()).collect();
    assert!(!notices.iter().any(|n| n.contains("checkpoint") || n.contains("as it was at the restart")), "the checkpoint of the first start is taken: {notices:?}");
    again.f.rig.project.put("main.rs", "fn main() { verbose(); quiet(); }\n");
    again.f.rig.clock.set(until_ms);
    again.f.rig.timers.poke();
    assert_eq!(again.done(&id).state, State::Done { ok: true }, "{}", again.f.rig.dump());
    let (home, root) = (again.f.rig.home.path(), again.f.rig.project.path());
    checkpoint::rewind(home, root, Some(&id), false).unwrap();
    assert_eq!(again.f.rig.project.read("main.rs"), "fn main() {}\n", "the folder as it was before the task's work began");
}

/// A task with a wall of its own waits out a limit, and J4n starts again after its wall is past: the wall counts from the task's start, so
/// the start stops it at its wall, once the loop follows the Log (a timer due at once is not lost below where it follows from).
#[test]
fn a_task_taken_back_after_its_wall_is_past_is_stopped_at_its_wall() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let mut spec = TaskSpec::new("add a --verbose flag to main.rs", "claude");
    spec.thread = Some("main".into());
    spec.limits.wall_ms = Some(H / 2);
    let id = l.f.rig.tasks.spawn(spec, Actor::Operator).unwrap();
    l.cooled(&id);
    l.f.rig.clock.set(T0 + H);
    let again = l.restart(vec![("", vec![works("")])]);
    let row = again.f.rig.until(&id, "stopped at its wall", |r| r.state.is_terminal());
    assert_eq!(row.state, State::Stopped { why: j4n_core::task::Why::Wall }, "{}", again.f.rig.dump());
    assert!(again.claude.starts().is_empty());
}

/// What the run had read that is not the operator's holds it after the restart as before: `task.cooling` says it, and the start that takes
/// the task back marks it so in the Gate.
#[test]
fn a_task_taken_back_is_held_to_what_its_run_had_read() {
    let l = lane(vec![("", vec![shut(T0 + 2 * H)])], &[], &[]);
    let gate = |f: &crate::front_cases::Fx| f.front.asks().gate.clone().expect("a gate");
    gate(&l.f).taint("t1", "example.com");
    let id = l.start("add a --verbose flag to main.rs");
    assert_eq!(id, "t1");
    l.cooled(&id);
    assert_eq!(l.f.rig.of_kind("task.cooling")[0].data["tainted"], "example.com");
    let again = l.restart(vec![("", vec![works("")])]);
    assert_eq!(gate(&again.f).tainted(&id).as_deref(), Some("example.com"));
}
