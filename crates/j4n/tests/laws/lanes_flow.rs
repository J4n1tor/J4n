//! `:lanes` says the one switch while J4n runs. The word is written for this project as a
//! proposal that is accepted at once and that `:undo` takes back; the strip shows it, the pack's branch rows load clean, and the next
//! start reads the word from the file. The front, the proposer, the Writer and the screen are the real ones, wired as the binary wires them.

use crate::screen_drive::Operator;
use crate::run_cases::Dirs;
use j4n::cli::{Approval, Opts};
use j4n::wire::{self, Setup, World};
use j4n_core::branch::{Class, Switch};
use j4n_core::gate::grant::here_dir;
use j4n_core::task::Mode;
use std::fs;

fn opts() -> Opts {
    Opts { doer: Some("test".into()), model: None, approval: Some(Approval::Deny), wall: None, usd: None, mode: Mode::Write, place: None, shape: false, anywhere: false }
}

fn open(d: &Dirs) -> World {
    let opts = opts();
    let setup = Setup { root: d.project(), home: d.j4n_home(), claude: Some("claude".into()) };
    crate::support::opened(|| wire::open(setup.clone(), &opts, true, "main"))
}

fn held(d: &Dirs) -> String {
    fs::read_to_string(here_dir(&d.j4n_home(), &d.project()).join("lanes.toml")).unwrap_or_default()
}

#[test]
fn the_word_is_single_until_said_is_drawn_on_the_strip_is_written_for_the_project_and_undo_takes_it_back() {
    let d = Dirs::new("lanes-live");
    let world = open(&d);
    assert!(world.notices.is_empty(), "{:?}", world.notices);
    assert_eq!(world.front.lanes_now(), Switch::Single, "single is the default");
    let rows = world.front.cfg().branches.clone();
    assert!(rows.allows(Class::Scout, Switch::Auto) && !rows.allows(Class::Piece, Switch::Auto) && rows.allows(Class::Piece, Switch::Wide), "the pack's rows are loaded");
    let mut op = Operator::sit(&world);
    op.type_line(":lanes");
    op.until("the words said", |s| s.contains("[single] · auto · wide"));
    op.type_line("hello");
    // the strip names the switch only when it is not `single`
    let s = op.until("the line is on the screen", |s| s.contains("hello"));
    assert!(!s.contains("lanes single"), "{s}");
    op.type_line(":lanes auto");
    let said = op.until("said back", |s| s.contains("lanes is auto"));
    assert!(!said.contains("the pack lanes is off"), "the pack is on here, and nothing is said of it: {said}");
    assert_eq!(world.front.lanes_now(), Switch::Auto);
    let file = held(&d);
    assert!(file.contains("id = \"lanes\"") && file.contains("value = \"auto\""), "{file}");
    op.until("the strip follows", |s| s.contains("lanes auto"));
    // the next start reads it from the file
    drop(op);
    world.close();
    drop(world);
    let again = open(&d);
    assert_eq!(again.front.cfg().lanes, Switch::Auto);
    let mut op = Operator::sit(&again);
    op.type_line(":undo");
    op.until("the word taken back", |s| s.contains("took back 1 change"));
    assert_eq!(again.front.lanes_now(), Switch::Single);
    assert!(!held(&d).contains("value = \"auto\""), "{}", held(&d));
    drop(op);
    again.close();
}

#[test]
fn a_word_that_is_not_one_is_refused_the_same_word_is_said_already_and_nothing_is_written() {
    let d = Dirs::new("lanes-refused");
    let world = open(&d);
    let mut op = Operator::sit(&world);
    op.type_line(":lanes narrow");
    op.until("the words said", |s| s.contains("narrow is not a word of lanes") && s.contains("single, auto, wide"));
    op.type_line(":lanes single");
    op.until("said already", |s| s.contains("lanes is single already"));
    op.type_line(":lanes wide");
    op.until("wide is said", |s| s.contains("lanes is wide"));
    assert!(held(&d).contains("value = \"wide\""), "{}", held(&d));
    assert_eq!(world.front.lanes_now(), Switch::Wide);
    drop(op);
    world.close();
}

#[test]
fn the_front_knows_the_doer_check_so_a_held_pieces_checks_can_start() {
    // the front knows the doer `check`, so `validate` can start a held piece's checks in the binary
    let d = Dirs::new("lanes-check-known");
    let world = open(&d);
    assert!(world.front.knows_doer("check"));
    world.close();
}

#[test]
fn the_tier_settings_are_empty_until_set_and_a_file_in_the_projects_folder_sets_the_planner_and_the_reviewer() {
    let d = Dirs::new("tiers");
    let world = open(&d);
    let cfg = world.front.cfg();
    assert!(cfg.planner.doer.is_none() && cfg.planner.model.is_none() && cfg.reviewer.doer.is_none() && cfg.reviewer.model.is_none(), "the thread's own until set");
    assert!(cfg.cheap.doer.is_none() && cfg.cheap.model.is_none(), "and the cheap branches' too");
    drop(cfg);
    world.close();
    drop(world);
    let dir = here_dir(&d.j4n_home(), &d.project());
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("tiers.toml"), "api = 1\n\n[[setting]]\nid = \"plan.model\"\nvalue = \"opus\"\n\n[[setting]]\nid = \"plan.review_doer\"\nvalue = \"claude\"\n\n[[setting]]\nid = \"plan.cheap_model\"\nvalue = \"haiku\"\n").unwrap();
    let again = open(&d);
    let cfg = again.front.cfg();
    assert_eq!((cfg.planner.doer.as_deref(), cfg.planner.model.as_deref()), (None, Some("opus")));
    assert_eq!((cfg.reviewer.doer.as_deref(), cfg.reviewer.model.as_deref()), (Some("claude"), None));
    assert_eq!((cfg.cheap.doer.as_deref(), cfg.cheap.model.as_deref()), (None, Some("haiku")));
    assert!(again.notices.is_empty(), "{:?}", again.notices);
}

#[test]
fn the_word_orchestrate_turns_the_chats_on_and_single_turns_them_off_and_leaves_no_trace_of_the_mode() {
    // while the word is `orchestrate` the chats act as on, whatever `chats.on` says; `:lanes single` ends it at once, and the round
    // trip leaves no session, no chat and no Log kind of the mode
    let d = Dirs::new("lanes-orchestrate");
    let world = open(&d);
    assert!(world.notices.is_empty(), "{:?}", world.notices);
    assert!(!world.front.chats_on(), "single: the chats are off");
    let mut op = Operator::sit(&world);
    op.type_line(":lanes");
    op.until("the four words said", |s| s.contains("[single] · auto · wide · orchestrate"));
    op.type_line(":lanes orchestrate");
    op.until("said back", |s| s.contains("lanes is orchestrate"));
    assert_eq!(world.front.lanes_now(), Switch::Orchestrate);
    assert!(world.front.chats_on() && world.front.main_works(), "the word turns the chats on");
    assert!(held(&d).contains("value = \"orchestrate\""), "{}", held(&d));
    op.type_line(":lanes single");
    op.until("said back", |s| s.contains("lanes is single"));
    assert_eq!(world.front.lanes_now(), Switch::Single);
    assert!(!world.front.chats_on() && !world.front.main_works(), "single turns them off again");
    let kinds: Vec<String> = world.front.log().read(0).map(|e| e.kind).collect();
    for gone in ["thread.bound", "chat.opened", "chat.routed", "chat.route.asked", "chat.message", "task.queued"] {
        assert!(!kinds.iter().any(|k| k == gone), "{gone} in {kinds:?}");
    }
    assert!(!kinds.iter().any(|k| k.contains("orchestrate")), "no Log kind of the mode: {kinds:?}");
    assert!(world.front.chats().is_empty() && world.front.binding("main").is_none(), "no chat, no session");
    drop(op);
    world.close();
}

#[test]
fn said_with_the_pack_off_the_switch_tells_that_no_scout_reviewer_or_piece_will_start() {
    // with the pack `lanes` off, `lanes = auto` keeps the plan and starts no branch, and `:lanes auto` says so, not only "lanes is auto"
    let d = Dirs::bare("lanes-pack-off");
    fs::create_dir_all(d.j4n_home()).unwrap();
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"lanes\"\non = false\n").unwrap();
    let world = open(&d);
    assert!(!world.front.cfg().branches.allows(Class::Scout, Switch::Auto), "with the pack turned off there are no branch rows");
    let mut op = Operator::sit(&world);
    op.type_line(":lanes auto");
    op.until("the pack is said to be off", |s| s.contains("lanes is auto") && s.contains("the pack lanes is off"));
    drop(op);
    world.close();
}

#[test]
fn turning_the_word_orchestrate_on_or_off_marks_mains_thread_fresh_and_the_next_line_starts_its_own_session() {
    // a line typed before the switch binds a session of Main's; the switch must not carry it into the mode
    let d = Dirs::bare("lanes-fresh");
    let world = open(&d);
    let mut op = Operator::sit(&world);
    op.type_line("say hello");
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while world.front.binding("main").is_none() || !world.front.tasks().book().rows().iter().all(|r| r.state.is_terminal()) {
        assert!(std::time::Instant::now() < end, "the first turn did not end");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let fresh = |w: &World| w.front.log().read(0).filter(|e| e.kind == "thread.fresh").count();
    assert_eq!(fresh(&world), 0);
    op.type_line(":lanes orchestrate");
    op.until("said back", |s| s.contains("lanes is orchestrate"));
    assert_eq!(fresh(&world), 1, "the switch marked Main's thread fresh");
    assert!(world.front.binding("main").is_none(), "no session is bound: the next line starts Main's own");
    // the next line starts Main's own session: no `follows` the session bound before the switch
    op.type_line("say hello again");
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while world.front.tasks().book().rows().len() < 2 || !world.front.tasks().book().rows().iter().all(|r| r.state.is_terminal()) {
        assert!(std::time::Instant::now() < end, "the second turn did not end");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let rows = world.front.tasks().book().rows();
    assert!(rows[0].spec.follows.is_none(), "the line before the switch was a first turn");
    assert!(rows[1].spec.follows.is_none(), "the line after it does not follow the session bound before the switch: {:?}", rows[1].spec.follows);
    // a switch to the same word, and an edit of another setting, do not
    op.type_line(":lanes orchestrate");
    op.until("refused", |s| s.contains("lanes is orchestrate already"));
    assert_eq!(fresh(&world), 1);
    // and the other way
    op.type_line(":lanes single");
    op.until("said back", |s| s.contains("lanes is single"));
    assert_eq!(fresh(&world), 2, "single is a new start too");
    // `:lanes auto` is neither: the word `orchestrate` did not change
    op.type_line(":lanes auto");
    op.until("said back", |s| s.contains("lanes is auto"));
    assert_eq!(fresh(&world), 2);
    // `:undo` of the word is a switch too
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let end = std::time::Instant::now() + crate::support::PATIENCE;
        while !done() {
            assert!(std::time::Instant::now() < end, "{what}");
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
    };
    op.type_line(":lanes orchestrate");
    wait("the word was not set again", &|| fresh(&world) == 3);
    op.type_line(":undo");
    wait("the undo of the word was not a new start", &|| fresh(&world) == 4);
    assert_eq!(world.front.lanes_now(), Switch::Auto, "back to what it was");
    drop(op);
    world.close();
}

fn lane_file(d: &Dirs) -> String {
    fs::read_to_string(here_dir(&d.j4n_home(), &d.project()).join("lane.toml")).unwrap_or_default()
}

fn count(w: &World, kind: &str) -> usize {
    w.front.log().read(0).filter(|e| e.kind == kind).count()
}

#[test]
fn the_lane_said_as_words_is_one_edit_of_every_row_it_names_and_one_undo_takes_it_all_back() {
    let d = Dirs::bare("lanes-words");
    let world = open(&d);
    let mut op = Operator::sit(&world);
    op.type_line(":lanes orchestrate on claude sonnet");
    op.until("said back", |s| s.contains("lanes is orchestrate") && s.contains("the main lane's doer is claude") && s.contains("its model sonnet"));
    assert_eq!(world.front.lanes_now(), Switch::Orchestrate);
    assert!(held(&d).contains("value = \"orchestrate\""), "{}", held(&d));
    let lane = lane_file(&d);
    assert!(lane.contains("id = \"lane.doer\"") && lane.contains("value = \"claude\"") && lane.contains("value = \"sonnet\""), "{lane}");
    let edits: Vec<_> = world.front.log().read(0).filter(|e| e.kind == "edit.applied").collect();
    assert_eq!(edits.len(), 1, "one edit");
    let what = edits[0].data["what"].to_string();
    for row in ["lanes", "lane.doer", "lane.model"] {
        assert!(what.contains(&format!("setting {row}\"")), "{row} in {what}");
    }
    assert_eq!(edits[0].data["changes"].as_array().map(Vec::len), Some(3), "{}", edits[0].data);
    assert_eq!((count(&world, "thread.fresh"), count(&world, "lanes.set")), (1, 1), "the word changed once");
    op.type_line(":undo");
    op.until("taken back", |s| s.contains("took back 3 change"));
    assert_eq!(world.front.lanes_now(), Switch::Single);
    assert!(!held(&d).contains("orchestrate") && !lane_file(&d).contains("claude") && !lane_file(&d).contains("sonnet"), "{} {}", held(&d), lane_file(&d));
    assert_eq!(world.front.cfg().main.doer, None, "the doer is the election's again");
    drop(op);
    world.close();
}

#[test]
fn words_that_cannot_be_mapped_are_refused_with_the_reason_and_nothing_is_written() {
    let d = Dirs::bare("lanes-words-refused");
    let world = open(&d);
    // the command word from a shell, quoted: a refusal is exit 1 with the reason
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let status = j4n::lines::drive_word(&world, &opts(), ":lanes orchestrate on claude sonnet; pi when simple", &mut out, &mut err);
    let err = String::from_utf8_lossy(&err);
    assert!(status == 1 && err.contains("`simple` is not a kind the read gives"), "{status} {err}");
    let mut op = Operator::sit(&world);
    op.type_line(":lanes orchestrate on claude sonnet; pi when simple");
    op.until("simple refused", |s| s.contains("simple is not a kind the read gives") && s.contains("answer, one, split"));
    op.type_line(":lanes orchestrate on claude sonnet; pi when answer");
    op.until("when refused", |s| s.contains("when is not built"));
    op.type_line(":lanes orchestrate on claude sonet");
    op.until("the model refused", |s| s.contains("sonet is not a model of claude") && s.contains("haiku, sonnet, opus"));
    op.type_line(":lanes orchestrate on test");
    op.until("not for work", |s| s.contains("test is a doer, but not for work"));
    op.type_line(":lanes orchestrate claude sonnet");
    op.until("the order refused", |s| s.contains("after orchestrate comes on <doer> [model]"));
    assert_eq!(world.front.lanes_now(), Switch::Single);
    assert_eq!((count(&world, "change.recorded"), count(&world, "edit.applied"), count(&world, "lanes.set")), (0, 0, 0), "nothing written");
    assert!(held(&d).is_empty() && lane_file(&d).is_empty(), "{} {}", held(&d), lane_file(&d));
    drop(op);
    world.close();
}

#[test]
fn a_doer_said_for_the_lane_while_main_is_bound_holds_for_the_next_binding_and_main_keeps_its_session() {
    let d = Dirs::bare("lanes-words-bound");
    let world = open(&d);
    let mut op = Operator::sit(&world);
    op.type_line("say hello");
    let end = std::time::Instant::now() + crate::support::PATIENCE;
    while world.front.binding("main").is_none() || !world.front.tasks().book().rows().iter().all(|r| r.state.is_terminal()) {
        assert!(std::time::Instant::now() < end, "the first turn did not end");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    let bound = world.front.binding("main").map(|b| b.doer);
    op.type_line(":lanes single on claude");
    op.until("said back", |s| s.contains("the main lane's doer is claude") && s.contains(":switch claude moves it"));
    assert_eq!(world.front.binding("main").map(|b| b.doer), bound, "Main stays where it is");
    assert_eq!((count(&world, "thread.fresh"), count(&world, "lanes.set")), (0, 0), "the word did not change");
    assert!(lane_file(&d).contains("value = \"claude\""), "{}", lane_file(&d));
    drop(op);
    world.close();
}
