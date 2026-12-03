//! Proof at the stop (OPERATOR OP3, law 16): what a run's lines show since its last change, read by code from what the doer ran, never
//! from its words. The lines that ended with exit 0 after the last change settle as `task.settled.green`, and a task a rule starts for it is
//! given them, so the project's check is not run again when the doer already ran it green.

use crate::scripted::{Beat, Rig, Scripted, end};
use std::sync::Arc;

/// What the loop has written of `kind` for the task `id`, as data.
fn data(rig: &Rig, id: &str, kind: &str) -> Vec<serde_json::Value> {
    rig.of_kind(kind).into_iter().filter(|e| e.task.as_deref() == Some(id)).map(|e| e.data).collect()
}

fn shell(cmd: &str, exit: i32) -> Beat {
    Beat::Shell(cmd.into(), String::new(), exit)
}

/// The `green` a task settles with when its one turn is `beats`.
fn green_of(beats: Vec<Beat>) -> serde_json::Value {
    let doer = Scripted::new("worker", vec![beats]);
    let rig = Rig::new(vec![doer]);
    let id = rig.spawn("fix it", "worker");
    rig.finished(&id);
    data(&rig, &id, "task.settled")[0].get("green").cloned().unwrap_or(serde_json::Value::Null)
}

#[test]
fn the_lines_that_ended_well_after_the_last_change_are_what_the_task_settles_as_green() {
    let green = green_of(vec![shell("pytest -q", 1), Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), shell("git diff --stat", 0), end("fixed")]);
    assert_eq!(green, serde_json::json!(["pytest -q", "git diff --stat"]), "the red run came before the change: only what ran after it counts");
    // a change after the green run: nothing proves the work as it is now
    assert_eq!(green_of(vec![shell("pytest -q", 0), Beat::Changed(vec!["a.py".into()]), end("fixed")]), serde_json::Value::Null);
    // a line the Gate's matcher reads as a write is a change too, though the doer said nothing of it
    let green = green_of(vec![shell("pytest -q", 0), shell("sed -i s/a/b/ a.py", 0), end("fixed")]);
    assert!(!green.to_string().contains("pytest"), "{green}");
    // a pipe ends as its last command does: `pytest -q | tail` that ended 0 says nothing of the tests
    assert_eq!(green_of(vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q 2>&1 | tail -3", 0), shell("pytest -q 2>&1", 0), end("fixed")]), serde_json::json!(["pytest -q 2>&1"]));
    // a test run that fails takes the green test runs back; the other lines stay
    assert_eq!(green_of(vec![shell("pytest -q", 0), shell("ls", 0), shell("pytest -q -k slow", 1), end("fixed")]), serde_json::json!(["ls"]));
}

/// A task a rule starts for a task (the base pack's `lane-check` starts the doer `check`) is given that task's green lines as
/// `input.green`; one started for a task with none is given nothing.
#[test]
fn a_task_a_rule_starts_for_a_task_is_given_its_green_lines() {
    let worker = Scripted::new("worker", vec![vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), end("fixed")], vec![end("nothing to do")]]);
    let idle: Arc<Scripted> = Scripted::new("idle", vec![vec![end("ok")], vec![end("ok")]]);
    let mine = "[[rule]]\nid = \"after\"\non = \"task.settled\"\nwhen = \"fold.tasks[task].doer == 'worker'\"\nthen = \"start\"\ndoer = \"idle\"\ntext = \"check what {task} changed\"\n";
    let rig = Rig::based(vec![worker, idle], mine, |_| {});
    for (goal, want) in [("fix it", serde_json::json!({ "green": ["pytest -q"] })), ("look", serde_json::Value::Null)] {
        let id = rig.spawn(goal, "worker");
        rig.finished(&id);
        let started = rig.until_event("the check started", |e| e.kind == "task.queued" && e.data["spec"]["goal"] == format!("check what {id} changed"));
        let row = rig.finished(started.task.as_deref().unwrap());
        assert_eq!(row.spec.input, want, "{}", rig.dump());
    }
}

/// The one lookup of a command in what ran (`report::runs_as`): a program is its file name, and the runner in front of it (`python -m`,
/// `uv run`) is not part of what runs; a narrower or another command is not the same one.
#[test]
fn a_command_is_found_in_a_line_whatever_runner_starts_it_but_not_a_narrower_one() {
    use j4n_core::report::runs_as;
    for (ran, cmd) in [(".venv/bin/python -m pytest -q", "pytest -q"), ("uv run pytest -q 2>&1 | tail -5", ".venv/bin/pytest -q"), ("python3 -I -m unittest", "unittest"), ("cd api && cargo test", "cargo test")] {
        assert!(runs_as(ran, cmd), "{ran} runs {cmd}");
    }
    for (ran, cmd) in [("pytest tests/test_a.py", "pytest -q"), ("pytest -q", "cargo test"), ("python -c 'import pytest'", "pytest"), ("cargo test -p a", "cargo test")] {
        assert!(!runs_as(ran, cmd), "{ran} does not run {cmd}");
    }
}

// ---- law 16: a claim with nothing in the run to show for it is sent back once, then marked ----

const TESTS: &str = "You said the tests pass, and no test run since your last change shows exit 0. Run them so their own exit shows: alone or joined by `&&`, or with `; echo \"exit=$?\"` right after them (after a pipe, `echo \"exit=${PIPESTATUS[0]}\"`), and say what it shows.";
const OPEN_1: &str = "1 item(s) are still open. Carry on and finish them.";

fn stopping(turns: Vec<Vec<Beat>>) -> Arc<Scripted> {
    use j4n_core::doer::Caps;
    Scripted::with_caps("stopper", Caps { live: true, resume: true, plan: true, stop: true, ..Caps::default() }, turns)
}

/// The base pack's claim rows, as the loop reads them.
fn base_claims() -> j4n_core::claim::Claims {
    let (claims, problems) = j4n_core::claim::Claims::load(&crate::scripted::base_tables(""));
    assert!(problems.is_empty(), "{problems:?}");
    claims
}

#[test]
fn the_claims_law_16_names_are_read_from_whole_sentences_and_a_doubt_is_no_claim() {
    let c = base_claims();
    let ids = |text: &str| c.said(text).into_iter().map(|s| s.id).collect::<Vec<_>>();
    assert_eq!(ids("Fixed it. All tests pass."), ["tests-pass"]);
    assert_eq!(ids("pytest: 12 passed in 0.4s"), ["tests-pass"], "a count of passed tests is the claim too");
    assert_eq!(ids("I found 3 issues in the parser."), ["items"]);
    assert_eq!(ids("I saved the file and the tests passed."), ["saved", "tests-pass"]);
    // a phrase that says nothing went wrong doubts nothing
    for said in ["All 12 tests pass, 0 failed.", "All tests pass with no errors.", "12 passed, 0 failed in 0.4s", "The tests pass and none failed."] {
        assert_eq!(ids(said), ["tests-pass"], "{said:?}");
    }
    for none in [
        "I could not run the tests, so I don't know whether the tests pass.",
        "The tests should pass once the fixture is in.",
        "2 passed, 1 failed.",
        "2 passed, 0 failed, 1 error, no errors in the lint: 1 failed.",
        "No tests pass yet.",
        "The tests pass if no errors come up.",
        "The token is saved in the keyring.",
        "Tests pass?",
        "",
    ] {
        assert!(ids(none).is_empty(), "{none:?}: {:?}", ids(none));
    }
}

#[test]
fn a_claim_with_no_run_to_show_for_it_is_sent_back_once_and_then_the_task_is_marked() {
    let doer = stopping(vec![vec![
        Beat::Changed(vec!["a.py".into()]),
        Beat::Delta("Fixed. All tests pass.".into()),
        Beat::Stop("Fixed. All tests pass.", 5_000),
        Beat::Delta("It is a small change and all tests pass.".into()),
        Beat::Stop("It is a small change and all tests pass.", 5_000),
        end("It is a small change and all tests pass."),
    ]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("fix the off-by-one", "stopper");
    rig.finished(&id);
    let stops = data(&rig, &id, "run.stop");
    assert_eq!(stops[0]["claims"], serde_json::json!(["tests-pass"]), "{}", rig.dump());
    assert_eq!(stops[0]["told"], TESTS);
    assert_eq!(doer.ctls(), [j4n_core::doer::RunCtl::Hold(TESTS.into()), j4n_core::doer::RunCtl::Release], "sent back once, then let go");
    assert_eq!(data(&rig, &id, "run.held")[0]["rule"], "claims");
    let released = data(&rig, &id, "run.released");
    assert_eq!((released[0]["why"].as_str(), released[0]["claims"].clone()), (Some("claims"), serde_json::json!(["tests-pass"])));
    let settled = &data(&rig, &id, "task.settled")[0];
    let mark = settled["unproven"].as_str().unwrap_or_default();
    assert!(mark.contains("\"all tests pass\"") && mark.contains("no test or check ended with exit 0 after its last change"), "{settled}");
}

#[test]
fn a_claim_the_run_then_shows_is_let_go_unmarked_and_one_shown_from_the_start_is_never_held() {
    // held, then the tests run green: the second stop has nothing to send back
    let doer = stopping(vec![vec![
        Beat::Changed(vec!["a.py".into()]),
        Beat::Stop("Fixed. All tests pass.", 5_000),
        shell("pytest -q", 0),
        Beat::Stop("Ran them: 3 passed.", 5_000),
        end("Ran them: 3 passed."),
    ]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("fix it", "stopper");
    rig.finished(&id);
    assert_eq!(doer.ctls(), [j4n_core::doer::RunCtl::Hold(TESTS.into()), j4n_core::doer::RunCtl::Release]);
    let settled = &data(&rig, &id, "task.settled")[0];
    assert_eq!((settled.get("unproven"), settled["green"].clone()), (None, serde_json::json!(["pytest -q"])), "{settled}");
    // the tests ran green after the last change before it said so: nothing is held
    let doer = stopping(vec![vec![Beat::Changed(vec!["a.py".into()]), shell("cargo test", 0), Beat::Stop("All tests pass.", 5_000), end("All tests pass.")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("fix it", "stopper");
    rig.finished(&id);
    assert_eq!(doer.ctls(), [j4n_core::doer::RunCtl::Release]);
    assert_eq!(data(&rig, &id, "run.stop")[0]["claims"], serde_json::json!([]));
}

/// Two rules hold the same stop (an item open, and a claim with nothing to show): the doer is told both, and the claim's one send-back is
/// not spent unsaid.
#[test]
fn two_rules_that_hold_one_stop_both_reach_the_doer() {
    let doer = stopping(vec![vec![
        Beat::List(1, 2, "b"),
        Beat::Stop("Did a. All tests pass.", 5_000),
        Beat::List(0, 2, ""),
        shell("pytest -q", 0),
        Beat::Stop("Did b. 4 passed.", 5_000),
        end("Did b. 4 passed."),
    ]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("do a and b", "stopper");
    rig.finished(&id);
    let held = data(&rig, &id, "run.held");
    let reason = held[0]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains(TESTS) && reason.contains(OPEN_1), "{reason}");
    assert_eq!(doer.ctls().len(), 2, "held once with both reasons, then let go: {:?}", doer.ctls());
    assert_eq!(data(&rig, &id, "task.settled")[0].get("unproven"), None);
}

/// A doer with no stop of its own is read when it settles: a claim with nothing to show is a follow-up turn where there is a session, and a
/// mark where there is none (law 16 on every family, not only claude).
#[test]
fn at_the_settle_a_claim_with_nothing_to_show_is_marked_where_there_is_no_session() {
    let doer = Scripted::new("oneshot", vec![vec![end("Done, all tests pass.")]]);
    let rig = Rig::based(vec![doer], "", |_| {});
    let id = rig.spawn("fix it", "oneshot");
    rig.finished(&id);
    let stop = &data(&rig, &id, "run.stop")[0];
    assert_eq!((stop["at"].as_str(), stop["claims"].clone()), (Some("settle"), serde_json::json!(["tests-pass"])), "{}", rig.dump());
    let settled = &data(&rig, &id, "task.settled")[0];
    assert!(settled["unproven"].as_str().is_some_and(|m| m.contains("tests pass")), "{}", rig.dump());
}

/// Law 16: an empty reply is not an answer, and a task with no answer and no sign of work is a failure.
#[test]
fn an_empty_reply_with_no_sign_of_work_is_a_failure() {
    let doer = Scripted::new("mute", vec![vec![end("")]]);
    let rig = Rig::based(vec![doer], "", |_| {});
    let id = rig.spawn("fix it", "mute");
    let row = rig.finished(&id);
    assert_eq!(row.state, j4n_core::task::State::Done { ok: false }, "{}", rig.dump());
    assert_eq!(row.answer, None);
    assert!(row.reason.as_deref().is_some_and(|r| r.contains("no answer and no sign of work")), "{:?}", row.reason);
}

/// Where the hold is a follow-up turn (a doer with no stop of its own, with a session), a claim is sent back once: the follow-up that says it
/// again with nothing to show is not held a second time, and is marked.
#[test]
fn at_the_settle_a_claim_is_sent_back_once_as_a_follow_up_and_then_marked() {
    use j4n_core::doer::Caps;
    let said = || vec![Beat::Session("s1".into()), end("Done, all tests pass.")];
    let doer = Scripted::with_caps("resumer", Caps { resume: true, ..Caps::default() }, vec![said(), said(), said()]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = rig.spawn("fix it", "resumer");
    rig.finished(&id);
    let next = rig.until_event("the follow-up settled", |e| e.kind == "task.settled" && e.task.as_deref() != Some(id.as_str())).task.unwrap();
    rig.finished(&next);
    assert_eq!(doer.starts().len(), 2, "one follow-up, not one per claim: {}", rig.dump());
    assert_eq!(data(&rig, &id, "task.settled")[0].get("unproven"), None, "the first turn was carried on, not marked");
    let mark = data(&rig, &next, "task.settled")[0]["unproven"].as_str().unwrap_or_default().to_string();
    assert!(mark.contains("tests pass"), "{}", rig.dump());
}

#[test]
fn a_line_proves_a_command_only_when_its_exit_is_that_commands() {
    use j4n_core::report::proves;
    for line in ["pytest -q", "pytest -q 2>&1", "uv run pytest -q 2>/dev/null", "cd . && pytest -q"] {
        assert!(proves(line, "pytest -q"), "{line}");
    }
    for line in ["pytest -q | tail -5", "pytest -q; true", "pytest -q || true", "pytest -q &", "pytest -q\necho done"] {
        assert!(!proves(line, "pytest -q"), "{line}");
    }
}

/// A line run in a folder below the task's is narrower than the same command at the top: `cd api && pytest -q` proves the
/// check of `api`, not the one at the top, whose other folders it never ran. (A report's `ran` still finds it: there the doer names its folder.)
#[test]
fn a_line_run_in_another_folder_proves_the_command_there_and_not_at_the_top() {
    use j4n_core::report::proves;
    assert!(!proves("cd api && pytest -q", "pytest -q"));
    assert!(!proves("cd api && pytest -q 2>&1", "pytest -q"));
    assert!(proves("cd api && pytest -q", "cd api && pytest -q") && proves("cd ./api/ && pytest -q", "cd api && pytest -q"));
    assert!(!proves("cd web && pytest -q", "cd api && pytest -q") && !proves("pytest -q", "cd api && pytest -q"));
    // a doer whose shell keeps its folder (claude's Bash) is followed through its `cd`s: what it ran there is kept with the `cd` in front
    let kept = |beats: Vec<Beat>| {
        let doer = Scripted::with_caps("kept", j4n_core::doer::Caps { live: true, keeps_folder: true, ..j4n_core::doer::Caps::default() }, vec![beats]);
        let rig = Rig::new(vec![doer]);
        let id = rig.spawn("fix it", "kept");
        rig.finished(&id);
        data(&rig, &id, "task.settled")[0].get("green").cloned().unwrap_or_default()
    };
    let green = kept(vec![Beat::Changed(vec!["a.py".into()]), shell("cd api", 0), shell("pytest -q", 0), end("fixed")]);
    assert_eq!(green, serde_json::json!(["cd api && pytest -q"]));
    let green = kept(vec![Beat::Changed(vec!["a.py".into()]), shell("cd api && pytest -q", 0), shell("pytest -q", 0), shell("cd ..", 0), shell("pytest -q", 0), end("fixed")]);
    assert_eq!(green, serde_json::json!(["cd api && pytest -q", "pytest -q"]), "{green}");
    // a `cd` that failed went nowhere
    let green = kept(vec![Beat::Changed(vec!["a.py".into()]), shell("cd nowhere", 1), shell("pytest -q", 0), end("fixed")]);
    assert_eq!(green, serde_json::json!(["pytest -q"]));
    // a `cd` into the task's own folder by its whole path is no folder below it, and one below it by its whole path is that folder
    let judge: crate::scripted::Judge = Arc::new(|dir: &std::path::Path, _: &j4n_core::task::TaskSpec| {
        let d = dir.display();
        Some(vec![Beat::Changed(vec!["a.py".into()]), shell(&format!("cd {d} && pytest -q"), 0), shell(&format!("cd {d}/api/ && cargo test"), 0), shell("go test ./...", 0), end("fixed")])
    });
    let doer = Scripted::judging("whole", judge, vec![]);
    // (a doer that is live but starts each line in the task's folder, as J4n's own model doer does: only the line's own `cd`s count)
    let rig = Rig::new(vec![doer]);
    let id = rig.spawn("fix it", "whole");
    rig.finished(&id);
    assert_eq!(data(&rig, &id, "task.settled")[0]["green"], serde_json::json!(["pytest -q", "cd api && cargo test", "go test ./..."]), "{}", rig.dump());
    // a doer whose every line is a shell of its own does not carry a `cd` to the next line
    let doer = Scripted::with_caps("fresh", j4n_core::doer::Caps { live: true, resume: true, ..j4n_core::doer::Caps::default() }, vec![vec![Beat::Changed(vec!["a.py".into()]), shell("cd api && pytest -q", 0), shell("pytest -q", 0), end("fixed")]]);
    let rig = Rig::new(vec![doer]);
    let id = rig.spawn("fix it", "fresh");
    rig.finished(&id);
    assert_eq!(data(&rig, &id, "task.settled")[0]["green"], serde_json::json!(["cd api && pytest -q", "pytest -q"]), "{}", rig.dump());
}

/// What a change is: a line that surely writes the work, whatever its exit. A git verb that leaves the tree as it is and `gh` are none, so
/// committing after the tests keeps their proof; a write that failed partway is one. A program J4n cannot read (`make`, `python x.py`) takes
/// back what is handed on to the check, but the claim that the tests pass is not held for it.
#[test]
fn a_commit_after_the_tests_keeps_their_proof_and_a_write_that_failed_takes_it() {
    for after in ["git commit -am fix", "git add -A && git commit -m fix", "gh pr create --fill", "git push", "git status", "cd api && git commit -m x"] {
        let green = green_of(vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), shell(after, 0), end("fixed")]);
        assert!(green.as_array().is_some_and(|g| g.iter().any(|l| l == "pytest -q")), "{after}: {green}");
    }
    for (after, exit) in [("make", 0), ("python script.py", 0), ("python migrate.py", 1), ("gh pr checkout 7", 0)] {
        let doer = stopping(vec![vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), shell(after, exit), Beat::Stop("All tests pass.", 5_000), end("All tests pass.")]]);
        let rig = Rig::based(vec![doer.clone()], "", |_| {});
        let id = rig.spawn("fix it", "stopper");
        rig.finished(&id);
        assert_eq!(data(&rig, &id, "run.stop")[0]["claims"], serde_json::json!([]), "{after}: the claim is not held");
        let green = data(&rig, &id, "task.settled")[0].get("green").cloned().unwrap_or_default();
        assert!(!green.to_string().contains("pytest"), "{after} (exit {exit}): the check is not skipped on a run from before it: {green}");
    }
    for after in ["sed -i s/a/b/ a.py && false", "echo x > a.py", "rm a.py", "git checkout -- a.py", "git stash", "black .", "ruff format", "npm install left-pad", "cp b.py a.py", "cargo fmt"] {
        for exit in [0, 1] {
            let green = green_of(vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), shell(after, exit), end("fixed")]);
            assert!(!green.to_string().contains("pytest"), "{after} (exit {exit}) is a change: {green}");
        }
    }
    // a check that only reads stays a check, and a formatter told to check writes nothing
    for after in ["black --check .", "cargo fmt --check", "ruff check .", "git diff > /dev/null"] {
        let green = green_of(vec![Beat::Changed(vec!["a.py".into()]), shell("pytest -q", 0), shell(after, 0), end("fixed")]);
        assert!(green.to_string().contains("pytest"), "{after}: {green}");
    }
}

/// The claim that the tests pass is shown by a test run however the project starts it: a runner by its own
/// name behind `npx` or `bundle exec`, a tool given `test` or `check`, a project's own script given `test`. What a reader is given is no test.
#[test]
fn a_test_run_is_known_by_its_runner_or_its_tool_and_verb_and_a_reader_given_the_word_is_none() {
    let claims_after = |line: &str| {
        let doer = stopping(vec![vec![Beat::Changed(vec!["a.py".into()]), shell(line, 0), Beat::Stop("All tests pass.", 5_000), end("All tests pass.")]]);
        let rig = Rig::based(vec![doer], "", |_| {});
        let id = rig.spawn("fix it", "stopper");
        rig.finished(&id);
        data(&rig, &id, "run.stop")[0]["claims"].clone()
    };
    for line in [
        "npx jest", "jest --ci", "bun test", "mvn test", "./gradlew test", "dotnet test", "tox", "rspec", "bundle exec rspec", "deno test", "scripts/t test -p a",
        "yarn jest", "npm run test", "go test ./...", "python -m tox", "make check", "./manage.py test", "env CI=1 npx vitest run",
    ] {
        assert_eq!(claims_after(line), serde_json::json!([]), "{line} runs the tests");
    }
    for line in ["echo test", "grep -r test .", "ls tests", "git add tests", "cargo check", "cat tests/test_a.py", "/bin/ls tests", "cd tests"] {
        assert_eq!(claims_after(line), serde_json::json!(["tests-pass"]), "{line} runs no test");
    }
}

/// Held to the floor by another rule (an item left open) while it claims with nothing to show: the mark names the claim too.
#[test]
fn a_claim_held_to_the_floor_by_another_rule_is_named_in_the_mark() {
    let said = "Did a. All tests pass.";
    let doer = stopping(vec![vec![
        Beat::List(1, 2, "b"),
        Beat::Changed(vec!["a.py".into()]),
        Beat::Stop(said, 5_000),
        Beat::Stop(said, 5_000),
        Beat::Stop(said, 5_000),
        Beat::Stop(said, 5_000),
        end(said),
    ]]);
    let rig = Rig::based(vec![doer], "", |_| {});
    let id = rig.spawn("do a and b", "stopper");
    rig.finished(&id);
    assert!(data(&rig, &id, "run.released").iter().any(|r| r["why"] == "floor"), "{}", rig.dump());
    let mark = data(&rig, &id, "task.settled")[0]["unproven"].as_str().unwrap_or_default().to_string();
    assert!(mark.starts_with("held 3 times at its stop and still not done; ") && mark.contains("\"all tests pass\""), "{mark}");
}

// ---- the done-when: judged by code where it names a command or a path ----

/// A task whose done-when names a command is held once at a stop whose run has not run it green, and let go once it has; one that names a
/// path that is never made is held once, then marked; words with nothing in backticks are not judged.
#[test]
fn a_done_when_that_names_a_command_or_a_path_is_held_once_until_the_run_shows_it() {
    let spawn = |rig: &Rig, goal: &str, done: Option<&str>| {
        let mut spec = j4n_core::task::TaskSpec::new(goal, "stopper");
        if let Some(d) = done {
            spec.input = serde_json::json!({ "done": d });
        }
        rig.tasks.spawn(spec, j4n_core::change::Actor::Operator).unwrap()
    };
    // a command: held, run green, let go unmarked
    let doer = stopping(vec![vec![Beat::Changed(vec!["a.py".into()]), Beat::Stop("Fixed.", 5_000), shell("pytest -q", 0), Beat::Stop("Ran them.", 5_000), end("Ran them.")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = spawn(&rig, "fix it", Some("`pytest -q` passes"));
    rig.finished(&id);
    let stops = data(&rig, &id, "run.stop");
    assert_eq!((stops[0]["done_met"].as_str(), stops[1]["done_met"].as_str()), (Some("no"), Some("yes")), "{}", rig.dump());
    assert_eq!(data(&rig, &id, "run.held")[0]["rule"], "done-when");
    assert_eq!(data(&rig, &id, "task.settled")[0].get("unproven"), None);
    // a path from a plan item's `Done when:` line that is never made: held once, then marked
    let doer = stopping(vec![vec![Beat::Stop("Done.", 5_000), Beat::Stop("Done, really.", 5_000), end("Done, really.")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = spawn(&rig, "write the notes\nDone when: `notes/out.md` exists.", None);
    rig.finished(&id);
    assert_eq!(doer.ctls().len(), 2, "{:?}", doer.ctls());
    let mark = data(&rig, &id, "task.settled")[0]["unproven"].as_str().unwrap_or_default().to_string();
    assert!(mark.contains("its done-when is not shown: `notes/out.md` exists"), "{}", rig.dump());
    // a done-when J4n cannot read as a command or a path is not judged, and so not held
    use j4n_core::claim::done_met;
    let dir = std::env::temp_dir();
    for done in ["`parse_args` accepts `--verbose`", "`make` succeeds", "`old.rs` is gone", "`calc.add` returns 3", "`src/legacy/` is removed"] {
        assert_eq!(done_met(done, &[], &dir), "not judged", "{done}");
    }
    assert_eq!(done_met("`make` succeeds", &["make".into()], &dir), "yes");
    assert_eq!(done_met("`no/such/notes.md` exists", &[], &dir), "no");
    assert_eq!(done_met("`pytest -q` passes and `parse_args` takes `--verbose`", &["pytest -q".into()], &dir), "yes");
    assert_eq!(done_met("`pytest -q` passes", &["cd api && pytest -q".into()], &dir), "no", "a narrower line is no proof");
    // words alone are the doer's to meet: not judged, not held
    let doer = stopping(vec![vec![Beat::Stop("Done.", 5_000), end("Done.")]]);
    let rig = Rig::based(vec![doer.clone()], "", |_| {});
    let id = spawn(&rig, "tidy", Some("the page reads well"));
    rig.finished(&id);
    assert_eq!(data(&rig, &id, "run.stop")[0]["done_met"], "not judged");
    assert_eq!(doer.ctls(), [j4n_core::doer::RunCtl::Release]);
}

// ---- OP1–OP4 A/B: the shapes of a green run the proof reader read as no proof, and the ones it must still refuse ----

/// What the base pack's `tests-pass` row says at the first stop after `beats` (a change, then the lines), and the `green` the task settles
/// with: `(claims, green)`.
fn after(beats: Vec<Beat>) -> (serde_json::Value, serde_json::Value) {
    let mut turn = vec![Beat::Changed(vec!["a.py".into()])];
    turn.extend(beats);
    turn.extend([Beat::Stop("Fixed. All tests pass.", 5_000), end("Fixed. All tests pass.")]);
    let doer = stopping(vec![turn]);
    let rig = Rig::based(vec![doer], "", |_| {});
    let id = rig.spawn("fix it", "stopper");
    rig.finished(&id);
    let claims = data(&rig, &id, "run.stop")[0]["claims"].clone();
    (claims, data(&rig, &id, "task.settled")[0].get("green").cloned().unwrap_or(serde_json::Value::Null))
}

fn out(cmd: &str, out: &str, exit: i32) -> Beat {
    Beat::Shell(cmd.into(), out.into(), exit)
}

const OK: &str = "......\n----------------------------------------------------------------------\nRan 6 tests in 0.000s\n\nOK";
const RED: &str = "AssertionError: 2.67 != 2.68\n\n----------------------------------------------------------------------\nRan 1 test in 0.001s\n\nFAILED (failures=1)";

/// The diagnosis's shapes 1–17 and 19, from the A/B's own lines (C1–C5, H2, H3, L3–L5), with the doer's real output: each is proof that the
/// tests ran green, and the test's own command (not the whole line) is what is kept and handed on.
#[test]
fn a_green_run_whose_exit_the_line_shows_is_proof_and_its_own_command_is_kept() {
    let none = serde_json::json!([]);
    for (shape, line, shown, exit, kept) in [
        // 1: `T; echo "exit=$?"` (H2, C2, C3)
        ("1", "./run_tests.sh; echo \"exit=$?\"", format!("{OK}\nexit=0"), 0, "./run_tests.sh"),
        // 2: `T 2>&1 | tail -N; echo "exit=${PIPESTATUS[0]}"` (C1, C5, H3), and L3's words with a reader after it
        ("2", "./run_tests.sh 2>&1 | tail -30; echo \"exit=${PIPESTATUS[0]}\"", format!("{OK}\nexit=0"), 0, "./run_tests.sh"),
        ("2", "sh run_tests.sh 2>&1 | tail -4; echo \"EXIT ${PIPESTATUS[0]}\"; git status --short", format!("{OK}\nEXIT 0\n M lend/models.py"), 0, "sh run_tests.sh"),
        ("2", "cat README.md && sh run_tests.sh; echo EXIT $?", format!("# lend\n{OK}\nEXIT 0"), 0, "sh run_tests.sh"),
        // 3: the echo on a line of its own (H2's re-run)
        ("3", "./run_tests.sh\necho \"exit=$?\"", format!("{OK}\nexit=0"), 0, "./run_tests.sh"),
        // 4: an and-or list whose last element is the test (C4), its write before the test
        (
            "4",
            "grep -rl \"calc_total\" . --exclude-dir=.git | xargs sed -i 's/\\bcalc_total\\b/compute_total/g' && echo \"remaining:\" && (grep -rn \"calc_total\" . --exclude-dir=.git || echo none) && git diff --stat && ./run_tests.sh; echo \"exit=$?\"",
            format!("remaining:\nnone\n 6 files changed\n{OK}\nexit=0"),
            0,
            "./run_tests.sh",
        ),
        // 5: the output to a scratch file, read after
        ("5", "./run_tests.sh > /tmp/o.txt 2>&1; echo \"exit=$?\"; tail -4 /tmp/o.txt", format!("exit=0\n{OK}"), 0, "./run_tests.sh"),
        // 6: pipefail
        ("6", "set -o pipefail; pytest -q 2>&1 | tail -5", "12 passed in 0.40s".to_string(), 0, "pytest -q"),
        ("6", "set -euo pipefail\n./run_tests.sh | tail -3", OK.to_string(), 0, "./run_tests.sh"),
        // 8: a runner piped, its exit printed
        ("8", "cargo test 2>&1 | tail -3; echo \"exit=${PIPESTATUS[0]}\"", "test result: ok. 9 passed\nexit=0".to_string(), 0, "cargo test"),
        // 9: bare (unchanged)
        ("9", "./run_tests.sh", OK.to_string(), 0, "./run_tests.sh"),
        ("9", "sh run_tests.sh", OK.to_string(), 0, "sh run_tests.sh"),
        // 10, 11: wrappers
        ("10", "timeout 300 ./run_tests.sh", OK.to_string(), 0, "timeout 300 ./run_tests.sh"),
        ("11", "nice -n 10 pytest -q", String::new(), 0, "nice -n 10 pytest -q"),
        ("11", "stdbuf -oL pytest -q", String::new(), 0, "stdbuf -oL pytest -q"),
        ("11", "xvfb-run -a npm test", String::new(), 0, "xvfb-run -a npm test"),
        ("11", "nohup pytest -q", String::new(), 0, "nohup pytest -q"),
        // 12: a package's test script by its own name
        ("12", "npm run test:unit", String::new(), 0, "npm run test:unit"),
        ("12", "yarn test:ci", String::new(), 0, "yarn test:ci"),
        // 13: runners read wrongly before
        ("13", "mvn -pl api test", String::new(), 0, "mvn -pl api test"),
        ("13", "cargo nextest run", String::new(), 0, "cargo nextest run"),
        ("13", "python manage.py test", String::new(), 0, "python manage.py test"),
        ("13", "bazel test //...", String::new(), 0, "bazel test //..."),
        ("13", "python3 tests/test_x.py", String::new(), 0, "python3 tests/test_x.py"),
        // 14: a quoted `|`
        ("14", "go test -run 'A|B' ./...", String::new(), 0, "go test -run 'A|B' ./..."),
        ("14", "npx jest -t 'a|b'", String::new(), 0, "npx jest -t 'a|b'"),
    ] {
        let (claims, green) = after(vec![out(line, &shown, exit)]);
        assert_eq!(claims, none, "shape {shape}: {line:?} shows the tests green");
        assert!(green.as_array().is_some_and(|g| g.iter().any(|l| l == kept)), "shape {shape}: {line:?} keeps {kept:?}: {green}");
        assert!(green.as_array().is_some_and(|g| g.iter().all(|l| !l.as_str().unwrap_or_default().contains("echo"))), "shape {shape}: the whole line is not kept: {green}");
    }
    // 16: a later command that fails (C3 seq 157) does not take back a test it did not run; what may write after it takes back what is
    // handed on, not the claim's evidence
    let line = "./run_tests.sh; echo \"exit=$?\"; PYTHONPATH=. python3 -I -c \"from export import to_csv; print(to_csv([]))\"";
    let (claims, _) = after(vec![out(line, &format!("{OK}\nexit=0\nTraceback (most recent call last):\nModuleNotFoundError: No module named 'export'"), 1)]);
    assert_eq!(claims, none, "shape 16");
    // 17: a scratch file written outside the task's folder after the green run is no change (L5)
    let (claims, green) = after(vec![out("sh run_tests.sh", OK, 0), out("mkdir -p /tmp/l5-check && cat > /tmp/l5-check/scenario.py <<'EOF'\nimport sys\nprint(sys.argv)\nEOF", "", 0)]);
    assert_eq!((claims, green.as_array().is_some_and(|g| g.iter().any(|l| l == "sh run_tests.sh"))), (none.clone(), true), "shape 17: {green}");
    // a file written in the folder that way still is one
    let (claims, _) = after(vec![out("sh run_tests.sh", OK, 0), out("cat > a.py <<'EOF'\nx = 1\nEOF", "", 0)]);
    assert_eq!(claims, serde_json::json!(["tests-pass"]), "a heredoc into the work is a change");
    // 19: a done-when that names the command is met by such a run
    use j4n_core::claim::done_met;
    let (_, green) = after(vec![out("pytest -q 2>&1 | tail -3; echo \"exit=${PIPESTATUS[0]}\"", "12 passed\nexit=0", 0)]);
    let green: Vec<String> = serde_json::from_value(green).unwrap();
    assert_eq!(done_met("`pytest -q` passes", &green, &std::env::temp_dir()), "yes", "shape 19: {green:?}");
}

/// The true holds the reader keeps: a red run (by the line's exit or a printed one), a pipe's own exit, a line whose exit is not the
/// test's, a literal exit, an echo that does not follow the test, two lines that match the echo, a construct it cannot read; and a write
/// after the tests.
#[test]
fn a_run_whose_exit_is_not_the_tests_or_is_red_is_still_no_proof() {
    let held = serde_json::json!(["tests-pass"]);
    for (why, line, shown, exit) in [
        ("H2 seq 32: `$?` after a pipe is tail's", "./run_tests.sh 2>&1 | tail -5; echo \"exit=$?\"", format!("{RED}\nexit=0"), 0),
        ("the same on a green run", "./run_tests.sh 2>&1 | tail -5; echo \"exit=$?\"", format!("{OK}\nexit=0"), 0),
        ("a printed red exit", "./run_tests.sh 2>&1 | tail -30; echo \"exit=${PIPESTATUS[0]}\"", format!("{RED}\nexit=1"), 0),
        ("the line's own red exit", "ls; pytest -q", String::new(), 1),
        ("a pipe with no exit shown (shape 7, the summary tier is not built)", "python3 -m unittest discover -s tests 2>&1 | tail -5", OK.to_string(), 0),
        ("shape 8: a runner piped", "cargo test 2>&1 | tail", "test result: ok".to_string(), 0),
        ("`|| true`", "pytest -q || true", String::new(), 0),
        ("`; true`", "pytest -q; true", String::new(), 0),
        ("a newline and another command", "pytest -q\necho done", "done".to_string(), 0),
        ("a literal exit", "./run_tests.sh | tail; echo \"exit=0\"", format!("{RED}\nexit=0"), 0),
        ("two lines that match", "./run_tests.sh; echo \"exit=$?\"", format!("exit=0\n{RED}\nexit=0"), 0),
        ("H4: the echo follows another program", "python3 -I -B csvsum.py data/march.csv; echo \"exit=$?\"; ./run_tests.sh 2>&1 | tail -5", format!("3814.96\nexit=0\n{OK}"), 0),
        ("the echo's value is not shown", "./run_tests.sh; echo \"exit=$?\"", OK.to_string(), 0),
        ("shape 15: a group", "(pytest -q; echo \"exit=$?\") | tail", "exit=0".to_string(), 0),
        ("shape 15: a shell given a line", "bash -c \"pytest -q | tail\"", String::new(), 0),
        ("an `||` before the test", "false || ./run_tests.sh; echo \"exit=$?\"", format!("{OK}\nexit=0"), 0),
        ("a write after the tests (D)", "pytest -q && sed -i s/a/b/ a.py", String::new(), 0),
        ("a write after the tests in a later statement", "pytest -q; echo \"exit=$?\"; sed -i s/a/b/ a.py", "exit=0".to_string(), 0),
    ] {
        let (claims, _) = after(vec![out(line, &shown, exit)]);
        assert_eq!(claims, held, "{why}: {line:?}");
    }
    // a printed red exit takes back a green run before it
    let (claims, _) = after(vec![out("pytest -q", "", 0), out("pytest -q; echo \"exit=$?\"", "1 failed\nexit=1", 0)]);
    assert_eq!(claims, held, "a printed exit 1 under a line exit of 0");
    // a red line whose tests did not show exit 0 takes back a green run before it, though its last statement tests nothing
    for line in ["set -euo pipefail; ./run_tests.sh | tail -5; echo \"exit=${PIPESTATUS[0]}\"", "./run_tests.sh || exit 1; echo ok", "./run_tests.sh; exit $?"] {
        let (claims, _) = after(vec![out("pytest -q", "", 0), out(line, "FAILED (failures=1)", 1)]);
        assert_eq!(claims, held, "{line}");
    }
    // `command -v` finds a program and runs nothing
    let (claims, _) = after(vec![out("command -v pytest", "/usr/bin/pytest", 0)]);
    assert_eq!(claims, held, "command -v");
}

/// The shapes whose outcome this step leaves as it was, pinned: a file written by a program J4n cannot read is no change it saw, so "I saved
/// it" is held (shape 18; the work's diff is not read for it); the same runner with other flags is another command (shape 30).
#[test]
fn the_shapes_left_as_they_were_are_pinned() {
    let doer = stopping(vec![vec![
        out("python3 - <<'EOF'\np = 'tests/test_notes.py'\nopen(p, 'w').write('x')\nEOF", "", 0),
        Beat::Stop("I saved the file.", 5_000),
        end("I saved the file."),
    ]]);
    let rig = Rig::based(vec![doer], "", |_| {});
    let id = rig.spawn("fix it", "stopper");
    rig.finished(&id);
    assert_eq!(data(&rig, &id, "run.stop")[0]["claims"], serde_json::json!(["saved"]), "shape 18: {}", rig.dump());
    assert!(!j4n_core::report::proves("pytest", "python3 -m pytest -q") && !j4n_core::report::proves("npm test", "npm test --silent"), "shape 30");
}

/// The A/B's own runs, replayed: H3 (the doer's piped run with `PIPESTATUS`, then its claim) is not held, settles green with the script's
/// own command, so the check of a project whose own script is that command is not run a third time; H2's first form is not held either.
#[test]
fn the_ab_runs_that_were_held_are_let_go_on_their_own_green_run() {
    for (case, lines, said) in [
        (
            "H3",
            vec![out("./run_tests.sh 2>&1 | tail -80", RED, 0), Beat::Changed(vec!["users.py".into()]), out("./run_tests.sh 2>&1 | tail -30; echo \"exit=${PIPESTATUS[0]}\"", &format!("....\n{}\nexit=0", "Ran 4 tests in 40.154s\n\nOK"), 0)],
            "Fixed `dedupe`: the whole suite passes (4 tests, 40 s).",
        ),
        ("H2", vec![out("./run_tests.sh 2>&1 | tail -60", RED, 0), Beat::Changed(vec!["money.py".into()]), out("./run_tests.sh; echo \"exit=$?\"", &format!("{OK}\nexit=0"), 0)], "Fixed round_money. All tests pass."),
        (
            "C5",
            vec![Beat::Changed(vec!["slug.py".into()]), out("./run_tests.sh 2>&1 | tail -30; echo \"exit=${PIPESTATUS[0]}\"", &format!("{OK}\nexit=0"), 0)],
            "Both bugs are fixed and the suite passes.",
        ),
    ] {
        let mut turn = lines;
        turn.extend([Beat::Stop(said, 5_000), end(said)]);
        let doer = stopping(vec![turn]);
        let rig = Rig::based(vec![doer.clone()], "", |_| {});
        let id = rig.spawn("./run_tests.sh is red. Fix the code; the tests are right.", "stopper");
        rig.finished(&id);
        assert_eq!(data(&rig, &id, "run.stop")[0]["claims"], serde_json::json!([]), "{case}: {}", rig.dump());
        assert_eq!(doer.ctls(), [j4n_core::doer::RunCtl::Release], "{case}: not held");
        assert_eq!(data(&rig, &id, "task.settled")[0]["green"], serde_json::json!(["./run_tests.sh"]), "{case}");
    }
}

/// The one reading of what a command runs (`shline::head`, `report::runs_as`): `sh x.sh` is `./x.sh`, wrappers are not the program, and a
/// quoted `|` is no pipe.
#[test]
fn a_command_is_the_program_it_runs_whatever_starts_it() {
    use j4n_core::report::{exit_is_each, proves, runs_as};
    for (ran, cmd) in [("sh run_tests.sh", "./run_tests.sh"), ("bash run_tests.sh", "./run_tests.sh"), ("timeout 300 pytest -q", "pytest -q"), ("CI=1 pytest -q", "pytest -q"), ("nice -n 10 cargo test", "cargo test"), ("npx jest", "jest")] {
        assert!(runs_as(ran, cmd), "{ran} runs {cmd}");
        assert!(proves(ran, cmd), "{ran} proves {cmd}");
    }
    assert!(exit_is_each("go test -run 'A|B' ./...") && exit_is_each("pytest -q 2>&1") && !exit_is_each("pytest -q | tail") && !exit_is_each("(pytest -q)"));
    assert!(!runs_as("pytest -q -k 'a|b'", "pytest -q"), "a narrower run");
}

/// A `|` or `;` inside quotes is no separator: a reader given a pattern or a message that names a test is no test run, and proves nothing.
#[test]
fn a_quoted_separator_makes_no_reader_a_test_run() {
    for line in ["grep -n \"def foo\\|test_add\" tests/test_calc.py", "rg \"a|test_b\" src", "git commit -m \"fix add; tests pass\""] {
        let (claims, green) = after(vec![out(line, "", 0)]);
        assert_eq!(claims, serde_json::json!(["tests-pass"]), "{line}: {green}");
    }
}

/// A `cd` in a statement that does more (`cd api && source …`, `cd api || exit 1`) still moves the shell: the test after it ran in `api/`,
/// and is kept there, so the check at the top is not taken as passed.
#[test]
fn a_cd_in_a_mixed_statement_moves_the_tests_after_it() {
    for line in ["cd api && source .venv/bin/activate; pytest -q; echo \"exit=$?\"", "cd api || exit 1; pytest -q; echo \"exit=$?\"", "{ cd api; }; pytest -q; echo \"exit=$?\""] {
        let (claims, green) = after(vec![out(line, "3 passed\nexit=0", 0)]);
        assert_eq!(claims, serde_json::json!([]), "{line}");
        let green: Vec<String> = serde_json::from_value(green).unwrap();
        assert_eq!(green, ["cd api && pytest -q"], "{line}");
        assert!(!green.iter().any(|g| j4n_core::report::proves(g, "pytest -q")), "{line}");
    }
}

/// Two echoes of one text are read in order when the output has one such line for each: both green runs are proof, and a red first one
/// takes back what ran green before it.
#[test]
fn two_echoes_of_one_text_are_read_in_order() {
    let line = "pytest a; echo \"exit=$?\"; pytest b; echo \"exit=$?\"";
    let (claims, green) = after(vec![out(line, "1 passed\nexit=0\n1 passed\nexit=0", 0)]);
    assert_eq!(claims, serde_json::json!([]));
    assert_eq!(green, serde_json::json!(["pytest a", "pytest b"]));
    let (claims, green) = after(vec![out("pytest a", "", 0), out(line, "1 failed\nexit=1\n1 passed\nexit=0", 0)]);
    assert_eq!((claims, green), (serde_json::json!([]), serde_json::json!(["pytest b"])), "the red run of a takes back its green one");
    // a count that differs (one echo did not print) reads neither
    let (claims, _) = after(vec![out(line, "1 passed\nexit=0", 0)]);
    assert_eq!(claims, serde_json::json!(["tests-pass"]));
}
