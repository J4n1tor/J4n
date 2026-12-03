//! qc reads a change through J4n's own git: over a hostile repository ([`Hostile`]) nothing its config names runs.

use crate::gitsafe_fixture::{Hostile, again_with_global};
use j4n_core::place::checkpoint::{self, Cfg};
use j4n_qc::change::Change;
use std::fs;

#[test]
fn gitsafe_qc_s_change_read_over_a_hostile_repository_runs_nothing_of_its_config() {
    let h = Hostile::new("qc");
    let c = Change::of_task(None, &h.root, None, &["a.txt".to_string(), "c.txt".to_string()]);
    assert_eq!(c.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"], "the changed file, against HEAD");
    assert_eq!(c.before("a.txt").as_deref(), Some("one\n"));
    h.assert_clean("a task's change");
    assert!(Change::of_path(&h.root, ".").unwrap().files.iter().any(|f| f.path == "c.txt"));
    assert!(Change::listing(&h.root).contains(&"c.txt".to_string()));
    assert_eq!(Change::of_range(&h.root, "HEAD").unwrap().files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["a.txt"]);
    assert!(Change::of_range(&h.root, "HEAD~1..HEAD").is_ok());
    assert!(j4n_qc::change::git(&h.root, &["grep", "-n", "-I", "-e", "three"]).is_some_and(|g| g.contains("c.txt")));
    h.assert_clean("a path, the listing, a range and a grep");
    // a checkpoint's commit is in J4n's git folder under its home, and the read finds it there
    let cp = checkpoint::begin(&h.home, &h.root, "t1", &Cfg::default()).unwrap();
    fs::write(h.root.join("a.txt"), "the task's\n").unwrap();
    cp.end().unwrap();
    let base = checkpoint::base_ref(&h.home, &h.root, "t1");
    let c = Change::of_task(Some(&h.home), &h.root, base, &["a.txt".to_string()]);
    assert_eq!(c.before("a.txt").as_deref(), Some("one, changed\n"));
    assert_eq!(c.files.len(), 1);
    h.assert_clean("a task's change against its checkpoint");
}

#[test]
fn gitsafe_qc_s_wall_holds_with_a_global_config_that_walks_submodules() {
    again_with_global("gitsafe_cases::gitsafe_qc_s_change_read_over_a_hostile_repository_runs_nothing_of_its_config");
}
