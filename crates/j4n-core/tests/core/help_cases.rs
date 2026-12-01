//! What J4n says of itself. `:help` lists every command of the packs that are on (the core's phrases and the packs' commands), and
//! `:help <words>` the ones that hold the words; no model is asked. The help card, the words of those commands with one sentence before
//! them, goes with the first line the operator types in a session, as the Brief section `j4n`, behind `brief.help`: the doer decides
//! whether a line is about J4n, and no word of the line decides it.

use crate::front_cases::{Fx, fx, fx_placed_on};
use crate::scripted::{Beat, Scripted, end, say};
use j4n_core::doer::Caps;
use j4n_core::front::catalogue::{HELP_CAP, HELP_HEAD};
use j4n_core::front::screen::Screen;
use j4n_core::front::Said;
use j4n_core::setting::Settings;
use j4n_core::task::Row;
use j4n_core::value::Value as Set;
use serde_json::Value;
use std::sync::Arc;

fn talker(id: &str, brief: bool, skills: bool) -> Arc<Scripted> {
    let turns = (0..4).map(|i| vec![Beat::Session(format!("{id}-s")), say(&format!("answer {i}")), end(&format!("answer {i}"))]).collect();
    Scripted::with_caps(id, Caps { live: true, resume: true, brief, skills, ..Caps::default() }, turns)
}

fn screen(pairs: Vec<(&'static str, Set)>) -> Screen {
    let mut s = Screen::builtin();
    s.set = Settings::from_pairs(pairs).tree();
    s
}

fn help(on: bool) -> Vec<(&'static str, Set)> {
    vec![("brief.help", Set::Bool(on))]
}

/// What the doer of a task was given besides its goal: its Brief, its text after the goal, or its notes.
fn given(r: &Row) -> String {
    ["brief", "cli_text", "reports"].iter().filter_map(|k| r.spec.input.get(*k).and_then(Value::as_str)).collect::<Vec<_>>().join("\n")
}

fn sections(f: &Fx) -> Vec<Vec<String>> {
    f.rig.of_kind("brief.rendered").iter().map(|e| e.data["sections"].as_array().unwrap().iter().filter_map(|s| s.as_str().map(String::from)).collect()).collect()
}

fn on(doer: Arc<Scripted>, pairs: Vec<(&'static str, Set)>) -> Fx {
    let id = j4n_core::doer::Doer::id(&*doer).to_string();
    fx_placed_on(vec![doer], None, Vec::new(), screen(pairs), |c| c.doer = Some(id))
}

#[test]
fn the_help_lists_every_command_and_finds_one_by_its_words() {
    let f = fx(vec![talker("alpha", true, false)], |_| {});
    let rows = f.front.help_rows();
    let screen = f.front.screen();
    let commands: Vec<&str> = screen.commands.all().iter().filter(|c| !c.doc.trim().is_empty()).map(|c| c.words[0].as_str()).collect();
    let phrases = rows.iter().filter(|r| !commands.contains(&r.word.as_str())).count();
    eprintln!("help rows: {} (the phrases alone, as the help listed before: {phrases}), commands of the screen: {}", rows.len(), commands.len());
    assert_eq!(f.say(":help"), Said::Command("help".into()));
    let note = f.notes().last().unwrap().clone();
    for w in commands.iter().chain([":clear", ":fresh", ":stop"].iter()) {
        assert!(note.lines().any(|l| l.starts_with(&format!("{w}  "))), "`{w}` is listed: {note}");
    }
    assert!(note.ends_with("`:help <words>` finds one"), "{note}");
    assert_eq!(note.lines().count(), rows.len() + 1, "each command once");
    // with words: the rows that hold them, the command of that name first
    assert_eq!(f.say(":help clear"), Said::Command("help".into()));
    let found = f.notes().last().unwrap().clone();
    assert!(found.starts_with(":clear  "), "{found}");
    assert!(found.lines().count() < note.lines().count(), "{found}");
    f.say(":help zzz");
    assert_eq!(f.notes().last().unwrap(), "no command holds `zzz`; `:help` lists them all");
    assert!(f.tasks().is_empty() && f.asked.lock().unwrap().is_empty(), "nothing was started or asked");
}

#[test]
fn the_card_is_the_command_words_only_with_no_doc_and_no_setting_value_within_its_cap() {
    let f = on(talker("alpha", true, false), vec![("brief.help", Set::Bool(true)), ("brief.cli", Set::text("zz-own-value"))]);
    let card = f.front.help_card();
    eprintln!("help card: {} tokens", j4n_core::brief::tokens(&card));
    assert!(card.starts_with(HELP_HEAD), "{card}");
    for w in [":clear", ":usage", ":switch", ":stop", ":help"] {
        assert!(card.split_whitespace().any(|x| x == w), "`{w}` is on the card: {card}");
    }
    assert!(!card.contains("zz-own-value"), "no setting's value: {card}");
    assert!(!card.contains("Leave J4n"), "no doc: {card}");
    assert!(j4n_core::brief::tokens(&card) <= HELP_CAP);
}

#[test]
fn the_card_goes_with_the_first_line_the_operator_types_whatever_its_words_and_not_with_the_next() {
    let f = on(talker("alpha", true, false), help(true));
    let first = f.turn("how do I clear the chat");
    let b = given(&first);
    assert!(b.contains(&format!("## j4n\n{HELP_HEAD}")) && b.contains(":clear"), "{b}");
    assert_eq!(sections(&f)[0].last().map(String::as_str), Some("j4n"), "{:?}", sections(&f));
    let Said::Started { task } = f.say("and how do I clear it again") else { panic!("{}", f.rig.dump()) };
    let second = f.rig.finished(&task);
    assert!(!given(&second).contains(HELP_HEAD), "a line carried on in its session gets nothing: {}", given(&second));
    assert!(!sections(&f)[1].iter().any(|s| s == "j4n"));
    // no word decides: a line about the project gets it too
    let g = on(talker("alpha", true, false), help(true));
    assert!(given(&g.turn("fix the failing test in src/lib.rs")).contains(HELP_HEAD));
}

#[test]
fn off_the_brief_is_what_it_was_and_on_it_asks_nothing_more() {
    let run = |pairs: Vec<(&'static str, Set)>| {
        let f = on(talker("alpha", true, false), pairs);
        let rows = [f.turn("how do I clear the chat"), f.turn("and then?")];
        (rows.iter().map(given).collect::<Vec<_>>(), f.tasks().len(), f.asked.lock().unwrap().len(), f.rig.of_kind("ask.step").len())
    };
    let (none, off, yes) = (run(Vec::new()), run(help(false)), run(help(true)));
    assert_eq!(none, off, "off is as the switch never was");
    assert!(!off.0[0].contains("## j4n"));
    assert_eq!(yes.0[0], format!("{}\n\n## j4n\n{}", off.0[0], f_card()), "on: the same Brief with the card at its end");
    assert_eq!((yes.1, yes.2, yes.3), (off.1, off.2, off.3), "no task and no ask more");
}

fn f_card() -> String {
    on(talker("alpha", true, false), help(true)).front.help_card()
}

#[test]
fn a_doer_with_no_brief_is_given_the_card_as_text_as_it_is_given_the_contract_and_never_with_its_notes() {
    // claude (a folder of skills) under `brief.cli = claude`: after its goal, as text
    let f = on(talker("claude", false, true), vec![("brief.help", Set::Bool(true)), ("brief.cli", Set::text("claude"))]);
    let text = given(&f.turn("how do I clear the chat"));
    assert!(text.contains(&format!("## j4n\n{HELP_HEAD}")), "{text}");
    // a bare doer: as text under `all`, and not at all where it is given no text (its notes carry no contract either)
    for (set, carried) in [("all", true), ("claude", false), ("off", false)] {
        let g = on(talker("codex", false, false), vec![("brief.help", Set::Bool(true)), ("brief.cli", Set::text(set))]);
        let text = given(&g.turn("how do I clear the chat"));
        assert_eq!((text.contains(HELP_HEAD), text.contains("## contract")), (carried, carried), "{set}: {text}");
    }
}
