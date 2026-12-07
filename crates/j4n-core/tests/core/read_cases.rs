//! A plain line is not read before it goes: no Decider, no quick model and no strong model is asked what it is. It goes as typed to the doer of
//! its chat, which reads it with J4n's tools (`toolbox`). What is timed here is what stood between the line and its doer's turn: the reads took
//! seconds of every line, so a line now starts its turn with no task before it.

use crate::front_cases::{chatty, fx, fx_deciding};
use j4n_core::branch::Switch;
use j4n_core::front::Said;

/// Under every word of `lanes`, with a cheap tier, Deciders and the old switches' settings at hand, the first task a plain line makes is its doer's
/// own turn: no read, look or weighing starts between the line and the turn, and nothing is written of a read.
#[test]
fn a_plain_line_starts_its_doers_turn_with_no_task_and_no_read_before_it() {
    for lanes in [Switch::Single, Switch::Orchestrate] {
        let f = fx_deciding(vec![chatty("claude", &["one", "two"]), chatty("cheap", &[r#"{"kind":"plan","why":"two programs"}"#])], Some("read:kind=split;weigh=answer"), |c| {
            c.doer = Some("claude".into());
            c.lanes = lanes;
            c.chats.screen = true;
            c.orchestrate.look = true;
            c.cheap.doer = Some("cheap".into());
        });
        for line in ["hello", "build a small Flask API in api/ and a Go client for it in cli/"] {
            let before = f.rig.events().len();
            let Said::Started { task } = f.say(line) else { panic!("{lanes:?} {line}: {}", f.rig.dump()) };
            let row = f.rig.finished(&task);
            assert_eq!((row.spec.doer.as_str(), row.spec.role.as_deref()), ("claude", Some("work")), "{lanes:?} {line}: {}", f.rig.dump());
            let after: Vec<_> = f.rig.events().into_iter().skip(before).collect();
            let first = after.iter().position(|e| e.kind.starts_with("task.")).expect("a task event");
            assert_eq!((after[first].kind.as_str(), after[first].task.as_deref()), ("task.queued", Some(task.as_str())), "{lanes:?} {line}: the line's own turn is its first task: {}", f.rig.dump());
            assert!(after.iter().all(|e| !matches!(e.kind.as_str(), "orchestrate.looked" | "intake.read" | "weigh.taken") && !(e.kind == "intake.decided" && e.data["by"] == "read")), "{lanes:?} {line}: {}", f.rig.dump());
        }
        assert!(f.tasks().iter().all(|r| r.spec.doer == "claude"), "the cheap doer is never started: {}", f.rig.dump());
        // the one question left before a line goes is the first line's `intake`, and under these lanes code answers it: no model, once
        let intake = f.rig.of_kind("intake.decided");
        assert!(intake.len() == 1 && intake[0].data["by"] == "front:lanes", "{lanes:?}: {}", f.rig.dump());
        assert!(f.asked.lock().unwrap().iter().all(|q| !q.point.starts_with("read:") && q.point != "weigh" && q.point != "way"), "{:?}", f.asked.lock().unwrap().iter().map(|q| q.point.clone()).collect::<Vec<_>>());
    }
}

#[test]
fn a_second_answer_to_a_question_already_answered_writes_no_row() {
    use crate::scripted::{Beat, Scripted, choice, end};
    let asker = Scripted::new("claude", vec![vec![Beat::Session("s".into()), Beat::Ask(choice("c", "which one?", &[("a", true), ("b", false)])), Beat::Hold, end("done")]]);
    let f = fx(vec![asker], |_| {});
    let j4n_core::front::Said::Started { task } = f.say("start the work") else { panic!("{}", f.rig.dump()) };
    f.rig.until(&task, "waiting", |r| matches!(r.state, j4n_core::task::State::Waiting { .. }));
    let ask = f.rig.tasks.book().open_asks()[0].ask.clone();
    assert!(matches!(f.front.reply("main", &ask, j4n_proto::Reply::Pick { id: "b".into() }), j4n_core::front::Said::Answered { .. }));
    f.rig.finished(&task);
    let before = f.notes().len();
    assert!(matches!(f.front.reply("main", &ask, j4n_proto::Reply::Pick { id: "b".into() }), j4n_core::front::Said::Refused(_)));
    assert_eq!(f.notes().len(), before, "{:?}", f.notes());
}

/// What the app shows, said by one connection: the Terminal panel at the bottom with one tab.
fn desk() -> std::sync::Arc<j4n_core::front::desk::Desk> {
    std::sync::Arc::new(j4n_core::front::desk::Desk::new(|| vec![serde_json::json!({ "session": "1", "title": "bash", "kind": "you", "alive": true })]))
}

fn attach(d: &j4n_core::front::desk::Desk) {
    d.said(7, "left".into(), vec![j4n_wire::PanelAt { id: "terminal".into(), place: "bottom".into(), open: true }, j4n_wire::PanelAt { id: "tasks".into(), place: "hidden".into(), open: false }]);
}

#[test]
fn a_doer_with_a_shell_is_told_of_the_app_s_terminal_on_every_turn_only_while_the_app_is_attached() {
    let d = desk();
    let held = d.clone();
    let f = fx(vec![chatty("claude", &["one", "two", "three"])], move |c| {
        c.doer = Some("claude".into());
        c.desk = Some(held);
    });
    let told = |r: &j4n_core::task::Row| r.spec.input.to_string().contains("j4n term run");
    assert!(!told(&f.turn("hello")), "no app: {}", f.rig.dump());
    attach(&d);
    let r = f.turn("now a program");
    assert!(r.spec.resume.is_some() && told(&r), "a later turn of the session is told: {}", r.spec.input);
    assert!(r.spec.input.to_string().contains("Terminal panel bottom, open, tabs: 1 bash"), "{}", r.spec.input);
    d.gone(7);
    assert!(!told(&f.turn("and again")), "the app went: {}", f.rig.dump());
}
