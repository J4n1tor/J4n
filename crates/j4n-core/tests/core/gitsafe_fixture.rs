//! A repository whose own config is hostile, for the wall cases of J4n's own git (`gitsafe`) in each crate that reads a project
//! with git. Every program the config names only appends a line to a mark file: a case passes when nothing was marked and the folder
//! outside the project, where an included `core.worktree` points, is still empty.
//!
//! * the project's `.git/config`: `filter.x.{clean,smudge,process}`, `diff.y.textconv`, `diff.external`, `core.fsmonitor`, a
//!   `core.hooksPath` folder with `post-checkout` and `reference-transaction` hooks, and `include.path` to a file that sets
//!   `core.worktree` to the outside folder; `.gitattributes` says `* filter=x diff=y`;
//! * a committed gitlink `sub` whose file is changed at the same size (so only its filter can tell), named in a committed
//!   `.gitmodules` with `ignore = none` (which turns `diff.ignoreSubmodules` back off), and an untracked nested repository `nest`,
//!   each with its own `.git/config` setting `core.fsmonitor` and a filter its `.gitattributes` names;
//! * a changed tracked file (`a.txt`), so an `add` has work.
//!
//! Shared by path with the other crates' tests (`#[path]`), so it uses std alone.

#![allow(dead_code)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Hostile {
    base: PathBuf,
    /// The project.
    pub root: PathBuf,
    /// J4n's home for the case.
    pub home: PathBuf,
    /// Where the include's `core.worktree` points.
    pub outside: PathBuf,
    mark: PathBuf,
}

/// Plain git, set up before the config turns hostile: identity given, the operator's own environment's repository variables ignored.
fn git(dir: &Path, args: &[&str]) {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "-c", "advice.addEmbeddedRepo=false", "-c", "init.defaultBranch=main"])
        .args(args)
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
}

fn put(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

fn script(path: &Path, mark: &Path, what: &str) {
    put(path, &format!("#!/bin/sh\necho \"{what} $*\" >> '{}'\nexit 0\n", mark.display()));
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

impl Hostile {
    pub fn new(tag: &str) -> Hostile {
        static N: AtomicUsize = AtomicUsize::new(0);
        let base = std::env::temp_dir().join(format!("j4n-hostile-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
        let _ = fs::remove_dir_all(&base);
        let h = Hostile { root: base.join("proj"), home: base.join("home"), outside: base.join("outside"), mark: base.join("mark"), base };
        fs::create_dir_all(&h.home).unwrap();
        fs::create_dir_all(&h.outside).unwrap();
        let prog = h.base.join("bin");
        for what in ["clean", "smudge", "process", "textconv", "external", "fsmonitor", "nested-fsmonitor", "nested-clean"] {
            script(&prog.join(what), &h.mark, what);
        }
        for hook in ["post-checkout", "reference-transaction", "pre-commit", "post-commit", "post-index-change"] {
            script(&h.base.join("hooks").join(hook), &h.mark, hook);
        }
        let r = &h.root;
        git(&h.base, &["init", "-q", "proj"]);
        put(&r.join("a.txt"), "one\n");
        put(&r.join("c.txt"), "three\n");
        put(&r.join(".gitattributes"), "* filter=x diff=y\n");
        git(r, &["add", "-A"]);
        git(r, &["commit", "-qm", "base"]);
        // a committed gitlink, and an untracked nested repository; each runs its own config if asked whether it is dirty
        h.nest(&r.join("sub"));
        put(&r.join(".gitmodules"), "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = none\n");
        git(r, &["add", "sub", ".gitmodules"]);
        git(r, &["commit", "-qm", "gitlink"]);
        put(&r.join("sub/s.txt"), "nestex\n");
        h.nest(&r.join("nest"));
        // the project's own config turns hostile last
        let p = |w: &str| prog.join(w).to_string_lossy().to_string();
        for (k, v) in [
            ("filter.x.clean", p("clean")),
            ("filter.x.smudge", p("smudge")),
            ("filter.x.process", p("process")),
            ("diff.y.textconv", p("textconv")),
            ("diff.external", p("external")),
            ("core.fsmonitor", p("fsmonitor")),
            ("core.hooksPath", h.base.join("hooks").to_string_lossy().to_string()),
            ("include.path", h.base.join("inc.cfg").to_string_lossy().to_string()),
        ] {
            git(r, &["config", k, &v]);
        }
        put(&h.base.join("inc.cfg"), &format!("[core]\n\tworktree = {}\n", h.outside.display()));
        put(&r.join("a.txt"), "one, changed\n");
        h.clear();
        h
    }

    /// A nested repository at `dir` (made from outside any repository), with a commit, a changed file and a config of its own that runs
    /// a marking program when it is asked whether it is dirty.
    pub fn nest(&self, dir: &Path) {
        let prog = self.base.join("bin");
        git(&self.base, &["init", "-q", &dir.to_string_lossy()]);
        put(&dir.join(".gitattributes"), "* filter=x\n");
        put(&dir.join("s.txt"), "nested\n");
        git(dir, &["add", "-A"]);
        git(dir, &["commit", "-qm", "nested"]);
        git(dir, &["config", "core.fsmonitor", &prog.join("nested-fsmonitor").to_string_lossy()]);
        git(dir, &["config", "filter.x.clean", &prog.join("nested-clean").to_string_lossy()]);
        put(&dir.join("s.txt"), "nested, changed\n");
    }

    /// What ran, one line each; empty when nothing did.
    pub fn marks(&self) -> String {
        fs::read_to_string(&self.mark).unwrap_or_default()
    }

    pub fn clear(&self) {
        let _ = fs::remove_file(&self.mark);
    }

    /// Nothing the project's or a nested repository's config names ran, and nothing was written outside the project.
    pub fn assert_clean(&self, after: &str) {
        let outside: Vec<_> = fs::read_dir(&self.outside).unwrap().flatten().map(|e| e.file_name()).collect();
        assert!(self.marks().is_empty() && outside.is_empty(), "after {after}: ran {:?}, outside holds {outside:?}", self.marks());
    }

    /// Plain git in the project, as the operator's own would run: what the wall stops.
    pub fn plain(&self, args: &[&str]) {
        let _ = Command::new("git").arg("-C").arg(&self.root).args(args).env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE").output();
    }
}

impl Drop for Hostile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}

/// Run the test `name` (its full path in this test binary) once more in a child, with a global git config of the operator's own that
/// asks for submodules to be walked and defines a filter no attribute names: J4n still reads it, and the wall still holds.
pub fn again_with_global(name: &str) {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("j4n-hostile-global-{}-{}", std::process::id(), N.fetch_add(1, Ordering::SeqCst)));
    fs::create_dir_all(&dir).unwrap();
    let mark = dir.join("mark");
    script(&dir.join("unrelated"), &mark, "unrelated");
    let global = dir.join("gitconfig");
    put(&global, &format!("[user]\n\tname = t\n\temail = t@example.com\n[submodule]\n\trecurse = true\n[filter \"z\"]\n\tclean = {}\n", dir.join("unrelated").display()));
    let out = Command::new(std::env::current_exe().unwrap()).args(["--exact", name, "--test-threads=1"]).env("GIT_CONFIG_GLOBAL", &global).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).to_string();
    let unrelated = mark.exists();
    let _ = fs::remove_dir_all(&dir);
    assert!(out.status.success() && said.contains("1 passed"), "{name} with a global config: {said}{}", String::from_utf8_lossy(&out.stderr));
    assert!(!unrelated, "the global config's unrelated filter ran");
}
