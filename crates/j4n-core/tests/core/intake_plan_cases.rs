//! A plan the chat's doer makes with the tool `plan`: its parts start at once as chats with no yes card, each on the doer, model and effort the
//! doer picked for it, the plan is shown as rows and kept in the Log (`orchestrate.plan`), and the parts' ends gather in the thread that planned.
//! A stop ends the plan as a whole or holds one part. Doers are scripted.

use crate::branch_validate::{CLEAN, Held, Rig3, caps, checker, doer};
use crate::front_cases::{Fx, chatty, fx_placed};
use crate::scripted::{Beat, Scripted};
use j4n_core::front::{Cfg, Said};
use j4n_core::toolbox::Toolbox;
use serde_json::{Value, json};

fn main_on_claude(c: &mut Cfg) {
    c.doer = Some("claude".into());
}

fn part(id: &str, writes: &[&str], effort: &str) -> Value {
    let mode = if writes.is_empty() { "read" } else { "write" };
    json!({ "id": id, "goal": format!("build the {id}"), "paths": [], "writes": writes, "done": format!("the {id} runs"), "doer": "pi", "model": "", "mode": mode, "effort": effort, "features": [], "context": "brief", "checks": [] })
}

/// One turn of Main's doer, then its call of the tool `plan` with `parts` and what it keeps for itself.
fn planned(f: &Fx, parts: Vec<Value>, keep: &str) -> Result<String, String> {
    let task = f.turn("build a small Flask API in api/ and a Go client for it in cli/").id;
    Toolbox::call(&f.front, &task, "plan", &json!({ "parts": parts, "keep": keep }), false)
}

fn rig(tune: impl FnOnce(&mut Cfg)) -> Fx {
    let held = Held::new();
    let doers = vec![chatty("claude", &["on it", "joined"]), doer("pi", &["part one", "part two"])];
    fx_placed(doers, None, vec![held.place()], |c| {
        main_on_claude(c);
        tune(c);
    })
}

fn events(f: &Fx, kind: &str) -> Vec<Value> {
    f.rig.of_kind(kind).into_iter().map(|e| e.data).collect()
}

fn chat_tasks(f: &Fx) -> Vec<j4n_core::task::Row> {
    f.tasks().into_iter().filter(|r| r.spec.input.get("chat").is_some() && r.spec.role.as_deref() == Some("work")).collect()
}

#[test]
fn a_plan_of_two_parts_starts_two_chats_under_single_with_no_yes_card_and_keeps_the_plan() {
    let f = rig(|_| {});
    let said = planned(&f, vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
    assert!(said.starts_with("started: c1") && said.contains("c2"), "{said}");
    // two chats, each on its part's effort, and no card of any kind; no planning turn: the doer that called the tool is the planner
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 2, "{}", f.rig.dump());
    assert!(f.tasks().iter().all(|r| r.spec.role.as_deref() != Some("split")), "{}", f.rig.dump());
    let briefed = events(&f, "chat.briefed");
    let effort = |id: &str| briefed.iter().find(|b| b["id"] == id).and_then(|b| chats.iter().find(|r| r.id == b["task"].as_str().unwrap_or_default())).and_then(|r| r.spec.tune.effort.clone());
    assert_eq!((effort("api").as_deref(), effort("cli").as_deref()), (Some("high"), Some("low")));
    assert!(chats.iter().all(|r| r.spec.place == "worktree" && r.spec.input["parent"] == "main"), "{chats:?}");
    assert!(f.front.split_asks().is_empty() && f.front.hand_asks().is_empty());
    assert!(f.front.chats_on(), "a plan's chats are shown under single");
    // the Log keeps the whole plan, and who made it
    let e = &events(&f, "orchestrate.plan")[0];
    assert_eq!((e["planner"]["by"].as_str(), e["planner"]["doer"].as_str()), (Some("tool"), Some("claude")), "{e}");
    assert_eq!(e["parts"].as_array().map(|p| p.iter().map(|p| (p["id"].as_str().unwrap(), p["effort"].as_str().unwrap())).collect::<Vec<_>>()), Some(vec![("api", "high"), ("cli", "low")]), "{e}");
    assert_eq!(e["started"].as_array().map(Vec::len), Some(2), "{e}");
    assert!(events(&f, "intake.decided").iter().any(|e| e["pick"] == "plan" && e["by"] == "tool"), "{}", f.rig.dump());
    // and the chat shows it as rows
    let notes = f.notes();
    for want in ["api  pi · high  build the api", "cli  pi · low  build the cli"] {
        assert!(notes.iter().any(|n| n.starts_with(want)), "{want:?} in {notes:?}");
    }
    assert!(notes.iter().any(|n| n.starts_with("started c") && n.contains("their ends gather here")), "{notes:?}");
}

#[test]
fn a_plan_of_one_part_still_takes_its_doer_and_effort_and_a_part_with_no_effort_is_left_to_its_doer() {
    let f = rig(|_| {});
    planned(&f, vec![part("api", &["api/app.py"], "medium")], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
    let chats = chat_tasks(&f);
    assert_eq!(chats.len(), 1, "{}", f.rig.dump());
    assert_eq!((chats[0].spec.doer.as_str(), chats[0].spec.tune.effort.as_deref()), ("pi", Some("medium")));
    assert_eq!(events(&f, "orchestrate.plan")[0]["parts"].as_array().map(Vec::len), Some(1));
    let f = rig(|_| {});
    planned(&f, vec![part("api", &["api/app.py"], "")], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
    assert_eq!(chat_tasks(&f)[0].spec.tune.effort, None);
}

#[test]
fn a_plans_parts_gather_in_the_thread_that_planned_and_its_doer_joins_them() {
    // a part that writes is checked, reviewed and laid in, then the thread's own doer joins what is here; a digest row says each end
    let report = json!({ "answer": "it is done", "found": [], "changed": "", "ran": [], "sure": "high", "open": [] }).to_string();
    let held = Held::new();
    let doers = vec![doer("claude", &["on it", "joined", "joined", "joined"]), doer("pi", &[&report]), doer("own", &[CLEAN; 6]), checker(4)];
    let f = fx_placed(doers, Some("pi"), vec![held.place()], |c| {
        main_on_claude(c);
        c.reviewer = j4n_core::front::Pin { doer: Some("own".into()), model: None };
    });
    let r = Rig3 { f, held };
    let part = json!({ "id": "part", "goal": "do the part and report", "paths": crate::branch_validate::A, "writes": ["src/a/1.rs"], "done": "it is done", "doer": "pi", "model": "", "mode": "write", "effort": "low", "features": [], "context": "brief", "checks": [] });
    // what the doer kept for itself waits for the join
    planned(&r.f, vec![part], "write the root README").unwrap_or_else(|e| panic!("{e}\n{}", r.f.rig.dump()));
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
fn a_plan_of_parts_that_only_read_hands_back_what_the_doer_kept_at_once() {
    // no part writes, so no join comes: the tool's answer tells the doer its own part now (this small read stays with it too, and says so)
    let f = rig(|_| {});
    let said = planned(&f, vec![part("survey", &[], "low")], "write the summary").unwrap_or_else(|e| e);
    assert!(said.contains("Yours to do now:") && said.contains("write the summary"), "{said}");
}

/// A plan of two parts that work until they are stopped, `stop` stops it, and the plan is stepped on: nothing of it starts again.
fn stopped_plan(stop: impl Fn(&Fx, &[j4n_core::task::Row])) -> Fx {
    let pi = Scripted::with_caps("pi", caps(), vec![vec![Beat::Session("pi-s".into()), Beat::Forever]; 6]);
    let held = Held::new();
    let f = fx_placed(vec![chatty("claude", &["on it", "joined", "joined"]), pi], None, vec![held.place()], main_on_claude);
    planned(&f, vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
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
fn a_plan_leaves_out_a_part_with_no_goal_and_starts_the_rest() {
    let empty = json!({ "goal": "", "done": "", "mode": "read", "doer": "pi" });
    let f = rig(|_| {});
    planned(&f, vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low"), empty.clone()], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
    assert_eq!(chat_tasks(&f).len(), 2, "{}", f.rig.dump());
    assert!(f.notes().iter().any(|n| n == "the planner gave part 3 no goal; left out"), "{:?}", f.notes());
    assert_eq!(events(&f, "orchestrate.plan")[0]["parts"].as_array().map(Vec::len), Some(2));
    // with no part left, nothing starts and the doer is told so
    let f = rig(|_| {});
    let err = planned(&f, vec![empty], "").unwrap_err();
    assert!(err.starts_with("no part started"), "{err}");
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
    let part = json!({ "id": "part", "goal": "do the part and report", "paths": crate::branch_validate::A, "writes": ["src/a/1.rs"], "done": "it is done", "doer": "pi", "model": "", "mode": "write", "effort": "low", "features": [], "context": "brief", "checks": [] });
    let claude = Scripted::with_caps("claude", caps(), [vec![vec![Beat::Session("claude-s".into()), crate::scripted::say("on it"), crate::scripted::end("on it")]], vec![vec![Beat::Session("claude-s".into()), Beat::Forever]; 4]].concat());
    let doers = vec![claude, doer("pi", &[&report]), doer("own", &[CLEAN; 6]), checker(4)];
    let f = fx_placed(doers, Some("pi"), vec![held.place()], |c| {
        main_on_claude(c);
        c.reviewer = j4n_core::front::Pin { doer: Some("own".into()), model: None };
    });
    let r = Rig3 { f, held };
    planned(&r.f, vec![part], "").unwrap_or_else(|e| panic!("{e}\n{}", r.f.rig.dump()));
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
    let held = Held::new();
    let f = fx_placed(vec![chatty("claude", &["on it", "joined", "joined"]), pi], None, vec![held.place()], main_on_claude);
    planned(&f, vec![part("api", &["api/app.py"], "high"), part("cli", &["cli/main.go"], "low")], "").unwrap_or_else(|e| panic!("{e}\n{}", f.rig.dump()));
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
    assert_eq!(f.tasks().iter().filter(|t| t.spec.doer == "claude").count(), 1, "Main is not woken to decide on a part the operator stopped: {}", f.rig.dump());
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
