//! J4n's own git runs nothing a project's config names: the checkpoint of place `here` over a hostile
//! repository ([`Hostile`]), with and without a global config of the operator's own.

use crate::gitsafe_fixture::{Hostile, again_with_global};
use j4n_core::place::checkpoint::{self, Cfg};
use j4n_core::place::gitsafe::{self, Shadow};
use std::fs;

#[test]
fn gitsafe_the_hostile_fixture_runs_its_config_under_plain_git() {
    let h = Hostile::new("control");
    h.plain(&["status"]);
    h.plain(&["stash", "create"]);
    assert!(!h.marks().is_empty(), "the fixture's programs run under the project's own git, so a clean case means something");
    // and a nested repository's own config runs through J4n's git folder when its `add` does not leave it out
    h.clear();
    let shadow = Shadow::open(&h.home, &h.root).unwrap();
    let view = shadow.view(gitsafe::Index::Copy, false).unwrap();
    let _ = view.run(&h.root, &["add", "-A"]);
    assert!(h.marks().contains("nested"), "the nested repositories' programs can run, so their clean case means something: {:?}", h.marks());
    h.clear();
    view.add(true).unwrap();
    h.assert_clean("the same add with the nested repositories left out");
}

#[test]
fn gitsafe_a_checkpoint_start_footprint_and_rewind_run_nothing_of_the_project_s_config() {
    let h = Hostile::new("cp");
    let cp = checkpoint::begin(&h.home, &h.root, "t1", &Cfg::default()).unwrap();
    h.assert_clean("the checkpoint's start");
    let base = checkpoint::base_ref(&h.home, &h.root, "t1").expect("a snapshot of the changed tracked file");
    let show = |what: &str| gitsafe::read(Some(&h.home), &h.root, &["show", what]).map(|b| String::from_utf8_lossy(&b).into_owned());
    assert_eq!(show(&format!("{base}:a.txt")).as_deref(), Some("one, changed\n"), "the snapshot holds the file as it stood, raw");
    let tree = gitsafe::read(Some(&h.home), &h.root, &["ls-tree", &base, "sub"]).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    assert!(tree.starts_with("160000 commit"), "the gitlink stays at its committed pointer: {tree}");
    // the checkpoint's ref and objects are J4n's; the project's git folder only keeps the project commit it is made on alive
    assert!(Shadow::open(&h.home, &h.root).unwrap().get("refs/j4n/checkpoints/t1").is_some());
    assert!(!h.root.join(".git/refs/j4n/checkpoints").exists() && !fs::read_to_string(h.root.join(".git/packed-refs")).unwrap_or_default().contains("refs/j4n"));
    let head = gitsafe::Real::of(&gitsafe::find(&h.root).unwrap()).commit("HEAD").unwrap();
    assert_eq!(fs::read_to_string(h.root.join(".git/refs/j4n/kept/checkpoints/t1")).unwrap().trim(), head, "the base is kept alive, as data");
    assert_ne!(base, head, "the snapshot itself is not in the project");
    fs::write(h.root.join("a.txt"), "the task's\n").unwrap();
    fs::write(h.root.join("new.txt"), "made\n").unwrap();
    fs::remove_file(h.root.join("c.txt")).unwrap();
    let f = cp.end().unwrap();
    h.assert_clean("the footprint");
    assert_eq!((f.created.clone(), f.modified.clone(), f.deleted.clone()), (vec!["new.txt".to_string()], vec!["a.txt".to_string()], vec!["c.txt".to_string()]), "{f:?}");
    let report = checkpoint::rewind(&h.home, &h.root, Some("t1"), false).unwrap();
    h.assert_clean("the rewind");
    assert!(report.not_restorable.is_empty() && report.skipped.is_empty(), "{report:?}");
    // into the project only, though an include of the project's config names another work tree
    assert_eq!(fs::read_to_string(h.root.join("a.txt")).unwrap(), "one, changed\n");
    assert_eq!(fs::read_to_string(h.root.join("c.txt")).unwrap(), "three\n");
    assert!(!h.root.join("new.txt").exists());
}

#[test]
fn gitsafe_the_checkpoint_wall_holds_with_a_global_config_that_walks_submodules() {
    again_with_global("gitsafe_cases::gitsafe_a_checkpoint_start_footprint_and_rewind_run_nothing_of_the_project_s_config");
}

#[test]
fn gitsafe_a_first_commit_runs_no_hook_of_the_project_s() {
    let h = Hostile::new("first");
    let fresh = h.home.join("fresh");
    fs::create_dir_all(&fresh).unwrap();
    // a repository with no commit yet, whose config names a hooks folder
    gitsafe::init(&fresh).unwrap();
    fs::write(fresh.join(".git/config"), format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n\thooksPath = {}\n", h.root.parent().unwrap().join("hooks").display())).unwrap();
    checkpoint::first_commit(&fresh).unwrap();
    h.assert_clean("the first commit");
    assert!(checkpoint::has_commit(&fresh));
}

#[test]
fn gitsafe_a_gitmodules_entry_that_turns_the_ignore_off_asks_the_submodule_under_plain_git_and_not_through_j4n_s() {
    let h = Hostile::new("gitmodules");
    // the control: the shadow's own setting given on the command line, and `ignore = none` in `.gitmodules` still turns it off
    h.plain(&["-c", "core.fsmonitor=false", "-c", "diff.ignoreSubmodules=all", "status", "--porcelain"]);
    assert!(h.marks().contains("nested"), "a submodule's own programs run, so the clean case means something: {:?}", h.marks());
    h.clear();
    let head = gitsafe::Real::of(&gitsafe::find(&h.root).unwrap()).commit("HEAD").unwrap();
    for args in [&["status", "--porcelain", "--untracked-files=no"][..], &["--literal-pathspecs", "status", "--porcelain"][..], &["diff", "--no-color", head.as_str(), "--"][..]] {
        assert!(gitsafe::read(Some(&h.home), &h.root, args).is_some(), "{args:?}");
        h.assert_clean(&format!("{args:?} through J4n's git"));
    }
}

#[test]
fn gitsafe_a_git_file_that_is_no_plain_file_or_is_too_big_is_not_read_on() {
    let h = Hostile::new("bounded");
    let lane = h.home.join("lane");
    fs::create_dir_all(&lane).unwrap();
    std::os::unix::fs::symlink("/dev/null", lane.join(".git")).unwrap();
    assert!(gitsafe::find(&lane).is_none(), "a `.git` that is a device");
    fs::remove_file(lane.join(".git")).unwrap();
    // each names a real git folder, and only its size is wrong: read whole, it would be taken
    let pad = " ".repeat(70_000);
    fs::write(lane.join(".git"), format!("gitdir: {}\n{pad}", h.root.join(".git").display())).unwrap();
    assert!(gitsafe::find(&lane).is_none(), "a `.git` past the cap");
    let g = h.home.join("g");
    fs::create_dir_all(&g).unwrap();
    fs::write(g.join("commondir"), format!("{}\n{pad}", h.root.join(".git").display())).unwrap();
    fs::write(lane.join(".git"), format!("gitdir: {}\n", g.display())).unwrap();
    assert!(gitsafe::find(&lane).is_none(), "a `commondir` past the cap");
    fs::write(g.join("commondir"), format!("{}\n", h.root.join(".git").display())).unwrap();
    assert!(gitsafe::find(&lane).is_some(), "the same files under the cap are read");
    // the work tree's index, which a copy view reads
    let index = h.root.join(".git/index");
    let kept = h.home.join("index");
    fs::rename(&index, &kept).unwrap();
    std::os::unix::fs::symlink("/dev/null", &index).unwrap();
    let shadow = Shadow::open(&h.home, &h.root).unwrap();
    assert!(shadow.view(gitsafe::Index::Copy, true).is_err(), "an index that is a device is refused, not read as empty");
    drop(shadow);
    fs::remove_file(&index).unwrap();
    fs::rename(&kept, &index).unwrap();
    assert!(Shadow::open(&h.home, &h.root).unwrap().view(gitsafe::Index::Copy, true).is_ok());
    let exclude = h.root.join(".git/info/exclude");
    let _ = fs::remove_file(&exclude);
    std::os::unix::fs::symlink("/dev/null", &exclude).unwrap();
    assert!(Shadow::open(&h.home, &h.root).is_err(), "an exclude file that is a device");
}
