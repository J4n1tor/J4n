//! The links between settings (`requires`, `only_when`) are the packs' own and well formed: with every pack on, each link reads, names a setting
//! that is loaded and a word that setting may hold, never its own row, and no `requires` runs in a circle. A folder whose settings break a link
//! loads as it did and only says why the setting has no say now.

use j4n::pack;
use j4n_core::setting::{Clause, SettingRow, Settings};
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use std::collections::{BTreeMap, BTreeSet};

/// The Table of `packs`, with the operator's folder for a project saying `rows` over them.
fn tables(packs: &[&str], rows: &str) -> Tables {
    let harness = pack::catalog().harness(packs, &[]);
    let folder = Layer::new(LayerKind::User, "home:projects/example", vec![SourceFile { path: "settings/mine.toml".into(), text: format!("api = 1\n{rows}") }]);
    let (t, found) = Tables::load(harness.layers.into_iter().chain([folder]).collect());
    assert!(found.is_empty(), "{found:?}");
    t
}

#[test]
fn every_link_of_every_pack_reads_names_a_loaded_setting_and_one_of_its_words_and_no_requires_runs_in_a_circle() {
    let catalog = pack::catalog();
    let every: Vec<&str> = catalog.ids().into_iter().filter(|id| *id != "test").collect();
    let t = tables(&every, "");
    let (_, found) = Settings::load(&t);
    assert!(found.is_empty(), "{found:?}");
    let rows: BTreeMap<String, SettingRow> = t.ids("setting").into_iter().map(|id| (id.to_string(), t.get::<SettingRow>(id).unwrap())).collect();
    let mut needs: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    let mut linked = 0;
    for (id, r) in &rows {
        for (field, links) in [("requires", &r.requires), ("only_when", &r.only_when)] {
            for l in links.iter().flatten() {
                linked += 1;
                let c = Clause::parse(l).unwrap_or_else(|| panic!("{id} {field}: `{l}` does not read"));
                assert_ne!(&c.id, id, "{id} links to itself");
                let to = rows.get(&c.id).unwrap_or_else(|| panic!("{id} {field}: `{}` is no setting of any pack", c.id));
                for w in &c.words {
                    assert!(to.words.as_ref().is_some_and(|ws| ws.contains(w)), "{id} {field}: `{w}` is not a word of {}", c.id);
                }
                if field == "requires" {
                    needs.entry(id).or_default().push(c.id.clone());
                }
            }
        }
    }
    assert!(linked >= 20, "the packs declare their links: {linked}");
    // no circle: from each row, the settings it needs never lead back to it
    for start in needs.keys() {
        let (mut seen, mut next) = (BTreeSet::new(), needs[start].clone());
        while let Some(n) = next.pop() {
            assert_ne!(n, *start, "{start} needs itself through its requires");
            if seen.insert(n.clone()) {
                next.extend(needs.get(n.as_str()).cloned().unwrap_or_default());
            }
        }
    }
}

fn set(id: &str, value: &str) -> String {
    format!("[[setting]]\nid = \"{id}\"\nvalue = {value}\n")
}

#[test]
fn folders_whose_settings_break_a_link_load_as_before_with_their_values_and_only_say_why() {
    let word = set("lanes", "\"orchestrate\"");
    // written as the released version wrote them: the switches of `auto` rows as `true` and `false`
    let no_chats = format!("{word}{}", set("chats.on", "false"));
    let shapes = [
        (no_chats.clone(), vec![("chats.on", Some("has no say now: lanes is orchestrate (it acts when it is not orchestrate)"))]),
        (format!("{no_chats}{}", set("crew.on", "true")), vec![("chats.on", Some("has no say now: lanes is orchestrate (it acts when it is not orchestrate)")), ("crew.envoys", None)]),
        (
            format!("{}{}{}{}", set("orchestrate.look", "true"), set("crew.on", "true"), set("plan.cheap_doer", "\"claude\""), set("plan.cheap_model", "\"haiku\"")),
            vec![("orchestrate.look", Some("has no say now: lanes is single (it acts when it is orchestrate)")), ("crew.on", None), ("plan.cheap_model", None), ("crew.goal", None)],
        ),
    ];
    for (rows, want) in shapes {
        let t = tables(&pack::ON, &rows);
        let (s, found) = Settings::load(&t);
        assert!(found.is_empty(), "no folder is refused or warned: {found:?}");
        for line in rows.split("[[setting]]").filter(|r| !r.trim().is_empty()) {
            let (id, value) = (line.split('"').nth(1).unwrap(), line.split("value = ").nth(1).unwrap().trim());
            let held = match s.get(id).unwrap() {
                j4n_core::value::Value::Bool(b) => b.to_string(),
                j4n_core::value::Value::Str(w) => format!("\"{w}\""),
                other => format!("{other:?}"),
            };
            assert_eq!(held, value.replace("\"on\"", "true"), "{id} holds what the folder says");
        }
        for (id, says) in want {
            assert_eq!(s.unmet(&t.get::<SettingRow>(id).unwrap()).map(|u| u.say()).as_deref(), says, "{id} in {rows}");
        }
    }
}
