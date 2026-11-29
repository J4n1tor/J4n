//! Settings (the kind `setting`): defaults, a layer's value, what does not fit, and the tree a rule reads.

use crate::scripted::base_tables;
use crate::world::*;
use j4n_core::setting::Settings;
use j4n_core::table::Level;
use j4n_core::value::{Key, Value};

fn load_one(body: &str) -> (Settings, String) {
    let (t, problems) = load(vec![pack("p", &format!("api = 1\n{body}"))]);
    let (s, more) = Settings::load(&t);
    (s, problems.iter().chain(&more).map(ToString::to_string).collect::<Vec<_>>().join(" | "))
}

fn at(tree: &Value, path: &[&str]) -> Value {
    tree.at(&path.iter().map(|p| Key::Name((*p).into())).collect::<Vec<_>>())
}

#[test]
fn the_base_packs_settings_have_their_defaults_and_a_layer_changes_one_value() {
    let (s, problems) = Settings::load(&base_tables(""));
    assert!(problems.is_empty(), "{problems:?}");
    let tree = s.tree();
    assert_eq!(at(&tree, &["loop", "followups"]), Value::num(3.0));
    assert_eq!(at(&tree, &["compact", "at"]), Value::num(0.7));
    assert_eq!(at(&tree, &["cool", "max"]), Value::Dur(6 * 3_600_000));
    let (s, problems) = Settings::load(&base_tables("[[setting]]\nid = \"loop.followups\"\nvalue = 7\n"));
    assert!(problems.is_empty(), "{problems:?}");
    assert_eq!(s.get("loop.followups"), Some(&Value::num(7.0)));
    assert_eq!(s.get("compact.max"), Some(&Value::num(3.0)), "the others stand");
}

#[test]
fn each_type_reads_its_own_kind_of_value_and_the_rest_are_refused() {
    let (s, said) = load_one(
        r#"
[[setting]]
id = "a.count"
ty = "int"
default = 2
[[setting]]
id = "a.ratio"
ty = "num"
default = 1
[[setting]]
id = "a.on"
ty = "bool"
default = true
[[setting]]
id = "a.wait"
ty = "dur"
default = "90s"
[[setting]]
id = "a.name"
ty = "str"
default = "x"
"#,
    );
    assert_eq!(said, "");
    assert_eq!(s.num("a.count", 0.0), 2.0);
    assert_eq!(s.num("a.ratio", 0.0), 1.0, "a whole number is a number");
    assert_eq!(s.get("a.on"), Some(&Value::Bool(true)));
    assert_eq!(s.dur_ms("a.wait", 0), 90_000);
    assert_eq!(s.get("a.name"), Some(&Value::text("x")));
    assert_eq!((s.word("a.name", "or"), s.word("a.count", "or"), s.word("nothing", "or")), ("x", "or", "or"), "words are for a setting that holds words");
    assert_eq!((s.num("a.wait", -1.0), s.dur_ms("a.count", 7), s.num("nothing", 4.0)), (-1.0, 7, 4.0), "a setting of another type, or none, is the fallback");
}

#[test]
fn a_default_that_does_not_fit_leaves_the_setting_out_and_a_value_that_does_not_leaves_the_default() {
    for (ty, default) in [("int", "\"two\""), ("int", "2.5"), ("bool", "1"), ("dur", "\"soon\""), ("dur", "5"), ("str", "3"), ("num", "\"x\"")] {
        let (s, said) = load_one(&format!("[[setting]]\nid = \"a.b\"\nty = \"{ty}\"\ndefault = {default}\n"));
        assert!(s.get("a.b").is_none() && said.contains("its default does not fit"), "{ty} {default}: {said}");
    }
    let (s, said) = load_one("[[setting]]\nid = \"a.b\"\nty = \"int\"\ndefault = 2\nmin = 1\nmax = 5\nvalue = 9\n");
    assert!(said.contains("is above 5") && said.contains("the default stands"), "{said}");
    assert_eq!(s.num("a.b", 0.0), 2.0);
    let (s, said) = load_one("[[setting]]\nid = \"a.b\"\nty = \"int\"\ndefault = 0\nmin = 1\n");
    assert!(s.get("a.b").is_none() && said.contains("is below 1"), "a default outside the bounds: {said}");
    let (s, said) = load_one("[[setting]]\nid = \"a.b\"\nty = \"int\"\ndefault = 2\nvalue = \"many\"\n");
    assert!(said.contains("is not Int") && s.num("a.b", 0.0) == 2.0, "{said}");
}

#[test]
fn ids_are_paths_and_one_cannot_sit_inside_another() {
    let (s, said) = load_one(
        r#"
[[setting]]
id = "a"
ty = "int"
default = 1
[[setting]]
id = "a.b"
ty = "int"
default = 2
[[setting]]
id = "c..d"
ty = "int"
default = 3
[[setting]]
id = "e.f"
ty = "int"
default = 4
[[setting]]
id = "e.g.h"
ty = "int"
default = 5
"#,
    );
    assert!(said.contains("part of this one") && said.contains("single dots"), "{said}");
    assert_eq!((s.get("a").is_some(), s.get("a.b").is_some(), s.get("c..d").is_some()), (true, false, false));
    let tree = s.tree();
    assert_eq!(at(&tree, &["e", "f"]), Value::num(4.0));
    assert_eq!(at(&tree, &["e", "g", "h"]), Value::num(5.0));
    assert_eq!(at(&tree, &["e", "nothing"]), Value::Missing);
}

const PACK: &str = r#"api = 1
[[setting]]
id = "compact.at"
ty = "num"
default = 0.7
min = 0.1
max = 1.0
[[setting]]
id = "compact.max"
ty = "int"
default = 3
"#;

/// A pack that defines two settings, and the operator's own file in the home layer.
fn with_home(text: &str) -> (Settings, String) {
    let (t, problems) = load(vec![pack("p", PACK), home(&[("settings.toml", &format!("api = 1\n{text}"))])]);
    let (s, more) = Settings::load(&t);
    (s, problems.iter().chain(&more).map(ToString::to_string).collect::<Vec<_>>().join(" | "))
}

#[test]
fn a_home_row_with_only_a_value_overrides_a_setting_a_pack_defines() {
    let (s, said) = with_home("[[setting]]\nid = \"compact.at\"\nvalue = 0.1\n");
    assert_eq!(said, "");
    assert_eq!(s.num("compact.at", 0.7), 0.1);
    assert_eq!(s.num("compact.max", 0.0), 3.0, "the others stand");
}

#[test]
fn a_home_row_with_a_value_that_does_not_fit_leaves_the_default_and_a_notice_names_the_file_and_the_id() {
    for (value, why) in [("\"x\"", "string is not Num"), ("0.05", "0.05 is below 0.1"), ("true", "boolean is not Num")] {
        let (s, said) = with_home(&format!("[[setting]]\nid = \"compact.at\"\nvalue = {value}\n"));
        assert_eq!(s.num("compact.at", -1.0), 0.7, "the default stands: {said}");
        assert!(said.contains("home:settings.toml") && said.contains("compact.at") && said.contains(why), "{value}: {said}");
    }
}

#[test]
fn a_home_row_with_only_a_value_for_an_id_no_layer_defines_is_refused_with_a_notice() {
    let (s, said) = with_home("[[setting]]\nid = \"compact.nope\"\nvalue = 1\n");
    assert!(s.get("compact.nope").is_none());
    assert!(said.contains("home:settings.toml") && said.contains("compact.nope") && said.contains("no layer defines it"), "{said}");
    assert_eq!(s.num("compact.at", 0.0), 0.7, "the others stand");
}

/// What a version removed, as the loader is given it: a setting and a kind that a pack took with it.
const GONE: [j4n_core::retired::Row; 2] = [("setting", "old.mode", "went with the pack old, removed in this version"), ("kind", "old_rule", "went with the pack old, removed in this version")];

#[test]
fn a_home_row_of_a_removed_setting_or_kind_is_ignored_with_its_note_and_an_id_never_known_is_refused_as_before() {
    let text = "api = 1\n[[setting]]\nid = \"old.mode\"\nvalue = \"on\"\n[[old_rule]]\nid = \"a\"\n[[old_rule]]\nid = \"b\"\n[[setting]]\nid = \"compact.nope\"\nvalue = 1\n[[setting]]\nid = \"compact.at\"\nvalue = 0.1\n";
    let (t, problems) = j4n_core::table::Tables::load_with(vec![pack("p", PACK), home(&[("settings.toml", text)])], &GONE, &[]);
    let (s, more) = Settings::load(&t);
    assert!(more.is_empty(), "{more:?}");
    let said = |id: &str| problems.iter().filter(|p| p.at.ends_with(id)).collect::<Vec<_>>();
    let old = said("[[setting]] old.mode");
    assert!(old.len() == 1 && old[0].level == Level::Warn && old[0].at == "home:settings.toml [[setting]] old.mode", "{problems:?}");
    assert_eq!(old[0].msg, "ignored: went with the pack old, removed in this version");
    assert!(said("[[old_rule]] a").iter().chain(&said("[[old_rule]] b")).all(|p| p.level == Level::Warn && p.msg.starts_with("ignored: went with the pack old")), "{problems:?}");
    // the doctor's list says each removed thing once, however many rows name it
    let gone: Vec<&str> = t.gone().iter().map(|g| g.what.as_str()).collect();
    assert_eq!(gone, ["kind old_rule", "setting old.mode"], "{:?}", t.gone());
    // an id no version had is refused as before, and the rest stands
    let nope = said("[[setting]] compact.nope");
    assert!(nope.len() == 1 && nope[0].level == Level::Refused && nope[0].msg.ends_with("no layer defines it"), "{problems:?}");
    assert_eq!(s.num("compact.at", 0.7), 0.1);
    assert!(s.get("old.mode").is_none());
    // the same rows without the list: as before, refused
    let (_, before) = j4n_core::table::Tables::load_with(vec![pack("p", PACK), home(&[("settings.toml", text)])], &[], &[]);
    assert!(before.iter().filter(|p| p.at.contains("old")).all(|p| p.level == Level::Refused), "{before:?}");
}

/// What a version renamed, as the loader is given it: a setting that took the name of one the pack declares.
const MOVED: [j4n_core::retired::Rename; 1] = [("setting", "compact.old", "compact.at")];

#[test]
fn a_row_of_a_renamed_setting_is_read_under_its_new_name_and_the_new_name_wins_in_the_same_folder_in_either_order() {
    let row = |id: &str, v: &str| format!("[[setting]]\nid = \"{id}\"\nvalue = {v}\n");
    let load = |layers: Vec<j4n_core::table::Layer>, moved: &[j4n_core::retired::Rename]| {
        let (t, problems) = j4n_core::table::Tables::load_with(layers, &[], moved);
        let (s, more) = Settings::load(&t);
        (t, s, problems.into_iter().chain(more).collect::<Vec<_>>())
    };
    let mine = |rows: &str| home(&[("settings.toml", &format!("api = 1\n{rows}"))]);
    // the old name alone: its value is read, and the start says so once
    let (_, s, said) = load(vec![pack("p", PACK), mine(&row("compact.old", "0.2"))], &MOVED);
    assert_eq!(s.num("compact.at", 0.7), 0.2);
    assert!(s.get("compact.old").is_none());
    assert!(said.len() == 1 && said[0].level == Level::Warn && said[0].at == "home:settings.toml [[setting]] compact.old", "{said:?}");
    assert!(said[0].msg.starts_with("read as `compact.at`"), "{said:?}");
    // both names in one folder, in either order: the new name's row is read, the old one is ignored with a note, nothing is refused
    for rows in [row("compact.old", "0.2") + &row("compact.at", "0.3"), row("compact.at", "0.3") + &row("compact.old", "0.2")] {
        let (_, s, said) = load(vec![pack("p", PACK), mine(&rows)], &MOVED);
        assert_eq!(s.num("compact.at", 0.7), 0.3, "{rows}");
        assert!(said.len() == 1 && said[0].level == Level::Warn && said[0].msg.starts_with("ignored: the name is `compact.at`"), "{said:?}");
    }
    // the layers keep their order: an old name in a higher folder is over a new name in a lower one
    let lower = layer(j4n_core::table::LayerKind::User, "lower", &[("settings.toml", &format!("api = 1\n{}", row("compact.at", "0.3")))]);
    let (_, s, _) = load(vec![pack("p", PACK), lower, mine(&row("compact.old", "0.4"))], &MOVED);
    assert_eq!(s.num("compact.at", 0.7), 0.4);
    // a value that does not fit is said where the old row is
    let (_, s, said) = load(vec![pack("p", PACK), mine(&row("compact.old", "5.0"))], &MOVED);
    assert_eq!(s.num("compact.at", 0.0), 0.7);
    assert!(said.iter().any(|p| p.at == "home:settings.toml [[setting]] compact.at" && p.msg.contains("does not fit")), "{said:?}");
    // an edit of the new name in a folder that holds only the old row adds a row of the new name, which the file does not hold yet
    let (t, _, _) = load(vec![pack("p", PACK), mine(&row("compact.old", "0.2"))], &MOVED);
    let op = j4n_core::table::Op::Set("value = 0.5".parse().unwrap());
    let w = j4n_core::table::Write { to: j4n_core::change::Where::Home, file: None, kind: "setting".into(), id: "compact.at".into(), op, by: j4n_core::change::Actor::Operator, cause: None, at_ms: 1 };
    let planned = t.plan(&w).expect("planned");
    assert_eq!(planned.change.before, None);
    // without the rename, the old name is refused as before
    let (_, s, said) = load(vec![pack("p", PACK), mine(&row("compact.old", "0.2"))], &[]);
    assert_eq!(s.num("compact.at", 0.0), 0.7);
    assert!(said.iter().any(|p| p.level == Level::Refused && p.msg.ends_with("no layer defines it")), "{said:?}");
}
