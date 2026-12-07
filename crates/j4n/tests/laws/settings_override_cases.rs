//! The operator's one-row override of a setting in `~/.j4n` takes effect in the binary's own wiring, and one that cannot is said
//! at start with its file and its id.

use crate::run_cases::Dirs;
use j4n::cli::{Approval, Opts};
use j4n::wire::{self, Setup, World};
use std::fs;

fn open(d: &Dirs, row: &str) -> World {
    open_with(d, row, &j4n_core::retired::RETIRED)
}

/// [`open`] with `retired` as what the version removed.
fn open_with(d: &Dirs, row: &str, retired: &'static [j4n_core::retired::Row]) -> World {
    fs::create_dir_all(d.j4n_home().join("settings")).unwrap();
    fs::write(d.j4n_home().join("settings/mine.toml"), format!("api = 1\n{row}")).unwrap();
    let setup = Setup { root: d.project(), home: d.j4n_home(), claude: Some("claude".into()) };
    let opts = Opts { doer: None, model: None, approval: Some(Approval::Deny), wall: None, usd: None, mode: j4n_core::task::Mode::Write, place: None, shape: false, anywhere: false };
    wire::open_with(setup, &opts, false, "main", retired).unwrap_or_else(|e| panic!("opens: {e}"))
}

#[test]
fn a_one_row_override_in_the_home_layer_is_the_value_the_loop_reads() {
    let d = Dirs::new("settings-override-fits");
    let w = open(&d, "[[setting]]\nid = \"compact.at\"\nvalue = 0.1\n");
    assert_eq!(w.front.cfg().compact_at, 0.1);
    assert!(w.notices.is_empty(), "{:?}", w.notices);
    w.close();
}

#[test]
fn a_one_row_override_that_does_not_fit_leaves_the_default_and_the_start_says_which_file_and_which_id() {
    let d = Dirs::new("settings-override-bad");
    let w = open(&d, "[[setting]]\nid = \"compact.at\"\nvalue = 0.01\n[[setting]]\nid = \"compact.nope\"\nvalue = 1\n");
    assert_eq!(w.front.cfg().compact_at, 0.7);
    let said = w.notices.join("\n");
    assert!(said.contains("home:settings/mine.toml [[setting]] compact.at") && said.contains("0.01 is below 0.1"), "{said}");
    assert!(said.contains("home:settings/mine.toml [[setting]] compact.nope") && said.contains("no layer defines it"), "{said}");
    w.close();
}

/// What a version removed, as the start is given it: a pack and a connector it shipped.
const GONE: [j4n_core::retired::Row; 2] = [("pack", "old", "the pack old was removed in this version"), ("connector", "old_tool", "went with the pack old, removed in this version")];

#[test]
fn a_home_that_still_names_a_removed_pack_and_its_entry_starts_and_says_each_once_and_an_id_never_known_is_refused_as_before() {
    let rows = "[[connector]]\nid = \"old_tool\"\nrisk = \"read\"\n[[setting]]\nid = \"compact.nope\"\nvalue = 1\n[[setting]]\nid = \"compact.at\"\nvalue = 0.1\n";
    let d = Dirs::new("settings-override-gone");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"old\"\n[[enable]]\nid = \"zebra-pack\"\n").unwrap();
    let w = open_with(&d, rows, &GONE);
    assert_eq!(w.front.cfg().compact_at, 0.1, "the rest of the folder stands");
    let said = w.notices.join("\n");
    let line = |what: &str| w.notices.iter().filter(|n| n.contains(what)).cloned().collect::<Vec<_>>();
    assert_eq!(line("[[enable]] old"), ["[[enable]] old: ignored: the pack old was removed in this version"], "{said}");
    assert_eq!(line("old_tool"), ["home:settings/mine.toml [[connector]] old_tool: ignored: went with the pack old, removed in this version"], "{said}");
    assert!(said.contains("home:settings/mine.toml [[setting]] compact.nope") && said.contains("no layer defines it"), "{said}");
    assert!(!said.contains("zebra-pack"), "a pack no version had is left out as before, unsaid: {said}");
    w.close();
    // the shipped table: the same folder names only ids no version had, so nothing is said removed and the connector row is refused
    let d = Dirs::new("settings-override-gone-shipped");
    fs::write(d.j4n_home().join("harness.toml"), "api = 1\n[[enable]]\nid = \"old\"\n").unwrap();
    let w = open(&d, rows);
    let said = w.notices.join("\n");
    assert!(!said.contains("ignored:") && said.contains("home:settings/mine.toml [[connector]] old_tool"), "{said}");
    w.close();
}

/// The settings of the reads a plain line went through before it was sent are gone: an old folder that sets them starts, the rest of it stands,
/// and each row is said once as ignored, with why.
#[test]
fn a_home_that_still_sets_the_old_reads_starts_and_says_each_row_ignored() {
    let d = Dirs::new("settings-override-old-reads");
    let w = open(&d, "[[setting]]\nid = \"intake.read\"\nvalue = false\n[[setting]]\nid = \"intake.strong_model\"\nvalue = \"opus\"\n[[setting]]\nid = \"weigh.on\"\nvalue = true\n[[setting]]\nid = \"compact.at\"\nvalue = 0.1\n");
    assert_eq!(w.front.cfg().compact_at, 0.1, "the rest of the folder stands");
    for id in ["intake.read", "intake.strong_model", "weigh.on"] {
        let said: Vec<&String> = w.notices.iter().filter(|n| n.contains(&format!("[[setting]] {id}:"))).collect();
        assert_eq!(said.len(), 1, "{id}: {:?}", w.notices);
        assert!(said[0].contains("ignored:") && said[0].contains("no line is read first"), "{id}: {said:?}");
    }
    assert!(!w.notices.iter().any(|n| n.contains("no layer defines it")), "{:?}", w.notices);
    w.close();
}

#[test]
fn the_price_words_are_read_from_tiers_prices_and_a_row_of_their_old_name_is_read_as_it_with_one_note() {
    let word = |w: &World, model: &str| w.front.cfg().prices.iter().find(|(m, _)| m == model).map(|(_, p)| *p);
    let d = Dirs::new("settings-override-prices");
    let w = open(&d, "[[setting]]\nid = \"tiers.prices\"\nvalue = \"haiku=1 sonnet=2\"\n");
    assert_eq!((word(&w, "sonnet"), word(&w, "opus")), (Some(2.0), None));
    assert!(w.notices.is_empty(), "{:?}", w.notices);
    w.close();
    let d = Dirs::new("settings-override-prices-old");
    let w = open(&d, "[[setting]]\nid = \"offload.prices\"\nvalue = \"haiku=1 sonnet=4\"\n");
    assert_eq!(word(&w, "sonnet"), Some(4.0), "the operator's prices stand under the new name");
    let said: Vec<&String> = w.notices.iter().filter(|n| n.contains("prices")).collect();
    assert_eq!(said, ["home:settings/mine.toml [[setting]] offload.prices: read as `tiers.prices`, its name since this version; rename the row and this note goes"], "{:?}", w.notices);
    w.close();
}
