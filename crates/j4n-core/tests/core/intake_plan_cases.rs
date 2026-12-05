//! A line the intake read as `plan`, under `single`: one planner (claude's opus at high effort when nothing is pinned) writes the plan and the briefs, the
//! plan is shown as rows and kept in the Log (`orchestrate.plan`), its questions are put before any part starts, and the parts start at once as chats with no
//! yes card, each on the doer, model and effort the planner picked. Their ends gather in the thread the line was typed in. Doers are scripted.

use crate::branch_validate::{CLEAN, Held, Rig3, caps, checker, doer};
use crate::front_cases::{Fx, chatty, fx_placed};
use crate::scripted::{Beat, Scripted};
use j4n_core::front::{Cfg, Said};
use serde_json::{Value, json};

const LINE: &str = "build a small Flask API in api/ with users and posts, and a Go command line client for it in cli/";
const READ: &str = r#"{"kind":"plan","why":"two programs"}"#;

fn intake(c: &mut Cfg) {
    c.doer = Some("claude".into());
    c.intake.read = true;
    c.intake.doer = "cheap".into();
}

fn part(id: &str, writes: &[&str], effort: &str) -> Value {
    let mode = if writes.is_empty() { "read" } else { "write" };
    json!({ "id": id, "goal": format!("build the {id}"), "paths": [], "writes": writes, "done": format!("the {id} runs"), "doer": "pi", "model": "", "mode": mode, "effort": effort, "features": [], "context": "brief", "checks": [] })
}

/// A plan answer: the parts, and the plan's own fields beside them.
fn plan(parts: Vec<Value>, extra: Value) -> String {
    let mut v = json!({ "roadmap": ["api", "cli"], "map": "api/ and cli/", "tips": ["keep the API schema first"], "advice": "Build the API first and test the client against it.", "risks": ["ports"], "chats": parts, "main": "" });
    v.as_object_mut().unwrap().extend(extra.as_object().cloned().unwrap_or_default());
    v.to_string()
}

fn rig(answer: &str, tune: impl FnOnce(&mut Cfg)) -> Fx {
    let held = Held::new();
    let doers = vec![chatty("claude", &[answer, "joined"]), doer("pi", &["part one", "part two"]), chatty("cheap", &[READ])];
    fx_placed(doers, None, vec![held.place()], |c| {
        intake(c);
        tune(c);
    })
}

fn events(f: &Fx, kind: &str) -> Vec<Value> {
    f.rig.of_kind(kind).into_iter().map(|e| e.data).collect()
}

fn chat_tasks(f: &Fx) -> Vec<j4n_core::task::Row> {
    f.tasks().into_iter().filter(|r| r.spec.input.get("chat").is_some() && r.spec.role.as_deref() == Some("work")).collect()
}

fn planning(f: &Fx) -> j4n_core::task::Row {
    f.tasks().into_iter().find(|r| r.spec.role.as_deref() == Some("split")).unwrap_or_else(|| panic!("no planning turn\n{}", f.rig.dump()))
}

#[test]
fn intake_plan_of_two_parts_starts_two_chats_under_single_with_no_yes_card_and_keeps_the_plan() {
    let f = rig(&plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], json!({})), |_| {});
    let said = f.say(LINE);
    assert_eq!(said, Said::Nothing, "{}", f.rig.dump());
    // the planner: claude's opus at high effort, nothing pinned
    let p = planning(&f);
    assert_eq!((p.spec.doer.as_str(), p.spec.tune.model.as_deref(), p.spec.tune.effort.as_deref()), ("claude", Some("opus"), Some("high")), "{:?}", p.spec);
    assert!(p.spec.goal.contains("\"roadmap\"") && p.spec.goal.contains("\"effort\": \"low|medium|high|xhigh\"") && p.spec.goal.contains("A plan may have one part"), "{}", p.spec.goal);
    // two chats, each on its part's effort, and no card of any kind
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 2, "{}", f.rig.dump());
    let briefed = events(&f, "chat.briefed");
    let effort = |id: &str| briefed.iter().find(|b| b["id"] == id).and_then(|b| chats.iter().find(|r| r.id == b["task"].as_str().unwrap_or_default())).and_then(|r| r.spec.tune.effort.clone());
    assert_eq!((effort("api").as_deref(), effort("cli").as_deref()), (Some("high"), Some("low")));
    assert!(chats.iter().all(|r| r.spec.place == "worktree" && r.spec.input["parent"] == "main"), "{chats:?}");
    assert!(f.front.split_asks().is_empty() && f.front.hand_asks().is_empty());
    assert!(f.front.chats_on(), "a plan's chats are shown under single");
    // the Log keeps the whole plan
    let e = &events(&f, "orchestrate.plan")[0];
    assert_eq!((e["planner"]["doer"].as_str(), e["planner"]["effort"].as_str()), (Some("claude"), Some("high")), "{e}");
    assert_eq!((e["roadmap"].clone(), e["tips"].clone(), e["map"].clone()), (json!(["api", "cli"]), json!(["keep the API schema first"]), json!("api/ and cli/")), "{e}");
    assert_eq!(e["parts"].as_array().map(|p| p.iter().map(|p| (p["id"].as_str().unwrap(), p["effort"].as_str().unwrap())).collect::<Vec<_>>()), Some(vec![("api", "high"), ("cli", "low")]), "{e}");
    assert_eq!(e["started"].as_array().map(Vec::len), Some(2), "{e}");
    assert_eq!(events(&f, "intake.decided")[0]["pick"], "plan");
    // and the chat shows it as rows
    let notes = f.notes();
    for want in ["plan · claude · opus · high · ", "1 api → 2 cli", "api  pi · high  build the api", "cli  pi · low  build the cli", "tips · keep the API schema first", "advice · Build the API first"] {
        assert!(notes.iter().any(|n| n.starts_with(want)), "{want:?} in {notes:?}");
    }
    assert!(notes.iter().any(|n| n.starts_with("started c") && n.contains("their ends gather here")), "{notes:?}");
    assert!(!notes.iter().any(|n| n.contains("which is off · ⏎ turns it on")), "the pack lanes is not proposed: {notes:?}");
}

#[test]
fn intake_plan_of_one_part_still_picks_its_doer_and_effort_and_shows_the_tips() {
    let f = rig(&plan(vec![part("api", &["api/app.py"], "medium")], json!({ "roadmap": ["api"] })), |_| {});
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 1, "{}", f.rig.dump());
    assert_eq!((chats[0].spec.doer.as_str(), chats[0].spec.tune.effort.as_deref()), ("pi", Some("medium")));
    assert_eq!(events(&f, "orchestrate.plan")[0]["parts"].as_array().map(Vec::len), Some(1));
    assert!(f.notes().iter().any(|n| n.starts_with("tips · keep the API schema first")), "{:?}", f.notes());
}

#[test]
fn intake_plan_pinned_planner_and_effort_are_taken_over_the_default() {
    let f = rig(&plan(vec![part("api", &["api/app.py"], "")], json!({})), |c| {
        c.planner = j4n_core::front::Pin { doer: None, model: Some("sonnet".into()) };
        c.intake.plan_effort = "xhigh".into();
    });
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    let p = planning(&f);
    assert_eq!((p.spec.tune.model.as_deref(), p.spec.tune.effort.as_deref()), (Some("sonnet"), Some("xhigh")));
    // a part with no effort is left to its doer
    assert_eq!(chat_tasks(&f)[0].spec.tune.effort, None);
    assert_eq!(j4n_core::front::look::Intake::default().plan_effort, "high");
}

#[test]
fn intake_plan_puts_its_question_first_and_the_answer_goes_with_every_part() {
    let q = json!({ "questions": [{ "q": "which database?", "options": ["sqlite", "postgres"] }] });
    let f = rig(&plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], q), |_| {});
    let front = f.front.clone();
    let job = std::thread::spawn(move || front.say("main", LINE));
    let end = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let row = loop {
        if let Some(v) = f.front.hand_asks().into_iter().next() {
            break v;
        }
        assert!(!job.is_finished() && std::time::Instant::now() < end, "no question was put\n{}", f.rig.dump());
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!((row.question.as_str(), row.asker.as_str()), ("which database?", "plan"), "{row:?}");
    assert_eq!(row.options.iter().map(|o| (o.label.as_str(), o.recommended)).collect::<Vec<_>>(), [("sqlite", true), ("postgres", false)]);
    // nothing starts while the question waits
    assert!(chat_tasks(&f).is_empty(), "{}", f.rig.dump());
    f.front.reply("main", &row.ask, j4n_proto::Reply::Pick { id: "o2".into() });
    assert_eq!(job.join().unwrap(), Said::Nothing);
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 2, "{}", f.rig.dump());
    assert!(chats.iter().all(|r| r.spec.goal.contains("The operator's answers to the planner's questions: which database? — postgres.")), "{:?}", chats.iter().map(|r| &r.spec.goal).collect::<Vec<_>>());
    let e = &events(&f, "orchestrate.plan")[0];
    assert_eq!((e["questions"][0]["answer"].as_str(), e["questions"][0]["by"].as_str()), (Some("postgres"), Some("you")), "{e}");
}

#[test]
fn intake_plan_parts_gather_in_the_thread_the_line_was_typed_in() {
    // a part that writes is checked, reviewed and laid in, then the thread's own doer joins what is here; a digest row says each end
    let report = json!({ "answer": "it is done", "found": [], "changed": "", "ran": [], "sure": "high", "open": [] }).to_string();
    let held = Held::new();
    let answer = plan(vec![json!({ "id": "part", "goal": "do the part and report", "paths": crate::branch_validate::A, "writes": ["src/a/1.rs"], "done": "it is done", "doer": "pi", "model": "", "mode": "write", "effort": "low", "features": [], "context": "brief", "checks": [] })], json!({ "main": "write the root README" }));
    let doers = vec![doer("claude", &[&answer, "joined", "joined", "joined"]), doer("pi", &[&report]), doer("own", &[CLEAN; 6]), checker(4), chatty("cheap", &[READ])];
    let f = fx_placed(doers, Some("pi"), vec![held.place()], |c| {
        intake(c);
        c.reviewer = j4n_core::front::Pin { doer: Some("own".into()), model: None };
    });
    let r = Rig3 { f, held };
    // what the planner left for the thread's own doer waits for the join
    assert_eq!(r.f.front.say("main", LINE), Said::Nothing, "{}", r.f.rig.dump());
    r.until("the part was laid in", |r| matches!(r.item("c1").state.as_str(), "merged" | "blocked"));
    for _ in 0..3 {
        r.step();
    }
    assert_eq!(r.item("c1").state, "merged", "{}", r.f.rig.dump());
    assert!(!events(&r.f, "orchestrate.digest").is_empty(), "{}", r.f.rig.dump());
    let join = r.f.tasks().into_iter().find(|t| t.spec.goal.contains("Now join what is here")).unwrap_or_else(|| panic!("the join turn\n{}", r.f.rig.dump()));
    assert_eq!(join.spec.thread.as_deref(), Some("main"));
    assert!(join.spec.goal.contains("as you planned it: write the root README"), "{}", join.spec.goal);
    assert_eq!(r.f.rig.of_kind("second.wire").len(), 1);
}

#[test]
fn intake_plan_of_parts_that_only_read_sends_what_the_planner_kept_at_once() {
    // no part writes, so no join comes: the thread's own doer is told its part now
    let f = rig(&plan(vec![part("survey", &[], "low")], json!({ "main": "write the summary" })), |_| {});
    let Said::Started { task } = f.say(LINE) else { panic!("{}", f.rig.dump()) };
    let own = f.rig.finished(&task);
    assert_eq!(own.spec.thread.as_deref(), Some("main"));
    assert!(own.spec.goal.contains("As you planned it: write the summary"), "{}", own.spec.goal);
}

#[test]
fn intake_plan_written_by_the_strong_read_starts_its_parts_with_no_second_planner() {
    // the fast read said plan, so the strong read was asked: its answer is the plan, and no planning turn follows
    let mut answer: Value = serde_json::from_str(&plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], json!({}))).unwrap();
    answer["kind"] = json!("plan");
    answer["why"] = json!("two programs");
    let held = Held::new();
    let doers = vec![chatty("claude", &["joined"]), doer("pi", &["part one", "part two"]), chatty("cheap", &[READ]), chatty("strong", &[&answer.to_string()])];
    let f = fx_placed(doers, None, vec![held.place()], |c| {
        intake(c);
        c.intake.strong = true;
        c.intake.strong_doer = "strong".into();
    });
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    assert!(f.tasks().iter().all(|r| r.spec.role.as_deref() != Some("split")), "no planning turn: {}", f.rig.dump());
    let reads: Vec<_> = f.tasks().into_iter().filter(|r| r.spec.input["strong"] == true).collect();
    assert_eq!(reads.len(), 1, "one strong call: {}", f.rig.dump());
    assert!(reads[0].spec.goal.contains("\"roadmap\"") && reads[0].spec.goal.contains("\"effort\": \"low|medium|high|xhigh\""), "the plan's shape is in the request: {}", reads[0].spec.goal);
    assert_eq!(chat_tasks(&f).len(), 2, "{}", f.rig.dump());
    let e = &events(&f, "orchestrate.plan")[0];
    assert_eq!((e["planner"]["by"].as_str(), e["planner"]["doer"].as_str(), e["started"].as_array().map(Vec::len)), (Some("read"), Some("strong"), Some(2)), "{e}");
    assert!(f.notes().iter().any(|n| n.starts_with("plan · strong")), "{:?}", f.notes());
    assert_eq!(events(&f, "intake.decided")[0]["pick"], "plan");
}

/// A plan of two parts that work until they are stopped, `stop` stops it, and the plan is stepped on: nothing of it starts again.
fn stopped_plan(stop: impl Fn(&Fx, &[j4n_core::task::Row])) -> Fx {
    let pi = Scripted::with_caps("pi", caps(), vec![vec![Beat::Session("pi-s".into()), Beat::Forever]; 6]);
    let answer = plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], json!({}));
    let held = Held::new();
    let f = fx_placed(vec![chatty("claude", &[&answer, "joined", "joined"]), pi, chatty("cheap", &[READ])], None, vec![held.place()], intake);
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 2, "{}", f.rig.dump());
    for c in &chats {
        f.rig.until(&c.id, "ran", |r| r.state == j4n_core::task::State::Running);
    }
    stop(&f, &chats);
    for c in &chats {
        f.rig.finished(&c.id);
    }
    let before = f.tasks().len();
    for _ in 0..4 {
        f.front.plan_step("main");
    }
    assert_eq!(f.tasks().len(), before, "no part, check, review or join starts again: {}", f.rig.dump());
    assert!(f.tasks().iter().all(|r| r.state.is_terminal()), "{}", f.rig.dump());
    let stopped = events(&f, "plan.stopped");
    assert_eq!(stopped.len(), 1, "{}", f.rig.dump());
    assert_eq!(stopped[0]["parts"].as_array().map(Vec::len), Some(2), "{}", stopped[0]);
    assert_eq!(f.notes().iter().filter(|n| n.as_str() == "plan stopped: 2 parts stopped").count(), 1, "{:?}", f.notes());
    let kept = f.keeper.plan("main").expect("the plan");
    assert!(kept.stopped.is_some() && kept.items.is_empty() && !kept.open(), "{kept:?}");
    f
}

#[test]
fn a_stop_from_the_plan_card_stops_the_whole_plan_and_nothing_of_it_starts_again() {
    stopped_plan(|f, chats| {
        // the card sends a stop for each task it shows: the first stops the plan, the next finds its task stopped
        for c in chats {
            assert_eq!(f.front.control("main", &c.id, j4n_proto::Control::Abort), Said::Command("stop".into()), "{}", f.rig.dump());
        }
    });
}

#[test]
fn stop_typed_while_a_plan_runs_stops_the_whole_plan() {
    let f = stopped_plan(|f, _| assert!(matches!(f.say(":stop"), Said::Command(_)), "{}", f.rig.dump()));
    assert!(f.rig.of_kind("chat.note").iter().all(|e| e.data["tone"] != "error"), "{:?}", f.notes());
}

#[test]
fn intake_plan_leaves_out_a_part_with_no_goal_and_starts_the_rest() {
    let empty = json!({ "goal": "", "done": "", "mode": "read", "doer": "pi" });
    let f = rig(&plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low"), empty.clone()], json!({})), |_| {});
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    assert_eq!(chat_tasks(&f).len(), 2, "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n == "the planner gave part 3 no goal; left out"), "{:?}", f.notes());
    assert_eq!(events(&f, "orchestrate.plan")[0]["parts"].as_array().map(Vec::len), Some(2));
    // with no part left, the line goes on as one task
    let f = rig(&plan(vec![empty], json!({})), |_| {});
    assert!(matches!(f.say(LINE), Said::Started { .. }), "{}", f.rig.dump());
    assert!(chat_tasks(&f).is_empty());
    assert!(f.notes().iter().any(|n| n.starts_with("no plan: no part has a goal (part-1)")), "{:?}", f.notes());
}

/// The rows of the chat `main` as the app gets them, and the plan's card among them.
fn card(f: &Fx) -> Value {
    let mut rows = j4n_core::front::rows::Rows::new();
    rows.zone = Some(0);
    f.rig.events().iter().filter(|e| e.thread.as_deref() == Some("main")).for_each(|e| rows.put(e));
    rows.rows().iter().find_map(|r| r.data.as_ref().and_then(|d| d.get("plan_card")).cloned()).unwrap_or_else(|| panic!("no plan card\n{}", f.rig.dump()))
}

/// A plan of one part that is laid in, and the join that works until it is stopped; `stop` is pressed while the join runs.
fn stopped_join(stop: impl Fn(&Rig3, &j4n_core::task::Row)) {
    let report = json!({ "answer": "it is done", "found": [], "changed": "", "ran": [], "sure": "high", "open": [] }).to_string();
    let held = Held::new();
    let answer = plan(vec![json!({ "id": "part", "goal": "do the part and report", "paths": crate::branch_validate::A, "writes": ["src/a/1.rs"], "done": "it is done", "doer": "pi", "model": "", "mode": "write", "effort": "low", "features": [], "context": "brief", "checks": [] })], json!({}));
    let claude = Scripted::with_caps("claude", caps(), [vec![vec![Beat::Session("claude-s".into()), crate::scripted::say(&answer), crate::scripted::end(&answer)]], vec![vec![Beat::Session("claude-s".into()), Beat::Forever]; 4]].concat());
    let doers = vec![claude, doer("pi", &[&report]), doer("own", &[CLEAN; 6]), checker(4), chatty("cheap", &[READ])];
    let f = fx_placed(doers, Some("pi"), vec![held.place()], |c| {
        intake(c);
        c.reviewer = j4n_core::front::Pin { doer: Some("own".into()), model: None };
    });
    let r = Rig3 { f, held };
    assert_eq!(r.f.front.say("main", LINE), Said::Nothing, "{}", r.f.rig.dump());
    r.until("the part was laid in", |r| r.item("c1").state == "merged");
    let joining = |r: &Rig3| r.f.tasks().into_iter().find(|t| t.spec.goal.contains("Now join what is here"));
    for _ in 0..20 {
        if joining(&r).is_some() {
            break;
        }
        r.f.front.plan_step("main");
    }
    let join = joining(&r).unwrap_or_else(|| panic!("the join turn\n{}", r.f.rig.dump()));
    r.f.rig.until(&join.id, "ran", |t| t.state == j4n_core::task::State::Running);
    stop(&r, &join);
    r.f.rig.finished(&join.id);
    let before = r.f.tasks().len();
    for _ in 0..4 {
        r.f.front.plan_step("main");
    }
    assert_eq!(r.f.tasks().len(), before, "nothing of the plan starts again: {}", r.f.rig.dump());
    assert!(r.f.tasks().iter().all(|t| t.state.is_terminal()), "{}", r.f.rig.dump());
    assert_eq!(events(&r.f, "plan.stopped").len(), 1, "the plan ends as a whole: {}", r.f.rig.dump());
    assert_eq!(r.f.notes().iter().filter(|n| n.as_str() == "plan stopped: the join stopped").count(), 1, "{:?}", r.f.notes());
    assert!(r.f.keeper.plan("main").is_some_and(|p| p.stopped.is_some()), "{}", r.f.rig.dump());
    assert_eq!(card(&r.f)["stopped"], true, "the card says stopped");
}

#[test]
fn a_stop_from_the_plan_card_while_the_join_runs_stops_the_whole_plan() {
    stopped_join(|r, join| assert_eq!(r.f.front.control("main", &join.id, j4n_proto::Control::Abort), Said::Command("stop".into()), "{}", r.f.rig.dump()));
}

#[test]
fn stop_typed_while_the_join_runs_stops_the_whole_plan() {
    stopped_join(|r, _| assert!(matches!(r.f.front.say("main", ":stop"), Said::Command(_)), "{}", r.f.rig.dump()));
}

/// A plan of two parts that work until they are stopped; `:stop` is typed in the chat of each part `stop` names, one after the other.
fn stopped_in_chats(stop: &[&str]) -> Fx {
    let pi = Scripted::with_caps("pi", caps(), vec![vec![Beat::Session("pi-s".into()), Beat::Forever]; 6]);
    let answer = plan(vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], json!({}));
    let held = Held::new();
    let f = fx_placed(vec![chatty("claude", &[&answer, "joined", "joined"]), pi, chatty("cheap", &[READ])], None, vec![held.place()], intake);
    assert_eq!(f.say(LINE), Said::Nothing, "{}", f.rig.dump());
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 2, "{}", f.rig.dump());
    for c in &chats {
        f.rig.until(&c.id, "ran", |r| r.state == j4n_core::task::State::Running);
    }
    let briefed = events(&f, "chat.briefed");
    for id in stop {
        let task = briefed.iter().find(|b| b["id"] == *id).and_then(|b| b["task"].as_str()).unwrap_or_else(|| panic!("the part {id}\n{}", f.rig.dump())).to_string();
        let chat = chats.iter().find(|c| c.id == task).and_then(|c| c.spec.thread.clone()).expect("the part's chat");
        assert!(matches!(f.front.say(&chat, ":stop"), Said::Command(_)), "{}", f.rig.dump());
        f.rig.finished(&task);
        for _ in 0..4 {
            f.front.plan_step("main");
            f.front.plan_step(&chat);
        }
    }
    f
}

#[test]
fn stop_typed_in_one_parts_chat_holds_that_part_and_the_rest_of_the_plan_goes_on() {
    let f = stopped_in_chats(&["api"]);
    let plan = f.keeper.plan("main").expect("the plan");
    let item = |goal: &str| plan.items.iter().find(|i| i.goal.contains(goal)).cloned().unwrap_or_else(|| panic!("{plan:?}"));
    let (api, cli) = (item("build the api"), item("build the cli"));
    assert_eq!((api.state.as_str(), api.block.as_str()), ("blocked", "stopped"), "a stopped part stays stopped: {}", f.rig.dump());
    assert_eq!(chat_tasks(&f).len(), 2, "the stopped part is not sent again: {}", f.rig.dump());
    assert_eq!(cli.state, "running", "{}", f.rig.dump());
    assert!(f.tasks().iter().any(|t| t.id == cli.task && !t.state.is_terminal()), "the other part works on: {}", f.rig.dump());
    assert!(events(&f, "plan.stopped").is_empty(), "the plan as a whole is not stopped");
    assert!(f.tasks().iter().all(|t| t.spec.doer != "claude" || t.spec.role.as_deref() == Some("split")), "Main is not woken to decide on a part the operator stopped: {}", f.rig.dump());
}

#[test]
fn stop_typed_in_the_chat_of_every_part_leaves_the_join_nothing_and_it_says_so() {
    let f = stopped_in_chats(&["api", "cli"]);
    assert_eq!(chat_tasks(&f).len(), 2, "no stopped part is sent again: {}", f.rig.dump());
    assert!(f.tasks().iter().all(|t| !t.spec.goal.contains("Now join what is here")), "no join turn: {}", f.rig.dump());
    assert!(f.tasks().iter().all(|t| t.state.is_terminal()), "{}", f.rig.dump());
    let wire = events(&f, "second.wire");
    assert_eq!(wire.len(), 1, "{}", f.rig.dump());
    assert_eq!((wire[0]["nothing"].as_bool(), wire[0]["task"].is_null()), (Some(true), true), "{}", wire[0]);
    assert!(f.notes().iter().any(|n| n == "every part was stopped: nothing to join"), "{:?}", f.notes());
    let card = card(&f);
    assert_eq!(card["join"]["nothing"], true, "{card}");
    assert!(card["parts"].as_array().is_some_and(|p| p.iter().all(|p| p["held"] == true)), "{card}");
}
