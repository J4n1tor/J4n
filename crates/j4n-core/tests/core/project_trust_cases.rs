//! Project trust (DEMO-GAME DG2b, `approval.project`): the mark is offered only on an empty folder, kept outside it, checked again at
//! each start, and is the only thing that says `trusted`: what it gives is a layer of settings over the operator's own.

use crate::world::Scratch;
use j4n_core::gate::project::{self, Mark};
use j4n_core::setting::Settings;
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use std::process::Command;

fn git(dir: &std::path::Path, args: &[&str]) {
    let ok = Command::new("git").args(["-c", "user.name=t", "-c", "user.email=t@example.com"]).args(args).current_dir(dir).output().unwrap().status.success();
    assert!(ok, "git {args:?}");
}

fn settings_with(mark: Option<&Mark>, home_says: &str) -> Settings {
    let base = Layer::new(LayerKind::Pack, "base", vec![SourceFile { path: "settings/s.toml".into(), text: include_str!("../../../../packs/base/settings/orchestrate.toml").into() }, SourceFile { path: "settings/w.toml".into(), text: include_str!("../../../../packs/base/settings/work.toml").into() }]);
    let home = Layer::new(LayerKind::User, "home", vec![SourceFile { path: "settings/h.toml".into(), text: format!("api = 1\n{home_says}") }]);
    let (tables, _) = Tables::load(vec![base, home, project::layer(mark)]);
    Settings::load(&tables).0
}

#[test]
fn trust_is_offered_on_an_empty_folder_only_and_kept_outside_it() {
    let (home, root) = (Scratch::new("trust-home"), Scratch::new("trust-root"));
    let root_path = root.path().canonicalize().unwrap();
    git(&root_path, &["init", "-q"]);
    assert!(project::offered(&root_path).is_ok(), "an empty folder with a .git and no commit");
    assert_eq!(project::check(home.path(), &root_path), Ok(None), "never given");
    let mark = project::trust(home.path(), &root_path, true, 7).unwrap();
    assert!(!root_path.join(project::FILE).exists() && !root_path.join(".j4n").exists(), "nothing is written in the folder");
    assert_eq!(project::check(home.path(), &root_path), Ok(Some(mark.clone())));
    assert_eq!(project::untrust(home.path(), &root_path), Ok(true));
    assert_eq!(project::check(home.path(), &root_path), Ok(None));
    // a folder with a file nobody here wrote is not offered
    let full = Scratch::new("trust-full");
    full.put("x.py", "print(1)\n");
    let err = project::trust(home.path(), &full.path().canonicalize().unwrap(), true, 7).unwrap_err();
    assert!(err.contains("empty folder") && err.contains("x.py"), "{err}");
}

#[test]
fn a_commit_a_remote_or_another_folder_at_the_path_ends_trust() {
    let home = Scratch::new("trust-home2");
    let root = Scratch::new("trust-root2");
    let r = root.path().canonicalize().unwrap();
    git(&r, &["init", "-q"]);
    project::trust(home.path(), &r, false, 1).unwrap();
    git(&r, &["remote", "add", "origin", "https://example.com/x.git"]);
    assert!(project::check(home.path(), &r).unwrap_err().contains("remote"));
    git(&r, &["remote", "remove", "origin"]);
    assert!(project::check(home.path(), &r).unwrap().is_some());
    git(&r, &["commit", "-q", "--allow-empty", "-m", "x"]);
    assert!(project::check(home.path(), &r).unwrap_err().contains("commit"));
    // the folder replaced at the same path
    std::fs::remove_dir_all(&r).unwrap();
    std::fs::create_dir_all(&r).unwrap();
    project::trust(home.path(), &r, false, 1).unwrap();
    let kept = project::check(home.path(), &r).unwrap().unwrap();
    std::fs::remove_dir_all(&r).unwrap();
    std::fs::create_dir_all(&r).unwrap();
    let again = project::check(home.path(), &r);
    assert!(again.is_err() || again.as_ref().unwrap().as_ref() != Some(&kept), "{again:?}");
}

#[test]
fn the_mark_alone_says_trusted_and_gives_the_sealed_box_and_the_inside_yes() {
    let mark = Mark { path: "/home/user/p".into(), dev: 1, ino: 2, root: None, jev: true, at_ms: 0 };
    let s = settings_with(Some(&mark), "");
    assert_eq!((s.word("approval.project", "?"), s.flag("approval.inside", false), s.word("box.all", "?")), ("trusted", true, "sealed"));
    // a home file that says trusted, with no mark, is overridden
    let s = settings_with(None, "[[setting]]\nid = \"approval.project\"\nvalue = \"trusted\"\n");
    assert_eq!(s.word("approval.project", "?"), "ask");
    assert!(s.flag("approval.inside", false), "inside is on by default, trusted or not");
    assert_ne!(s.word("box.all", "off"), "sealed");
    // trust's box wins over a home that turned box.all off
    let s = settings_with(Some(&mark), "[[setting]]\nid = \"box.all\"\nvalue = \"off\"\n");
    assert_eq!(s.word("box.all", "?"), "sealed");
}
