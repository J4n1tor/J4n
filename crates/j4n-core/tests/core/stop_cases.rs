//! The stop bridge (OPERATOR OP2): a doer about to end its turn says `run.stop` and waits; the rules that hold answer it before the loop gives
//! its word. A hold keeps the turn going with the reason, a task held `stop.holds` times is let go marked `unproven`, a hold that comes after the
//! doer stopped waiting marks it too, and a doer with no stop of its own is read when it settles, where a hold is a follow-up turn in its
//! session, or a mark where it has none.

use crate::scripted::{Beat, Rig, Scripted, end};
use j4n_core::doer::{Caps, RunCtl};
use j4n_core::task::State;
use std::sync::Arc;

const OPEN_2: &str = "2 item(s) are still open. Carry on and finish them.";

fn stopping(turns: Vec<Vec<Beat>>) -> Arc<Scripted> {
    Scripted::with_caps("stopper", Caps { live: true, resume: true, plan: true, stop: true, ..Caps::default() }, turns)
}

fn setting(id: &str, value: &str) -> String {
    format!("[[setting]]\nid = \"{id}\"\nvalue = {value}\n")
}

/// What the loop has written of `kind` for the task `id`, as data.
fn data(rig: &Rig, id: &str, kind: &str) -> Vec<serde_json::Value> {
    rig.of_kind(kind).into_iter().filter(|e| e.task.as_deref() == Some(id)).map(|e| e.data).collect()
}

/// A rig with an extra doer that only answers: once its task is over, what the loop had in its inbox before it is done.
fn barrier(rig: &Rig) {
    let id = rig.spawn("settle", "idle");
    rig.finished(&id);
}

fn idle() -> Arc<Scripted> {
    Scripted::new("idle", vec![vec![end("ok")]])
}

#[test]
fn a_stop_with_items_open_is_held_and_the_same_turn_goes_on_until_its_list_is_done() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(2, 2, "a"), Beat::Delta("done, I think".into()), Beat::Stop("done, I think", 5_000), Beat::List(0, 2, ""), Beat::Delta("all done".into()), Beat::Stop("all done", 5_000), end("all done")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("do a and b", "stopper");
    let row = rig.finished(&id);
    assert_eq!((row.state, row.todo_left), (State::Done { ok: true }, 0), "{:?}", rig.kinds(&id));
    let stops = data(&rig, &id, "run.stop");
    assert_eq!(stops.iter().map(|s| (s["todo_left"].as_u64(), s["at"].as_str(), s["holds"].as_u64())).collect::<Vec<_>>(), [(Some(2), Some("stop"), Some(0)), (Some(0), Some("stop"), Some(1))]);
    assert_eq!(stops[0]["last"], "done, I think", "what it said last is in the Log (and is a doer's words: tainted for a rule)");
    let held = data(&rig, &id, "run.held");
    assert_eq!(held, [serde_json::json!({ "reason": OPEN_2, "holds": 1, "rule": "followups", "at": "stop" })]);
    assert_eq!(doer.ctls(), [RunCtl::Hold(OPEN_2.into()), RunCtl::Release], "held once with the reason, then let go");
    assert_eq!(doer.starts().len(), 1, "the same run, no follow-up turn");
    let fired = rig.of_kind("rule.fired");
    assert_eq!(fired.iter().map(|e| e.data["then"].as_str().unwrap_or("")).collect::<Vec<_>>(), ["hold"], "the verb is said as itself, not as `cool`");
    let settled = data(&rig, &id, "task.settled");
    assert_eq!((settled[0]["held"].as_u64(), settled[0].get("unproven")), (Some(1), None), "{:?}", settled[0]);
    // a held stop is a boundary: the words before it are narration of their own, not run into the answer
    let said: Vec<String> = data(&rig, &id, "run.message").iter().map(|m| m["text"].as_str().unwrap_or("").to_string()).collect();
    assert_eq!(said, ["done, I think", "all done"], "{said:?}");
    assert_eq!(row.answer.as_deref(), Some("all done"));
}

#[test]
fn past_the_floor_the_stop_is_let_go_and_the_task_is_marked_unproven_never_passed_in_silence() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(1, 1, "a"), Beat::Stop("done", 5_000), Beat::Stop("done", 5_000), Beat::End(Some("done".into()), 1)]]);
    let rig = Rig::based(vec![doer.clone(), idle()], &setting("stop.holds", "1"), |_| {});
    let id = rig.spawn("do a", "stopper");
    let row = rig.finished(&id);
    barrier(&rig);
    assert_eq!(doer.ctls(), [RunCtl::Hold("1 item(s) are still open. Carry on and finish them.".into()), RunCtl::Release]);
    assert_eq!(data(&rig, &id, "run.released"), [serde_json::json!({ "why": "floor", "holds": 1, "rule": "followups" })]);
    let settled = &data(&rig, &id, "task.settled")[0];
    assert_eq!((row.todo_left, settled["held"].as_u64()), (1, Some(1)));
    assert_eq!(settled["unproven"], "held 1 times at its stop and still not done");
    assert_eq!(doer.starts().len(), 1, "a run that stopped is not carried on again at its settle");
}

/// With `stop.holds` at 0 holds are off: a stop a rule would hold is let go at once, said as `off`, and the mark says holds are off, not
/// that it was held no times.
#[test]
fn with_no_holds_a_stop_is_let_go_at_once_and_the_mark_says_holds_are_off() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(1, 1, "a"), Beat::Stop("done", 5_000), Beat::End(Some("done".into()), 1)]]);
    let rig = Rig::based(vec![doer.clone(), idle()], &setting("stop.holds", "0"), |_| {});
    let id = rig.spawn("do a", "stopper");
    rig.finished(&id);
    barrier(&rig);
    assert_eq!(doer.ctls(), [RunCtl::Release]);
    assert_eq!(data(&rig, &id, "run.released"), [serde_json::json!({ "why": "off", "holds": 0, "rule": "followups" })]);
    assert_eq!(data(&rig, &id, "task.settled")[0]["unproven"], "a rule would hold it, and holds are off (`stop.holds` is 0)");
}

/// A doer that waits no time at its stop refuses every word, however soon it comes; its end may reach the loop before the rules
/// have spoken (no pause) or after (a pause). Either way the hold is not dropped: the task is marked, and settles once.
#[test]
fn a_hold_that_comes_after_the_doer_stopped_waiting_marks_the_task_and_the_turn_ends() {
    for pause in [None, Some(200)] {
        let mut beats = vec![Beat::Session("s".into()), Beat::List(2, 2, "a"), Beat::Stop("done", 0)];
        beats.extend(pause.map(Beat::Pause));
        beats.push(Beat::End(Some("done".into()), 2));
        let doer = stopping(vec![beats]);
        let rig = Rig::based(vec![doer.clone(), idle()], "", |_| {});
        let id = rig.spawn("do a and b", "stopper");
        rig.finished(&id);
        barrier(&rig);
        assert_eq!(data(&rig, &id, "run.released"), [serde_json::json!({ "why": "deadline", "holds": 0, "rule": "followups" })], "pause {pause:?}: {:?}", rig.kinds(&id));
        let settled = data(&rig, &id, "task.settled");
        assert_eq!(settled.len(), 1, "pause {pause:?}");
        assert!(settled[0]["unproven"].as_str().is_some_and(|w| w.contains("stop.wait")), "pause {pause:?}: {:?}", settled[0]);
        assert!(settled[0].get("held").is_none());
        assert!(rig.of_kind("rule.dropped").is_empty(), "the hold found its stop: {:?}", rig.of_kind("rule.dropped"));
        // the hold is told and refused, or not told at all when the end came first
        assert!(doer.ctls().iter().all(|c| *c == RunCtl::Hold(OPEN_2.into())) && doer.ctls().len() <= 1, "{:?}", doer.ctls());
    }
}

#[test]
fn a_doer_with_no_stop_and_no_session_is_marked_at_its_settle_not_carried_on() {
    let doer = Scripted::with_caps("plain", Caps { plan: true, ..Caps::default() }, vec![vec![Beat::List(2, 2, "a"), Beat::End(Some("half".into()), 2)]]);
    let rig = Rig::based(vec![doer.clone(), idle()], "", |_| {});
    let id = rig.spawn("do a and b", "plain");
    rig.finished(&id);
    barrier(&rig);
    assert_eq!(data(&rig, &id, "run.stop")[0]["at"], "settle", "its end is read as a stop");
    assert_eq!(data(&rig, &id, "run.released"), [serde_json::json!({ "why": "no-session", "holds": 0, "rule": "followups" })]);
    assert!(data(&rig, &id, "task.settled")[0]["unproven"].as_str().is_some_and(|w| w.contains("no session")));
    assert_eq!(doer.starts().len(), 1);
}

#[test]
fn a_stop_with_nothing_open_is_let_go_and_writes_no_hold() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(0, 1, ""), Beat::Stop("done", 5_000), end("done")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("do a", "stopper");
    rig.finished(&id);
    assert_eq!(doer.ctls(), [RunCtl::Release]);
    assert!(data(&rig, &id, "run.held").is_empty() && data(&rig, &id, "run.released").is_empty());
    assert_eq!(rig.kinds(&id).iter().filter(|k| *k == "run.stop").count(), 1, "the stop, and no second reading of the end");
}

/// A run held at its stop whose turn then ends without stopping again (claude past its own cap of blocks in a row ends the turn by itself)
/// is marked: the hold was given, but what it asked for was never read at a stop.
#[test]
fn a_turn_that_ends_after_a_hold_without_stopping_again_is_marked_unproven() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(2, 2, "a"), Beat::Stop("done", 5_000), Beat::End(Some("done".into()), 2)]]);
    let rig = Rig::based(vec![doer.clone(), idle()], "", |_| {});
    let id = rig.spawn("do a and b", "stopper");
    rig.finished(&id);
    barrier(&rig);
    assert_eq!(doer.ctls(), [RunCtl::Hold(OPEN_2.into())]);
    let settled = &data(&rig, &id, "task.settled")[0];
    assert_eq!(settled["held"].as_u64(), Some(1));
    assert!(settled["unproven"].as_str().is_some_and(|w| w.contains("without stopping again")), "{settled:?}");
    assert_eq!(doer.starts().len(), 1, "a run that stopped is not carried on again at its settle");
}

/// A hold the run refuses for another reason than its wait (its input is gone) is said as that reason, not as a wait that ran out.
#[test]
fn a_hold_refused_for_another_reason_than_the_wait_is_said_as_itself() {
    let doer = stopping(vec![vec![Beat::Session("s".into()), Beat::List(2, 2, "a"), Beat::Deaf("done"), Beat::Pause(200), Beat::End(Some("done".into()), 2)]]);
    let rig = Rig::based(vec![doer.clone(), idle()], "", |_| {});
    let id = rig.spawn("do a and b", "stopper");
    rig.finished(&id);
    barrier(&rig);
    let released = data(&rig, &id, "run.released");
    assert_eq!(released.iter().map(|r| (r["why"].as_str(), r["error"].as_str())).collect::<Vec<_>>(), [(Some("refused"), Some("the child is gone"))], "{:?}", rig.kinds(&id));
    let settled = &data(&rig, &id, "task.settled")[0];
    assert_eq!(settled["unproven"], "the hold could not be given: the child is gone");
}
