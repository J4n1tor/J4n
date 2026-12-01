//! A setting is checked by its row as an edit is (its type, its range, its words), every
//! reader shares one live handle, `Cfg::apply` fills the front's fields from the settings as they are now, and a row says whether it waits
//! for the next start.

use crate::front_cases::{chatty, fx};
use j4n_core::branch::Switch;
use j4n_core::front::Cfg;
use j4n_core::front::screen::Screen;
use j4n_core::setting::{Live, SettingRow, Settings};
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use j4n_core::value::Value;
use serde_json::json;
use std::collections::BTreeMap;

const FILES: [(&str, &str); 8] = [
    ("settings/theme.toml", include_str!("../../../../packs/base/settings/theme.toml")),
    ("settings/lanes.toml", include_str!("../../../../packs/base/settings/lanes.toml")),
    ("settings/loop.toml", include_str!("../../../../packs/base/settings/loop.toml")),
    ("settings/route.toml", include_str!("../../../../packs/base/settings/route.toml")),
    ("settings/look.toml", include_str!("../../../../packs/base/settings/look.toml")),
    ("settings/cost.toml", include_str!("../../../../packs/base/settings/cost.toml")),
    ("settings/orchestrate.toml", include_str!("../../../../packs/base/settings/orchestrate.toml")),
    ("settings/crew.toml", include_str!("../../../../packs/crew/settings/crew.toml")),
];

fn tables(home: &str) -> Tables {
    let base = Layer::new(LayerKind::Pack, "base", FILES.iter().map(|(p, t)| SourceFile { path: (*p).into(), text: (*t).into() }).collect());
    let mine = Layer::new(LayerKind::User, "home", vec![SourceFile { path: "mine.toml".into(), text: format!("api = 1\n{home}") }]);
    let (t, found) = Tables::load(vec![base, mine]);
    assert!(found.is_empty(), "{found:?}");
    t
}

fn row(t: &Tables, id: &str) -> SettingRow {
    t.get::<SettingRow>(id).unwrap()
}

#[test]
fn an_edit_of_a_setting_is_checked_by_its_type_its_range_and_its_words() {
    let t = tables("");
    let lanes = row(&t, "lanes");
    assert_eq!(lanes.words.as_deref(), Some(&["single".to_string(), "auto".into(), "wide".into(), "orchestrate".into()][..]), "an enum row has its words (trap 6)");
    assert_eq!(lanes.value_of(&json!("auto")), Ok(toml::Value::String("auto".into())));
    assert!(lanes.value_of(&json!("wider")).unwrap_err().contains("single, auto, wide"), "a word that is none of them is refused and they are named");
    let at = row(&t, "compact.at");
    assert_eq!(at.value_of(&json!(0.5)), Ok(toml::Value::Float(0.5)));
    assert_eq!(at.value_of(&json!("0.5")), Ok(toml::Value::Float(0.5)), "a number typed as words is a number");
    assert!(at.value_of(&json!(3.0)).unwrap_err().contains("above"), "out of range");
    assert!(at.value_of(&json!(true)).is_err(), "not a number");
    let chats = row(&t, "chats.on");
    assert_eq!(chats.value_of(&json!("on")), Ok(toml::Value::Boolean(true)));
    assert!(!chats.is_live(), "chats.on is wired at the start: it waits for the next one");
    assert!(lanes.is_live(), "a row that does not say is live");
    assert_eq!(row(&t, "cool.max").value_of(&json!("45m")), Ok(toml::Value::String("45m".into())));
    assert!(row(&t, "cool.max").value_of(&json!("soon")).is_err(), "a duration is checked as one");
}

#[test]
fn the_theme_words_of_the_rows_are_the_words_the_protocol_names() {
    let t = tables("");
    for (part, words) in j4n_proto::Look::PARTS.iter().filter(|(p, _)| *p != "motion") {
        let w = row(&t, &format!("theme.{part}")).words.unwrap_or_default();
        // the marks take `auto` too, which the core makes a tier before the screen is sent the look
        let said = j4n_core::front::fonts::said_words(part, words);
        assert_eq!(w, said.iter().map(|s| s.to_string()).collect::<Vec<_>>(), "theme.{part}");
    }
}

#[test]
fn one_live_handle_is_shared_and_an_edit_swaps_what_every_holder_reads() {
    let live = Live::new(Settings::load(&tables("")).0);
    let held = live.clone();
    assert_eq!(held.word("lanes", "?"), "single");
    live.set(Settings::load(&tables("[[setting]]\nid = \"lanes\"\nvalue = \"auto\"\n")).0);
    assert_eq!(held.word("lanes", "?"), "auto", "the clone reads the new settings");
    assert_eq!(held.now().tree.pointer("/lanes"), Value::text("auto"), "and so does the tree a rule reads");
}

#[test]
fn cfg_apply_fills_the_fields_from_the_settings_as_they_are_now_and_leaves_what_is_wired_at_the_start() {
    let t = tables("[[setting]]\nid = \"lanes\"\nvalue = \"wide\"\n[[setting]]\nid = \"session.mode\"\nvalue = \"each\"\n[[setting]]\nid = \"plan.doer\"\nvalue = \"codex\"\n[[setting]]\nid = \"chats.on\"\nvalue = true\n");
    let mut cfg = Cfg::new("p");
    cfg.chats.on = false;
    let notices = cfg.apply(&Settings::load(&t).0, &t);
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!(cfg.lanes.word(), "wide");
    assert_eq!(cfg.session.word(), "each");
    assert_eq!(cfg.planner.doer.as_deref(), Some("codex"));
    assert!(!cfg.chats.on, "chats.on is wired at the start: apply does not turn it on");
    // a word the code does not know stands as the default, with a notice
    let bad = tables("[[setting]]\nid = \"session.mode\"\nvalue = \"sometimes\"\n");
    assert!(cfg.apply(&Settings::load(&bad).0, &bad).iter().any(|n| n.contains("auto stands")));
}

#[test]
fn a_setting_row_says_whether_it_waits_for_the_next_start() {
    let start = tables("");
    let (screen, _) = Screen::load(start.clone(), &Settings::load(&start).0, Vec::new(), &BTreeMap::new());
    let now = tables("[[setting]]\nid = \"chats.on\"\nvalue = true\n[[setting]]\nid = \"lanes\"\nvalue = \"auto\"\n");
    let edited = screen.with_settings(&Settings::load(&now).0, now);
    let of = |id: &str| {
        edited.setting_rows().into_iter().find(|r| r.pointer("/id") == Value::text(id)).unwrap()
    };
    assert_eq!((of("chats.on").pointer("/next_start"), of("chats.on").pointer("/waits")), (Value::Bool(true), Value::Bool(true)), "changed, and wired at the start");
    assert_eq!((of("lanes").pointer("/next_start"), of("lanes").pointer("/waits")), (Value::Bool(false), Value::Bool(false)), "live: it waits for nothing");
    assert_eq!(of("lanes").pointer("/now"), Value::text("auto"), "the screen's settings are the edited ones (trap 4)");
    assert_eq!(edited.waiting(), vec!["chats.on".to_string()], "what the restart card names");
    assert!(screen.waiting().is_empty());
}

/// The three sub-settings of the mode, as `Settings` read them, in a home that says `rows`.
fn mode(rows: &str) -> (bool, bool, bool) {
    let t = tables(rows);
    let (s, found) = Settings::load(&t);
    assert!(found.is_empty(), "{found:?}");
    (s.flag("orchestrate.look", false), s.flag("crew.on", false), s.flag("crew.envoys", false))
}

const WORD: &str = "[[setting]]\nid = \"lanes\"\nvalue = \"orchestrate\"\n";

fn set(id: &str, value: &str) -> String {
    format!("[[setting]]\nid = \"{id}\"\nvalue = {value}\n")
}

#[test]
fn s_os1_the_word_orchestrate_alone_turns_the_look_the_crew_and_the_envoys_on_and_single_leaves_them_off() {
    assert_eq!(mode(""), (false, false, false), "single, nothing said: off, as before");
    assert_eq!(mode(WORD), (true, true, true), "only the word: every one follows it");
    assert_eq!(mode("[[setting]]\nid = \"lanes\"\nvalue = \"wide\"\n"), (false, false, false), "another word of lanes is not the switch");
    // the three are `auto` and say so, in the row and the screen
    let t = tables(WORD);
    for id in ["orchestrate.look", "crew.on", "crew.envoys"] {
        assert_eq!(row(&t, id).follows(), Some(("lanes", "orchestrate")), "{id}");
    }
    let (screen, _) = Screen::load(t.clone(), &Settings::load(&t).0, Vec::new(), &BTreeMap::new());
    let of = |id: &str| screen.setting_rows().into_iter().find(|r| r.pointer("/id") == Value::text(id)).unwrap().pointer("/now");
    assert_eq!((of("crew.on"), of("orchestrate.look")), (Value::text("auto"), Value::text("auto")), "the page says the word, not what it comes to");
}

#[test]
fn s_os1_a_hand_set_value_wins_over_auto_both_ways_and_a_true_or_false_of_an_older_file_reads_as_before() {
    for id in ["orchestrate.look", "crew.on", "crew.envoys"] {
        let pick = |word: &str, value: &str| {
            let (a, b, c) = mode(&format!("{word}{}", set(id, value)));
            match id {
                "orchestrate.look" => a,
                "crew.on" => b,
                _ => c,
            }
        };
        let (single, orchestrate) = ("", WORD);
        assert!(!pick(orchestrate, "false") && !pick(orchestrate, "\"off\""), "{id}: off by hand under the word stays off");
        assert!(pick(single, "true") && pick(single, "\"on\""), "{id}: on by hand under single stays on");
        assert!(pick(orchestrate, "true") && pick(orchestrate, "\"auto\"") && !pick(single, "\"auto\"") && !pick(single, "false"), "{id}");
    }
    let t = tables(&format!("{WORD}{}", set("crew.envoys", "false")));
    let mut cfg = Cfg::new("p");
    cfg.apply(&Settings::load(&t).0, &t);
    assert_eq!((cfg.orchestrate.look, cfg.crew.on, cfg.crew.envoys), (true, true, false), "Cfg reads the same: the envoys stay off by hand");
}

#[test]
fn s_os1_an_edit_of_a_row_with_auto_takes_a_yes_a_no_or_auto_and_a_word_that_is_none_is_refused() {
    let t = tables("");
    let look = row(&t, "orchestrate.look");
    assert_eq!(look.value_of(&json!(true)), Ok(toml::Value::String("on".into())), "the key of the catalogue sends a bool");
    assert_eq!(look.value_of(&json!(false)), Ok(toml::Value::String("off".into())));
    assert_eq!(look.value_of(&json!("auto")), Ok(toml::Value::String("auto".into())));
    assert_eq!((look.value_of(&json!("true")), look.value_of(&json!("false"))), (Ok(toml::Value::String("on".into())), Ok(toml::Value::String("off".into()))), "the words a switch took before");
    assert!(look.value_of(&json!("maybe")).unwrap_err().contains("auto, on, off"));
    assert!(row(&t, "crew.goal").value_of(&json!(true)).is_err(), "a row without `auto` is still words only");
}

/// A front whose Cfg is filled from the settings of a home that says `rows`, as the start fills it, with a screen (chats shown) and the doer `claude`.
fn front_of(rows: &'static str) -> crate::front_cases::Fx {
    fx(vec![chatty("claude", &["a"])], move |c| {
        let t = tables(rows);
        c.apply(&Settings::load(&t).0, &t);
        c.doer = Some("claude".into());
        c.chats.screen = true;
    })
}

#[test]
fn s_os1_with_only_the_word_set_the_chats_main_the_look_the_crew_and_the_envoys_act() {
    let f = front_of(WORD);
    assert_eq!(f.front.cfg().lanes, Switch::Orchestrate);
    assert!(f.front.chats_on() && f.front.main_works(), "the chats and Main");
    let c = f.front.cfg();
    assert!(c.orchestrate.look && c.crew.on && c.crew.envoys, "the look, the crew and its envoys, with no other setting touched");
    assert!(f.front.envoys_on(), "an envoy may be opened (it still acts only under a charter that is signed)");
    // single: none of it, whatever the packs hold
    let f = front_of("");
    let c = f.front.cfg();
    assert!(!f.front.chats_on() && !f.front.main_works() && !c.orchestrate.look && !c.crew.on && !c.crew.envoys && !f.front.envoys_on());
    // the word with the look turned off by hand: Main works, the line is not looked at
    let f = front_of("[[setting]]\nid = \"lanes\"\nvalue = \"orchestrate\"\n[[setting]]\nid = \"orchestrate.look\"\nvalue = false\n");
    assert!(f.front.main_works() && !f.front.cfg().orchestrate.look && f.front.cfg().crew.on);
}

#[test]
fn s_os9_a_ready_row_is_checked_against_the_settings_there_are_and_the_values_they_take() {
    use j4n_core::pack::Manifest;
    let t = tables("");
    let manifest = |set: &str| Manifest::parse(&format!("api = 1\nid = \"p\"\nversion = \"0.0.0\"\nsummary = \"s\"\nstability = \"experimental\"\n[ready]\n[ready.set]\n{set}\n")).unwrap();
    let problems = |set: &str| manifest(set).ready.unwrap().problems("p", &t).into_iter().map(|p| p.msg).collect::<Vec<_>>();
    assert!(problems("lanes = \"orchestrate\"").is_empty());
    assert!(problems("nope = true")[0].contains("is not a setting"));
    assert!(problems("lanes = \"sideways\"")[0].contains("is not a word of lanes"));
    assert!(problems("lanes = 3")[0].contains("lanes"));
    let none = Manifest::parse("api = 1\nid = \"p\"\nversion = \"0.0.0\"\nsummary = \"s\"\nstability = \"experimental\"\n[ready]\n[ready.set]\n").unwrap();
    assert!(none.ready.unwrap().problems("p", &t)[0].msg.contains("names one to"), "a row that sets nothing is refused");
    assert!(manifest("lanes = \"orchestrate\"").ready.unwrap().default, "ready is on by default for a pack the operator enables");
}

/// The marks are `auto` until the operator says a word: the row says the tier it comes to and why (a test run says
/// `J4N_FONTS=icons`, so the icons), the editor holds the word, and a word that is set is the row's and the look's as it is.
#[test]
fn the_row_of_the_marks_says_what_auto_comes_to_and_a_word_that_is_set_stands() {
    let of = |home: &str| {
        let t = tables(home);
        let (screen, _) = Screen::load(t.clone(), &Settings::load(&t).0, Vec::new(), &BTreeMap::new());
        let row = screen.setting_rows().into_iter().find(|r| r.pointer("/id") == Value::text("theme.marks")).unwrap();
        (row.pointer("/now"), row.pointer("/edit/value"), screen.look().marks)
    };
    assert_eq!(of(""), (Value::text("auto · icons: J4N_FONTS"), Value::text("auto"), "auto".to_string()));
    assert_eq!(of(&set("theme.marks", "\"unicode\"")), (Value::text("unicode"), Value::text("unicode"), "unicode".to_string()), "the operator's word wins");
    assert_eq!(of(&set("theme.marks", "\"icons\"")).0, Value::text("icons"), "and so does the icons said as a word");
}

/// Why `id` has no say in a home that says `rows`, as the settings read it; none: it has its say.
fn no_say(rows: &str, id: &str) -> Option<String> {
    let t = tables(rows);
    let (s, found) = Settings::load(&t);
    assert!(found.is_empty(), "{found:?}");
    s.unmet(&row(&t, id)).map(|u| u.say())
}

#[test]
fn a_link_is_a_setting_a_setting_with_its_words_or_a_setting_without_them_and_nothing_else() {
    use j4n_core::setting::Clause;
    let c = |id: &str, words: &[&str], not| Some(Clause { id: id.into(), words: words.iter().map(|w| w.to_string()).collect(), not });
    assert_eq!(Clause::parse("crew.on"), c("crew.on", &[], false));
    assert_eq!(Clause::parse("lanes=orchestrate"), c("lanes", &["orchestrate"], false));
    assert_eq!(Clause::parse("lanes!=single|auto"), c("lanes", &["single", "auto"], true));
    for bad in ["", "lanes=", "lanes!=", "=on", "a..b", "!crew.on", "lanes = orchestrate", "lanes=a||b", "crew.on|lanes"] {
        assert_eq!(Clause::parse(bad), None, "{bad:?}");
    }
}

#[test]
fn a_setting_whose_links_do_not_hold_says_why_it_has_no_say_on_a_switch_a_word_an_auto_row_and_a_setting_not_loaded() {
    let on_here = "[[setting]]\nid = \"orchestrate.look\"\nvalue = \"on\"\n";
    assert_eq!(no_say(on_here, "orchestrate.look").as_deref(), Some("has no say now: lanes is single (it acts when it is orchestrate)"));
    assert_eq!(no_say(&format!("{WORD}{on_here}"), "orchestrate.look"), None, "under the word it acts");
    // a `requires` on an `auto` row reads what it comes to, and comes before `only_when`
    assert_eq!(no_say(&set("crew.envoys", "\"on\""), "crew.envoys").as_deref(), Some("has no say now: crew.on is off"));
    assert_eq!(no_say(&format!("{WORD}{}", set("crew.on", "\"off\"")), "crew.envoys").as_deref(), Some("has no say now: crew.on is off"));
    assert_eq!(no_say(&set("crew.on", "\"on\""), "crew.envoys").as_deref(), Some("has no say now: lanes is single (it acts when it is orchestrate)"));
    assert_eq!(no_say(&set("crew.on", "\"on\""), "crew.goal"), None);
    // words, and words it must not hold
    assert_eq!(no_say(&set("crew.on", "true"), "crew.checkers").as_deref(), Some("has no say now: crew.goal is cost (it acts when it is quality)"));
    assert_eq!(no_say(&format!("{}{}", set("crew.on", "true"), set("crew.goal", "\"quality\"")), "crew.checkers"), None);
    assert_eq!(no_say(&format!("{WORD}{}", set("chats.on", "false")), "chats.on").as_deref(), Some("has no say now: lanes is orchestrate (it acts when it is not orchestrate)"));
    assert_eq!(no_say(&set("chats.on", "true"), "chats.on"), None);
    // a switch, and words that are empty
    assert_eq!(no_say(&set("complete.on", "false"), "complete.decider").as_deref(), Some("has no say now: complete.on is off"));
    assert_eq!(no_say("", "complete.decider"), None);
    assert_eq!(no_say(&set("lane.account", "\"me\""), "lane.account").as_deref(), Some("has no say now: lane.doer is empty"));
    assert_eq!(no_say(&format!("{}{}", set("lane.doer", "\"claude\""), set("lane.account", "\"me\"")), "lane.account"), None);
    // a setting of a pack that is off: these tables have no `watch` rows
    let t = tables("");
    let mut hot = row(&t, "session.big");
    hot.requires = Some(vec!["watch.upstream".into()]);
    assert_eq!(Settings::load(&t).0.unmet(&hot).map(|u| u.why).as_deref(), Some("watch.upstream is not loaded: its pack is off"));
}

#[test]
fn a_link_that_cannot_be_read_is_refused_at_load_and_the_row_loads_without_it_and_the_pack_says_the_links_not_a_folder() {
    let pack = "api = 1\n[[setting]]\nid = \"x.on\"\nty = \"bool\"\ndefault = true\n[[setting]]\nid = \"x.n\"\nty = \"int\"\ndefault = 2\nrequires = [\"x.on\", \"x on\"]\n";
    let base = Layer::new(LayerKind::Pack, "x", vec![SourceFile { path: "settings/x.toml".into(), text: pack.into() }, SourceFile { path: "kinds/setting.toml".into(), text: include_str!("../../../../packs/base/kinds/setting.toml").into() }]);
    let mine = Layer::new(LayerKind::User, "home", vec![SourceFile { path: "mine.toml".into(), text: "api = 1\n[[setting]]\nid = \"x.n\"\nvalue = 5\nrequires = []\n[[setting]]\nid = \"x.on\"\nvalue = false\n".into() }]);
    let (t, found) = Tables::load(vec![base, mine]);
    let said: Vec<String> = found.iter().map(|p| p.to_string()).collect();
    assert!(said.iter().any(|p| p.contains("x.n") && p.contains("`requires`") && p.contains("ignored")), "a folder cannot rewrite a pack's links: {said:?}");
    let (s, found) = Settings::load(&t);
    let said: Vec<String> = found.iter().map(|p| p.to_string()).collect();
    assert_eq!(said.len(), 1, "{said:?}");
    assert!(said[0].contains("setting x.n") && said[0].contains("`x on`") && said[0].contains("left out"), "{said:?}");
    assert_eq!(s.num("x.n", 0.0), 5.0, "the row loads, with the value the folder said");
    assert_eq!(s.unmet(&row(&t, "x.n")).map(|u| u.say()).as_deref(), Some("has no say now: x.on is off"), "the link that reads still counts");
}

#[test]
fn the_three_real_shapes_of_a_folder_load_as_before_and_say_what_has_no_say() {
    // written as the released version wrote them: switches of `auto` rows as `true` and `false`
    let orchestrate_no_chats = format!("{WORD}{}", set("chats.on", "false"));
    let with_crew = format!("{orchestrate_no_chats}{}", set("crew.on", "\"on\""));
    let single_on = format!("{}{}{}{}", set("orchestrate.look", "true"), set("crew.on", "true"), set("plan.cheap_doer", "\"claude\""), set("plan.cheap_model", "\"haiku\""));
    for rows in [&orchestrate_no_chats, &with_crew] {
        let t = tables(rows);
        let (s, _) = Settings::load(&t);
        assert_eq!((s.word("lanes", ""), s.flag("chats.on", true), s.flag("crew.on", false)), ("orchestrate", false, true));
        assert!(no_say(rows, "chats.on").is_some_and(|w| w.contains("lanes is orchestrate")));
    }
    let t = tables(&single_on);
    let (s, _) = Settings::load(&t);
    assert!(s.flag("orchestrate.look", false) && s.flag("crew.on", false) && s.word("plan.cheap_model", "") == "haiku", "the values stand");
    assert!(no_say(&single_on, "orchestrate.look").is_some_and(|w| w.contains("lanes is single")));
    assert_eq!((no_say(&single_on, "crew.on"), no_say(&single_on, "plan.cheap_doer")), (None, None), "the crew acts under single, and the cheap tier is weighed there");
    // a run of parts steps its plan under single, and a piece still out when the word turns to single is checked and reviewed there
    let plan = format!("{}{}{}", set("plan.sends", "1"), set("plan.review_doer", "\"claude\""), set("plan.review_model", "\"opus\""));
    for id in ["plan.sends", "plan.review_doer", "plan.review_model"] {
        assert_eq!(no_say(&plan, id), None, "{id} acts under single");
    }
}

#[test]
fn the_settings_row_says_why_it_has_no_say_in_its_detail_and_says_nothing_when_it_acts() {
    let says = |rows: &str, id: &str| {
        let t = tables(rows);
        let (screen, _) = Screen::load(t.clone(), &Settings::load(&t).0, Vec::new(), &BTreeMap::new());
        screen.setting_rows().into_iter().find(|r| r.pointer("/id") == Value::text(id)).unwrap().pointer("/says")
    };
    let look = set("orchestrate.look", "\"on\"");
    assert_eq!(says(&look, "orchestrate.look"), Value::text("has no say now: lanes is single (it acts when it is orchestrate)"));
    assert_eq!(says(&format!("{WORD}{look}"), "orchestrate.look"), Value::Missing, "under the word it acts: nothing is said");
    assert_eq!(says("", "lanes"), Value::Missing, "a row with no links says nothing");
}

#[test]
fn lane_words_written_by_hand_load_as_single_and_say_the_command_that_writes_them_and_an_older_folder_loads_as_it_did() {
    let t = tables(&set("lanes", "\"orchestrate on claude sonnet\""));
    let mut cfg = Cfg::new("p");
    let notices = cfg.apply(&Settings::load(&t).0, &t);
    assert_eq!(cfg.lanes, Switch::Single, "the words are not compiled at load");
    assert!(notices.iter().any(|n| n.contains("single stands") && n.contains("`:lanes orchestrate on claude sonnet` writes the words")), "{notices:?}");
    // a folder as the released version wrote it: one word and the doer and the model, each a row of its own
    let t = tables(&format!("{}{}{}", set("lanes", "\"auto\""), set("lane.doer", "\"claude\""), set("lane.model", "\"sonnet\"")));
    let mut cfg = Cfg::new("p");
    let notices = cfg.apply(&Settings::load(&t).0, &t);
    assert!(notices.is_empty(), "{notices:?}");
    assert_eq!((cfg.lanes, cfg.main.doer.as_deref(), cfg.main.model.as_deref()), (Switch::Auto, Some("claude"), Some("sonnet")));
    // one word that is not one says nothing of the words
    let t = tables(&set("lanes", "\"narrow\""));
    let notices = Cfg::new("p").apply(&Settings::load(&t).0, &t);
    assert!(notices.iter().any(|n| n.contains("single stands")) && !notices.iter().any(|n| n.contains(":lanes")), "{notices:?}");
}
