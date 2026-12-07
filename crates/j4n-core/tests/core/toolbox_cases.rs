//! The front's side of J4n's toolbox: `switch` switches the chat (for good, or for one turn and back), a turn that only reads is
//! refused what acts, a key is never set, and `ask_operator`'s pick comes back as its label.

use crate::front_cases::{chatty, fx};
use j4n_core::ask::{Answer, AskShape};
use j4n_core::toolbox::{Toolbox, answered, ask_spec};
use serde_json::json;

#[test]
fn switch_switches_the_chat_and_once_goes_back_after_its_one_turn() {
    let f = fx(vec![chatty("claude", &["one", "two", "three"]), chatty("pi", &["p1", "p2"])], |_| {});
    let task = f.turn("hello").id;
    let doer = |f: &crate::front_cases::Fx| f.front.binding("main").map(|b| b.doer).unwrap_or_default();
    assert_eq!(doer(&f), "claude");
    let said = Toolbox::call(&f.front, &task, "switch", &json!({ "doer": "pi", "scope": "chat" }), false).expect("switches");
    assert!(said.contains("pi"), "{said}");
    assert_eq!(doer(&f), "pi", "a picked switch is done, not dropped");
    // once: the next turn runs on claude, then the chat is pi's again
    Toolbox::call(&f.front, &task, "switch", &json!({ "doer": "claude", "scope": "once" }), false).expect("switches once");
    assert_eq!(doer(&f), "claude");
    let row = f.turn("again");
    assert_eq!(row.spec.doer, "claude");
    f.front.plan_step("main");
    assert_eq!(doer(&f), "pi", "{}", f.rig.dump());
    // what acts is refused in a turn that only reads; an unknown doer and a bad scope are refused
    assert!(Toolbox::call(&f.front, &task, "switch", &json!({ "doer": "claude", "scope": "chat" }), true).unwrap_err().contains("only reads"));
    assert!(Toolbox::call(&f.front, &task, "switch", &json!({ "doer": "nobody", "scope": "chat" }), false).is_err());
    assert!(Toolbox::call(&f.front, &task, "switch", &json!({ "doer": "pi", "scope": "always" }), false).is_err());
    assert_eq!(doer(&f), "pi");
}

#[test]
fn a_setting_that_holds_a_key_is_never_set_by_a_tool_and_history_reads_the_chat() {
    let f = fx(vec![chatty("claude", &["the answer"])], |_| {});
    let task = f.turn("what is here").id;
    assert!(Toolbox::call(&f.front, &task, "setting", &json!({ "id": "doer.keys", "value": "claude" }), false).is_err());
    let read = Toolbox::call(&f.front, &task, "history_read", &json!({}), false).expect("reads");
    assert!(read.contains("operator: what is here") && read.contains("the answer"), "{read}");
    assert!(Toolbox::call(&f.front, &task, "plan", &json!({ "parts": [] }), true).unwrap_err().contains("only reads"));
}

#[test]
fn ask_operator_is_a_pick_card_with_short_labels_and_the_pick_comes_back_as_its_label() {
    let long = "a label far longer than the card can show on one line of it";
    let (spec, labels) = ask_spec("t#1", &json!({ "question": "Which way?", "options": [{ "label": "switch to pi", "detail": "cheaper" }, { "label": long }] })).unwrap();
    let AskShape::Choice { options } = &spec.shape else { panic!("{spec:?}") };
    assert_eq!((options[0].label.as_str(), options[0].note.as_str()), ("switch to pi", "cheaper"));
    assert!(options[1].label.chars().count() <= j4n_core::toolbox::LABEL_MAX && options[1].note.contains(long), "{:?}", options[1]);
    assert_eq!(answered(&labels, &Answer::Pick { id: "1".into() }), "switch to pi");
    assert_eq!(answered(&labels, &Answer::Pick { id: "2".into() }), long, "the whole label, not the cut one");
    assert_eq!(answered(&labels, &Answer::Text { text: "neither".into() }), "neither");
    let (text, _) = ask_spec("t#2", &json!({ "question": "Why?" })).unwrap();
    assert_eq!(text.shape, AskShape::Text);
    assert!(ask_spec("t#3", &json!({ "options": [] })).is_err());
}

/// `plan` from the chat's doer starts its parts as chats, as a plan of the intake does, and the Log keeps the plan.
#[test]
fn plan_from_the_chats_doer_starts_its_parts_and_keeps_the_plan() {
    use crate::branch_validate::{Held, doer};
    let held = Held::new();
    let f = crate::front_cases::fx_placed(vec![chatty("claude", &["hello", "joined"]), doer("pi", &["part one"])], None, vec![held.place()], |c| c.doer = Some("claude".into()));
    let task = f.turn("hi").id;
    let part = json!({ "id": "api", "goal": "build the api", "paths": [], "writes": ["api/app.py"], "done": "the api runs", "doer": "pi", "model": "", "mode": "write", "effort": "low", "features": [], "context": "brief", "checks": [] });
    let said = Toolbox::call(&f.front, &task, "plan", &json!({ "parts": [part] }), false).unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
    assert!(said.starts_with("started: c1"), "{said}");
    let plan = f.rig.of_kind("orchestrate.plan");
    assert_eq!(plan.len(), 1, "{}", f.rig.dump());
    assert_eq!(plan[0].data["parts"][0]["id"], "api", "{:?}", plan[0].data);
    let chats: Vec<_> = f.tasks().into_iter().filter(|r| r.spec.input.get("chat").is_some() && r.spec.role.as_deref() == Some("work")).collect();
    assert_eq!((chats.len(), chats[0].spec.doer.as_str()), (1, "pi"), "{}", f.rig.dump());
}

/// A setting that decides what J4n may do is never set by the chat's doer; another is set at once, as an edit the operator can undo.
#[test]
fn a_setting_that_decides_what_j4n_may_do_is_never_set_by_the_chats_doer() {
    let f = crate::front_cases::fx_proposing(vec![chatty("claude", &["the answer", "again"])], |_| {});
    let task = f.turn("what is here").id;
    let why = Toolbox::call(&f.front, &task, "setting", &json!({ "id": "approval.offer", "value": "empty" }), false).unwrap_err();
    assert!(why.contains("only the operator"), "{why}");
    for (id, value) in [("qc.jev", json!(true)), ("offload.cap_usd", json!(50)), ("web.search", json!("on"))] {
        let why = Toolbox::call(&f.front, &task, "setting", &json!({ "id": id, "value": value }), false).unwrap_err();
        assert!(why.contains("only the operator"), "{id}: {why}");
    }
    assert!(f.rig.of_kind("edit.applied").is_empty() && f.rig.of_kind("proposal.made").is_empty(), "{}", f.rig.dump());
    let said = Toolbox::call(&f.front, &task, "setting", &json!({ "id": "check.after", "value": true }), false).unwrap_or_else(|e| panic!("{e}"));
    assert!(!said.contains("proposed"), "{said}");
    assert_eq!(f.rig.of_kind("edit.applied").len(), 1, "{}", f.rig.dump());
}
