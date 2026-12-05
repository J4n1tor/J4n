//! The read: a plain line under the switch is read by the Deciders first, by the quick model only for what they left open, and as typed where nothing did.
//! The Deciders here are scripted (`read:kind=one;…`), the model is a scripted cheap doer that plays back an answer, and what code does with the answers is read back from
//! the Log: no word of a line decides where it goes.

use crate::front_cases::{Fx, chatty, fx, fx_deciding};
use j4n_core::branch::Switch;
use j4n_core::front::{Cfg, Said};
use serde_json::Value;

fn looking(c: &mut Cfg) {
    c.doer = Some("claude".into());
    c.lanes = Switch::Orchestrate;
    c.chats.screen = true;
    c.orchestrate.look = true;
    c.cheap.doer = Some("cheap".into());
    // every question may go to the model here; the default is the questions cleared for the model
    c.orchestrate.read_model = ["kind", "goes_on", "chat", "asked"].map(String::from).to_vec();
}

fn looked(f: &Fx) -> Vec<Value> {
    f.rig.of_kind("orchestrate.looked").into_iter().map(|e| e.data).collect()
}

fn model_steps(f: &Fx) -> Vec<j4n_core::task::Row> {
    f.tasks().into_iter().filter(|r| r.spec.role.as_deref() == Some("look")).collect()
}

const SURE: &str = "read:kind=one;read:goes_on=no;read:chat=none;read:asked=none";

#[test]
fn a_decider_sure_of_every_question_settles_the_line_and_no_model_is_called() {
    let f = fx_deciding(vec![chatty("claude", &["done"]), chatty("cheap", &["{}"])], Some(SURE), looking);
    f.turn("fix the typo in the readme");
    let l = &looked(&f)[0];
    assert_eq!(l["read"]["kind"]["by"], "decider:jev", "{l}");
    assert_eq!(l["read"]["kind"]["pick"], "one");
    assert!(l["read"]["open"].as_array().unwrap().is_empty(), "{l}");
    assert_eq!(l["taken"], "one");
    assert!(model_steps(&f).is_empty(), "no model call: {}", f.rig.dump());
    assert!(l["task"].is_null() && l["model"].is_null(), "{l}");
    assert!(f.notes().iter().any(|n| n.starts_with("read as one") && n.contains("decider:jev")), "{:?}", f.notes());
}

#[test]
fn a_decider_under_its_confidence_passes_only_the_open_questions_to_the_model() {
    // the Decider is sure of the kind and says nothing of the doer: the model is asked for the doer alone
    let f = fx_deciding(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"asked": null, "why": "no doer is asked for"}"#])], Some("read:kind=one"), looking);
    f.turn("fix the typo in the readme");
    let steps = model_steps(&f);
    assert_eq!(steps.len(), 1, "{}", f.rig.dump());
    let goal = &steps[0].spec.goal;
    assert!(goal.contains("\"asked\"") && !goal.contains("\"kind\": what the line is") && !goal.contains("Operator-line-catalogue"), "only the open question is put: {goal}");
    let l = &looked(&f)[0];
    assert_eq!((l["read"]["kind"]["by"].as_str(), l["read"]["asked"]["by"].as_str().map(|b| b.starts_with("model:"))), (Some("decider:jev"), Some(true)), "{l}");
    assert_eq!(l["read"]["open"].as_array().unwrap().len(), 0, "{l}");
}

#[test]
fn a_line_a_decider_read_as_split_reaches_the_model_for_its_parts_alone() {
    let parts = r#"{"chats": [{"goal": "rewrite the parser", "writes": true, "doer": "", "model": ""}, {"goal": "port the docs site", "writes": true, "doer": "", "model": ""}], "why": "two places"}"#;
    let f = fx_deciding(vec![chatty("claude", &["done", "done", "done"]), chatty("cheap", &[parts])], Some("read:kind=split;read:goes_on=no;read:chat=none;read:asked=none"), looking);
    f.say("rewrite the parser in src/parse and, separately, port the docs site in web/ to the new theme");
    let steps = model_steps(&f);
    assert_eq!(steps.len(), 1, "the model is asked, for the parts: {}", f.rig.dump());
    assert!(steps[0].spec.goal.contains("read as a split: give its parts") && !steps[0].spec.goal.contains("\"kind\": what the line is"), "{}", steps[0].spec.goal);
    let l = &looked(&f)[0];
    assert_eq!((l["read"]["kind"]["by"].as_str(), l["taken"].as_str(), l["chats"].as_u64()), (Some("decider:jev"), Some("split"), Some(2)), "{l}");
}

#[test]
fn a_line_settled_as_split_is_asked_for_its_parts_with_what_a_split_is_and_never_told_none_will_do() {
    // the kind was the Decider's: the model is not asked it again, but it is told what a split is, a new program of several features among it
    let parts = r#"{"chats": [{"goal": "the engine module", "writes": true, "doer": "", "model": ""}, {"goal": "the screen module", "writes": true, "doer": "", "model": ""}], "why": "two modules"}"#;
    let f = fx_deciding(vec![chatty("claude", &["done", "done", "done"]), chatty("cheap", &[parts])], Some("read:kind=split;read:goes_on=no;read:chat=none;read:asked=none"), looking);
    f.say("build a terminal chess game with an engine module, a pieces module and a screen module");
    let steps = model_steps(&f);
    assert_eq!(steps.len(), 1, "{}", f.rig.dump());
    let goal = &steps[0].spec.goal;
    assert!(goal.contains("read as a split: give its parts") && goal.contains("2 to 4"), "the parts are asked for: {goal}");
    assert!(goal.contains("A part that uses what another part makes") && goal.contains("A new program asked for with several features of its own") && goal.contains("modules that Main sets the interfaces of"), "what a split is: {goal}");
    assert!(!goal.contains("empty unless split") && !goal.contains("\"kind\": what the line is"), "no way out to none, and no kind question: {goal}");
}

#[test]
fn the_tetris_line_with_a_in_it_is_read_and_not_skipped() {
    // `with a` made a model name of the line, and the look was skipped without a word
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind": "one", "asked": null, "why": "one lane"}"#])], looking);
    f.turn("build me a tetris clone in python with a clean screen and use the arrow keys");
    let l = &looked(&f);
    assert_eq!(l.len(), 1, "{:?}", f.notes());
    assert_eq!((l[0]["decision"].as_str(), l[0]["read"]["kind"]["pick"].as_str()), (Some("one"), Some("one")), "{}", l[0]);
    assert!(l[0]["skipped"].is_null() && l[0]["read"]["asked"]["pick"].is_null(), "no doer was asked for: {}", l[0]);
    assert_eq!(f.front.binding("main").unwrap().doer, "claude", "the line named no doer");
}

#[test]
fn with_no_decider_and_no_model_the_line_goes_to_main_as_typed_and_the_row_says_why() {
    let f = fx(vec![chatty("claude", &["done"])], |c| {
        looking(c);
        c.cheap.doer = None;
    });
    f.turn("fix the typo in the readme");
    let l = &looked(&f)[0];
    assert!(l["error"].as_str().is_some_and(|e| e.contains("no cheap tier")), "{l}");
    assert!(l["read"]["kind"].is_null() && !l["read"]["open"].as_array().unwrap().is_empty(), "{l}");
    assert!(f.notes().iter().any(|n| n.starts_with("the line was not read") && n.contains("goes to Main as typed")), "{:?}", f.notes());
    assert!(model_steps(&f).is_empty());
}

#[test]
fn a_line_typed_while_a_task_works_is_not_read_and_the_log_says_so() {
    use crate::scripted::{Beat, Scripted, end};
    let slow = Scripted::new("claude", vec![vec![Beat::Session("s".into()), Beat::Hold, end("done")]]);
    let f = fx(vec![slow, chatty("cheap", &["{}"])], looking);
    let j4n_core::front::Said::Started { task } = f.say("start the work") else { panic!("{}", f.rig.dump()) };
    f.rig.until(&task, "running", |r| r.state == j4n_core::task::State::Running);
    let before = looked(&f).len();
    let _ = f.say("and also the second part");
    let all = looked(&f);
    assert_eq!(all.len(), before + 1, "the skipped line has its row: {}", f.rig.dump());
    assert_eq!(all.last().unwrap()["skipped"], "a task works: the line steers it");
    let _ = f.rig.tasks.ctl(&task, j4n_core::task::Ctl::Abort, j4n_core::change::Actor::Operator);
    f.rig.finished(&task);
}

#[test]
fn a_line_typed_while_a_task_waits_says_whether_it_goes_with_the_answer() {
    use crate::scripted::{Beat, Scripted, approval, choice, end};
    // an approval keeps the line and gives it with the answer; a question of choice does not, and the skip row says only that it waits
    for (ask, want) in [
        (approval("a", "make build"), "a task waits on an approval: the line goes to it with the answer"),
        (choice("c", "which one?", &[("a", true), ("b", false)]), "a task waits on an answer: the line is not sent"),
    ] {
        let asker = Scripted::new("claude", vec![vec![Beat::Session("s".into()), Beat::Ask(ask), Beat::Hold, end("done")]]);
        let f = fx(vec![asker, chatty("cheap", &["{}"])], looking);
        let j4n_core::front::Said::Started { task } = f.say("start the work") else { panic!("{}", f.rig.dump()) };
        f.rig.until(&task, "waiting", |r| matches!(r.state, j4n_core::task::State::Waiting { .. }));
        let before = looked(&f).len();
        let _ = f.say("and also the second part");
        let all = looked(&f);
        assert_eq!(all.len(), before + 1, "the skipped line has its row: {}", f.rig.dump());
        assert_eq!(all.last().unwrap()["skipped"], want);
        let _ = f.rig.tasks.ctl(&task, j4n_core::task::Ctl::Abort, j4n_core::change::Actor::Operator);
        f.rig.finished(&task);
    }
}

/// What a line of the corpus is and what the scripted read says of it: the doer the line asks for (`""`: none), and the doer the line must end up on.
fn corpus() -> Vec<(String, &'static str, &'static str)> {
    // each template is a line whose words would have fooled a word rule (a trigger word before a doer, a model name, a doer's name in prose) or that really asks for a doer
    let prose = [
        "build me a tetris clone with a clean screen",
        "use the arrow keys to move the piece",
        "run the tests on the parser module",
        "compute pi to 50 digits in a script",
        "ask the team whether the release can go out",
        "what do you use for formatting here?",
        "claude is slow today, can you check the retry config",
        "switch to the new theme in the docs site",
        "via the cli, add a --verbose flag",
        "fix the failing test in test_parser.py with a small change",
        "explain how the pi doer is chosen",
        "document the own and test fields of the config",
    ];
    let asked = [
        "please have pi do the refactor of the lexer",
        "ask codex what the retry module does",
        "I want opus on this one: review the diff",
        "let pi write the tests for the gate",
        "get claude to explain the log format",
        "can omp look at the build script?",
    ];
    let mut out = Vec::new();
    for (i, p) in prose.iter().enumerate() {
        for v in ["", "now ", "ok, ", "and ", "then "] {
            let _ = i;
            out.push((format!("{v}{p}"), "", "claude"));
        }
    }
    for (i, p) in asked.iter().enumerate() {
        let doer = ["pi", "pi", "claude", "pi", "claude", "pi"][i];
        out.push((p.to_string(), doer, doer));
    }
    out
}

#[test]
fn sixty_lines_with_words_that_fooled_the_rules_and_lines_that_ask_for_a_doer_go_where_the_scripted_read_says() {
    let cases = corpus();
    assert!(cases.len() >= 60, "{}", cases.len());
    for (line, asked, doer) in &cases {
        let read = if asked.is_empty() { r#"{"kind": "one", "asked": null, "why": "x"}"#.to_string() } else { format!(r#"{{"kind": "one", "asked": {{"doer": "{asked}", "model": ""}}, "why": "x"}}"#) };
        let read: &'static str = Box::leak(read.into_boxed_str());
        let f = fx(vec![chatty("claude", &["a"]), chatty("pi", &["b"]), chatty("cheap", &[read])], looking);
        f.turn(line);
        assert_eq!(f.front.binding("main").unwrap().doer, *doer, "{line:?}: {}", f.rig.dump());
        let l = &looked(&f)[0];
        assert_eq!(l["read"]["asked"]["pick"].is_null(), asked.is_empty(), "{line:?}: {l}");
    }
}

#[test]
fn a_question_the_pilot_did_not_clear_is_not_put_to_the_model_and_the_line_goes_as_typed_for_it() {
    // the default lets the model answer `kind` alone: the doer asked for stays open, and the line is one lane on the doer it had
    let f = fx(vec![chatty("claude", &["a"]), chatty("pi", &["b"]), chatty("cheap", &[r#"{"kind": "one", "asked": {"doer": "pi", "model": ""}, "why": "x"}"#])], |c| {
        looking(c);
        c.orchestrate.read_model = j4n_core::front::look::READ_MODEL.map(String::from).to_vec();
    });
    f.turn("have pi do the refactor of the lexer");
    let steps = model_steps(&f);
    assert_eq!(steps.len(), 1);
    assert!(!steps[0].spec.goal.contains("\"asked\": the doer"), "{}", steps[0].spec.goal);
    let l = &looked(&f)[0];
    assert!(l["read"]["asked"].is_null() && l["read"]["open"].as_array().unwrap().iter().any(|o| o == "read:asked"), "{l}");
    assert_eq!(f.front.binding("main").unwrap().doer, "claude", "the line asked for no doer as far as the read could tell");
}

// ---- the intake read: every plain line, under any lanes ----

/// The intake on, read by the scripted doer `cheap`; lanes stay `single`.
fn intake(c: &mut Cfg) {
    c.doer = Some("claude".into());
    c.intake.read = true;
    c.intake.doer = "cheap".into();
}

fn work(f: &Fx) -> Vec<j4n_core::task::Row> {
    f.tasks().into_iter().filter(|r| r.spec.role.as_deref() != Some("look")).collect()
}

fn decided(f: &Fx) -> Vec<Value> {
    f.rig.of_kind("intake.decided").into_iter().map(|e| e.data).collect()
}

/// Type `line` on a thread of its own and wait for the pick row it puts.
fn row_of(f: &Fx, line: &'static str) -> (std::thread::JoinHandle<j4n_core::front::Said>, j4n_proto::AskView) {
    let front = f.front.clone();
    let job = std::thread::spawn(move || front.say("main", line));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        if let Some(v) = f.front.hand_asks().into_iter().next() {
            return (job, v);
        }
        assert!(!job.is_finished() && std::time::Instant::now() < end, "no pick row was shown\n{}", f.rig.dump());
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn read_intake_an_action_that_only_shows_runs_at_once_and_says_what_it_was_taken_as() {
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind":"action","action":{"command":"usage","args":""},"why":"asks for the usage"}"#])], intake);
    f.say("how much of my plan is left this week");
    assert!(work(&f).is_empty(), "no task: {}", f.rig.dump());
    let d = &decided(&f)[0];
    assert_eq!((d["pick"].as_str(), d["by"].as_str(), d["command"].as_str(), d["safe"].as_bool()), (Some("command"), Some("read"), Some(":usage"), Some(true)), "{d}");
    let notes = f.notes();
    assert!(notes.iter().any(|n| n.starts_with("read as action `:usage`")), "{notes:?}");
    assert!(notes.iter().any(|n| n == "took this as `:usage`; to send it to the model as it is: `:ask how much of my plan is left this week`"), "{notes:?}");
    let l = &looked(&f)[0];
    assert_eq!((l["decision"].as_str(), l["intake"].as_bool(), l["action"]["command"].as_str()), (Some("action"), Some(true), Some("usage")), "{l}");
    // the read was the quick model's own, with J4n's actions beside the line, and no Decider was asked
    let step = &model_steps(&f)[0];
    assert!(step.spec.goal.contains("J4n's actions") && step.spec.goal.contains("usage") && step.spec.goal.contains("\"unsure\""), "{}", step.spec.goal);
}

#[test]
fn read_intake_an_action_that_changes_things_waits_for_a_yes_on_a_card_and_runs_only_on_it() {
    let quit = r#"{"kind":"action","action":{"command":"quit","args":""},"why":"leave"}"#;
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[quit])], intake);
    let (job, row) = row_of(&f, "close everything down");
    assert_eq!((row.shape, row.question.as_str()), (j4n_proto::Shape::YesNo, "run `:quit`?"), "{row:?}");
    f.front.reply("main", &row.ask, j4n_proto::Reply::No);
    assert_eq!(job.join().unwrap(), j4n_core::front::Said::Nothing);
    assert_eq!(decided(&f)[0]["answer"], "no");
    assert!(f.notes().iter().any(|n| n == "not run: `:quit` · the line was not sent") && work(&f).is_empty(), "{:?}", f.notes());
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[quit])], intake);
    let (job, row) = row_of(&f, "close everything down");
    f.front.reply("main", &row.ask, j4n_proto::Reply::Yes);
    assert_eq!(job.join().unwrap(), j4n_core::front::Said::Quit);
    assert_eq!(decided(&f)[0]["answer"], "yes");
    // a run with nobody at the keyboard reads no line: it goes on as typed
    let f = crate::front_cases::fx_headless(vec![chatty("claude", &["done"]), chatty("cheap", &[quit])], None, intake);
    f.turn("close everything down");
    assert!(model_steps(&f).is_empty(), "{}", f.rig.dump());
}

#[test]
fn read_intake_a_command_that_is_none_goes_on_as_typed() {
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind":"action","action":{"command":"frobnicate","args":"x"},"why":"?"}"#])], intake);
    f.turn("frobnicate the widgets");
    assert_eq!(work(&f).len(), 1, "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n.contains("`:frobnicate x`, which is no command of J4n here: it goes on as typed")), "{:?}", f.notes());
}

#[test]
fn read_intake_unsure_puts_one_card_and_its_picks_route() {
    let vague = r#"{"kind":"unsure","action":{"command":"usage","args":""},"why":"too vague"}"#;
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[vague])], intake);
    let (job, row) = row_of(&f, "do the thing");
    assert_eq!(row.options.iter().map(|o| (o.id.as_str(), o.recommended)).collect::<Vec<_>>(), [("one", true), ("split", false), ("answer", false), ("action", false)], "{row:?}");
    assert!(row.options[3].label == "run `:usage`" && row.why.contains("too vague"), "{row:?}");
    f.front.reply("main", &row.ask, j4n_proto::Reply::Yes);
    assert!(matches!(job.join().unwrap(), j4n_core::front::Said::Started { .. }));
    assert_eq!(f.rig.of_kind("orchestrate.way")[0].data["pick"], "one");
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[vague])], intake);
    let (job, row) = row_of(&f, "do the thing");
    f.front.reply("main", &row.ask, j4n_proto::Reply::Pick { id: "action".into() });
    job.join().unwrap();
    assert!(work(&f).is_empty() && f.notes().iter().any(|n| n == "ran `:usage`: you picked it"), "{:?}", f.notes());
}

#[test]
fn read_intake_plan_with_an_answer_that_is_no_plan_goes_on_as_one_task_and_says_why() {
    // the planner answers words, not a plan: the line goes on to the thread's doer as typed, and is decided once
    let f = fx(vec![chatty("claude", &["I would start with the API", "done"]), chatty("cheap", &[r#"{"kind":"plan","why":"two programs"}"#])], intake);
    let line = "make a small Flask API in api/ and a Go CLI client in cli/";
    let Said::Started { task } = f.say(line) else { panic!("{}", f.rig.dump()) };
    f.rig.finished(&task);
    assert!(f.notes().iter().any(|n| n == "no plan: the answer holds no JSON object · it goes on as one task"), "{:?}", f.notes());
    let plan = &f.rig.of_kind("orchestrate.plan")[0].data;
    assert_eq!(plan["error"], "the answer holds no JSON object", "{plan}");
    assert_eq!(work(&f).iter().filter(|r| r.spec.role.as_deref() == Some("work") && r.spec.goal.contains(line)).count(), 1, "{}", f.rig.dump());
    let d = decided(&f);
    assert_eq!(d.len(), 1, "the line is decided once: {d:?}");
    assert!(d[0]["by"].as_str().is_some_and(|b| b.starts_with("read:model:")) && d[0]["pick"] == "plan", "{d:?}");
    assert!(!f.notes().iter().any(|n| n.contains("not built yet") || n.contains("planning runs in a later step")), "{:?}", f.notes());
}

#[test]
fn read_intake_a_read_too_slow_lets_the_line_go_on_and_says_why() {
    use crate::scripted::{Beat, Scripted, end};
    let mute = Scripted::new("cheap", vec![vec![Beat::Session("s".into()), Beat::Hold, end("{}")]]);
    let f = fx(vec![chatty("claude", &["done"]), mute], |c| {
        intake(c);
        c.intake.wait = std::time::Duration::from_millis(300);
    });
    f.turn("fix the typo in the readme");
    assert_eq!(work(&f).len(), 1, "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n.starts_with("the line was not read: no reply came in") && n.ends_with("it goes on as typed")), "{:?}", f.notes());
}

#[test]
fn read_intake_leaves_commands_and_named_doers_alone() {
    let f = fx(vec![chatty("claude", &["done", "done"]), chatty("cheap", &["{}"])], intake);
    f.say(":status");
    f.turn("@claude fix the typo in the readme");
    assert!(model_steps(&f).is_empty(), "{}", f.rig.dump());
}

#[test]
fn read_intake_on_claude_alone_reads_every_line_on_haiku() {
    let direct = r#"{"kind":"direct","why":"one fix"}"#;
    let f = fx(vec![chatty("claude", &[direct, "done", direct, "done"])], |c| {
        c.intake.read = true;
    });
    f.turn("fix the typo in the readme");
    f.turn("and the one in the changelog");
    let steps = model_steps(&f);
    assert_eq!(steps.len(), 2, "{}", f.rig.dump());
    assert!(steps.iter().all(|s| (s.spec.doer.as_str(), s.spec.tune.model.as_deref()) == ("claude", Some("haiku"))), "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n.starts_with("read as direct")), "{:?}", f.notes());
}

#[test]
fn read_intake_on_the_chat_s_own_doer_carries_on_no_session_and_leaves_the_chat_s_session_alone() {
    use crate::scripted::{Beat, Scripted, end, say};
    let direct = r#"{"kind":"direct","why":"one change"}"#;
    let turn = |s: &str, a: &str| vec![Beat::Session(s.into()), say(a), end(a)];
    let pi = Scripted::new("pi", vec![turn("r1", direct), turn("w1", "done"), turn("r2", direct), turn("w1", "done")]);
    let f = fx(vec![pi], |c| {
        c.doer = Some("pi".into());
        c.intake.read = true;
        c.intake.doer = "pi".into();
    });
    f.turn("fix the typo in the readme");
    f.turn("and the one in the changelog");
    let (reads, work): (Vec<_>, Vec<_>) = f.tasks().into_iter().partition(|r| r.spec.role.as_deref() == Some("look"));
    assert_eq!(reads.len(), 2, "pi reads every line: {}", f.rig.dump());
    assert!(reads.iter().all(|r| r.spec.resume.is_none()), "a read carries on no session: {reads:?}");
    assert_eq!(work.last().and_then(|r| r.spec.resume.as_ref()).map(|s| s.id.as_str()), Some("w1"), "the chat goes on in its own session: {}", f.rig.dump());
}

#[test]
fn read_intake_leaves_an_answer_to_an_open_question_alone() {
    use crate::scripted::{Beat, Scripted, choice, end};
    let asker = Scripted::new("claude", vec![vec![Beat::Session("s".into()), Beat::Ask(choice("c", "which one?", &[("a", true), ("b", false)])), Beat::Hold, end("done")]]);
    let f = fx(vec![asker, chatty("cheap", &["{}"])], intake);
    let j4n_core::front::Said::Started { task } = f.say("start the work") else { panic!("{}", f.rig.dump()) };
    f.rig.until(&task, "waiting", |r| matches!(r.state, j4n_core::task::State::Waiting { .. }));
    let steps = model_steps(&f).len();
    assert!(matches!(f.say("b"), j4n_core::front::Said::Answered { .. }), "{}", f.rig.dump());
    assert_eq!(model_steps(&f).len(), steps, "the answer is not read: {}", f.rig.dump());
    f.rig.finished(&task);
}

#[test]
fn read_intake_a_second_answer_to_a_question_already_answered_writes_no_row() {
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

#[test]
fn read_intake_falls_back_to_claude_when_the_pi_read_fails() {
    let f = fx(vec![chatty("pi", &["no json here"]), chatty("claude", &[r#"{"kind":"direct","why":"one fix"}"#, "done"])], |c| {
        c.intake.read = true;
    });
    f.turn("fix the typo in the readme");
    let steps = model_steps(&f);
    let doers: Vec<&str> = steps.iter().map(|s| s.spec.doer.as_str()).collect();
    assert_eq!(doers, ["pi", "claude"], "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n.starts_with("read as direct")), "{:?}", f.notes());
}

/// What the app shows, said by one connection: the Terminal panel at the bottom with one tab.
fn desk() -> std::sync::Arc<j4n_core::front::desk::Desk> {
    std::sync::Arc::new(j4n_core::front::desk::Desk::new(|| vec![serde_json::json!({ "session": "1", "title": "bash", "kind": "you", "alive": true })]))
}

fn attach(d: &j4n_core::front::desk::Desk) {
    d.said(7, "left".into(), vec![j4n_wire::PanelAt { id: "terminal".into(), place: "bottom".into(), open: true }, j4n_wire::PanelAt { id: "tasks".into(), place: "hidden".into(), open: false }]);
}

#[test]
fn read_intake_is_shown_the_exchange_before_the_line_and_the_app_s_layout_and_a_run_there_waits_for_a_yes() {
    let d = desk();
    let direct = r#"{"kind":"direct","why":"a new program"}"#;
    let shell = r#"{"kind":"action","action":{"command":"shell","args":"python3 snake.py"},"why":"run the game"}"#;
    let held = d.clone();
    let f = fx(vec![chatty("claude", &["Wrote snake.py: run it with python3 snake.py", "done"]), chatty("cheap", &[direct, shell])], move |c| {
        intake(c);
        c.desk = Some(held);
    });
    f.turn("write me a very basic snake game in python that runs in the terminal");
    // the first read was made with no app attached and nothing said before it
    let first = &model_steps(&f)[0];
    assert!(!first.spec.goal.contains("The operator's app now") && !first.spec.goal.contains("The exchange before"), "{}", first.spec.goal);
    attach(&d);
    let (job, row) = row_of(&f, "run it in the terminal below");
    assert_eq!((row.shape, row.question.as_str()), (j4n_proto::Shape::YesNo, "run `:shell python3 snake.py`?"), "{row:?}");
    f.front.reply("main", &row.ask, j4n_proto::Reply::No);
    assert_eq!(job.join().unwrap(), Said::Nothing);
    let read = &model_steps(&f)[1];
    let goal = &read.spec.goal;
    assert!(goal.contains("The operator's app now (data): chat left · Terminal panel bottom, open, tabs: 1 bash · Tasks panel hidden"), "{goal}");
    assert!(goal.contains("operator: write me a very basic snake game in python that runs in the terminal\nanswer: Wrote snake.py: run it with python3 snake.py"), "{goal}");
    assert!(goal.contains("run a program in a new tab of the app's Terminal panel"), "{goal}");
    // the read's task is J4n's helper, called by the line it read and never by its prompt
    assert_eq!((read.spec.helper(), read.spec.title().as_str()), (Some("read"), "run it in the terminal below"));
    assert_eq!((work(&f)[0].spec.helper(), work(&f)[0].spec.title().as_str()), (None, "write me a very basic snake game in python that runs in the terminal"));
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

// ---- the strong read: what the fast read does not settle, a strong model reads with the whole context ----

/// The intake with the strong read on, by the scripted doer `strong`.
fn strong(c: &mut Cfg) {
    intake(c);
    c.intake.strong = true;
    c.intake.strong_doer = "strong".into();
}

fn strong_steps(f: &Fx) -> Vec<j4n_core::task::Row> {
    model_steps(f).into_iter().filter(|r| r.spec.input["strong"] == true).collect()
}

#[test]
fn read_strong_a_sure_action_a_sure_answer_and_a_sure_direct_line_stay_with_the_fast_read() {
    for (fast, line) in [
        (r#"{"kind":"action","sure":0.95,"refers_back":false,"action":{"command":"usage","args":""},"why":"usage"}"#, "how much of my plan is left this week"),
        (r#"{"kind":"answer","sure":0.9,"refers_back":true,"why":"a question"}"#, "what did that do?"),
        (r#"{"kind":"direct","sure":0.85,"refers_back":false,"why":"one fix"}"#, "fix the typo in the readme"),
    ] {
        let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[fast]), chatty("strong", &[r#"{"kind":"answer","why":"x"}"#])], strong);
        f.say(line);
        assert!(strong_steps(&f).is_empty(), "{line}: no strong read\n{}", f.rig.dump());
        assert!(f.notes().iter().any(|n| n.starts_with("read as ") && n.contains(" · fast · ")), "{line}: {:?}", f.notes());
        assert_eq!(f.rig.of_kind("orchestrate.looked")[0].data["decided"], "fast");
    }
}

#[test]
fn read_strong_each_trigger_sends_the_line_to_the_strong_read() {
    for (fast, why) in [
        (r#"{"kind":"plan","sure":0.99,"why":"two programs"}"#, "plan"),
        (r#"{"kind":"unsure","sure":0.9,"why":"vague"}"#, "unsure"),
        (r#"{"kind":"direct","sure":0.5,"refers_back":false,"why":"maybe"}"#, "sure 0.50"),
        (r#"{"kind":"action","why":"no sureness said"}"#, "sure 0.00"),
        (r#"{"kind":"direct","sure":0.95,"refers_back":true,"why":"it"}"#, "refers back"),
        ("no json here", "the fast read failed"),
    ] {
        let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[fast]), chatty("strong", &[r#"{"kind":"answer","why":"a reply"}"#])], strong);
        f.turn("make it faster");
        let steps = strong_steps(&f);
        assert_eq!(steps.len(), 1, "{why}: {}", f.rig.dump());
        assert_eq!((steps[0].spec.doer.as_str(), steps[0].spec.tune.effort.as_deref()), ("strong", Some("high")), "{why}");
        assert!(f.notes().iter().any(|n| n.starts_with("thinking it through (") && n.contains(&format!("… · {why}"))), "{why}: {:?}", f.notes());
        let l = &f.rig.of_kind("orchestrate.looked")[0].data;
        assert_eq!((l["decided"].as_str(), l["decision"].as_str()), (Some("strong"), Some("answer")), "{why}: {l}");
        assert!(l["escalated"].as_str().is_some_and(|e| e.starts_with(why)), "{why}: {l}");
    }
}

#[test]
fn read_strong_writes_the_task_of_a_line_that_refers_back_and_the_doer_is_given_it_after_the_line() {
    let d = desk();
    let held = d.clone();
    let first = r#"{"kind":"direct","sure":0.95,"refers_back":false,"why":"one change"}"#;
    let back = r#"{"kind":"direct","sure":0.9,"refers_back":true,"why":"it"}"#;
    let written = r#"{"kind":"direct","task":{"goal":"make the parser in src/parse.rs faster","done_when":"the parse bench runs in half the time","files":["src/parse.rs"],"notes":"it is the parser of the turn before"},"why":"it is the parser"}"#;
    let f = fx(vec![chatty("claude", &["Wrote the parser in src/parse.rs", "done"]), chatty("cheap", &[first, back]), chatty("strong", &[written])], move |c| {
        strong(c);
        c.desk = Some(held);
    });
    f.turn("write a parser for the config files in src/parse.rs");
    attach(&d);
    let work = f.turn("make it faster");
    assert!(work.spec.goal.contains("make it faster\n\nJ4n's reading:\ngoal: make the parser in src/parse.rs faster\ndone when: the parse bench runs in half the time\nfiles: src/parse.rs\nnotes: it is the parser of the turn before"), "{}", work.spec.goal);
    // the strong read was shown the turn before, the app's layout and the plan's shape
    let goal = &strong_steps(&f)[0].spec.goal;
    assert!(goal.contains("operator: write a parser for the config files in src/parse.rs\nanswer: Wrote the parser in src/parse.rs"), "{goal}");
    assert!(goal.contains("The operator's app now (data): chat left · Terminal panel bottom"), "{goal}");
    assert!(goal.contains("\"roadmap\"") && goal.contains("J4n's actions") && goal.contains("The quick read said (data): kind direct, sure 0.90, refers_back true"), "{goal}");
    assert!(f.notes().iter().any(|n| n.starts_with("read as direct · strong after fast (refers back)")), "{:?}", f.notes());
}

#[test]
fn read_strong_that_fails_leaves_the_fast_read_or_the_line_as_typed() {
    // the fast read was not sure: its word stands when the strong read gives no answer
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind":"direct","sure":0.5,"why":"maybe"}"#]), chatty("strong", &["I think it is a fix"])], strong);
    let work = f.turn("fix the typo in the readme");
    assert_eq!(work.spec.goal.lines().next(), Some("fix the typo in the readme"), "{}", f.rig.dump());
    assert!(!work.spec.goal.contains("J4n's reading"));
    assert!(f.notes().iter().any(|n| n == "thinking it through failed: the answer holds no JSON object · the fast read stands"), "{:?}", f.notes());
    // neither read answered: the line goes as typed and the row says both
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &["no"]), chatty("strong", &["no"])], strong);
    f.turn("fix the typo in the readme");
    assert!(f.notes().iter().any(|n| n.starts_with("the line was not read: ") && n.contains("thinking it through failed") && n.ends_with("it goes on as typed")), "{:?}", f.notes());
}

#[test]
fn read_strong_unsure_puts_its_own_readings_on_the_card() {
    let unsure = r#"{"kind":"unsure","options":["fix the failing login test","write the README"],"why":"the thing is not said"}"#;
    let f = fx(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind":"unsure","sure":0.9,"why":"vague"}"#]), chatty("strong", &[unsure])], strong);
    let (job, row) = row_of(&f, "do the thing");
    assert_eq!(row.options.iter().map(|o| (o.label.as_str(), o.recommended)).collect::<Vec<_>>(), [("fix the failing login test", true), ("write the README", false)], "{row:?}");
    f.front.reply("main", &row.ask, j4n_proto::Reply::Pick { id: row.options[1].id.clone() });
    assert!(matches!(job.join().unwrap(), Said::Started { .. }));
    let task = work(&f).into_iter().last().unwrap();
    let task = f.rig.finished(&task.id);
    assert!(task.spec.goal.contains("do the thing\n\nWhat the operator means, in their words: write the README"), "{}", task.spec.goal);
}

#[test]
fn read_under_orchestrate_mains_line_takes_the_intake_read_fast_then_strong_and_not_the_decider_ladder() {
    // the Decider is sure of every question, so the ladder would settle the line with no model; the intake reads it instead
    let both = |c: &mut Cfg| {
        looking(c);
        strong(c);
    };
    let f = fx_deciding(vec![chatty("claude", &["done"]), chatty("cheap", &[r#"{"kind":"direct","sure":0.5,"why":"maybe"}"#]), chatty("strong", &[r#"{"kind":"answer","why":"a reply"}"#])], Some(SURE), both);
    assert!(f.front.main_works(), "Main works its lines under orchestrate");
    f.turn("make it faster");
    let l = &looked(&f)[0];
    assert_eq!((l["intake"].as_bool(), l["decided"].as_str(), l["decision"].as_str()), (Some(true), Some("strong"), Some("answer")), "{l}");
    assert!(l["read"]["kind"]["by"].as_str().is_none_or(|b| !b.starts_with("decider:")), "no Decider settles the kind: {l}");
    let steps = model_steps(&f);
    assert_eq!(steps.iter().filter(|r| r.spec.doer == "cheap").count(), 1, "the fast read: {}", f.rig.dump());
    assert_eq!(strong_steps(&f).len(), 1, "the strong read: {}", f.rig.dump());
    // with the intake off, the ladder still reads Main's lines
    let f = fx_deciding(vec![chatty("claude", &["done"]), chatty("cheap", &["{}"])], Some(SURE), looking);
    f.turn("fix the typo in the readme");
    assert_eq!(looked(&f)[0]["read"]["kind"]["by"], "decider:jev", "{}", f.rig.dump());
}
