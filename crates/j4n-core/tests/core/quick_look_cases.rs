//! What a plan answer is read as (`look::parse`, which the planning turn's answer goes through) and the catalogue of what J4n offers, which the
//! planning turn and its page are given. No model is asked.

use j4n_core::front::catalogue::{Roster, build};
use j4n_core::front::look::{Decision, parse};
use j4n_core::pack::{Info, Origin};
use serde_json::json;

#[test]
fn the_answer_is_read_from_the_first_json_object_and_what_is_badly_formed_is_left_out() {
    let l = parse("```json\n{\"decision\":\"split\",\"chats\":[{\"goal\":\"a\",\"writes\":false,\"doer\":\"claude\",\"model\":\"haiku\"},\"x\",{\"goal\":\"b\"}],\"features\":[\"skills\",3],\"why\":\"two parts\"}\n```").unwrap();
    assert_eq!((l.decision, l.chats.len(), l.features.clone()), (Decision::Split, 2, vec!["skills".to_string()]));
    assert!(!l.chats[0].writes && l.chats[1].writes, "a chat that does not say it reads is taken as writing");
    let five = format!("{{\"decision\":\"split\",\"chats\":[{}]}}", [r#"{"goal":"g"}"#; 6].join(","));
    assert_eq!(parse(&five).unwrap().chats.len(), 4, "at most four");
    assert!(parse("no").is_err() && parse("{").is_err());
}

fn info(id: &str, on: bool, summary: &str, use_when: &str, words: &[&str]) -> Info {
    Info { id: id.into(), version: "0.0.0".into(), summary: summary.into(), use_when: use_when.into(), tag: "", origin: Origin::Builtin, on, note: String::new(), adds: String::new(), widens: false, pin: String::new(), words: words.iter().map(|w| w.to_string()).collect(), ready: None, keyed: Vec::new() }
}

#[test]
fn the_catalogue_leads_with_when_to_use_a_pack_marks_the_off_ones_and_is_shortened_to_its_cap() {
    let long = "a summary written for a developer that goes on and on about the kernel and the switch and the way it was built and measured";
    let packs: Vec<Info> = (0..12).map(|n| info(&format!("pack{n}"), n % 2 == 0, long, "a line asks for something this pack does", &[":go", ":stop"])).chain([info("base", true, "core", "", &[]), info("test", true, "offline", "", &[])]).collect();
    let roster = [Roster { doer: "claude".into(), models: vec!["haiku".into(), "opus".into()] }, Roster { doer: "pi".into(), models: vec![] }];
    let whole = build(&packs, &roster, &["debug-cause".into()], 100_000);
    assert!(whole.text.contains("- pack1 [off]: a summary") && whole.text.contains("use when a line asks for something this pack does (:go :stop)"), "{}", whole.text);
    assert!(!whole.text.contains("- base") && !whole.text.contains("- test"), "the core words and the offline tool are no feature a line asks for");
    assert!(whole.text.contains("claude [haiku (cheap), opus (strong, dear)]; pi;") && whole.text.contains("Skills that fit this project: debug-cause."));
    assert_eq!(whole.packs.len(), 12);
    // a cap takes the commands first, then the summaries, then the skills, and never the roster or a pack that is on
    let skills = ["debug-cause".to_string()];
    let at = |cap: usize| build(&packs, &roster, &skills, cap);
    let mut seen = Vec::new();
    for cap in (1..=whole.tokens).rev() {
        let c = at(cap);
        let level = (c.text.contains(":go"), c.text.contains("a summary"), c.text.contains("Skills"));
        if seen.last() != Some(&level) {
            seen.push(level);
        }
        assert!(c.text.contains("use when") && c.text.contains("claude ["), "{}", c.text);
    }
    assert_eq!(seen, [(true, true, true), (false, true, true), (false, false, true), (false, false, false)]);
    let least = build(&packs, &roster, &["debug-cause".into()], 1);
    assert!(least.text.contains("claude [") && !least.text.contains("Skills") && !least.packs.iter().any(|p| packs.iter().any(|i| i.id == *p && !i.on)), "{}", least.text);
}

#[test]
fn the_catalogue_page_is_made_of_the_data_of_the_text_and_says_what_a_cap_left_out_and_how_to_turn_the_look_on() {
    let long = "a summary written for a developer that goes on and on";
    let packs: Vec<Info> = (0..6).map(|n| info(&format!("pack{n}"), n % 2 == 0, long, "a line asks for something this pack does", &[":go"])).chain([info("base", true, "core", "", &[])]).collect();
    let roster = [Roster { doer: "claude".into(), models: vec!["haiku".into(), "opus".into()] }];
    let whole = build(&packs, &roster, &[], 100_000);
    let rows = j4n_core::front::catalogue::rows(&packs, &roster, &whole, false);
    let ids: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
    assert_eq!(ids, ["look", "pack:pack0", "pack:pack1", "pack:pack2", "pack:pack3", "pack:pack4", "pack:pack5", "doer:claude"], "the core words are no row, and the doers are");
    // the packs the text names are the rows that are not marked, whatever the cap
    for cap in [100_000, 120, 1] {
        let told = build(&packs, &roster, &[], cap);
        let rows = j4n_core::front::catalogue::rows(&packs, &roster, &told, false);
        let named: Vec<&str> = rows.iter().filter(|r| r.key.starts_with("pack:") && !r.cells[2].text.starts_with("not told")).map(|r| &r.key["pack:".len()..]).collect();
        assert_eq!(named, told.packs.iter().map(String::as_str).collect::<Vec<_>>(), "cap {cap}");
    }
    // off, the first row says how to turn it on and the key does; on, the key turns it off, and `u` takes it back either way
    let off = &rows[0];
    assert!(off.cells[1].text == "off" && off.cells[2].text.contains("⏎ turns it on"), "{off:?}");
    let on = &j4n_core::front::catalogue::rows(&packs, &roster, &whole, true)[0];
    let value = |r: &j4n_proto::Row| match &r.actions[0].intent { j4n_proto::Intent::Set { id, value, .. } => (id.clone(), value.clone()), other => panic!("{other:?}") };
    assert_eq!((value(off), value(on)), ((String::from("orchestrate.look"), json!(true)), (String::from("orchestrate.look"), json!(false))));
    assert!(off.actions[1].key == "u" && on.cells[1].text == "on");
}
