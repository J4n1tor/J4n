//! J4n's own git runs nothing a project's config names: place `worktree` over a hostile repository
//! ([`Hostile`]): the cut, the settle, the look and the apply, the rewind of the apply, the revive, and a lane dropped with nothing in it.

use crate::gitsafe_fixture::{Hostile, again_with_global};
use j4n_connect::place::{Apply, Worktree};
use j4n_core::place::checkpoint::{self, Cfg};
use j4n_core::place::gitsafe::Shadow;
use j4n_core::place::{Place, Prepare, Take, Taken};
use j4n_core::task::TaskSpec;
use std::fs;

fn names(v: &[String]) -> Vec<&str> {
    v.iter().map(String::as_str).collect()
}

#[test]
fn gitsafe_a_lane_is_cut_settled_applied_revived_and_dropped_running_nothing_of_the_project_s_config() {
    let h = Hostile::new("lane");
    let place = Worktree::new(&h.home, &h.root, Apply::Off, Cfg::default());
    let spec = TaskSpec::new("go", "d");
    let site = place.prepare(&Prepare { task: "t1", spec: &spec, root: &h.root }).unwrap();
    h.assert_clean("the cut");
    assert_eq!(fs::read_to_string(site.dir.join("c.txt")).unwrap(), "three\n", "the lane holds the commit, raw");
    fs::write(site.dir.join("c.txt"), "three, the task's\n").unwrap();
    fs::write(site.dir.join("new.txt"), "made\n").unwrap();
    // a nested repository the task makes in its lane is not its work: J4n's add leaves it out, and asks it nothing
    h.nest(&site.dir.join("made-repo"));
    h.clear();
    let settled = place.settle(&site);
    h.assert_clean("the settle");
    let kept = settled.kept.clone().unwrap_or_else(|| panic!("{settled:?}"));
    assert_eq!(names(&kept.work.files), ["c.txt", "new.txt"], "no gitlink is added for the new repository");
    assert!(matches!(place.take("t1", Take::Look).unwrap(), Taken::Clean(..)));
    h.assert_clean("the look");
    match place.take("t1", Take::Apply).unwrap() {
        Taken::Clean(work, _) => assert_eq!(names(&work.files), ["c.txt", "new.txt"]),
        other => panic!("{other:?}"),
    }
    h.assert_clean("the apply");
    assert_eq!(fs::read_to_string(h.root.join("c.txt")).unwrap(), "three, the task's\n");
    assert_eq!(fs::read_to_string(h.root.join("a.txt")).unwrap(), "one, changed\n", "the operator's own change is untouched");
    // the lane's backup is J4n's, not a ref of the project's; the project only keeps the lane's last commit alive
    assert!(Shadow::open(&h.home, &h.root).unwrap().get("refs/j4n/backups/t1").is_some());
    assert!(!h.root.join(".git/refs/j4n/backups").exists() && h.root.join(".git/refs/j4n/kept/backups/t1").is_file());
    checkpoint::rewind(&h.home, &h.root, Some("t1"), false).unwrap();
    h.assert_clean("the rewind of the apply");
    assert_eq!(fs::read_to_string(h.root.join("c.txt")).unwrap(), "three\n");
    match place.take("t1", Take::Apply).unwrap() {
        Taken::Clean(work, _) => assert_eq!(names(&work.files), ["c.txt", "new.txt"], "cut again from its backup"),
        other => panic!("{other:?}"),
    }
    h.assert_clean("the revive");
    assert_eq!(fs::read_to_string(h.root.join("new.txt")).unwrap(), "made\n");
    let empty = place.prepare(&Prepare { task: "t2", spec: &spec, root: &h.root }).unwrap();
    let settled = place.settle(&empty);
    h.assert_clean("a lane dropped with nothing in it");
    assert!(settled.kept.is_none() && !empty.dir.exists(), "{settled:?}");
}

#[test]
fn gitsafe_a_nested_repository_made_in_a_lane_runs_its_config_under_an_add_that_does_not_leave_it_out() {
    let h = Hostile::new("lane-control");
    let place = Worktree::new(&h.home, &h.root, Apply::Off, Cfg::default());
    let spec = TaskSpec::new("go", "d");
    let site = place.prepare(&Prepare { task: "t1", spec: &spec, root: &h.root }).unwrap();
    h.nest(&site.dir.join("made-repo"));
    h.clear();
    let shadow = Shadow::open(&h.home, &site.dir).unwrap();
    let view = shadow.view(j4n_core::place::gitsafe::Index::Lane("t1"), false).unwrap();
    // the first add makes it a gitlink of the lane's index; the next one (each settle, look and take adds) asks it whether it is dirty
    let _ = view.run(&site.dir, &["add", "-A"]);
    let _ = view.run(&site.dir, &["add", "-A"]);
    assert!(h.marks().contains("nested"), "the control of the lane case: {:?}", h.marks());
}

#[test]
fn gitsafe_the_lane_wall_holds_with_a_global_config_that_walks_submodules() {
    again_with_global("gitsafe_cases::gitsafe_a_lane_is_cut_settled_applied_revived_and_dropped_running_nothing_of_the_project_s_config");
}
