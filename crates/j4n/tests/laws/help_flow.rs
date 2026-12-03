//! What J4n says of itself, through the binary's own wiring: `:help` lists every command of the packs that are on, as the reference
//! lists them, and the help card (the words of those commands, with one sentence before them) holds no word law 14 keeps out of a
//! model's text, stays within its cap with every pack on, and goes with the first line of a session as the Brief section `j4n`.

use crate::run_cases::Dirs;
use j4n::cli::{Approval, Opts};
use j4n::wire::{self, Setup, World};
use j4n_core::front::Said;
use j4n_core::front::catalogue::{HELP_CAP, HELP_HEAD};
use j4n_core::task::Mode;
use serde_json::Value;
use std::fs;

fn open(d: &Dirs) -> World {
    let setup = Setup { root: d.project(), home: d.j4n_home(), claude: Some("claude".into()) };
    let opts = Opts { doer: Some("test".into()), model: None, approval: Some(Approval::Deny), wall: None, usd: None, mode: Mode::Write, place: None, shape: false, anywhere: false };
    crate::support::opened(|| wire::open(setup.clone(), &opts, false, "main"))
}

fn events(w: &World, kind: &str) -> Vec<Value> {
    w.front.log().sync();
    w.front.log().read(0).filter(|e| e.kind == kind).map(|e| e.data).collect()
}

/// The first word of each row in the sections of `packs` of docs/reference/commands.md.
fn reference_words(packs: &[&str]) -> Vec<String> {
    let text = fs::read_to_string(crate::support::root().join("docs/reference/commands.md")).unwrap();
    let mut pack = String::new();
    let mut out = Vec::new();
    for line in text.lines() {
        if let Some(p) = line.strip_prefix("## ") {
            pack = p.trim().to_string();
        } else if packs.contains(&pack.as_str()) && line.starts_with("| `") {
            out.push(line.trim_start_matches("| `").split('`').next().unwrap().to_string());
        }
    }
    out
}

#[test]
fn the_help_of_j4n_basic_lists_every_command_the_reference_lists_for_its_packs() {
    let d = Dirs::bare("help-basic");
    let w = open(&d);
    assert_eq!(w.front.say("main", ":help"), Said::Command("help".into()));
    let note = events(&w, "chat.note").last().and_then(|n| n["text"].as_str().map(String::from)).unwrap_or_default();
    let words = reference_words(&j4n::pack::ON);
    assert!(words.len() > 20, "{words:?}");
    let missing: Vec<&String> = words.iter().filter(|w| !note.lines().any(|l| l.starts_with(&format!("{w}  ")))).collect();
    assert!(missing.is_empty(), "the help leaves out {missing:?}:\n{note}");
    eprintln!("`:help` of J4n basic: {} rows", note.lines().count() - 1);
    w.close();
}

#[test]
fn the_card_is_clean_model_text_within_its_cap_with_j4n_basic_and_with_every_pack() {
    let basic = Dirs::bare("help-card-basic");
    let every = Dirs::new("help-card-every");
    let catalog = j4n::pack::catalog();
    let ids = catalog.ids();
    fs::write(every.j4n_home().join("legacy-packs.toml"), ids.iter().fold("api = 1\n".to_string(), |t, p| t + &format!("[[enable]]\nid = \"{p}\"\n"))).unwrap();
    for (what, d) in [("J4n basic", &basic), ("every pack", &every)] {
        let w = open(d);
        let card = w.front.help_card();
        let tokens = j4n_core::brief::tokens(&card);
        eprintln!("help card, {what}: {tokens} tokens, {} words", card.split_whitespace().filter(|x| x.starts_with([':', '/'])).count());
        assert!(tokens <= HELP_CAP, "{what}: {tokens}");
        let flagged = crate::clean_text::flagged(&card);
        assert!(flagged.is_empty(), "{what}: {flagged:?}\n{card}");
        assert!(card.contains(":clear") && card.contains(":usage"), "{what}: {card}");
        w.close();
    }
}

/// The first line of a session through the `test` doer: with its row's `brief = true` (as a model takes a Brief) it is given the card,
/// last, by default and not with the switch off; the plain `test` doer, which plays what follows its goal as steps, is given no text
/// after its goal and so no card, and still answers what its goal says.
#[test]
fn the_first_line_of_a_session_carries_the_card_by_default_and_not_with_the_switch_off() {
    for (tag, brief, on) in [("help-brief-on", true, true), ("help-brief-off", true, false), ("help-plain", false, true)] {
        let d = Dirs::new(tag);
        if !on {
            fs::write(d.j4n_home().join("settings/help-off.toml"), "api = 1\n[[setting]]\nid = \"brief.help\"\nvalue = false\n").unwrap();
        }
        if brief {
            fs::create_dir_all(d.j4n_home().join("connectors")).unwrap();
            fs::write(d.j4n_home().join("connectors/test.toml"), "api = 1\n[[connector]]\nid = \"test\"\nis = \"agent\"\ndialect = \"test\"\nroles = [\"scripted\"]\nbrief = true\n").unwrap();
        }
        let w = open(&d);
        let Said::Started { task } = w.front.say("main", "how do I clear the chat") else { panic!("not started") };
        let row = w.front.tasks().book().wait(&task, |r| r.state.is_terminal(), crate::support::PATIENCE).unwrap();
        let input = events(&w, "task.queued").into_iter().find(|e| e["spec"]["doer"] == "test").map(|e| e["spec"]["input"].clone()).unwrap();
        if brief {
            let sections = events(&w, "brief.rendered")[0]["sections"].as_array().unwrap().clone();
            assert_eq!(sections.last().and_then(Value::as_str) == Some("j4n"), on, "{tag}: {sections:?}");
            assert_eq!(input["brief"].as_str().unwrap_or_default().contains(&format!("## j4n\n{HELP_HEAD}")), on, "{tag}: {input}");
        } else {
            assert!(!input.to_string().contains(HELP_HEAD), "{tag}: {input}");
            let said = row.answer.clone().unwrap_or_default();
            assert!(said.contains("how do I clear the chat") && !said.contains(":clear"), "{tag}: {said}");
        }
        w.close();
    }
}
