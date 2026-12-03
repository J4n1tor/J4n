//! The project's notes for agents through the binary's own wiring and the scripted `test` doer: the Brief section `guide` on the first
//! line of a session and on no later one, nothing in the notes of a doer given no Brief and no text after its goal, and nothing for a doer
//! whose row says it reads the notes (and their imports) by itself.

use crate::run_cases::Dirs;
use j4n::cli::{Approval, Opts};
use j4n::wire::{self, Setup, World};
use j4n_core::front::Said;
use j4n_core::task::Mode;
use serde_json::Value;
use std::fs;

const AGENTS: &str = "# How we work\nRun ./scripts/verify.sh before you say it is done.\n";

/// A world on the `test` doer whose operator row adds `row` to the base row's fields.
fn open(d: &Dirs, row: &str) -> World {
    open_as(d, row, Approval::Deny)
}

fn open_as(d: &Dirs, row: &str, approval: Approval) -> World {
    open_on(d, row, approval, approval == Approval::Ask)
}

/// [`open_as`], with or without a screen (`interactive`).
fn open_on(d: &Dirs, row: &str, approval: Approval, interactive: bool) -> World {
    if !row.is_empty() {
        fs::create_dir_all(d.j4n_home().join("connectors")).unwrap();
        fs::write(d.j4n_home().join("connectors/test.toml"), format!("api = 1\n[[connector]]\nid = \"test\"\nis = \"agent\"\ndialect = \"test\"\nroles = [\"scripted\"]\n{row}\n")).unwrap();
    }
    let setup = Setup { root: d.project(), home: d.j4n_home(), claude: Some("claude".into()) };
    let opts = Opts { doer: Some("test".into()), model: None, approval: Some(approval), wall: None, usd: None, mode: Mode::Write, place: None, shape: false, anywhere: false };
    let w = crate::support::opened(|| wire::open(setup.clone(), &opts, interactive, "main"));
    assert!(w.notices.is_empty(), "{:?}", w.notices);
    w
}

fn dump(w: &World) -> String {
    w.front.log().sync();
    w.front.log().read(0).map(|e| format!("{:>4} {:<16} {} {}", e.seq, e.kind, e.task.as_deref().unwrap_or("-"), e.data)).collect::<Vec<_>>().join("\n")
}

fn events(w: &World, kind: &str) -> Vec<Value> {
    w.front.log().sync();
    w.front.log().read(0).filter(|e| e.kind == kind).map(|e| e.data).collect()
}

fn line(w: &World, text: &str) {
    let Said::Started { task } = w.front.say("main", text) else { panic!("{text:?} did not start a task\n{}", dump(w)) };
    w.front.tasks().book().wait(&task, |r| r.state.is_terminal(), crate::support::PATIENCE).unwrap_or_else(|| panic!("{task} never ended\n{}", dump(w)));
}

/// The input each line's task was given, in order.
fn inputs(w: &World) -> Vec<Value> {
    events(w, "task.queued").into_iter().filter(|e| e["spec"]["doer"] == "test").map(|e| e["spec"]["input"].clone()).collect()
}

#[test]
fn a_doer_that_takes_a_brief_gets_the_guide_on_the_first_line_of_its_session_and_on_no_other() {
    let d = Dirs::new("notes-brief");
    d.offload_off();
    d.put("AGENTS.md", AGENTS);
    let w = open(&d, "brief = true");
    for l in ["say the first piece of work is done", "say the second piece of work is done", "say the third piece of work is done"] {
        line(&w, l);
    }
    let rendered = events(&w, "brief.rendered");
    assert_eq!(rendered.len(), 3, "{}", dump(&w));
    let briefs: Vec<String> = inputs(&w).iter().map(|i| i["brief"].as_str().unwrap_or_default().to_string()).collect();
    assert!(briefs[0].contains("## guide\n") && briefs[0].contains("Run ./scripts/verify.sh"), "{}", briefs[0]);
    assert_eq!(rendered[0]["guide"]["files"], serde_json::json!(["AGENTS.md"]));
    assert!(rendered[0]["sections"].as_array().unwrap().iter().any(|s| s == "guide"));
    // the first line also names its sections given once a session, which a doer that sends the Brief with each request keeps
    let once: Vec<String> = inputs(&w).iter().map(|i| i["brief_once"].as_str().unwrap_or_default().to_string()).collect();
    assert!(once[0].contains("## guide\n") && once[0].contains("Run ./scripts/verify.sh") && !once[0].contains("## contract"), "{}", once[0]);
    // a line in the session has it already
    for ((r, b), o) in rendered.iter().zip(&briefs).zip(&once).skip(1).filter(|((r, _), _)| r["in_session"] == true) {
        assert!(r.get("guide").is_none() && !b.contains("## guide") && o.is_empty(), "{r}\n{b}");
    }
    assert!(rendered.iter().skip(1).any(|r| r["in_session"] == true), "the third line goes on in the session: {}", dump(&w));
    w.close();
}

#[test]
fn a_doer_given_no_brief_and_no_text_gets_no_guide_in_its_notes() {
    // as the contract and the project card: such a doer reads its own notes, and what is joined to its goal is not the place for them
    let d = Dirs::new("notes-text");
    d.offload_off();
    d.put("AGENTS.md", AGENTS);
    let w = open(&d, "");
    line(&w, "say the first piece of work is done");
    let input = &inputs(&w)[0];
    assert!(input.get("brief").is_none() && input.get("cli_text").is_none(), "the `test` doer takes no Brief and is given no text: {input}");
    assert!(!input.to_string().contains("verify.sh"), "{input}");
    w.close();
}

#[test]
fn a_doer_that_reads_the_notes_and_their_imports_by_itself_is_sent_none_of_them() {
    let d = Dirs::new("notes-reads");
    d.offload_off();
    d.put("CLAUDE.md", "# Rules\nSee @AGENTS.md for the rest.\n");
    d.put("AGENTS.md", AGENTS);
    let w = open(&d, "brief = true\nreads = [\"CLAUDE.md|AGENTS.md\"]\nimports = true");
    line(&w, "say the first piece of work is done");
    let rendered = &events(&w, "brief.rendered")[0];
    assert_eq!(rendered["guide"]["files"], serde_json::json!([]), "{rendered}");
    assert_eq!(rendered["guide"]["skipped"], serde_json::json!(["AGENTS.md", "CLAUDE.md"]));
    assert!(!rendered["sections"].as_array().unwrap().iter().any(|s| s == "guide"), "{rendered}");
    assert!(!inputs(&w)[0]["brief"].as_str().unwrap_or_default().contains("verify.sh"));
    w.close();
}

// ---- how the project is checked: the notes name a command J4n's own rows would not run ----

const NOTES: &str = "# How we work\n\n- before you claim done, run `./scripts/verify.sh`\n";

/// A project whose notes name `./scripts/verify.sh` and whose `pyproject.toml` would pick pytest, with the check after a change on.
fn noted(tag: &str) -> Dirs {
    let d = Dirs::new(tag);
    d.offload_off();
    d.put("AGENTS.md", NOTES);
    d.put("pyproject.toml", "[tool.pytest.ini_options]\n");
    let script = d.put("scripts/verify.sh", "#!/bin/sh\ntouch verified\n");
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(script, fs::Permissions::from_mode(0o755)).unwrap();
    // the check after a change, as it ships
    fs::write(d.j4n_home().join("settings/no-watch.toml"), "api = 1\n").unwrap();
    d
}

fn here(d: &Dirs) -> std::path::PathBuf {
    j4n_core::gate::grant::here_dir(&d.j4n_home(), &d.project())
}

/// A change by the test doer, its approval answered yes where one is asked; then the checks that settled since, once all have.
fn change(w: &World, file: &str) -> Vec<j4n_core::task::Row> {
    let before = checks(w).len();
    let Said::Started { task } = w.front.say("main", &format!("write {file} two; say changed")) else { panic!("{}", dump(w)) };
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while !w.front.tasks().book().get(&task).is_some_and(|r| r.state.is_terminal()) {
        if let Some(a) = w.front.tasks().book().open_asks().into_iter().next() {
            w.front.reply("main", &a.ask, j4n_proto::Reply::Yes);
        }
        assert!(std::time::Instant::now() < end, "{}", dump(w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    // a rule that starts a check has the time to do it
    std::thread::sleep(std::time::Duration::from_millis(300));
    while checks(w).iter().any(|r| !r.state.is_terminal()) {
        assert!(std::time::Instant::now() < end, "{}", dump(w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    checks(w).into_iter().skip(before).collect()
}

fn checks(w: &World) -> Vec<j4n_core::task::Row> {
    w.front.tasks().book().rows().into_iter().filter(|r| r.spec.doer == "check").collect()
}

/// The card's row, once the front has looked at what settled.
fn card(w: &World) -> j4n_proto::AskView {
    w.front.plan_step("main");
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    loop {
        if let Some(v) = w.front.who().hands().views().into_iter().find(|v| v.question == "how is this project checked?") {
            return v;
        }
        assert!(std::time::Instant::now() < end, "no card\n{}", dump(w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

fn pick(w: &World, v: &j4n_proto::AskView, id: &str, until: &str) {
    assert_eq!(w.front.who().hands().answer(&v.ask, &j4n_proto::Reply::Pick { id: id.into() }), Some(Ok(())));
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while !events(w, "chat.note").iter().any(|n| n["text"].as_str().is_some_and(|t| t.contains(until))) {
        assert!(std::time::Instant::now() < end, "{}", dump(w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

#[test]
fn a_project_whose_notes_name_another_check_is_asked_once_and_a_pick_of_deploy_holds_after_a_new_start() {
    let d = noted("notes-how-deploy");
    let w = open_as(&d, "", Approval::Ask);
    let first = change(&w, "a.txt");
    assert_eq!(first.len(), 1, "{}", dump(&w));
    assert!(first[0].answer.as_deref().is_some_and(|a| a.starts_with("how this project is checked is not set: the notes name `./scripts/verify.sh` (AGENTS.md:3)")), "{:?}", first[0].answer);
    assert!(!events(&w, "run.shell").iter().any(|_| true), "nothing ran: {}", dump(&w));
    let v = card(&w);
    assert_eq!(v.options.len(), 4);
    w.front.plan_step("main");
    assert_eq!(w.front.who().hands().views().len(), 1, "one card");
    pick(&w, &v, "deploy", "check.mode is deploy");
    assert!(fs::read_to_string(here(&d).join("check.toml")).unwrap().contains("deploy"));
    assert!(change(&w, "b.txt").is_empty(), "a change is no longer checked here: {}", dump(&w));
    w.close();
    drop(w);
    let w = open_as(&d, "", Approval::Ask);
    assert!(change(&w, "c.txt").is_empty(), "{}", dump(&w));
    w.front.plan_step("main");
    assert!(w.front.who().hands().views().is_empty(), "not asked again");
    w.close();
}

#[test]
fn a_pick_of_the_notes_command_is_this_projects_check_and_is_named_before_it_runs() {
    let d = noted("notes-how-cmd");
    let w = open_as(&d, "", Approval::Ask);
    change(&w, "a.txt");
    let v = card(&w);
    pick(&w, &v, "cmd", "`./scripts/verify.sh` is its check");
    let next = change(&w, "b.txt");
    assert_eq!(next.len(), 1, "{}", dump(&w));
    assert_eq!(next[0].answer.as_deref(), Some("`./scripts/verify.sh` (0-project): passed"), "{}", dump(&w));
    let said: Vec<String> = events(&w, "run.notice").iter().filter_map(|n| n["text"].as_str().map(String::from)).collect();
    assert!(said.iter().any(|t| t.starts_with("runs `./scripts/verify.sh` in ") && t.ends_with("(row 0-project, from here:checks/project.toml)")), "{said:?}");
    assert!(d.project().join("verified").exists());
    w.close();
}

#[test]
fn with_no_one_to_ask_detection_runs_and_nothing_is_saved() {
    let d = noted("notes-how-headless");
    let w = open_as(&d, "", Approval::Full);
    let first = change(&w, "a.txt");
    assert_eq!(first.len(), 1, "{}", dump(&w));
    assert!(!first[0].answer.as_deref().unwrap_or_default().starts_with("how this project"), "{:?}", first[0].answer);
    assert!(!events(&w, "run.shell").is_empty(), "J4n's own detection ran: {}", dump(&w));
    assert!(!here(&d).join("check.toml").exists() && !here(&d).join("checks/project.toml").exists());
    w.close();
}

#[test]
fn a_run_with_no_screen_that_asks_approvals_runs_detection_and_saves_nothing() {
    // a pipe has no place to show the card: nobody is there to answer it, as with no one to ask approvals
    let d = noted("notes-how-pipe");
    let w = open_on(&d, "", Approval::Ask, false);
    let first = change(&w, "a.txt");
    assert_eq!(first.len(), 1, "{}", dump(&w));
    assert!(!first[0].answer.as_deref().unwrap_or_default().starts_with("how this project"), "{:?}", first[0].answer);
    assert!(!events(&w, "run.shell").is_empty(), "J4n's own detection ran: {}", dump(&w));
    w.front.plan_step("main");
    assert!(w.front.who().hands().views().is_empty() && !here(&d).join("check.toml").exists());
    w.close();
}

#[test]
fn notes_that_name_the_check_j4n_would_run_ask_nothing() {
    let d = Dirs::new("notes-how-same");
    d.offload_off();
    d.put("AGENTS.md", "# How we work\n\n- test with `make test`\n");
    d.put("Makefile", "test:\n\ttouch made\n");
    // the check after a change, as it ships
    fs::write(d.j4n_home().join("settings/no-watch.toml"), "api = 1\n").unwrap();
    let w = open_as(&d, "", Approval::Ask);
    let first = change(&w, "a.txt");
    assert_eq!(first[0].answer.as_deref(), Some("`make test` (7-make): passed"), "{}", dump(&w));
    w.front.plan_step("main");
    assert!(w.front.who().hands().views().is_empty());
    w.close();
}

#[test]
fn on_the_screen_the_card_comes_by_itself_after_the_check_settles_and_a_digit_answers_it() {
    use crate::screen_drive::{Operator, asked, flat};
    use j4n_tui::headless::{KeyCode, press};
    let d = noted("notes-how-screen");
    let w = open_as(&d, "", Approval::Ask);
    let mut op = Operator::sit(&w);
    change(&w, "a.txt");
    // nothing but the screen's own look at what settled puts it
    let s = op.until("the card", |s| asked(s) && flat(s).contains("how is this project checked?"));
    assert!(flat(&s).contains("./scripts/verify.sh") && flat(&s).contains("deploy"), "{s}");
    // Esc puts it away and keeps it open: a line typed meanwhile is a line of its own, and the card still waits
    op.press(vec![press(KeyCode::Esc)]);
    op.until("kept open", |s| flat(s).contains("question kept open"));
    let before = inputs(&w).len();
    op.type_line("say hello");
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while inputs(&w).len() == before || w.front.tasks().book().rows().iter().any(|r| !r.state.is_terminal()) {
        assert!(std::time::Instant::now() < end, "{}", dump(&w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(w.front.who().hands().views().len(), 1, "the card still waits");
    assert!(!here(&d).join("check.toml").exists(), "nothing was saved");
    // brought back, a digit answers it: the notes' command is first
    op.press(vec![press(KeyCode::Char('?'))]);
    op.until("the card again", |s| asked(s) && flat(s).contains("how is this project checked?"));
    op.press(vec![press(KeyCode::Char('1'))]);
    op.until("saved", |s| flat(s).contains("is its check"));
    let next = change(&w, "c.txt");
    assert_eq!(next.last().and_then(|r| r.answer.as_deref()), Some("`./scripts/verify.sh` (0-project): passed"), "{}", dump(&w));
    drop(op);
    w.close();
}

#[test]
fn a_card_left_open_holds_nothing_when_the_project_is_closed_and_opened_again_and_one_given_up_is_put_again() {
    let d = noted("notes-how-reopen");
    let w = open_as(&d, "", Approval::Ask);
    change(&w, "a.txt");
    card(&w);
    w.close();
    drop(w);
    let w = open_as(&d, "", Approval::Ask);
    change(&w, "b.txt");
    let v = card(&w);
    // given up unanswered (here a no): nothing is saved, and the next check that is not run asks again
    assert_eq!(w.front.who().hands().answer(&v.ask, &j4n_proto::Reply::No), Some(Ok(())));
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while !events(&w, "chat.note").iter().any(|n| n["text"].as_str().is_some_and(|t| t.contains("stays unset"))) {
        assert!(std::time::Instant::now() < end, "{}", dump(&w));
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert!(!here(&d).join("check.toml").exists());
    change(&w, "c.txt");
    let v = card(&w);
    pick(&w, &v, "off", "check.mode is off");
    w.close();
}
