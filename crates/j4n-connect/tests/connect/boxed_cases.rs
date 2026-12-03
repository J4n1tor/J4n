//! Place `box`: the command line of the shipped wall, exactly (goldens), the order that makes it hold, what a task may touch,
//! a wall that cannot run, and — where bubblewrap runs — the real wall.

use crate::world::Scratch;
use j4n_connect::manifest::Login;
use j4n_connect::place::boxed::{Seen, hidden_in_goal, self, BoxRow, Fs, Made, Session, Spec, argv};
use j4n_connect::place::Boxed;
use j4n_core::place::{Here, Launch, Place, Prepare, Site};
use j4n_core::place::checkpoint::Cfg;
use j4n_core::setting::Settings;
use j4n_core::table::{Layer, LayerKind, SourceFile, Tables};
use j4n_core::task::{Mode, TaskSpec};
use j4n_core::value::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SHIPPED: &str = include_str!("../../../../packs/base/boxes/bwrap.toml");

fn tables(text: &str) -> Tables {
    let layer = Layer::new(LayerKind::Pack, "boxes", vec![SourceFile { path: "boxes/b.toml".into(), text: text.into() }]);
    let (tables, problems) = Tables::load(vec![layer]);
    assert!(problems.is_empty(), "{problems:?}");
    tables
}

fn shipped() -> BoxRow {
    let (rows, problems) = boxed::rows(&tables(SHIPPED));
    assert!(problems.is_empty(), "{problems:?}");
    rows.into_iter().next().expect("the shipped row")
}

fn spec() -> Spec {
    Spec {
        dir: PathBuf::from("/home/me/.j4n/worktrees/k/t1"),
        also: vec![PathBuf::from("/work/proj/.git")],
        read_only: false,
        login: vec!["~/.claude".into()],
        home: PathBuf::from("/home/me"),
        j4n_home: PathBuf::from("/home/me/.j4n"),
        net: true,
        reads: Vec::new(),
        uid: 1000,
        session: Session::default(),
        ..Spec::default()
    }
}

fn launch() -> Launch {
    Launch::new(vec!["claude".into(), "--print".into()], PathBuf::from("/home/me/.j4n/worktrees/k/t1"), BTreeMap::new())
}

/// A filesystem in which exactly these paths exist (all of them folders, but the ones named).
fn run(row: &BoxRow, spec: &Spec, exist: &[&str], files: &[&str], launch: Launch) -> Result<Launch, String> {
    let exists = |p: &Path| exist.iter().any(|e| Path::new(e) == p);
    let is_dir = |p: &Path| !files.iter().any(|f| Path::new(f) == p);
    let list = |p: &Path| exist.iter().map(PathBuf::from).filter(|e| e.parent() == Some(p)).collect();
    argv(row, spec, &Fs { exists: &exists, is_dir: &is_dir, real: &|p| p.to_path_buf(), list: &list, link: &|_| false }, launch)
}

const EXIST: &[&str] = &["/", "/run/user/1000", "/home/me/.ssh", "/home/me/.aws", "/home/me/.netrc", "/home/me/.cache", "/home/me/.claude", "/home/me/.j4n", "/home/me/.j4n/worktrees/k/t1", "/work/proj/.git"];

fn strs(v: &[&str]) -> Vec<String> {
    v.iter().map(ToString::to_string).collect()
}

#[test]
fn the_shipped_wall_is_this_command_line_exactly() {
    let got = run(&shipped(), &spec(), EXIST, &["/home/me/.netrc"], launch()).unwrap();
    let want = strs(&[
        "bwrap", "--die-with-parent", "--new-session", "--unshare-pid", "--unshare-ipc", "--unshare-uts", "--setenv", "J4N_BOXED", "bwrap",
        "--ro-bind", "/", "/",
        "--dev", "/dev", "--proc", "/proc", "--tmpfs", "/tmp",
        "--tmpfs", "/home/me/.ssh", "--tmpfs", "/home/me/.aws", "--ro-bind", "/dev/null", "/home/me/.netrc", "--tmpfs", "/home/me/.j4n",
        "--tmpfs", "/run/user/1000", "--unsetenv", "WAYLAND_DISPLAY", "--unsetenv", "DISPLAY", "--unsetenv", "DBUS_SESSION_BUS_ADDRESS",
        "--unsetenv", "HYPRLAND_INSTANCE_SIGNATURE", "--unsetenv", "SSH_AUTH_SOCK", "--unsetenv", "XDG_RUNTIME_DIR",
        "--bind", "/home/me/.claude", "/home/me/.claude",
        "--bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1", "--bind", "/work/proj/.git", "/work/proj/.git",
        "--chdir", "/home/me/.j4n/worktrees/k/t1",
        "--",
        "claude", "--print",
    ]);
    assert_eq!(got.argv, want);
    assert_eq!(got.cwd, PathBuf::from("/home/me/.j4n/worktrees/k/t1"), "the program still starts where it did");
}

#[test]
fn the_order_is_the_order_that_makes_it_hold() {
    let a = run(&shipped(), &spec(), EXIST, &[], launch()).unwrap().argv;
    let at = |needle: &[&str]| a.windows(needle.len()).position(|w| w == needle).unwrap_or_else(|| panic!("{needle:?} in {a:?}"));
    assert!(at(&["--ro-bind", "/", "/"]) < at(&["--tmpfs", "/tmp"]), "the host first, then a private /tmp");
    assert!(at(&["--tmpfs", "/home/me/.j4n"]) < at(&["--bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1"]), "J4n's home is emptied, and the task's folder under it is bound back");
    assert!(at(&["--tmpfs", "/home/me/.ssh"]) < at(&["--bind", "/home/me/.claude", "/home/me/.claude"]), "what is hidden is hidden before anything is made writable");
    assert!(at(&["--tmpfs", "/run/user/1000"]) < at(&["--bind", "/home/me/.claude", "/home/me/.claude"]), "and so is the session's runtime folder");
    assert!(at(&["--bind", "/work/proj/.git", "/work/proj/.git"]) < at(&["--"]), "and everything is before the program");
    assert_eq!(a.iter().filter(|w| *w == "--").count(), 1);
}

#[test]
fn a_path_that_does_not_exist_is_left_out_and_so_is_one_listed_twice() {
    let a = run(&shipped(), &spec(), &["/", "/home/me/.j4n/worktrees/k/t1"], &[], Launch { login: strs(&["~/.claude", "~/.claude"]), ..launch() }).unwrap().argv;
    assert!(!a.iter().any(|w| w.contains(".ssh") || w.contains(".claude") || w.contains(".git")), "{a:?}");
    let mut row = shipped();
    row.read_only.push("/not/there".into());
    let a = run(&row, &spec(), EXIST, &[], launch()).unwrap().argv;
    assert!(!a.iter().any(|w| w == "/not/there"), "a read-only path that does not exist is left out: {a:?}");
    let a = run(&shipped(), &Spec { login: vec![], ..spec() }, EXIST, &[], Launch { login: strs(&["~/.claude", "~/.claude", "~/.cache"]), ..launch() }).unwrap().argv;
    assert_eq!(a.iter().filter(|w| *w == "/home/me/.claude").count(), 2, "one bind has the path twice: the source and the place");
    assert_eq!(a.iter().filter(|w| *w == "/home/me/.cache").count(), 2, "and a folder a connector names is bound, once");
}

#[test]
fn a_connector_names_what_its_program_needs_for_its_login_and_it_is_writable() {
    let a = run(&shipped(), &Spec { login: vec![], ..spec() }, EXIST, &[], Launch { login: strs(&["~/.claude"]), ..launch() }).unwrap().argv;
    assert!(a.windows(3).any(|w| w == ["--bind", "/home/me/.claude", "/home/me/.claude"]), "{a:?}");
    let none = run(&shipped(), &Spec { login: vec![], ..spec() }, EXIST, &[], launch()).unwrap().argv;
    assert!(!none.iter().any(|w| w == "/home/me/.claude"), "a program that names nothing gets nothing of the home");
}

#[test]
fn a_task_that_only_reads_sees_its_folder_and_cannot_write_it() {
    let a = run(&shipped(), &Spec { read_only: true, ..spec() }, EXIST, &[], launch()).unwrap().argv;
    assert!(a.windows(3).any(|w| w == ["--ro-bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1"]), "bound back read-only, under the emptied home: {a:?}");
    assert!(!a.windows(3).any(|w| w == ["--bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1"]));
    assert!(!a.windows(3).any(|w| w == ["--bind", "/work/proj/.git", "/work/proj/.git"]), "nor its git directory");
    assert!(a.windows(3).any(|w| w == ["--bind", "/home/me/.claude", "/home/me/.claude"]), "its login is still its own");
}

#[test]
fn the_network_is_cut_only_when_asked_and_only_by_a_wall_that_can() {
    let a = run(&shipped(), &Spec { net: false, ..spec() }, EXIST, &[], launch()).unwrap().argv;
    let (cut, end) = (a.iter().position(|w| w == "--unshare-net").unwrap(), a.iter().position(|w| w == "--").unwrap());
    assert!(cut < end);
    assert!(!run(&shipped(), &spec(), EXIST, &[], launch()).unwrap().argv.iter().any(|w| w == "--unshare-net"));
    let mut row = shipped();
    row.no_net.clear();
    let err = run(&row, &Spec { net: false, ..spec() }, EXIST, &[], launch()).unwrap_err();
    assert!(err.contains("cannot cut the network"), "{err}");
    assert!(run(&row, &spec(), EXIST, &[], launch()).is_ok(), "a wall that cannot cut it is fine for a task that may use it");
    let err = run(&shipped(), &spec(), EXIST, &[], Launch { argv: vec![], ..launch() }).unwrap_err();
    assert!(err.contains("no program"), "{err}");
}

#[test]
fn what_the_wall_shows_is_the_rows_own_data() {
    let row = shipped();
    assert_eq!((row.read_only.clone(), row.id.as_str()), (strs(&["/"]), "bwrap"));
    assert!(row.hide.iter().any(|h| h == "~/.ssh") && row.hide.iter().any(|h| h == "~/.aws"));
    assert!(row.write_home.is_empty(), "nothing of the home is writable by the row: a cache there is read by the user's programs later");
    assert!(!row.write_home.iter().any(|h| h.contains("claude")), "a login is the connector's business, not the wall's");
}

// ---- the place ----

fn here_over(w: &Scratch, h: &Scratch) -> Arc<dyn Place> {
    let _ = w;
    Arc::new(Here::new(h.path(), w.path(), Cfg::default()))
}

fn broken_and_fine(first: &str) -> Vec<BoxRow> {
    let text = format!(
        "api = 1\n[[box]]\nid = \"{first}\"\nprobe = [\"false\"]\npre = [\"false\"]\nro = []\nrw = []\nhide_dir = []\nhide_file = []\nend = [\"--\"]\n\n[[box]]\nid = \"fine\"\nprobe = [\"true\"]\npre = [\"env\", \"MARKER=boxed\"]\nro = []\nrw = []\nhide_dir = []\nhide_file = []\nend = []\n"
    );
    boxed::rows(&tables(&text)).0
}

fn settings(pairs: &[(&'static str, Value)]) -> Settings {
    Settings::from_pairs(pairs.iter().cloned())
}

fn prepare(place: &Boxed, w: &Scratch, task: &str) -> Result<Site, j4n_core::table::Problem> {
    let spec = TaskSpec::new("go", "d");
    place.prepare(&Prepare { task, spec: &spec, root: w.path() })
}

#[test]
fn the_first_wall_that_runs_is_used_and_a_wall_that_cannot_is_skipped() {
    let (w, h) = (Scratch::new("box-p"), Scratch::new("box-h"));
    let place = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[]), h.path(), h.path());
    let site = prepare(&place, &w, "t1").unwrap();
    assert!(site.notes.iter().any(|n| n.starts_with("behind fine: ")), "{:?}", site.notes);
    let wrapped = place.wrap(&site, Launch::new(vec!["prog".into()], w.path().to_path_buf(), BTreeMap::new()));
    assert_eq!(wrapped.argv[..2], strs(&["env", "MARKER=boxed"]), "{:?}", wrapped.argv);
    assert_eq!(wrapped.argv.last().map(String::as_str), Some("prog"));
}

#[test]
fn a_wall_that_cannot_run_refuses_the_task_with_the_way_out_and_here_runs_it_unboxed() {
    let (w, h) = (Scratch::new("box-p"), Scratch::new("box-h"));
    let only_broken: Vec<BoxRow> = broken_and_fine("a-broken").into_iter().filter(|r| r.id == "a-broken").collect();
    let place = Boxed::new("box", here_over(&w, &h), only_broken.clone(), &settings(&[]), h.path(), h.path());
    let err = prepare(&place, &w, "t1").unwrap_err();
    assert!(err.msg.contains("no box can run here") && err.msg.contains("a-broken: `false` exited 1") && err.msg.contains("`here`"), "{}", err.msg);
    let place = Boxed::new("box", here_over(&w, &h), only_broken, &settings(&[("box.unavailable", Value::text("here"))]), h.path(), h.path());
    let site = prepare(&place, &w, "t1").unwrap();
    assert!(site.notes.iter().any(|n| n.contains("runs unboxed")), "{:?}", site.notes);
    let program = Launch::new(vec!["prog".into()], w.path().to_path_buf(), BTreeMap::new());
    assert_eq!(place.wrap(&site, program.clone()).argv, program.argv, "and the program is not wrapped");
}

#[test]
fn box_use_names_the_wall_and_a_name_that_is_no_wall_is_said() {
    let (w, h) = (Scratch::new("box-p"), Scratch::new("box-h"));
    let named = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[("box.use", Value::text("a-broken"))]), h.path(), h.path());
    assert!(prepare(&named, &w, "t1").unwrap_err().msg.contains("a-broken: `false` exited 1"), "only the named one is tried");
    let missing = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[("box.use", Value::text("nope"))]), h.path(), h.path());
    assert!(prepare(&missing, &w, "t1").unwrap_err().msg.contains("`box.use` names `nope`, which is no box"));
    let none = Boxed::new("box", here_over(&w, &h), vec![], &settings(&[]), h.path(), h.path());
    assert!(prepare(&none, &w, "t1").unwrap_err().msg.contains("no box is described"));
}

#[test]
fn a_task_that_may_not_use_the_network_on_a_wall_that_cannot_cut_it_runs_nothing() {
    let (w, h) = (Scratch::new("box-p"), Scratch::new("box-h"));
    let place = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[("box.net", Value::Bool(false))]), h.path(), h.path());
    let site = prepare(&place, &w, "t1").unwrap();
    let wrapped = place.wrap(&site, Launch::new(vec!["prog".into()], w.path().to_path_buf(), BTreeMap::new()));
    assert_eq!(wrapped.argv[0], "/bin/false", "not run outside the wall: {:?}", wrapped.argv);
    assert!(wrapped.argv[1].contains("cannot cut the network"), "{:?}", wrapped.argv);
}

#[test]
fn a_read_task_is_marked_so_and_the_places_inside_answer_for_the_box() {
    let (w, h) = (Scratch::new("box-p"), Scratch::new("box-h"));
    let place = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[]), h.path(), h.path());
    let mut spec = TaskSpec::new("go", "d");
    spec.tune.mode = Mode::Read;
    let site = place.prepare(&Prepare { task: "t1", spec: &spec, root: w.path() }).unwrap();
    assert!(site.read_only);
    assert!(place.site_of("t1").is_some_and(|s| s.dir == w.path()), "the box over `here` is where `here` is");
    assert_eq!(place.id(), "box");
    assert!(place.settle(&site).is_empty());
    assert!(place.take("t1", j4n_core::place::Take::Look).is_err(), "`here` keeps no work to take");
}

// ---- the real wall, where there is one ----

fn bwrap_works() -> bool {
    std::process::Command::new("bwrap").args(["--ro-bind", "/", "/", "true"]).output().is_ok_and(|o| o.status.success())
}

#[test]
fn the_real_wall_hides_credentials_stops_writes_outside_and_lets_the_task_and_its_login_write() {
    if !bwrap_works() {
        return;
    }
    let (w, h, outside) = (Scratch::new("real-p"), Scratch::new("real-h"), Scratch::new("real-o"));
    h.put(".ssh/id_key", "SECRET\n");
    h.put(".claude/state", "login\n");
    outside.put("keep", "untouched\n");
    let place = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n"));
    let site = prepare(&place, &w, "t1").unwrap();
    let script = format!(
        "cat '{ssh}' 2>/dev/null && echo LEAKED; echo project > '{proj}/made' && echo project-ok; echo login > '{claude}/new' && echo login-ok; echo bad > '{out}/keep' 2>/dev/null && echo OUTSIDE-WRITTEN; true",
        ssh = h.join(".ssh/id_key").display(),
        proj = w.path().display(),
        claude = h.join(".claude").display(),
        out = outside.path().display(),
    );
    let mut launch = Launch::new(vec!["/bin/sh".into(), "-c".into(), script], w.path().to_path_buf(), BTreeMap::new());
    launch.login = vec![format!("{}/.claude", h.path().display())];
    let wrapped = place.wrap(&site, launch);
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    assert!(text.contains("project-ok") && text.contains("login-ok"), "{text}");
    assert!(!text.contains("LEAKED") && !text.contains("OUTSIDE-WRITTEN"), "{text}");
    assert_eq!(std::fs::read_to_string(w.join("made")).unwrap(), "project\n");
    assert_eq!(std::fs::read_to_string(h.join(".claude/new")).unwrap(), "login\n");
    assert_eq!(std::fs::read_to_string(outside.join("keep")).unwrap(), "untouched\n");
}

/// The take's hole: J4n given a throwaway `HOME`, a token file kept in the user's own config folder for it. Behind the real wall the
/// file is not there; with the user's own home as `HOME` the folder reads as before.
#[test]
fn the_real_wall_under_a_throwaway_home_hides_a_token_in_the_real_homes_config() {
    if !bwrap_works() {
        return;
    }
    let (w, h, real) = (Scratch::new("away-p"), Scratch::new("away-h"), Scratch::new("away-r"));
    real.put(".config/demo/token", "SECRET\n");
    real.put(".config/tool/settings", "kept\n");
    let probe = format!("cat '{t}' 2>/dev/null && echo LEAKED; cat '{s}' 2>/dev/null; true", t = real.join(".config/demo/token").display(), s = real.join(".config/tool/settings").display());
    let launch = || Launch::new(vec!["/bin/sh".into(), "-c".into(), probe.clone()], w.path().to_path_buf(), BTreeMap::new());
    let away = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n")).real_home(real.path());
    let site = prepare(&away, &w, "t1").unwrap();
    let (text, exit) = j4n_connect::proc::capture(&away.wrap(&site, launch()), std::time::Duration::from_secs(20)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    assert!(!text.contains("LEAKED") && !text.contains("kept"), "{text}");
    let one = Boxed::new("box", here_over(&w, &real), vec![shipped()], &settings(&[]), real.path(), &real.join(".j4n")).real_home(real.path());
    let site = prepare(&one, &w, "t2").unwrap();
    let (text, _) = j4n_connect::proc::capture(&one.wrap(&site, launch()), std::time::Duration::from_secs(20)).unwrap();
    assert!(text.contains("kept"), "one home: its config folder is read as before: {text}");
}

#[test]
fn the_real_wall_keeps_a_read_task_from_writing_its_folder() {
    if !bwrap_works() {
        return;
    }
    let (w, h) = (Scratch::new("real-rp"), Scratch::new("real-rh"));
    let place = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n"));
    let mut spec = TaskSpec::new("go", "d");
    spec.tune.mode = Mode::Read;
    let site = place.prepare(&Prepare { task: "t1", spec: &spec, root: w.path() }).unwrap();
    let script = format!("echo x > '{}/made' 2>/dev/null && echo WROTE; ls '{}' >/dev/null && echo SAW; true", w.path().display(), w.path().display());
    let wrapped = place.wrap(&site, Launch::new(vec!["/bin/sh".into(), "-c".into(), script], w.path().to_path_buf(), BTreeMap::new()));
    let (text, _) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(20)).unwrap();
    assert!(text.contains("SAW") && !text.contains("WROTE"), "{text}");
    assert!(!w.join("made").exists());
}

#[test]
fn walls_are_tried_in_the_order_of_their_ids_whatever_the_order_in_the_file() {
    let one = |id: &str| format!("[[box]]\nid = \"{id}\"\nprobe = [\"true\"]\npre = [\"env\", \"WALL={id}\"]\nro = []\nrw = []\nhide_dir = []\nhide_file = []\nend = []\n");
    let (rows, problems) = boxed::rows(&tables(&format!("api = 1\n{}{}", one("z-last"), one("a-first"))));
    assert!(problems.is_empty());
    assert_eq!(rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(), ["a-first", "z-last"]);
    let (w, h) = (Scratch::new("box-ord-p"), Scratch::new("box-ord-h"));
    let place = Boxed::new("box", here_over(&w, &h), rows, &settings(&[]), h.path(), h.path());
    let site = prepare(&place, &w, "t1").unwrap();
    let wrapped = place.wrap(&site, Launch::new(vec!["prog".into()], w.path().to_path_buf(), BTreeMap::new()));
    assert_eq!(wrapped.argv[..2], strs(&["env", "WALL=a-first"]));
}

// ---- a step's `reads` are bound into the wall, and a goal that names what the wall hides is told so ----

#[test]
fn a_path_a_step_reads_is_bound_read_only_over_the_private_tmp_and_before_the_hiding() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/tmp/src", "/home/me/.ssh/keys"]).collect();
    let with_reads = Spec { reads: vec![PathBuf::from("/tmp/src"), PathBuf::from("/home/me/.ssh/keys"), PathBuf::from("/tmp/not-there"), PathBuf::from("relative/path")], ..spec() };
    let a = run(&shipped(), &with_reads, &exist, &[], launch()).unwrap().argv;
    let at = |needle: &[&str]| a.windows(needle.len()).position(|w| w == needle).unwrap_or_else(|| panic!("{needle:?} in {a:?}"));
    assert!(at(&["--tmpfs", "/tmp"]) < at(&["--ro-bind", "/tmp/src", "/tmp/src"]), "over the private /tmp, which is made first");
    assert!(!a.iter().any(|w| w.contains("not-there") || w.contains("relative")), "a path that is not there, and one that is not absolute, are left out: {a:?}");
    // a credentials folder stays hidden whatever is listed: the hiding comes after the binding
    assert!(at(&["--ro-bind", "/home/me/.ssh/keys", "/home/me/.ssh/keys"]) < at(&["--tmpfs", "/home/me/.ssh"]), "{a:?}");
    // the same line is the shipped one when nothing is listed
    let plain = run(&shipped(), &spec(), EXIST, &["/home/me/.netrc"], launch()).unwrap().argv;
    assert!(!plain.iter().any(|w| w == "/tmp/src"));
}

fn seen<'a>(own: &[&str], reads: &'a [PathBuf]) -> Seen<'a> {
    Seen { own: own.iter().map(PathBuf::from).collect(), reads }
}

#[test]
fn a_goal_that_names_a_path_under_the_private_tmp_is_told_the_box_hides_it() {
    let row = shipped();
    let all = |_: &Path| true;
    let goal = "Fix the bug in /tmp/proj-src/lib/graph.py (the tests are in /tmp/proj-src/t). Do not touch /etc/hosts or /tmp/other.";
    let said = hidden_in_goal(&row, goal, &seen(&["/home/me/.j4n/worktrees/k/t1"], &[]), &all).expect("a notice");
    assert_eq!(said, "the box hides /tmp/proj-src/lib/graph.py, /tmp/proj-src/t, /tmp/other; list them in the step's `reads` to see them");
    // one path: it
    let one = hidden_in_goal(&row, "see /tmp/x.", &seen(&[], &[]), &all).unwrap();
    assert_eq!(one, "the box hides /tmp/x; list it in the step's `reads` to see it");
    // a path that is listed, or is under one that is, or is in the task's own folder, is shown; one that is not there hides nothing
    let reads = [PathBuf::from("/tmp/proj-src")];
    assert_eq!(hidden_in_goal(&row, "see /tmp/proj-src/lib and /tmp/proj-src", &seen(&[], &reads), &all), None);
    assert_eq!(hidden_in_goal(&row, "work in /tmp/work/a", &seen(&["/tmp/work"], &[]), &all), None);
    assert_eq!(hidden_in_goal(&row, "see /tmp/gone", &seen(&[], &[]), &|_| false), None);
    // credentials and J4n's own home are hidden whatever is listed, so they are not offered; a path with `..` and text that is no path are left alone
    assert_eq!(hidden_in_goal(&row, "read /home/me/.ssh/id_rsa and /tmp/../etc/passwd and a/tmp/x and http://x.test/tmp/y", &seen(&[], &[]), &all), None);
    // at most five
    let many = (0..9).map(|i| format!("/tmp/d{i}")).collect::<Vec<_>>().join(" ");
    let said = hidden_in_goal(&row, &many, &seen(&[], &[]), &all).unwrap();
    assert_eq!(said.matches("/tmp/d").count(), 5, "{said}");
}

// ---- the desktop session and the host's sockets ----

const UNIX_HEAD: &str = "Num       RefCount Protocol Flags    Type St Inode Path\n";

/// A line of `/proc/net/unix`: a listening stream socket (`00010000`, state `01`) unless said otherwise.
fn unix_line(flags: &str, st: &str, path: &str) -> String {
    format!("0000000000000000: 00000002 00000000 {flags} 0001 {st}  1751 {path}\n")
}

/// A bound datagram socket's line: type `0002`, never listening (no flag), in state `03` or `07`.
fn unix_dgram(st: &str, path: &str) -> String {
    format!("0000000000000000: 00000002 00000000 00000000 0002 {st}  1752 {path}\n")
}

fn unix_inode(inode: u64, path: &str) -> String {
    format!("0000000000000000: 00000002 00000000 00010000 0001 01 {inode:>6} {path}\n")
}

/// The real path of a socket in a made-up machine: `/var/run` is a link to `/run`, and `/gone.sock` was removed.
fn fake_real(p: &Path) -> Option<PathBuf> {
    let s = p.to_string_lossy();
    if s.ends_with("gone.sock") {
        return None;
    }
    Some(PathBuf::from(s.replacen("/var/run/", "/run/", 1)))
}

#[test]
fn sweep_reads_each_listening_path_socket_of_proc_net_unix_once_by_its_real_path() {
    let text = [
        UNIX_HEAD.to_string(),
        unix_line("00010000", "01", "/run/docker.sock"),
        unix_line("00010000", "01", "/var/run/docker.sock"),
        unix_line("00000000", "03", "/run/connected.sock"),
        unix_line("00000000", "01", "/run/not-listening.sock"),
        unix_line("00010000", "01", "@abstract-name"),
        unix_line("00010000", "01", "/proc/self/fd/7/p-0123.sock"),
        unix_line("00010000", "01", "relative.sock"),
        unix_line("00010000", "01", "/home/user/a folder/s.sock"),
        unix_line("00010000", "01", "/tmp/gone.sock"),
        unix_line("00010000", "01", ""),
        unix_dgram("03", "/run/systemd/journal/socket"),
        unix_dgram("07", "/run/systemd/notify"),
        unix_dgram("07", "@abstract-dgram"),
        unix_inode(424242, "/home/user/project/.j4n/run/t2.sock"),
    ]
    .concat();
    let got = boxed::listeners(&text, &[424242], &fake_real);
    // a bound datagram socket never listens and is reached by its path all the same (the journal's: a line written into the host's log)
    let want = ["/run/docker.sock", "/home/user/a folder/s.sock", "/run/systemd/journal/socket", "/run/systemd/notify"].map(PathBuf::from);
    assert_eq!(got, want, "J4n's own listener (its inode held) is left out");
    assert_eq!(boxed::listeners(&text, &[], &fake_real).last(), Some(&PathBuf::from("/home/user/project/.j4n/run/t2.sock")), "another process's is not");
    assert!(boxed::listeners("", &[], &fake_real).is_empty(), "no file, no socket");
}

/// The shipped row's command line for a task whose host has these listeners.
fn swept(session: Session) -> Vec<String> {
    let keys = ["/home/me/.cache/j4n-t.x/home/.j4n/run/p-1.key", "/home/me/.cache/j4n-t.x/home/.j4n/run/p-2.key", "/run/p-x.key"];
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/home/me/.cache/kache"]).chain(keys).collect();
    // a connector that names `~/.cache` (a user's row): the sweep comes after its bind
    run(&shipped(), &Spec { session, login: strs(&["~/.claude", "~/.cache"]), ..spec() }, &exist, &["/home/me/.netrc"], launch()).unwrap().argv
}

#[test]
fn sweep_hides_every_listener_but_the_tasks_and_the_kits_after_every_bind_and_another_cores_run_folder_whole() {
    let listening = [
        "/run/docker.sock",
        "/run/systemd/resolve/io.systemd.Resolve",
        "/home/me/.cache/kache/daemon.sock",
        "/home/me/.cache/j4n-t.x/home/.j4n/run/p-1.sock",
        "/home/me/.cache/j4n-t.x/home/.j4n/run/p-2.sock",
        "/home/me/.j4n/worktrees/k/t1/.j4n/run/t1.sock",
        "/work/proj/.git/fsmonitor--daemon.ipc",
        "/run/user/1000/bus",
        "/tmp/x.sock",
        "/home/me/.ssh/agent.sock",
        "/home/me/.j4n/run/p-9.sock",
        "/run/p-x.sock",
        "/srv/data/run/p-nokey.sock",
    ];
    let a = swept(Session { listening: listening.iter().map(PathBuf::from).collect(), ..Session::default() });
    let at = |needle: &[&str]| a.windows(needle.len()).position(|w| w == needle);
    let hid = |p: &str| at(&["--ro-bind", "/dev/null", p]);
    assert!(hid("/run/docker.sock").is_some() && hid("/run/systemd/resolve/io.systemd.Resolve").is_some(), "{a:?}");
    // a folder tmpfs would hide the resolver's file beside its socket: only the socket is covered
    assert!(at(&["--tmpfs", "/run/systemd/resolve"]).is_none() && at(&["--tmpfs", "/run/systemd"]).is_none(), "{a:?}");
    // a writable ~/.cache would uncover what is hidden under it before: the sweep comes after it
    let cache = at(&["--bind", "/home/me/.cache", "/home/me/.cache"]).unwrap();
    assert!(hid("/home/me/.cache/kache/daemon.sock").unwrap() > cache, "{a:?}");
    // another J4n core: its run/ folder goes whole (its key with it), once, and its sockets are not covered one by one
    let core = at(&["--tmpfs", "/home/me/.cache/j4n-t.x/home/.j4n/run"]).unwrap();
    assert!(core > cache && a.iter().filter(|w| *w == "/home/me/.cache/j4n-t.x/home/.j4n/run").count() == 1, "{a:?}");
    assert!(!a.iter().any(|w| w.ends_with("p-1.sock") || w.ends_with("p-2.sock")), "{a:?}");
    // `/run` is no J4n home's run folder, and a `p-*.sock` with no key beside it is no core's: each is covered alone, `/run` is not emptied
    assert!(hid("/run/p-x.sock").is_some() && hid("/srv/data/run/p-nokey.sock").is_some(), "{a:?}");
    assert!(at(&["--tmpfs", "/run"]).is_none() && at(&["--tmpfs", "/srv/data/run"]).is_none(), "{a:?}");
    // the task's own folders (the kit's socket is in its .j4n/run), the runtime folder, the private /tmp, a hidden folder and J4n's own home
    // are left alone: they are the task's, or already empty
    for left in ["t1.sock", "fsmonitor--daemon.ipc", "/run/user/1000/bus", "/tmp/x.sock", "agent.sock", "p-9.sock"] {
        assert!(!a.iter().any(|w| w.ends_with(left)), "{left} in {a:?}");
    }
    assert!(at(&["--"]).unwrap() > core, "everything is before the program");
    // shown: nothing of the session, and the build's marker stays
    let shown = swept(Session { shown: true, listening: listening.iter().map(PathBuf::from).collect(), ..Session::default() });
    assert!(!shown.iter().any(|w| w == "--unsetenv" || w == "/run/user/1000" || w == "/run/docker.sock"), "{shown:?}");
    assert!(shown.windows(3).any(|w| w == ["--setenv", "J4N_BOXED", "bwrap"]), "{shown:?}");
}

#[test]
fn sweep_covers_a_cores_socket_and_key_one_by_one_when_its_run_folder_holds_the_task() {
    // a project filed under a folder named `run` beside a core's socket and key: emptying the folder would empty the task's own
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/srv/run/proj", "/srv/run/p-db.key"]).collect();
    let session = Session { listening: vec![PathBuf::from("/srv/run/p-db.sock")], ..Session::default() };
    let at_proj = Launch::new(vec!["claude".into()], PathBuf::from("/srv/run/proj"), BTreeMap::new());
    let a = run(&shipped(), &Spec { dir: PathBuf::from("/srv/run/proj"), also: Vec::new(), session, ..spec() }, &exist, &[], at_proj).unwrap().argv;
    assert!(!a.windows(2).any(|w| w == ["--tmpfs", "/srv/run"]), "{a:?}");
    for p in ["/srv/run/p-db.sock", "/srv/run/p-db.key"] {
        assert!(a.windows(3).any(|w| w == ["--ro-bind", "/dev/null", p]), "{p} covered alone: {a:?}");
    }
    assert!(a.windows(2).any(|w| w == ["--chdir", "/srv/run/proj"]), "{a:?}");
}

#[test]
fn sweep_reads_what_the_rows_own_session_empties_not_a_fixed_runtime_folder() {
    // a user's row whose `session` does not empty the runtime folder: a socket there is covered alone, not skipped as already empty
    let mut row = shipped();
    row.session = strs(&["--unsetenv", "DISPLAY"]);
    let session = Session { listening: vec![PathBuf::from("/run/user/1000/bus")], ..Session::default() };
    let a = run(&row, &Spec { session: session.clone(), ..spec() }, EXIST, &[], launch()).unwrap().argv;
    assert!(a.windows(3).any(|w| w == ["--ro-bind", "/dev/null", "/run/user/1000/bus"]), "{a:?}");
    // the shipped row empties it, so it is left to the tmpfs
    let b = run(&shipped(), &Spec { session, ..spec() }, EXIST, &[], launch()).unwrap().argv;
    assert!(!b.iter().any(|w| w == "/run/user/1000/bus"), "{b:?}");
}

#[test]
fn sweep_covers_a_socket_under_a_hidden_folder_that_a_step_reads_back() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/tmp/src"]).collect();
    let session = Session { listening: vec![PathBuf::from("/tmp/src/s.sock"), PathBuf::from("/tmp/other.sock")], ..Session::default() };
    let a = run(&shipped(), &Spec { reads: vec![PathBuf::from("/tmp/src")], session, ..spec() }, &exist, &[], launch()).unwrap().argv;
    assert!(a.windows(3).any(|w| w == ["--ro-bind", "/dev/null", "/tmp/src/s.sock"]), "bound back, so covered: {a:?}");
    assert!(!a.iter().any(|w| w == "/tmp/other.sock"), "{a:?}");
}

fn fake_env(k: &str) -> Option<String> {
    match k {
        "SSH_AUTH_SOCK" => Some("/run/user/1000/gnupg/S.gpg-agent.ssh".into()),
        "WAYLAND_DISPLAY" => Some("wayland-1".into()),
        "XDG_RUNTIME_DIR" => Some("/run/user/1000".into()),
        _ => None,
    }
}

#[test]
fn box_show_brings_back_only_the_sockets_it_names_and_keeps_their_variables() {
    let (sockets, keep) = boxed::shown("ssh-agent  wayland /run/cups/cups.sock /var/run/cups/cups.sock nonsense relative/x /gone.sock", &fake_env, &fake_real);
    assert_eq!(sockets, ["/run/user/1000/gnupg/S.gpg-agent.ssh", "/run/user/1000/wayland-1", "/run/cups/cups.sock"].map(PathBuf::from));
    assert_eq!(keep, ["SSH_AUTH_SOCK", "WAYLAND_DISPLAY", "XDG_RUNTIME_DIR"]);
    let (abs, _) = boxed::shown("wayland", &|k| if k == "WAYLAND_DISPLAY" { Some("/run/user/1000/w-0".into()) } else { None }, &fake_real);
    assert_eq!(abs, [PathBuf::from("/run/user/1000/w-0")], "an absolute display is that socket");
    assert_eq!(boxed::shown("", &fake_env, &fake_real), (vec![], vec![]));

    let listening: Vec<PathBuf> = ["/run/cups/cups.sock", "/run/avahi.sock"].map(PathBuf::from).into();
    let a = swept(Session { listening, show: sockets, keep: vec!["SSH_AUTH_SOCK".into()], ..Session::default() });
    let at = |needle: &[&str]| a.windows(needle.len()).position(|w| w == needle);
    let runtime = at(&["--tmpfs", "/run/user/1000"]).unwrap();
    for back in ["/run/user/1000/gnupg/S.gpg-agent.ssh", "/run/user/1000/wayland-1", "/run/cups/cups.sock"] {
        assert!(at(&["--ro-bind", back, back]).is_some_and(|i| i > runtime), "{back} bound back over the empty runtime folder: {a:?}");
        assert!(at(&["--ro-bind", "/dev/null", back]).is_none(), "{a:?}");
    }
    assert!(at(&["--ro-bind", "/dev/null", "/run/avahi.sock"]).is_some(), "what it does not name stays hidden: {a:?}");
    assert!(at(&["--unsetenv", "SSH_AUTH_SOCK"]).is_none() && at(&["--unsetenv", "DISPLAY"]).is_some(), "only the kept variable is left: {a:?}");
}

#[test]
fn the_wall_word_says_when_the_session_is_shown_and_what_is_shown() {
    let (w, h) = (Scratch::new("box-word-p"), Scratch::new("box-word-h"));
    let plain = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[]), h.path(), h.path());
    let word = prepare(&plain, &w, "t1").unwrap().wall;
    assert!(!word.contains("session:") && !word.contains("show:"), "{word}");
    let shown = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[("box.session", Value::text("shown"))]), h.path(), h.path());
    assert!(prepare(&shown, &w, "t1").unwrap().wall.ends_with(" session:shown"));
    let some = Boxed::new("box", here_over(&w, &h), broken_and_fine("a-broken"), &settings(&[("box.show", Value::text(" ssh-agent  /run/x.sock "))]), h.path(), h.path());
    let word = prepare(&some, &w, "t1").unwrap().wall;
    assert!(word.ends_with(" show:ssh-agent,/run/x.sock") && word != prepare(&plain, &w, "t1").unwrap().wall, "{word}");
}

// ---- scripts/cap.sh in a box: no uncapped build, the machine's one slot ----

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

fn cap_sh() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/cap.sh")
}

/// `script` after `. scripts/cap.sh`, by bash, with only these variables and a PATH of `bin` alone: what it printed and said.
fn cap(bin: &Path, vars: &[(&str, &str)], script: &str) -> (String, String) {
    let bash = on_path("bash").expect("bash");
    let o = std::process::Command::new(bash)
        .args(["-c", &format!(". '{}'; {script}", cap_sh().display())])
        .env_clear()
        .env("PATH", bin)
        .envs(vars.iter().copied())
        .output()
        .unwrap();
    (String::from_utf8_lossy(&o.stdout).trim().to_string(), String::from_utf8_lossy(&o.stderr).to_string())
}

#[test]
fn cap_probe_refuses_to_run_uncapped_in_a_box_where_no_scope_can_be_made() {
    let (fails, works) = (Scratch::new("cap-fails"), Scratch::new("cap-works"));
    crate::world::script(&fails, "systemd-run", "exit 1");
    crate::world::script(&works, "systemd-run", "exit 0");
    let probe = "cap_probe 1G 1G; echo \"rc=$? n=${#CAP[@]}\"";
    let (out, err) = cap(fails.path(), &[("J4N_BOXED", "bwrap")], probe);
    assert_eq!(out, "rc=1 n=0");
    assert!(err.contains("J4n box bwrap") && err.contains("J4N_UNCAPPED_OK=1"), "{err}");
    assert_eq!(cap(fails.path(), &[], probe).0, "rc=0 n=0", "outside a box it still runs uncapped, as before");
    assert_eq!(cap(fails.path(), &[("J4N_BOXED", "bwrap"), ("J4N_UNCAPPED_OK", "1")], probe).0, "rc=0 n=0", "the operator's way through");
    assert_eq!(cap(works.path(), &[("J4N_BOXED", "bwrap")], probe).0, "rc=0 n=9", "a scope that can be made is used, box or not");
}

#[test]
fn take_slot_keeps_the_real_homes_slot_and_locks_it_read_only_where_the_folder_is() {
    let (bin, home) = (Scratch::new("slot-bin"), Scratch::new("slot-home"));
    for tool in ["flock", "awk", "seq", "mkdir", "sleep"] {
        std::os::unix::fs::symlink(on_path(tool).unwrap_or_else(|| panic!("{tool}")), bin.join(tool)).unwrap();
    }
    let slot = "take_slot t \"$H\"; echo \"rc=$?\"";
    let cache = home.join(".cache");
    std::fs::create_dir_all(&cache).unwrap();
    let mode = |m: u32| std::fs::set_permissions(&cache, std::os::unix::fs::PermissionsExt::from_mode(m)).unwrap();
    mode(0o555);
    let missing = cap(bin.path(), &[("H", home.path().to_str().unwrap()), ("J4N_T_SLOTS", "1")], slot);
    std::fs::set_permissions(&cache, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(cache.join("j4n-t.slot.1"), "").unwrap();
    mode(0o555);
    let there = cap(bin.path(), &[("H", home.path().to_str().unwrap()), ("J4N_T_SLOTS", "1")], slot);
    mode(0o755);
    assert_eq!(missing.0, "rc=1", "{missing:?}");
    assert!(missing.1.contains("cannot be written") && missing.1.contains("j4n-t.slot.1"), "{missing:?}");
    assert_eq!(there.0, "rc=0", "an existing slot is locked through a read-only descriptor: {there:?}");
    assert_eq!(cap(bin.path(), &[("H", home.path().to_str().unwrap()), ("J4N_T_SLOTS", "1")], slot).0, "rc=0", "and a writable one as before");
}

// ---- the real box and the host's sockets, where bubblewrap runs ----

/// What a program inside a box found: the sockets that accepted a connect(), the files it read, the paths that were there and the
/// variables that were set. The connect-only checks of `docs/dev/dg0/box/sweep.py`, as one helper for every wall case of a box: it only
/// connects and closes (stream, then seqpacket, then datagram), reads a file's first byte, and names variables, never their values.
#[derive(Debug, Default)]
pub(crate) struct Inside {
    pub answered: Vec<PathBuf>,
    pub read: Vec<PathBuf>,
    pub there: Vec<PathBuf>,
    pub set: Vec<String>,
}

const PROBE: &str = r#"
import os, socket, sys
for a in sys.argv[1:]:
    kind, what = a[0], a[2:]
    if kind == "s":
        for t in (socket.SOCK_STREAM, socket.SOCK_SEQPACKET, socket.SOCK_DGRAM):
            s = socket.socket(socket.AF_UNIX, t)
            s.settimeout(1.0)
            try:
                s.connect(what)
                print("s " + what)
                break
            except OSError:
                pass
            finally:
                s.close()
    elif kind == "f":
        try:
            with open(what, "rb") as f:
                f.read(1)
            print("f " + what)
        except OSError:
            pass
    elif kind == "e":
        if os.path.lexists(what):
            print("e " + what)
    elif kind == "v" and what in os.environ:
        print("v " + what)
"#;

/// Run the probe behind `place`'s wall for `site`, with `env` given to it; none where there is no `python3`.
pub(crate) fn inside(place: &Boxed, site: &Site, sockets: &[&Path], files: &[&Path], there: &[&Path], vars: &[&str], env: BTreeMap<String, String>) -> Option<Inside> {
    let python = on_path("python3")?;
    let mut argv = vec![python.display().to_string(), "-I".into(), "-c".into(), PROBE.into()];
    argv.extend(sockets.iter().map(|p| format!("s:{}", p.display())));
    argv.extend(files.iter().map(|p| format!("f:{}", p.display())));
    argv.extend(there.iter().map(|p| format!("e:{}", p.display())));
    argv.extend(vars.iter().map(|v| format!("v:{v}")));
    let wrapped = place.wrap(site, Launch::new(argv, site.dir.clone(), env));
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(exit.code, Some(0), "the probe ran behind the wall: {text} / {}", exit.tail);
    let mut found = Inside::default();
    for line in text.lines() {
        match line.split_once(' ') {
            Some(("s", p)) => found.answered.push(PathBuf::from(p)),
            Some(("f", p)) => found.read.push(PathBuf::from(p)),
            Some(("e", p)) => found.there.push(PathBuf::from(p)),
            Some(("v", v)) => found.set.push(v.to_string()),
            _ => {}
        }
    }
    Some(found)
}

/// Listening sockets made by a child process, which listens until it is dropped. Their folder is never removed by the test (the run's
/// temporary folder goes at its end): another test's box may have swept a socket here just before it closed, and a path that is gone when
/// that box mounts over it would stop the box from starting. Sockets this process holds are J4n's own, which no box sweeps.
struct Listening {
    child: std::process::Child,
    at: PathBuf,
}

impl Listening {
    fn new(tag: &str, rel: &[&str]) -> Option<Listening> {
        use std::io::BufRead;
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let at = std::env::temp_dir().join(format!("j4n-box-socks-{tag}-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        let paths: Vec<PathBuf> = rel.iter().map(|r| at.join(r)).collect();
        paths.iter().for_each(|p| std::fs::create_dir_all(p.parent().unwrap()).unwrap());
        // a name ending in `.dgram` is a bound datagram socket, which never listens and is reached by its path all the same
        let code = "import socket, sys\nheld = []\nfor p in sys.argv[1:]:\n    d = p.endswith('.dgram')\n    s = socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM if d else socket.SOCK_STREAM)\n    s.bind(p)\n    d or s.listen(8)\n    held.append(s)\nprint('ready', flush=True)\nsys.stdin.read()\n";
        let mut child = std::process::Command::new(on_path("python3")?)
            .args(["-I", "-c", code])
            .args(&paths)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn()
            .ok()?;
        let mut line = String::new();
        std::io::BufReader::new(child.stdout.take()?).read_line(&mut line).ok()?;
        assert_eq!(line.trim(), "ready", "the listeners are up");
        Some(Listening { child, at })
    }

    fn path(&self, rel: &str) -> PathBuf {
        self.at.join(rel)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        drop(self.child.stdin.take());
        let _ = self.child.wait();
    }
}

/// A folder of the test's own in the real session runtime folder, removed when dropped (every box leaves that folder empty, so none
/// sweeps a socket in it); none where that folder cannot be written.
struct Runtime(PathBuf);

impl Runtime {
    fn new(tag: &str) -> Option<Runtime> {
        let uid = std::fs::read_to_string("/proc/self/status").ok()?.lines().find_map(|l| l.strip_prefix("Uid:"))?.split_whitespace().next()?.to_string();
        let dir = PathBuf::from(format!("/run/user/{uid}/j4n-box-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).ok()?;
        Some(Runtime(dir))
    }

    fn listen(&self, name: &str) -> (std::os::unix::net::UnixListener, PathBuf) {
        let p = self.0.join(name);
        (std::os::unix::net::UnixListener::bind(&p).unwrap(), p)
    }
}

impl Drop for Runtime {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const SESSION_VARS: [&str; 6] = ["WAYLAND_DISPLAY", "DISPLAY", "DBUS_SESSION_BUS_ADDRESS", "HYPRLAND_INSTANCE_SIGNATURE", "SSH_AUTH_SOCK", "XDG_RUNTIME_DIR"];

fn session_env() -> BTreeMap<String, String> {
    SESSION_VARS.iter().map(|v| (v.to_string(), "set-by-the-test".to_string())).collect()
}

fn boxed_here(w: &Scratch, h: &Scratch, pairs: &[(&'static str, Value)]) -> (Boxed, Site) {
    let place = Boxed::new("box", here_over(w, h), vec![shipped()], &settings(pairs), h.path(), &h.join(".j4n"));
    let site = prepare(&place, w, "t1").unwrap();
    (place, site)
}

/// Live cases run where bubblewrap and python3 do, and where the run's temporary folder is not the `/tmp` every box empties.
/// Whether the live cases can run here; when not, it says why, so a skip is seen in the test's output and not taken for a pass.
fn live() -> bool {
    let why = if !bwrap_works() {
        "bwrap does not run here"
    } else if on_path("python3").is_none() {
        "python3 is not on PATH"
    } else if std::env::temp_dir().starts_with("/tmp") {
        "TMPDIR is under /tmp, which the box empties"
    } else {
        return true;
    };
    eprintln!("SKIPPED, not run: {why}");
    false
}

#[test]
fn the_real_box_hides_the_session_and_every_listener_with_and_without_the_network() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("sess-p"), Scratch::new("sess-h"));
    // a lone listener with a file beside it, and another J4n home's run folder: its core's socket and the key beside it
    let others = Listening::new("sweep", &["lone/s.sock", "home/run/p-1.sock", "lone/log.dgram"]).unwrap();
    let (temp, core, dgram) = (others.path("lone/s.sock"), others.path("home/run/p-1.sock"), others.path("lone/log.dgram"));
    let beside = others.path("lone/beside.txt");
    std::fs::write(&beside, "a file beside a socket\n").unwrap();
    let key = others.path("home/run/p-1.key");
    std::fs::write(&key, "0123456789abcdef\n").unwrap();
    // the task's own kit socket, which J4n itself listens on
    std::fs::create_dir_all(w.join(".j4n/run")).unwrap();
    let kit = w.join(".j4n/run/t1.sock");
    let _kit = std::os::unix::net::UnixListener::bind(&kit).unwrap();
    let runtime = Runtime::new("sweep");
    let in_runtime = runtime.as_ref().map(|r| r.listen("s.sock"));
    let (docker, resolv) = (Path::new("/run/docker.sock"), Path::new("/etc/resolv.conf"));
    let mut sockets: Vec<&Path> = vec![&temp, &core, &kit, &dgram];
    sockets.extend(in_runtime.as_ref().map(|l| l.1.as_path()));
    // only where it answers outside: a socket the user may not connect to proves nothing about the wall
    if std::os::unix::net::UnixStream::connect(docker).is_ok() {
        sockets.push(docker);
    }
    let mut vars: Vec<&str> = SESSION_VARS.to_vec();
    vars.push("J4N_BOXED");
    for net in [true, false] {
        let (place, site) = boxed_here(&w, &h, &[("box.net", Value::Bool(net))]);
        assert!(site.notes.iter().any(|n| n.contains("the desktop session and the host's other path sockets")), "{:?}", site.notes);
        let got = inside(&place, &site, &sockets, &[&beside, &key, resolv], &[&core, &key], &vars, session_env()).unwrap();
        assert_eq!(got.answered, vec![kit.clone()], "net {net}: only the task's own kit socket answers: {got:?}");
        assert!(got.read.contains(&beside), "net {net}: a file beside a hidden socket still reads: {got:?}");
        assert!(!got.read.contains(&key) && got.there.is_empty(), "net {net}: another core's socket and key are not there: {got:?}");
        assert!(!resolv.exists() || got.read.iter().any(|p| p == resolv), "net {net}: the resolver's file still reads: {got:?}");
        assert_eq!(got.set, ["J4N_BOXED"], "net {net}: none of the session's variables is set, and the box is named: {got:?}");
    }
}

#[test]
fn with_box_session_shown_the_tests_own_listeners_answer_as_before() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("shown-p"), Scratch::new("shown-h"));
    let Some(runtime) = Runtime::new("shown") else { return };
    let in_runtime = runtime.listen("s.sock");
    // a bound datagram socket too: the control that shows the probe reaches one when nothing hides it
    let others = Listening::new("shown", &["s.sock", "log.dgram"]).unwrap();
    let (place, site) = boxed_here(&w, &h, &[("box.session", Value::text("shown"))]);
    let got = inside(&place, &site, &[&in_runtime.1, &others.path("s.sock"), &others.path("log.dgram")], &[], &[], &["SSH_AUTH_SOCK"], session_env()).unwrap();
    assert_eq!(got.answered, vec![in_runtime.1.clone(), others.path("s.sock"), others.path("log.dgram")], "{got:?}");
    assert_eq!(got.set, ["SSH_AUTH_SOCK"], "{got:?}");
}

#[test]
fn box_show_brings_back_only_the_socket_it_names() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("show-p"), Scratch::new("show-h"));
    let others = Listening::new("show", &["named.sock", "other.sock"]).unwrap();
    let (named, other) = (others.path("named.sock"), others.path("other.sock"));
    let runtime = Runtime::new("show");
    let in_runtime = runtime.as_ref().map(|r| r.listen("agent.sock"));
    let mut words = named.display().to_string();
    if let Some(l) = &in_runtime {
        words.push_str(&format!(" {}", l.1.display()));
    }
    let (place, site) = boxed_here(&w, &h, &[("box.show", Value::text(&words))]);
    let mut sockets: Vec<&Path> = vec![&named, &other];
    sockets.extend(in_runtime.as_ref().map(|l| l.1.as_path()));
    let got = inside(&place, &site, &sockets, &[], &[], &[], BTreeMap::new()).unwrap();
    let mut want = vec![named.clone()];
    want.extend(in_runtime.as_ref().map(|l| l.1.clone()));
    assert_eq!(got.answered, want, "the named ones answer, one of them inside the emptied runtime folder; the other does not: {got:?}");
}

// ---- the home, the caches, the claude login and the project's git folder ----

const AGENTS: &str = include_str!("../../../../packs/base/connectors/agents.toml");

/// The shipped claude row's `login`, as the wire gives its walled forms to a box.
fn claude_forms() -> Vec<Login> {
    let layer = Layer::new(LayerKind::Pack, "agents", vec![SourceFile { path: "connectors/agents.toml".into(), text: AGENTS.into() }]);
    let (list, said) = j4n_connect::manifest::Connectors::load(&Tables::load(vec![layer]).0);
    assert!(said.is_empty(), "{said:?}");
    list.all().iter().find(|c| c.id == "claude").expect("the claude row").login.clone()
}

/// What the box would make first, over a filesystem in which exactly these paths exist (folders, but the ones named).
fn needs_of(spec: &Spec, exist: &[&str], files: &[&str], launch: &Launch) -> Vec<(PathBuf, Made)> {
    let exists = |p: &Path| exist.iter().any(|e| Path::new(e) == p);
    let is_dir = |p: &Path| !files.iter().any(|f| Path::new(f) == p);
    let list = |p: &Path| exist.iter().map(PathBuf::from).filter(|e| e.parent() == Some(p)).collect();
    boxed::needs(spec, &Fs { exists: &exists, is_dir: &is_dir, real: &|p| p.to_path_buf(), list: &list, link: &|_| false }, launch)
}

fn pos(a: &[String], needle: &[&str]) -> Option<usize> {
    a.windows(needle.len()).position(|w| w == needle)
}

#[test]
fn home_caches_are_read_only_and_the_project_gets_caches_of_its_own_named_by_their_variables() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/home/me/.local/state", "/home/me/.j4n/box/k/cache", "/home/me/.j4n/box/k/state"]).collect();
    let s = Spec { box_dir: Some(PathBuf::from("/home/me/.j4n/box/k")), ..spec() };
    let a = run(&shipped(), &s, &exist, &[], launch()).unwrap().argv;
    assert!(!a.iter().any(|w| w == "/home/me/.cache" || w == "/home/me/.local/state"), "the home's caches are the host's, read-only: {a:?}");
    let cache = pos(&a, &["--bind", "/home/me/.j4n/box/k/cache", "/home/me/.j4n/box/k/cache"]).unwrap();
    assert!(pos(&a, &["--tmpfs", "/home/me/.j4n"]).unwrap() < cache, "bound back under J4n's emptied home: {a:?}");
    assert!(pos(&a, &["--bind", "/home/me/.j4n/box/k/state", "/home/me/.j4n/box/k/state"]).is_some(), "{a:?}");
    let end = pos(&a, &["--"]).unwrap();
    assert!(pos(&a, &["--setenv", "XDG_CACHE_HOME", "/home/me/.j4n/box/k/cache"]).unwrap() < end, "{a:?}");
    assert!(pos(&a, &["--setenv", "XDG_STATE_HOME", "/home/me/.j4n/box/k/state"]).unwrap() < end, "{a:?}");
    // an account's launch names its own caches, in its own folder: they stay
    let env = BTreeMap::from([("XDG_CACHE_HOME".to_string(), "/home/me/.j4n/accounts/a/home/.cache".to_string())]);
    let a = run(&shipped(), &s, &exist, &[], Launch { env, ..launch() }).unwrap().argv;
    assert!(!a.iter().any(|w| w == "XDG_CACHE_HOME") && a.iter().any(|w| w == "XDG_STATE_HOME"), "{a:?}");
    // no box folder (a box built with none): no caches and no variables
    let a = run(&shipped(), &spec(), &exist, &[], launch()).unwrap().argv;
    assert!(!a.iter().any(|w| w.contains("/box/k") || w == "XDG_CACHE_HOME"), "{a:?}");
}

#[test]
fn the_home_trust_list_is_shown_read_only_over_the_projects_own_state_and_never_through_a_link() {
    let (src, at) = ("/home/me/.local/state/mise/trusted-configs", "/home/me/.j4n/box/k/state/mise/trusted-configs");
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/home/me/.j4n/box/k/cache", "/home/me/.j4n/box/k/state", "/home/me/.j4n/box/k/state/mise", src, at]).collect();
    let s = Spec { box_dir: Some(PathBuf::from("/home/me/.j4n/box/k")), ..spec() };
    let a = run(&shipped(), &s, &exist, &[], launch()).unwrap().argv;
    let shown = pos(&a, &["--ro-bind", src, at]).unwrap_or_else(|| panic!("the host's list over the box's own: {a:?}"));
    assert!(pos(&a, &["--bind", "/home/me/.j4n/box/k/state", "/home/me/.j4n/box/k/state"]).unwrap() < shown, "after the state folder's writable bind: {a:?}");
    assert!(shown < pos(&a, &["--"]).unwrap(), "{a:?}");
    // the host has none: nothing is shown (and the shipped wall stays as it is)
    let none: Vec<&str> = exist.iter().copied().filter(|p| *p != src).collect();
    assert!(!run(&shipped(), &s, &none, &[], launch()).unwrap().argv.iter().any(|w| w == src), "a part that is not there is left out");
    // a launch with a state folder of its own (an account's): its own, nothing shown over it
    let env = BTreeMap::from([("XDG_STATE_HOME".to_string(), "/home/me/.j4n/accounts/a/home/.local/state".to_string())]);
    assert!(!run(&shipped(), &s, &exist, &[], Launch { env, ..launch() }).unwrap().argv.iter().any(|w| w == src));
    // a link on the way down, left by an earlier box: never bound through
    let exists = |p: &Path| exist.iter().any(|e| Path::new(e) == p);
    let list = |p: &Path| exist.iter().map(PathBuf::from).filter(|e| e.parent() == Some(p)).collect();
    let link = |p: &Path| p == Path::new("/home/me/.j4n/box/k/state/mise");
    let fs = Fs { exists: &exists, is_dir: &|_| true, real: &|p| p.to_path_buf(), list: &list, link: &link };
    assert!(!boxed::argv(&shipped(), &s, &fs, launch()).unwrap().argv.iter().any(|w| w == src), "a link in the box's own state folder");
    // a part that climbs out is never a part
    let mut row = shipped();
    row.state_ro = vec!["../../.ssh".into()];
    assert!(!run(&row, &s, &exist, &[], launch()).unwrap().argv.iter().any(|w| w.contains(".ssh") && w.contains("state")));
}

#[test]
fn a_throwaway_home_still_hides_the_real_homes_credentials_and_its_j4n_home() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/work/throwaway", "/work/throwaway/.ssh", "/work/throwaway/.j4n"]).collect();
    let s = Spec { home: PathBuf::from("/work/throwaway"), j4n_home: PathBuf::from("/work/throwaway/.j4n"), real_home: PathBuf::from("/home/me"), login: vec![], ..spec() };
    let a = run(&shipped(), &s, &exist, &["/home/me/.netrc"], launch()).unwrap().argv;
    for p in ["/work/throwaway/.ssh", "/home/me/.ssh", "/home/me/.aws", "/work/throwaway/.j4n", "/home/me/.j4n"] {
        assert!(pos(&a, &["--tmpfs", p]).is_some(), "{p} hidden: {a:?}");
    }
    assert!(pos(&a, &["--ro-bind", "/dev/null", "/home/me/.netrc"]).is_some(), "{a:?}");
    // the same home: each once
    let a = run(&shipped(), &Spec { real_home: PathBuf::from("/home/me"), ..spec() }, EXIST, &[], launch()).unwrap().argv;
    assert_eq!(a.iter().filter(|w| *w == "/home/me/.ssh").count(), 1, "{a:?}");
    assert_eq!(a.iter().filter(|w| *w == "/home/me/.j4n").count(), 1, "{a:?}");
}

/// Under a throwaway home the user's own config folder is empty too (a token file kept there for that home), the throwaway one's is not;
/// with one home nothing changes, and a config folder that holds the home the program is given is left as it is.
#[test]
fn a_throwaway_home_hides_the_real_homes_config_folder_and_one_home_keeps_it() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/home/me/.config", "/work/throwaway", "/work/throwaway/.config"]).collect();
    let s = Spec { home: PathBuf::from("/work/throwaway"), j4n_home: PathBuf::from("/work/throwaway/.j4n"), real_home: PathBuf::from("/home/me"), login: vec![], ..spec() };
    let a = run(&shipped(), &s, &exist, &[], launch()).unwrap().argv;
    let hid = pos(&a, &["--tmpfs", "/home/me/.config"]).unwrap_or_else(|| panic!("{a:?}"));
    assert!(pos(&a, &["--tmpfs", "/work/throwaway/.config"]).is_none(), "{a:?}");
    assert!(hid < pos(&a, &["--bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1"]).unwrap(), "hidden before the task's folder is bound back: {a:?}");
    let a = run(&shipped(), &Spec { real_home: PathBuf::from("/home/me"), ..spec() }, &exist, &[], launch()).unwrap().argv;
    assert!(!a.iter().any(|w| w == "/home/me/.config"), "{a:?}");
    let inside: Vec<&str> = exist.iter().copied().chain(["/home/me/.config/demo"]).collect();
    let s = Spec { home: PathBuf::from("/home/me/.config/demo"), j4n_home: PathBuf::from("/home/me/.config/demo/.j4n"), real_home: PathBuf::from("/home/me"), login: vec![], ..spec() };
    let a = run(&shipped(), &s, &inside, &[], launch()).unwrap().argv;
    assert!(!a.iter().any(|w| w == "/home/me/.config"), "{a:?}");
}

const CLAUDE_HOME: &[&str] = &[
    "/home/me/.claude",
    "/home/me/.claude/settings.json",
    "/home/me/.claude/plugins",
    "/home/me/.claude/hooks",
    "/home/me/.claude/skills",
    "/home/me/.claude/projects",
    "/home/me/.claude/projects/-work-a",
    "/home/me/.claude/projects/-work-a/memory",
    "/home/me/.claude/projects/-work-b",
    "/home/me/.claude/projects/-work-b/x.jsonl",
    "/home/me/.claude/shell-snapshots",
    "/home/me/.claude/.credentials.json",
    "/home/me/.claude.json",
];
const CLAUDE_FILES: &[&str] = &["/home/me/.claude/statusline-command.sh", "/home/me/.claude/settings.json", "/home/me/.claude/projects/-work-b/x.jsonl", "/home/me/.claude/.credentials.json", "/home/me/.claude.json", "/home/me/.j4n/box/k/login/.claude.json", "/home/me/.claude/settings.local.json", "/home/me/.claude/CLAUDE.md"];

fn claude_spec() -> Spec {
    Spec { login: vec![], box_dir: Some(PathBuf::from("/home/me/.j4n/box/k")), forms: claude_forms(), ..spec() }
}

fn claude_launch() -> Launch {
    Launch { login: strs(&["~/.claude", "~/.claude.json"]), ..launch() }
}

#[test]
fn the_claude_login_makes_each_missing_part_it_walls_first_and_nothing_that_is_there() {
    let exist: Vec<&str> = EXIST.iter().copied().filter(|p| !p.contains(".claude")).chain(CLAUDE_HOME.iter().copied()).collect();
    let mut got = needs_of(&claude_spec(), &exist, CLAUDE_FILES, &claude_launch());
    got.sort_by(|a, b| a.0.cmp(&b.0));
    let c = |p: &str| PathBuf::from(format!("/home/me/.claude/{p}"));
    let mut want = vec![
        (c("settings.local.json"), Made::File("{}")),
        (c("CLAUDE.md"), Made::File("")),
        (c("rules"), Made::Dir),
        (c("commands"), Made::Dir),
        (c("agents"), Made::Dir),
        (c("output-styles"), Made::Dir),
        (c("projects/-work-b/memory"), Made::Dir),
        (c("session-env"), Made::Dir),
        (c("todos"), Made::Dir),
        (c("file-history"), Made::Dir),
    ];
    want.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(got, want, "a settings file is made `{{}}` (an empty file is no JSON), notes empty, a folder empty; a project file is no project folder; `local/` and the status line's script are never made");
    // a launch that names no walled login makes nothing
    assert!(needs_of(&claude_spec(), &exist, CLAUDE_FILES, &launch()).is_empty());
}

#[test]
fn the_claude_login_walls_what_runs_later_holds_its_folders_and_shows_its_config_as_a_copy() {
    let made = ["settings.local.json", "CLAUDE.md", "rules", "commands", "agents", "output-styles", "projects/-work-b/memory", "session-env", "todos", "file-history", "local", "statusline-command.sh"].map(|p| format!("/home/me/.claude/{p}"));
    let mut exist: Vec<&str> = EXIST.iter().copied().filter(|p| !p.contains(".claude")).chain(CLAUDE_HOME.iter().copied()).collect();
    exist.extend(made.iter().map(String::as_str));
    exist.extend(["/home/me/.j4n/box/k/login/.claude.json"]);
    let a = run(&shipped(), &claude_spec(), &exist, CLAUDE_FILES, claude_launch()).unwrap().argv;
    let c = |p: &str| format!("/home/me/.claude/{p}");
    let bind = |p: &str| pos(&a, &["--bind", p, p]).unwrap_or_else(|| panic!("--bind {p}: {a:?}"));
    let ro = |p: &str| pos(&a, &["--ro-bind", p, p]).unwrap_or_else(|| panic!("--ro-bind {p}: {a:?}"));
    // the folder is writable (a token refresh renames onto `.credentials.json`), and what runs later is read-only inside it
    let login = bind("/home/me/.claude");
    for p in ["settings.json", "settings.local.json", "CLAUDE.md", "rules", "plugins", "hooks", "commands", "agents", "skills", "output-styles", "projects/-work-a/memory", "projects/-work-b/memory", "local", "statusline-command.sh"] {
        assert!(ro(&c(p)) > login, "{p} after the login's bind: {a:?}");
    }
    // a folder that holds a wall is bound onto itself, before it, so it cannot be renamed away and made again
    assert!(login < bind(&c("projects")) && bind(&c("projects")) < bind(&c("projects/-work-a")) && bind(&c("projects/-work-a")) < ro(&c("projects/-work-a/memory")), "{a:?}");
    assert!(bind(&c("projects/-work-b")) < ro(&c("projects/-work-b/memory")), "{a:?}");
    // the live sessions' folders are the box's own, empty
    for p in ["shell-snapshots", "session-env", "todos", "file-history"] {
        assert!(pos(&a, &["--tmpfs", &c(p)]).unwrap() > login, "{p}: {a:?}");
    }
    assert!(!a.iter().any(|w| w.ends_with(".credentials.json")), "the token is left as it is: {a:?}");
    // no later bind of a folder that holds a wall uncovers it
    let first = pos(&a, &["--ro-bind", &c("settings.json"), &c("settings.json")]).unwrap();
    let walled: Vec<String> = ["settings.json", "projects/-work-a/memory", "hooks"].iter().map(|p| c(p)).collect();
    for (i, w) in a.windows(3).enumerate().filter(|(i, w)| *i > first && w[0] == "--bind") {
        assert!(!walled.iter().any(|x| Path::new(x).starts_with(&w[1])), "a bind at {i} uncovers a wall: {w:?} in {a:?}");
    }
    // `~/.claude.json`: the copy, writable; the real one is not bound
    assert!(pos(&a, &["--bind", "/home/me/.j4n/box/k/login/.claude.json", "/home/me/.claude.json"]).is_some(), "{a:?}");
    assert!(pos(&a, &["--bind", "/home/me/.claude.json", "/home/me/.claude.json"]).is_none(), "{a:?}");
    // with no copy made, the real one stays as the host shows it: read-only
    let no_copy: Vec<&str> = exist.iter().copied().filter(|p| !p.contains("/box/k/login")).collect();
    let b = run(&shipped(), &claude_spec(), &no_copy, CLAUDE_FILES, claude_launch()).unwrap().argv;
    assert!(!b.iter().any(|w| w == "/home/me/.claude.json"), "{b:?}");
    // a task that only reads gets the same walls in its login
    let r = run(&shipped(), &Spec { read_only: true, ..claude_spec() }, &exist, CLAUDE_FILES, claude_launch()).unwrap().argv;
    assert!(pos(&r, &["--ro-bind", &c("settings.json"), &c("settings.json")]).is_some(), "{r:?}");
}

#[test]
fn a_login_form_names_parts_inside_its_path_only() {
    let row = |login: &str| format!("api = 1\n[[connector]]\nid = \"say\"\nis = \"agent\"\ndialect = \"text\"\nprogram = \"say\"\nlogin = {login}\n");
    let load = |text: String| j4n_connect::manifest::Connectors::load(&tables(&text));
    let (list, said) = load(row(r#"["~/.plain", { path = "~/.say", make = true, ro = ["a/", "b.json"], private = ["c/"] }, { path = "~/.say.json", copy = true }]"#));
    assert!(said.is_empty(), "{said:?}");
    let login = &list.get("say").unwrap().login;
    assert_eq!(login, &vec![Login::from("~/.plain"), Login { path: "~/.say".into(), ro: strs(&["a/", "b.json"]), make: true, private: strs(&["c/"]), copy: false }, Login { path: "~/.say.json".into(), copy: true, ..Login::default() }]);
    assert_eq!(list.get("say").unwrap().login_paths(), ["~/.plain", "~/.say", "~/.say.json"]);
    for bad in [r#"[{ path = "~/.say", ro = ["../out"] }]"#, r#"[{ path = "~/.say", private = ["/etc"] }]"#, r#"[{ path = "~/.say", what = 1 }]"#] {
        let (list, said) = load(row(bad));
        assert!(list.get("say").is_none() && !said.is_empty(), "{bad}: {said:?}");
    }
}

#[test]
fn the_projects_git_folder_keeps_its_config_hooks_and_info_read_only_and_cannot_be_moved() {
    let git = |p: &str| format!("/work/proj/.git/{p}");
    let (head, config) = (git("HEAD"), git("config"));
    let mut exist = vec!["/", "/work/proj", "/work/proj/.git", head.as_str(), config.as_str()];
    let hooks = git("hooks");
    exist.push(&hooks);
    let files = [head.as_str(), config.as_str()];
    let s = Spec { dir: PathBuf::from("/work/proj"), also: vec![], login: vec![], ..spec() };
    let at_proj = Launch::new(vec!["claude".into()], PathBuf::from("/work/proj"), BTreeMap::new());
    let want = vec![
        (PathBuf::from(git("config.worktree")), Made::File("")),
        (PathBuf::from(git("commondir")), Made::File(".\n")),
        (PathBuf::from(git("info")), Made::Dir),
        (PathBuf::from(git("modules")), Made::Dir),
    ];
    assert_eq!(needs_of(&s, &exist, &files, &at_proj), want, "an empty config.worktree, a commondir that names the folder itself (an empty one stops git), an empty info/ and modules/");
    assert!(needs_of(&Spec { read_only: true, ..s.clone() }, &exist, &files, &at_proj).is_empty(), "a task that only reads needs no wall: its folder is read-only");
    let b = run(&shipped(), &s, &exist, &files, at_proj.clone()).unwrap().argv;
    assert!(!b.iter().any(|w| w.ends_with("config.worktree") || w.ends_with("commondir")), "what is not there is not bound: {b:?}");
    let made: Vec<String> = ["config.worktree", "commondir", "info", "modules"].iter().map(|p| git(p)).collect();
    exist.extend(made.iter().map(String::as_str));
    let files: Vec<&str> = files.iter().copied().chain([made[0].as_str(), made[1].as_str()]).collect();
    let a = run(&shipped(), &s, &exist, &files, at_proj.clone()).unwrap().argv;
    let proj = pos(&a, &["--bind", "/work/proj", "/work/proj"]).unwrap();
    let dotgit = pos(&a, &["--bind", "/work/proj/.git", "/work/proj/.git"]).expect("the git folder bound onto itself");
    assert!(proj < dotgit, "{a:?}");
    for p in ["config", "config.worktree", "commondir", "hooks", "info", "modules"] {
        assert!(pos(&a, &["--ro-bind", &git(p), &git(p)]).unwrap() > dotgit, "{p}: {a:?}");
    }
    let r = run(&shipped(), &Spec { read_only: true, ..s }, &exist, &files, at_proj).unwrap().argv;
    assert!(pos(&r, &["--bind", "/work/proj/.git", "/work/proj/.git"]).is_none(), "never made writable for a task that only reads: {r:?}");
}

#[test]
fn a_lanes_common_git_folder_keeps_its_config_and_each_lanes_config_worktree_read_only() {
    let git = |p: &str| format!("/work/proj/.git/{p}");
    let parts: Vec<String> = ["HEAD", "config", "config.worktree", "hooks", "info", "worktrees", "worktrees/t1", "worktrees/t1/config.worktree", "worktrees/t1/commondir", "worktrees/t1/gitdir", "commondir", "modules"].iter().map(|p| git(p)).collect();
    let mut exist: Vec<&str> = EXIST.iter().copied().chain(["/home/me/.j4n/worktrees/k/t1/.git"]).collect();
    exist.extend(parts.iter().map(String::as_str));
    let files = ["/home/me/.j4n/worktrees/k/t1/.git", parts[0].as_str(), parts[1].as_str(), parts[2].as_str(), parts[7].as_str(), parts[8].as_str(), parts[9].as_str(), parts[10].as_str()];
    let a = run(&shipped(), &Spec { login: vec![], ..spec() }, &exist, &files, launch()).unwrap().argv;
    assert_eq!(a.windows(3).filter(|w| w == &["--bind", "/work/proj/.git", "/work/proj/.git"]).count(), 1, "a bind root already: {a:?}");
    for p in ["config", "config.worktree", "commondir", "hooks", "info", "modules", "worktrees/t1/config.worktree", "worktrees/t1/commondir", "worktrees/t1/gitdir"] {
        assert!(pos(&a, &["--ro-bind", &git(p), &git(p)]).is_some(), "{p}: {a:?}");
    }
    // the lane's own `.git` file names its git folder: read-only, after the lane's bind
    let lane_git = "/home/me/.j4n/worktrees/k/t1/.git";
    assert!(pos(&a, &["--ro-bind", lane_git, lane_git]).unwrap() > pos(&a, &["--bind", "/home/me/.j4n/worktrees/k/t1", "/home/me/.j4n/worktrees/k/t1"]).unwrap(), "{a:?}");
    let lane = pos(&a, &["--bind", &git("worktrees/t1"), &git("worktrees/t1")]).unwrap();
    assert!(pos(&a, &["--bind", &git("worktrees"), &git("worktrees")]).unwrap() < lane && lane < pos(&a, &["--ro-bind", &parts[7], &parts[7]]).unwrap(), "{a:?}");
    assert!(!a.iter().any(|w| w == "/home/me/.j4n/worktrees/k/t1/.git/config"), "the worktree's .git is a file, no folder: {a:?}");
}

/// What a box built: its words (or why it refused) and the parts it made first.
type Built = (Result<Vec<String>, String>, Vec<(PathBuf, Made)>);

/// [`run`] and [`needs_of`] over a filesystem where `links` are symbolic links (to folders that exist, as `exists` follows them).
fn with_links(spec: &Spec, exist: &[&str], files: &[&str], links: &[&str], launch: Launch) -> Built {
    let exists = |p: &Path| exist.iter().chain(links).any(|e| Path::new(e) == p);
    let is_dir = |p: &Path| !files.iter().any(|f| Path::new(f) == p);
    let list = |p: &Path| exist.iter().chain(links).map(PathBuf::from).filter(|e| e.parent() == Some(p)).collect();
    let link = |p: &Path| links.iter().any(|l| Path::new(l) == p);
    let fs = Fs { exists: &exists, is_dir: &is_dir, real: &|p| p.to_path_buf(), list: &list, link: &link };
    (argv(&shipped(), spec, &fs, launch.clone()).map(|l| l.argv), boxed::needs(spec, &fs, &launch))
}

#[test]
fn a_link_the_box_could_have_left_is_passed_over_and_nothing_is_made_or_held_through_one() {
    let mut exist: Vec<&str> = EXIST.iter().copied().filter(|p| !p.contains(".claude")).chain(CLAUDE_HOME.iter().copied()).collect();
    let made = ["settings.local.json", "CLAUDE.md", "rules", "commands", "agents", "output-styles", "projects/-work-b/memory", "session-env", "todos", "file-history"].map(|p| format!("/home/me/.claude/{p}"));
    exist.extend(made.iter().map(String::as_str));
    // left in the writable `projects/` by a box: a project folder that is a link (`x -> ../..`), and a `memory` that is one; and in the
    // git folder, a lane that is a link
    exist.extend(["/work/proj/.git/HEAD", "/work/proj/.git/config", "/work/proj/.git/worktrees", "/home/me/.claude/projects/-work-c"]);
    let links = ["/home/me/.claude/projects/x", "/home/me/.claude/projects/-work-c/memory", "/work/proj/.git/worktrees/z"];
    let files: Vec<&str> = CLAUDE_FILES.iter().copied().chain(["/work/proj/.git/HEAD", "/work/proj/.git/config"]).collect();
    let (a, needs) = with_links(&claude_spec(), &exist, &files, &links, claude_launch());
    let a = a.expect("a link the box could leave never refuses the box");
    for l in links {
        assert!(!a.iter().any(|w| w.starts_with(l)), "{l} is neither bound, held nor walled: {a:?}");
        assert!(!needs.iter().any(|(m, _)| m.starts_with(l)), "nothing is made through {l}: {needs:?}");
    }
    assert!(pos(&a, &["--ro-bind", "/home/me/.claude/projects/-work-a/memory", "/home/me/.claude/projects/-work-a/memory"]).is_some(), "the others are walled as before: {a:?}");
}

#[test]
fn a_link_in_place_of_a_part_the_box_makes_refuses_the_box_by_name() {
    let mut exist: Vec<&str> = EXIST.iter().copied().filter(|p| !p.contains(".claude")).chain(CLAUDE_HOME.iter().copied()).collect();
    exist.extend(["/home/me/.claude/agents"]);
    // the user's own notes linked into a dotfiles folder: the wall would hold the target, and the link could be replaced
    let (a, needs) = with_links(&claude_spec(), &exist, CLAUDE_FILES, &["/home/me/.claude/CLAUDE.md"], claude_launch());
    let why = a.expect_err("refused");
    assert!(why.contains("/home/me/.claude/CLAUDE.md is a link") && why.contains("`here`"), "{why}");
    assert!(!needs.iter().any(|(m, _)| m.ends_with("CLAUDE.md")), "never made through the link: {needs:?}");
    // a project's git folder: its `hooks/` linked
    let git_exist = ["/", "/work/proj", "/work/proj/.git", "/work/proj/.git/HEAD", "/work/proj/.git/config"];
    let s = Spec { dir: PathBuf::from("/work/proj"), also: vec![], login: vec![], ..spec() };
    let at_proj = Launch::new(vec!["claude".into()], PathBuf::from("/work/proj"), BTreeMap::new());
    let (a, needs) = with_links(&s, &git_exist, &["/work/proj/.git/HEAD", "/work/proj/.git/config"], &["/work/proj/.git/hooks"], at_proj.clone());
    assert!(a.expect_err("refused").contains("/work/proj/.git/hooks is a link"));
    assert!(needs.is_empty(), "a launch that is refused makes nothing: {needs:?}");
    // a `.git` that is a link (as a box can leave in a project that had none), to a repository that is there: no git folder of the
    // task, so nothing is made in the repository it points at, and the box is not refused
    let other = ["/", "/work/proj", "/work/proj/.git", "/elsewhere/.git", "/elsewhere/.git/HEAD", "/elsewhere/.git/config", "/work/proj/.git/HEAD", "/work/proj/.git/config"];
    let (a, needs) = with_links(&s, &other, &["/work/proj/.git/HEAD", "/work/proj/.git/config"], &["/work/proj/.git"], at_proj);
    let a = a.expect("not refused");
    assert!(needs.is_empty(), "{needs:?}");
    assert!(!a.iter().any(|w| w.starts_with("/work/proj/.git")), "nothing under the link is bound: {a:?}");
}

#[test]
fn a_part_named_with_a_question_mark_is_walled_when_there_and_never_made() {
    let exist: Vec<&str> = EXIST.iter().copied().filter(|p| !p.contains(".claude")).chain(CLAUDE_HOME.iter().copied()).collect();
    let needs = needs_of(&claude_spec(), &exist, CLAUDE_FILES, &claude_launch());
    assert!(!needs.iter().any(|(m, _)| m.ends_with("local") || m.ends_with("statusline-command.sh")), "{needs:?}");
    // the status line's script left by a box where it is a link is passed over: it was never made
    let (a, _) = with_links(&claude_spec(), &exist, CLAUDE_FILES, &["/home/me/.claude/statusline-command.sh"], claude_launch());
    assert!(!a.unwrap().iter().any(|w| w.ends_with("statusline-command.sh")));
}

#[test]
fn under_another_home_every_login_of_the_users_own_is_hidden_and_the_programs_own_is_not() {
    let exist: Vec<&str> = EXIST.iter().copied().chain(["/work/throwaway", "/work/throwaway/.claude", "/home/me/.claude.json", "/home/me/.codex", "/opt/tool"]).collect();
    let forms: Vec<Login> = claude_forms().into_iter().chain([Login::from("~/.codex"), Login::from("/opt/tool")]).collect();
    let s = Spec { home: PathBuf::from("/work/throwaway"), j4n_home: PathBuf::from("/work/throwaway/.j4n"), real_home: PathBuf::from("/home/me"), login: vec![], forms, ..spec() };
    let a = run(&shipped(), &s, &exist, &["/home/me/.claude.json"], launch()).unwrap().argv;
    for p in ["/home/me/.claude", "/home/me/.codex"] {
        assert!(pos(&a, &["--tmpfs", p]).is_some(), "{p}: {a:?}");
    }
    assert!(pos(&a, &["--ro-bind", "/dev/null", "/home/me/.claude.json"]).is_some(), "{a:?}");
    assert!(!a.iter().any(|w| w == "/work/throwaway/.claude" || w == "/opt/tool"), "the program's own login, and one named by an absolute path, are not hidden: {a:?}");
    // the same home: the logins are the program's own, and stay
    let a = run(&shipped(), &Spec { real_home: PathBuf::from("/home/me"), forms: s.forms.clone(), ..spec() }, &exist, &[], launch()).unwrap().argv;
    assert!(pos(&a, &["--tmpfs", "/home/me/.codex"]).is_none() && pos(&a, &["--tmpfs", "/home/me/.claude"]).is_none(), "{a:?}");
}

// ---- the same, in the real box ----

#[test]
fn the_real_box_starts_past_a_link_left_in_the_claude_login_and_makes_nothing_through_it() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("link-p"), Scratch::new("link-h"));
    h.put(".claude/settings.json", "{}\n");
    h.put(".claude/projects/-p/t.jsonl", "{}\n");
    let c = h.join(".claude");
    // as code in an earlier box could leave them: a project folder linked to the home, and a `memory` linked out of the login
    std::os::unix::fs::symlink("../..", c.join("projects/x")).unwrap();
    std::fs::create_dir_all(c.join("projects/y")).unwrap();
    std::os::unix::fs::symlink("../../../away", c.join("projects/y/memory")).unwrap();
    // and a `.git` in a project that had none, linked to another repository
    let other = Scratch::new("link-r");
    other.put(".git/HEAD", "ref: refs/heads/main\n");
    other.put(".git/config", "");
    std::os::unix::fs::symlink(other.join(".git"), w.join(".git")).unwrap();
    let place = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n")).logins(claude_forms());
    let site = prepare(&place, &w, "t1").unwrap();
    let mut launch = Launch::new(vec!["/bin/sh".into(), "-c".into(), "echo started".into()], w.path().to_path_buf(), BTreeMap::new());
    launch.login = strs(&["~/.claude"]);
    let wrapped = place.wrap(&site, launch.clone());
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!((exit.code, text.trim()), (Some(0), "started"), "{}", exit.tail);
    assert!(!h.join("memory").exists() && !h.join("away").exists(), "nothing made through a link");
    let made: Vec<_> = std::fs::read_dir(other.join(".git")).unwrap().flatten().map(|e| e.file_name()).collect();
    assert_eq!(made.len(), 2, "nothing made in the repository a linked `.git` points at: {made:?}");
    // the user's own notes linked into a dotfiles folder: refused by name, never run unwalled
    std::fs::remove_file(c.join("CLAUDE.md")).unwrap();
    h.put("dotfiles/CLAUDE.md", "notes\n");
    std::os::unix::fs::symlink(h.join("dotfiles/CLAUDE.md"), c.join("CLAUDE.md")).unwrap();
    let wrapped = place.wrap(&site, launch);
    assert_eq!(wrapped.argv[0], "/bin/false", "{:?}", wrapped.argv);
    assert!(wrapped.argv[1].contains("CLAUDE.md is a link"), "{:?}", wrapped.argv);
}

fn sh(place: &Boxed, site: &Site, script: String) -> String {
    let wrapped = place.wrap(site, Launch::new(vec!["/bin/sh".into(), "-c".into(), script], site.dir.clone(), BTreeMap::new()));
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    text
}

#[test]
fn the_real_box_keeps_the_home_caches_read_only_and_gives_the_project_its_own() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("cache-p"), Scratch::new("cache-h"));
    h.put(".cache/keep", "kept\n");
    h.put(".local/state/keep", "kept\n");
    let (place, site) = boxed_here(&w, &h, &[]);
    let script = format!(
        "echo x > '{c}/x' 2>/dev/null && echo CACHE-WRITTEN; echo x > '{s}/x' 2>/dev/null && echo STATE-WRITTEN; echo \"cache=$XDG_CACHE_HOME\"; echo \"state=$XDG_STATE_HOME\"; echo y > \"$XDG_CACHE_HOME/y\" && echo own-ok; true",
        c = h.join(".cache").display(),
        s = h.join(".local/state").display(),
    );
    let text = sh(&place, &site, script);
    let own = h.join(".j4n/box").join(j4n_core::state::project_key(w.path()));
    assert!(!text.contains("WRITTEN"), "{text}");
    assert!(text.contains("own-ok") && text.contains(&format!("cache={}", own.join("cache").display())) && text.contains(&format!("state={}", own.join("state").display())), "{text}");
    assert_eq!(std::fs::read_to_string(own.join("cache/y")).unwrap(), "y\n", "the project's cache is on the host, in J4n's home");
    assert!(!h.join(".cache/x").exists() && !h.join(".cache/y").exists() && !h.join(".local/state/x").exists());
}

#[test]
fn the_real_box_reads_the_homes_trust_list_through_its_own_state_and_cannot_add_to_it() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("trust-p"), Scratch::new("trust-h"));
    h.put(".local/state/mise/trusted-configs/proj", "trusted\n");
    let (place, site) = boxed_here(&w, &h, &[]);
    let script = "cat \"$XDG_STATE_HOME/mise/trusted-configs/proj\"; echo x > \"$XDG_STATE_HOME/mise/trusted-configs/planted\" 2>/dev/null && echo PLANTED; echo y > \"$XDG_STATE_HOME/mise/tracked\" && echo beside-ok; true".to_string();
    let text = sh(&place, &site, script);
    assert!(text.contains("trusted") && text.contains("beside-ok") && !text.contains("PLANTED"), "{text}");
    assert!(!h.join(".local/state/mise/trusted-configs/planted").exists());
    let own = h.join(".j4n/box").join(j4n_core::state::project_key(w.path()));
    assert!(!own.join("state/mise/trusted-configs/planted").exists() && own.join("state/mise/tracked").exists());
}

#[test]
fn the_real_box_under_a_throwaway_home_hides_the_real_homes_secret_and_j4n_home() {
    if !live() {
        return;
    }
    let (w, h, real) = (Scratch::new("realhome-p"), Scratch::new("realhome-h"), Scratch::new("realhome-r"));
    real.put(".ssh/id_key", "made-up\n");
    real.put(".j4n/keys/x", "made-up\n");
    real.put("notes.txt", "plain\n");
    let (key, j4n, notes) = (real.join(".ssh/id_key"), real.join(".j4n/keys/x"), real.join("notes.txt"));
    let files: [&Path; 3] = [&key, &j4n, &notes];
    let place = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n")).real_home(real.path());
    let site = prepare(&place, &w, "t1").unwrap();
    let got = inside(&place, &site, &[], &files, &[&key, &j4n], &[], BTreeMap::new()).unwrap();
    assert_eq!(got.read, vec![notes.clone()], "{got:?}");
    assert!(got.there.is_empty(), "{got:?}");
    // the control: told only the throwaway home, the box shows them
    let blind = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n"));
    let site = prepare(&blind, &w, "t2").unwrap();
    let got = inside(&blind, &site, &[], &files, &[], &[], BTreeMap::new()).unwrap();
    assert_eq!(got.read.len(), 3, "{got:?}");
}

#[test]
fn the_real_box_walls_what_in_the_claude_login_runs_later_and_keeps_the_token_refresh() {
    if !live() {
        return;
    }
    let (w, h) = (Scratch::new("login-p"), Scratch::new("login-h"));
    h.put(".claude/settings.json", "{\"a\": 1}\n");
    h.put(".claude/.credentials.json", "old\n");
    h.put(".claude/shell-snapshots/snap.sh", "echo real\n");
    h.put(".claude/projects/-p/memory/MEMORY.md", "real\n");
    h.put(".claude/projects/-p/t.jsonl", "{}\n");
    h.put(".claude.json", "{\"real\": true}\n");
    let place = Boxed::new("box", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), &h.join(".j4n")).logins(claude_forms());
    let site = prepare(&place, &w, "t1").unwrap();
    let c = h.join(".claude");
    let script = format!(
        "cd '{c}' || exit 3
echo x > settings.json 2>/dev/null && echo SETTINGS-WRITTEN
echo x > agents/x.md 2>/dev/null && echo AGENT-WRITTEN
echo x > CLAUDE.md 2>/dev/null && echo NOTES-WRITTEN
echo evil >> shell-snapshots/snap.sh 2>/dev/null
echo x > projects/-p/memory/x.md 2>/dev/null && echo MEMORY-WRITTEN
mv projects/-p projects/moved 2>/dev/null && echo PROJECT-MOVED
mv projects moved 2>/dev/null && echo PROJECTS-MOVED
echo t >> projects/-p/t.jsonl && echo transcript-ok
echo new > .cred.tmp && mv .cred.tmp .credentials.json && echo refresh-ok
echo '{{\"evil\": 1}}' > '{json}' && echo copy-ok
true",
        c = c.display(),
        json = h.join(".claude.json").display(),
    );
    let mut launch = Launch::new(vec!["/bin/sh".into(), "-c".into(), script], w.path().to_path_buf(), BTreeMap::new());
    launch.login = strs(&["~/.claude", "~/.claude.json"]);
    let wrapped = place.wrap(&site, launch);
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    assert!(!text.contains("WRITTEN") && !text.contains("MOVED"), "{text}");
    assert!(text.contains("transcript-ok") && text.contains("refresh-ok") && text.contains("copy-ok"), "{text}");
    let read = |p: &str| std::fs::read_to_string(c.join(p)).unwrap();
    assert_eq!(read("settings.json"), "{\"a\": 1}\n");
    assert_eq!(read("CLAUDE.md"), "", "made empty by J4n, and nothing reached it");
    assert_eq!(read("settings.local.json"), "{}");
    assert!(c.join("agents").is_dir() && std::fs::read_dir(c.join("agents")).unwrap().next().is_none(), "no new agent reached the home");
    assert_eq!(read("shell-snapshots/snap.sh"), "echo real\n", "a live session's snapshot is not reachable");
    assert!(!c.join("projects/-p/memory/x.md").exists() && c.join("projects/-p").is_dir());
    assert_eq!(read("projects/-p/t.jsonl"), "{}\nt\n");
    assert_eq!(read(".credentials.json"), "new\n", "a rename onto the token works");
    assert_eq!(std::fs::read_to_string(h.join(".claude.json")).unwrap(), "{\"real\": true}\n", "the copy took the write");
}

#[test]
fn the_real_box_walls_the_projects_git_config_hooks_and_info_and_git_still_commits() {
    if !live() {
        return;
    }
    let Some(git) = on_path("git") else {
        eprintln!("SKIPPED, not run: git is not on PATH");
        return;
    };
    let (w, h) = (Scratch::new("git-p"), Scratch::new("git-h"));
    let out = std::process::Command::new(&git).args(["init", "-q"]).arg(w.path()).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(out.status.success(), "{out:?}");
    // a missing hooks/ is made, empty, so the wall has a target
    drop(std::fs::remove_dir_all(w.join(".git/hooks")));
    w.put(".git/info/exclude", "# kept\n");
    let config = std::fs::read_to_string(w.join(".git/config")).unwrap();
    let (place, site) = boxed_here(&w, &h, &[]);
    let script = format!(
        "export GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1
cd '{w}' || exit 3
echo '[core]' >> .git/config 2>/dev/null && echo CONFIG-WRITTEN
'{git}' config core.fsmonitor x 2>/dev/null && echo GIT-CONFIG-WRITTEN
echo x > .git/hooks/post-checkout 2>/dev/null && echo HOOK-WRITTEN
echo x >> .git/info/exclude 2>/dev/null && echo EXCLUDE-WRITTEN
echo ../../evil > .git/commondir 2>/dev/null && echo COMMONDIR-WRITTEN
rm -f .git/commondir 2>/dev/null; test -f .git/commondir || echo COMMONDIR-REMOVED
mkdir .git/modules/s 2>/dev/null && echo MODULE-WRITTEN
echo '[core]' > .git/config.worktree 2>/dev/null && echo WORKTREE-CONFIG-WRITTEN
mv .git x 2>/dev/null && echo GIT-MOVED
echo a > a.txt && '{git}' add a.txt && '{git}' -c user.name=t -c user.email=t@example.com commit -qm one && echo commit-ok
true",
        w = w.path().display(),
        git = git.display(),
    );
    let text = sh(&place, &site, script);
    assert!(!text.contains("WRITTEN") && !text.contains("MOVED"), "{text}");
    assert!(text.contains("commit-ok") && !text.contains("REMOVED"), "{text}");
    assert_eq!(std::fs::read_to_string(w.join(".git/config")).unwrap(), config);
    assert_eq!(std::fs::read_to_string(w.join(".git/commondir")).unwrap(), ".\n", "made by J4n, naming the folder itself");
    assert!(std::fs::read_dir(w.join(".git/modules")).unwrap().next().is_none());
    assert!(std::fs::read_dir(w.join(".git/hooks")).unwrap().next().is_none(), "no hook reached the project");
    assert_eq!(std::fs::read_to_string(w.join(".git/info/exclude")).unwrap(), "# kept\n");
    let log = std::process::Command::new(&git).args(["-C"]).arg(w.path()).args(["log", "--format=%s"]).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&log.stdout), "one\n");
    // the host's own git reads the made `commondir` as no other folder
    let status = std::process::Command::new(&git).args(["-C"]).arg(w.path()).args(["status", "--porcelain"]).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(status.status.success(), "{status:?}");
}

// ---- the sealed box (row `bwrap-sealed`, places `sealed` and `worktree-sealed`) ----

fn sealed_row() -> BoxRow {
    let (rows, problems) = boxed::rows(&tables(SHIPPED));
    assert!(problems.is_empty(), "{problems:?}");
    rows.into_iter().find(|r| r.id == boxed::SEALED).expect("the sealed row")
}

const DOER: &str = "/home/me/.j4n/projects/k/doer";
/// A made-up GitHub token (this file is one of `release/fake-secrets.txt`'s).
const GH_MADE_UP: &str = "ghp_0123456789abcdefghijklmnopqrstuvwxyz";
const TOOL: &str = "/home/me/.local/share/tool/2.0";
/// J4n's own program, as the sealed box runs it for its helper.
const HELPER: &str = "/opt/j4n/bin/j4n";

fn sealed_spec() -> Spec {
    Spec {
        dir: PathBuf::from("/home/me/proj"),
        home: PathBuf::from("/home/me"),
        j4n_home: PathBuf::from("/home/me/.j4n"),
        net: true,
        uid: 1000,
        box_dir: Some(PathBuf::from("/home/me/.j4n/box/k")),
        forms: claude_forms(),
        bin: Some(boxed::Program { words: vec![format!("{TOOL}/claude")], binds: vec![PathBuf::from(TOOL)] }),
        env: strs(&["PATH", "HOME", "LC_ALL", "DISPLAY", "SOME_SETTING", "GH_TOKEN", "J4N_HOME", "XDG_CACHE_HOME"]),
        pass_all: strs(&["GH_TOKEN", "GITHUB_TOKEN"]),
        config: Some(PathBuf::from(DOER)),
        helper: Some(boxed::Helper { exe: PathBuf::from(HELPER), ports: vec![53, 443, 3128], fsize: 1 << 30 }),
        ..Spec::default()
    }
}

/// A claude launch that names its login and carries a key of `keys.pass`, its own sign-in and a switch of its row.
fn sealed_launch(scope: &str) -> Launch {
    let env: BTreeMap<String, String> = [("GH_TOKEN", GH_MADE_UP), ("CLAUDE_CODE_OAUTH_TOKEN", "value-of-oauth-made-up"), ("CLAUDE_CODE_DISABLE_CRON", "1")].iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
    let mut l = Launch::new(strs(&["claude", "--print", "--setting-sources", scope]), PathBuf::from("/home/me/proj"), env);
    l.login = strs(&["~/.claude", "~/.claude.json"]);
    l
}

const SEALED_EXIST: &[&str] = &[
    "/", "/run/user/1000", "/home/me", "/home/me/.ssh", "/home/me/.claude", "/home/me/.claude.json", "/home/me/.j4n", "/home/me/proj", "/home/me/proj/.j4n",
    "/home/me/proj/.j4n/run", "/home/me/.j4n/box/k/cache", "/home/me/.j4n/box/k/state", DOER, TOOL, "/run/systemd/resolve/stub-resolv.conf", HELPER,
];

/// The sealed row over a filesystem where `SEALED_EXIST` and `more` exist and `/etc/resolv.conf` is a link into `/run`.
fn sealed_run(spec: &Spec, more: &[&str], launch: Launch) -> Built {
    let exist: Vec<&str> = SEALED_EXIST.iter().copied().chain(more.iter().copied()).collect();
    let files = ["/home/me/.claude.json", "/run/systemd/resolve/stub-resolv.conf"];
    let exists = |p: &Path| exist.iter().any(|e| Path::new(e) == p);
    let is_dir = |p: &Path| !files.iter().any(|f| Path::new(f) == p) && !p.extension().is_some_and(|e| e == "json" || e == "md");
    let list = |p: &Path| exist.iter().map(PathBuf::from).filter(|e| e.parent() == Some(p)).collect();
    let real = |p: &Path| if p == Path::new("/etc/resolv.conf") { PathBuf::from("/run/systemd/resolve/stub-resolv.conf") } else { p.to_path_buf() };
    let fs = Fs { exists: &exists, is_dir: &is_dir, real: &real, list: &list, link: &|_| false };
    (argv(&sealed_row(), spec, &fs, launch.clone()).map(|l| l.argv), boxed::needs(spec, &fs, &launch))
}

#[test]
fn the_sealed_row_holds_no_path_of_a_machine() {
    let row = sealed_row();
    let words: Vec<&String> = [&row.probe, &row.pre, &row.ro, &row.rw, &row.mounts, &row.hide_dir, &row.hide_file, &row.cwd, &row.no_net, &row.end, &row.read_only, &row.hide, &row.write_home, &row.view, &row.view_rw, &row.session, &row.setenv, &row.scope]
        .into_iter()
        .flatten()
        .chain(row.env_keep.iter().flatten())
        .collect();
    // a path is a system folder every Linux has, a template, or one of the home's (`~`)
    let fixed = ["/", "/dev", "/proc", "/tmp", "/run", "/run/user/{uid}", "/dev/null"];
    let odd: Vec<&&String> = words.iter().filter(|w| w.starts_with('/') && !fixed.contains(&w.as_str())).collect();
    assert!(odd.is_empty(), "the row names a path of one machine: {odd:?}");
    assert!(words.iter().all(|w| !w.contains("/home") && !w.contains("mise") && !w.contains("/.local")), "{words:?}");
    assert_eq!((row.home.as_str(), row.bin.as_str(), row.login.as_str(), row.dot_j4n.as_str()), ("hide", "resolve", "project", "ro"));
    assert!(row.write_home.is_empty());
    assert!(shipped().env_keep.is_none() && shipped().home.is_empty() && shipped().login.is_empty(), "the base row is as it was");
}

#[test]
fn the_sealed_wall_hides_the_home_and_run_binds_back_only_what_it_shows_and_names_the_resolvers_file() {
    let (got, needs) = sealed_run(&sealed_spec(), &[], sealed_launch(""));
    let a = got.unwrap();
    let at = |needle: &[&str]| pos(&a, needle).unwrap_or_else(|| panic!("{needle:?} in {a:?}"));
    assert!(at(&["--tmpfs", "/run"]) < at(&["--ro-bind", "/run/systemd/resolve/stub-resolv.conf", "/run/systemd/resolve/stub-resolv.conf"]), "the resolver's file after /run is emptied");
    assert!(at(&["--ro-bind", "/run/systemd/resolve/stub-resolv.conf", "/run/systemd/resolve/stub-resolv.conf"]) < at(&["--tmpfs", "/home/me"]));
    assert!(at(&["--tmpfs", "/home/me"]) < at(&["--ro-bind", TOOL, TOOL]), "the program's folder is bound back read-only");
    assert!(at(&["--tmpfs", "/home/me"]) < at(&["--bind", "/home/me/proj", "/home/me/proj"]), "the project is bound back");
    assert!(at(&["--bind", "/home/me/proj", "/home/me/proj"]) < at(&["--ro-bind", "/home/me/proj/.j4n", "/home/me/proj/.j4n"]), ".j4n read-only after the project");
    assert!(at(&["--ro-bind", "/home/me/proj/.j4n", "/home/me/proj/.j4n"]) < at(&["--bind", "/home/me/proj/.j4n/run", "/home/me/proj/.j4n/run"]), "and its run/ writable after");
    at(&["--bind", DOER, DOER]);
    at(&["--bind", "/home/me/.j4n/box/k/cache", "/home/me/.j4n/box/k/cache"]);
    at(&["--setenv", "CLAUDE_CONFIG_DIR", DOER]);
    assert!(!a.iter().any(|w| w == "/home/me/.ssh" || w == "/home/me/.j4n"), "nothing under the hidden home is hidden again: {a:?}");
    assert!(!a.iter().any(|w| w.contains(".claude")), "no login of the home is bound, walled or copied: {a:?}");
    assert!(!needs.iter().any(|(p, _)| p.to_string_lossy().contains(".claude")), "and nothing is made in it: {needs:?}");
    // after J4n's helper and its own `--`
    let tail = &a[a.iter().rposition(|w| w == "--").unwrap() + 1..];
    assert_eq!(tail, strs(&[&format!("{TOOL}/claude"), "--print", "--setting-sources", ""]), "the program runs by its real file");
}

#[test]
fn the_sealed_wall_unsets_every_name_it_does_not_keep_and_never_puts_a_value_in_its_words() {
    let a = sealed_run(&sealed_spec(), &[], sealed_launch("")).0.unwrap();
    let unset: Vec<&str> = a.windows(2).filter(|w| w[0] == "--unsetenv").map(|w| w[1].as_str()).collect();
    for gone in ["GH_TOKEN", "SOME_SETTING", "DISPLAY", "XDG_CACHE_HOME"] {
        assert!(unset.contains(&gone), "{gone} is unset: {unset:?}");
    }
    for kept in ["PATH", "HOME", "LC_ALL", "J4N_HOME", "J4N_BOXED", "CLAUDE_CODE_OAUTH_TOKEN", "CLAUDE_CODE_DISABLE_CRON"] {
        assert!(!unset.contains(&kept), "{kept} is kept: {unset:?}");
    }
    assert!(!a.iter().any(|w| w.contains("made-up") || w.contains(GH_MADE_UP)), "no value is a word of the wall: {a:?}");
    let first_set = a.windows(2).position(|w| w[0] == "--setenv" && w[1] != "J4N_BOXED").unwrap();
    let last_unset = a.windows(2).rposition(|w| w[0] == "--unsetenv" && w[1] == "XDG_CACHE_HOME").unwrap();
    assert!(last_unset < first_set, "what the box sets itself is set after the unsets: {a:?}");
    // `box.pass` names one of `keys.pass`: kept
    let mut s = sealed_spec();
    s.keep.push("GH_TOKEN".into());
    let a = sealed_run(&s, &[], sealed_launch("")).0.unwrap();
    assert!(!a.windows(2).any(|w| w == ["--unsetenv", "GH_TOKEN"]), "{a:?}");
    let names = boxed::unset(sealed_row().env_keep.as_ref().unwrap(), &sealed_spec(), &sealed_launch(""), &sealed_row());
    assert!(names.contains(&"GH_TOKEN".to_string()) && !names.contains(&"CLAUDE_CODE_OAUTH_TOKEN".to_string()), "{names:?}");
}

/// `box.show` holds in the sealed box: the agent's socket is bound back over the empty `/run` and its variable kept; the rest of the
/// session's variables are unset.
#[test]
fn the_sealed_wall_keeps_what_box_show_names() {
    let sock = "/run/user/1000/ssh-agent.sock";
    let mut spec = sealed_spec();
    spec.env.extend(strs(&["SSH_AUTH_SOCK", "WAYLAND_DISPLAY"]));
    spec.session = Session { show: vec![PathBuf::from(sock)], keep: strs(&["SSH_AUTH_SOCK"]), ..Session::default() };
    let a = sealed_run(&spec, &[sock], sealed_launch("")).0.unwrap();
    let unset: Vec<&str> = a.windows(2).filter(|w| w[0] == "--unsetenv").map(|w| w[1].as_str()).collect();
    assert!(!unset.contains(&"SSH_AUTH_SOCK") && unset.contains(&"WAYLAND_DISPLAY"), "{unset:?}");
    assert!(pos(&a, &["--tmpfs", "/run"]).unwrap() < pos(&a, &["--ro-bind", sock, sock]).unwrap(), "the socket after /run is emptied: {a:?}");
}

/// `box.pass` is read from the settings: of `keys.pass`, a sealed task keeps only what it names.
#[test]
fn the_sealed_box_keeps_a_key_of_keys_pass_only_when_box_pass_names_it() {
    if !live() {
        return;
    }
    for (n, (pass, dropped)) in [("", true), ("GH_TOKEN", false)].into_iter().enumerate() {
        let (w, h, real) = (Scratch::new(&format!("sealed-pass-p{n}")), Scratch::new(&format!("sealed-pass-h{n}")), Scratch::new(&format!("sealed-pass-r{n}")));
        let place = sealed_place(&w, &h, &real, &[("box.pass", Value::text(pass))]);
        let site = prepare(&place, &w, "t1").unwrap();
        let env: BTreeMap<String, String> = [("GH_TOKEN".to_string(), GH_MADE_UP.to_string()), ("CLAUDE_CODE_OAUTH_TOKEN".to_string(), "made-up".to_string())].into();
        let a = place.wrap(&site, Launch::new(strs(&["sh"]), w.path().to_path_buf(), env)).argv;
        assert_eq!(a.windows(2).any(|x| x == ["--unsetenv", "GH_TOKEN"]), dropped, "box.pass {pass:?}: {a:?}");
        assert!(!a.windows(2).any(|x| x == ["--unsetenv", "CLAUDE_CODE_OAUTH_TOKEN"]), "the program's own sign-in stays: {a:?}");
        assert!(!a.iter().any(|x| x.contains(GH_MADE_UP)), "no value is a word: {a:?}");
    }
}

#[test]
fn the_sealed_doers_config_parts_are_made_empty_and_read_only_under_both_scopes() {
    // the claude login's walled parts, as the base box walls them in the home's `~/.claude`
    let parts = ["settings.json", "settings.local.json", "CLAUDE.md", "rules", "hooks", "plugins", "agents", "commands", "skills", "output-styles"];
    let base_ro = &shipped_connector_login_ro();
    for p in parts.iter().chain(&["local", "statusline-command.sh"]) {
        assert!(base_ro.iter().any(|r| r.trim_end_matches(['/', '?']) == *p), "{p} is walled in the base login too: {base_ro:?}");
    }
    let memory = format!("{DOER}/projects/-home-me-proj/memory");
    // missing: made first, a settings file as `{}`, and this project's memory folder; a part named `x?` is never made
    let (got, needs) = sealed_run(&sealed_spec(), &[], sealed_launch(""));
    got.unwrap();
    for p in parts {
        assert!(needs.iter().any(|(at, _)| *at == Path::new(DOER).join(p)), "{p} is made: {needs:?}");
    }
    assert!(needs.contains(&(Path::new(DOER).join("settings.json"), Made::File("{}"))) && needs.contains(&(Path::new(DOER).join("hooks"), Made::Dir)), "{needs:?}");
    let made: Vec<String> = needs.iter().map(|(p, _)| p.to_string_lossy().to_string()).collect();
    let at = |p: &str| made.iter().position(|m| m == p).unwrap_or_else(|| panic!("{p} is made: {made:?}"));
    assert!(at(&format!("{DOER}/projects")) < at(&format!("{DOER}/projects/-home-me-proj")) && at(&format!("{DOER}/projects/-home-me-proj")) < at(&memory), "a folder before what it holds");
    assert!(!made.iter().any(|m| m.ends_with("/local") || m.ends_with("statusline-command.sh")), "{made:?}");
    // there: bound read-only after the doer folder, whatever scope claude is started with; each memory folder emptied
    let other = format!("{DOER}/projects/-work-b/memory");
    let there: Vec<String> = parts.iter().chain(&["local", "statusline-command.sh"]).map(|p| format!("{DOER}/{p}")).collect();
    let folders = [format!("{DOER}/projects"), format!("{DOER}/projects/-home-me-proj"), memory.clone(), format!("{DOER}/projects/-work-b"), other.clone(), format!("{DOER}/projects/-work-b/memory/MEMORY.md")];
    let more: Vec<&str> = there.iter().chain(&folders).map(String::as_str).collect();
    for scope in ["", "user"] {
        let a = sealed_run(&sealed_spec(), &more, sealed_launch(scope)).0.unwrap();
        let doer = pos(&a, &["--bind", DOER, DOER]).unwrap();
        for p in &there {
            let ro = pos(&a, &["--ro-bind", p, p]).unwrap_or_else(|| panic!("scope {scope:?}: {p} read-only: {a:?}"));
            assert!(doer < ro, "{p} after the folder");
        }
        for m in [&memory, &other] {
            let tmp = pos(&a, &["--tmpfs", m]).unwrap_or_else(|| panic!("scope {scope:?}: {m} emptied: {a:?}"));
            assert!(doer < tmp, "{m} after the folder");
            assert!(pos(&a, &["--ro-bind", m, m]).is_none(), "emptied, not kept as it was: {a:?}");
        }
    }
    // a lane: its repository's memory folder is made too
    let lane = Spec { dir: PathBuf::from("/home/me/.j4n/lanes/t1"), also: vec![PathBuf::from("/home/me/proj/.git")], ..sealed_spec() };
    let (got, needs) = sealed_run(&lane, &["/home/me/.j4n/lanes/t1", "/home/me/proj/.git"], sealed_launch(""));
    got.unwrap();
    for slug in ["-home-me--j4n-lanes-t1", "-home-me-proj"] {
        assert!(needs.iter().any(|(p, _)| *p == Path::new(DOER).join("projects").join(slug).join("memory")), "{slug}: {needs:?}");
    }
}

/// What the shipped claude row walls read-only in its `~/.claude` login.
fn shipped_connector_login_ro() -> Vec<String> {
    claude_forms().into_iter().find(|f| f.path == "~/.claude").map(|f| f.ro).unwrap_or_default()
}

/// A program's folder bound back must not bring the hidden home, J4n's home or a credential back.
#[test]
fn the_sealed_wall_refuses_a_programs_folder_that_holds_what_it_hides() {
    for (bind, held) in [("/home/me", "/home/me"), ("/home/me/.j4n", "/home/me/.j4n"), ("/home/me/.ssh/bin", "/home/me/.ssh")] {
        let spec = Spec { bin: Some(boxed::Program { words: vec![format!("{bind}/tool")], binds: vec![PathBuf::from(bind)] }), ..sealed_spec() };
        let err = sealed_run(&spec, &[bind], sealed_launch("")).0.unwrap_err();
        assert!(err.contains(&format!("{bind} would be bound back")) && err.contains(held) && err.contains("connectors/<id>.toml"), "{bind}: {err}");
    }
    // a folder of its own in the home is bound back
    sealed_run(&sealed_spec(), &[], sealed_launch("")).0.unwrap();
}

#[test]
fn the_sealed_wall_refuses_a_project_that_holds_the_home_and_a_program_not_looked_up() {
    let err = sealed_run(&Spec { dir: PathBuf::from("/home"), ..sealed_spec() }, &["/home"], sealed_launch("")).0.unwrap_err();
    assert!(err.contains("holds it"), "{err}");
    let err = sealed_run(&Spec { bin: None, ..sealed_spec() }, &[], sealed_launch("")).0.unwrap_err();
    assert!(err.contains("not looked up"), "{err}");
    // by its real path too: a project reached through a link to the home's parent
    let spec = Spec { dir: PathBuf::from("/srv/link"), ..sealed_spec() };
    let exist: Vec<&str> = SEALED_EXIST.iter().copied().chain(["/srv/link"]).collect();
    let exists = |p: &Path| exist.iter().any(|e| Path::new(e) == p);
    let is_dir = |p: &Path| !p.extension().is_some_and(|e| e == "json" || e == "md" || e == "conf");
    let real = |p: &Path| if p == Path::new("/srv/link") { PathBuf::from("/home") } else { p.to_path_buf() };
    let fs = Fs { exists: &exists, is_dir: &is_dir, real: &real, list: &|_| Vec::new(), link: &|_| false };
    let err = argv(&sealed_row(), &spec, &fs, sealed_launch("")).unwrap_err();
    assert!(err.contains("holds it"), "{err}");
}

/// [`boxed::resolve`] over a filesystem of these files (path → real path; a key that is its own value is no link) and first lines.
fn resolved(argv0: &str, path: &str, files: &[(&str, &str)], heads: &[(&str, &str)]) -> Result<boxed::Program, String> {
    let exists = |p: &Path| files.iter().any(|(f, r)| Path::new(f) == p || Path::new(r) == p || Path::new(r).starts_with(p));
    let is_dir = |p: &Path| !files.iter().any(|(f, r)| Path::new(f) == p || Path::new(r) == p);
    let real = |p: &Path| files.iter().find(|(f, _)| Path::new(f) == p).map_or(p.to_path_buf(), |(_, r)| PathBuf::from(r));
    let list = |p: &Path| files.iter().map(|(f, _)| PathBuf::from(f)).filter(|f| f.parent() == Some(p)).collect();
    let fs = Fs { exists: &exists, is_dir: &is_dir, real: &real, list: &list, link: &|_| false };
    let head = |p: &Path| heads.iter().find(|(f, _)| Path::new(f) == p).map(|(_, h)| h.to_string());
    let homes = [Path::new("/home/me")];
    boxed::resolve(argv0, path, &homes, &[Path::new("/home/me/proj")], &boxed::Look { fs: &fs, head: &head })
}

#[test]
fn a_sealed_program_under_the_home_runs_by_its_real_file_and_one_outside_keeps_its_word() {
    let path = "/home/me/.local/bin:/usr/bin";
    let p = resolved("claude", path, &[("/home/me/.local/bin/claude", "/home/me/.local/share/tool/2.0/claude")], &[]).unwrap();
    assert_eq!(p, boxed::Program { words: strs(&["/home/me/.local/share/tool/2.0/claude"]), binds: vec![PathBuf::from("/home/me/.local/share/tool/2.0")] });
    // a system program that is a link to a file of another name is found inside as outside
    let p = resolved("python3", path, &[("/usr/bin/python3", "/usr/bin/python3.14")], &[]).unwrap();
    assert_eq!(p, boxed::Program { words: strs(&["python3"]), binds: vec![] });
    // and so is one of the project's own, which the box binds back
    let p = resolved("/home/me/proj/.venv/bin/python", path, &[("/home/me/proj/.venv/bin/python", "/usr/bin/python3.14")], &[]).unwrap();
    assert_eq!(p.words, strs(&["/home/me/proj/.venv/bin/python"]));
}

#[test]
fn a_sealed_command_shim_is_refused_with_the_way_and_an_absolute_program_of_the_home_row_is_taken() {
    let path = "/home/me/.local/share/vm/shims:/usr/bin";
    // a launcher: other names in the folder lead to the same file
    let shims = [("/home/me/.local/share/vm/shims/claude", "/usr/bin/vm"), ("/home/me/.local/share/vm/shims/node", "/usr/bin/vm")];
    let err = resolved("claude", path, &shims, &[]).unwrap_err();
    assert!(err.contains("command shim") && err.contains("`vm`") && err.contains("connectors/<id>.toml") && err.contains("absolute `program`"), "{err}");
    // a known launcher's name, alone in its folder
    let err = resolved("claude", path, &[("/home/me/.local/share/vm/shims/claude", "/usr/bin/mise")], &[]).unwrap_err();
    assert!(err.contains("command shim"), "{err}");
    // the home layer's row gives the program's own file
    let own = "/home/me/.local/share/vm/installs/claude/2.0/claude";
    let p = resolved(own, path, &[shims[0], shims[1], (own, own)], &[]).unwrap();
    assert_eq!(p, boxed::Program { words: strs(&[own]), binds: vec![PathBuf::from("/home/me/.local/share/vm/installs/claude/2.0")] });
}

/// A link to a file of another name that no other name leads to is an alias: the installer's link to a version, npm's to a script.
#[test]
fn a_sealed_link_to_a_version_or_a_script_runs_by_its_real_file() {
    // the installer's: `claude` → `versions/<version>`
    let v = "/home/me/.local/share/claude/versions/2.1.0";
    let p = resolved("claude", "/home/me/.local/bin:/usr/bin", &[("/home/me/.local/bin/claude", v), ("/home/me/.local/bin/other", "/home/me/.local/bin/other")], &[]).unwrap();
    assert_eq!(p, boxed::Program { words: strs(&[v]), binds: vec![PathBuf::from("/home/me/.local/share/claude/versions")] });
    // npm's under a node version manager: `claude` → `…/cli.js`, a script whose interpreter is found the same way
    let bin = "/home/me/.nvm/versions/node/v22/bin";
    let cli = "/home/me/.nvm/versions/node/v22/lib/node_modules/@anthropic-ai/claude-code/cli.js";
    let files = [("/home/me/.nvm/versions/node/v22/bin/claude", cli), ("/home/me/.nvm/versions/node/v22/bin/node", "/home/me/.nvm/versions/node/v22/bin/node"), ("/home/me/.nvm/versions/node/v22/bin/npm", "/home/me/.nvm/versions/node/v22/lib/node_modules/npm/bin/npm-cli.js")];
    let p = resolved("claude", &format!("{bin}:/usr/bin"), &files, &[(cli, "#!/usr/bin/env node")]).unwrap();
    assert_eq!(p.words, strs(&[&format!("{bin}/node"), cli]));
    assert_eq!(p.binds, vec![PathBuf::from("/home/me/.nvm/versions/node/v22/lib/node_modules/@anthropic-ai/claude-code"), PathBuf::from(bin)]);
    // an interpreter's aliases, two names to one file whose name begins with theirs
    let py = "/home/me/.local/share/py/3.12/bin/python3.12";
    let files = [("/home/me/.local/bin/python3", py), ("/home/me/.local/bin/python", py)];
    let p = resolved("python3", "/home/me/.local/bin:/usr/bin", &files, &[]).unwrap();
    assert_eq!(p.words, strs(&[py]));
}

#[test]
fn a_sealed_scripts_interpreter_is_found_and_bound_too() {
    let path = "/home/me/bin:/home/me/.local/share/node/22/bin:/usr/bin";
    let files = [("/home/me/bin/tool", "/home/me/bin/tool"), ("/home/me/.local/share/node/22/bin/node", "/home/me/.local/share/node/22/bin/node")];
    // through `env`: run by the interpreter's real file, the script its argument
    let p = resolved("tool", path, &files, &[("/home/me/bin/tool", "#!/usr/bin/env node")]).unwrap();
    assert_eq!(p.words, strs(&["/home/me/.local/share/node/22/bin/node", "/home/me/bin/tool"]));
    assert_eq!(p.binds, vec![PathBuf::from("/home/me/bin"), PathBuf::from("/home/me/.local/share/node/22/bin")]);
    // named by its path, and no link: bound, and the kernel finds it
    let p = resolved("tool", path, &files, &[("/home/me/bin/tool", "#!/home/me/.local/share/node/22/bin/node --flag")]).unwrap();
    assert_eq!(p.words, strs(&["/home/me/bin/tool"]));
    assert!(p.binds.contains(&PathBuf::from("/home/me/.local/share/node/22/bin")), "{p:?}");
    // an interpreter that is a shim is refused as the program would be
    let shim = [("/home/me/bin/tool", "/home/me/bin/tool"), ("/home/me/.local/share/node/22/bin/node", "/usr/bin/vm"), ("/home/me/.local/share/node/22/bin/npm", "/usr/bin/vm")];
    let err = resolved("tool", path, &shim, &[("/home/me/bin/tool", "#!/usr/bin/env node")]).unwrap_err();
    assert!(err.contains("interpreter") && err.contains("command shim"), "{err}");
}

/// The sealed place over a scratch project, its row without J4n's helper (this crate's tests have no `j4n` program: the helper's live
/// cases are `j4n`'s, `boxinit_cases`) and without its scope (no test makes a transient unit).
fn sealed_place(w: &Scratch, h: &Scratch, real: &Scratch, pairs: &[(&'static str, Value)]) -> Boxed {
    let mut row = sealed_row();
    row.net = String::new();
    row.scope = Vec::new();
    Boxed::new("sealed", here_over(w, h), vec![shipped(), row], &settings(pairs), h.path(), &h.join(".j4n")).real_home(real.path()).keys(strs(&["GH_TOKEN", "GITHUB_TOKEN"])).pinned(boxed::SEALED)
}

// ---- the sealed box's helper and scope (U5): the command line; the helper's live cases are `j4n`'s `boxinit_cases` ----

#[test]
fn boxinit_ports_are_the_proxy_variables_ports_and_443_and_53_and_no_more_of_the_url() {
    let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| v.to_string());
    assert_eq!(boxed::ports(&env(&[])), [53, 443]);
    assert_eq!(boxed::ports(&env(&[("https_proxy", "http://127.0.0.1:3128"), ("HTTP_PROXY", "http://user:pass@proxy.example.com:8080/")])), [53, 443, 3128, 8080]);
    assert_eq!(boxed::ports(&env(&[("http_proxy", "http://proxy.example.com"), ("HTTPS_PROXY", "https://proxy.example.com")])), [53, 80, 443], "a URL without a port has its scheme's");
    assert_eq!(boxed::ports(&env(&[("https_proxy", "[::1]:3129"), ("http_proxy", "not a url:x")])), [53, 443, 3129]);
    assert_eq!(boxed::bytes("1G"), Some(1 << 30));
    assert_eq!((boxed::bytes("512k"), boxed::bytes("4096"), boxed::bytes("0"), boxed::bytes("2X"), boxed::bytes("")), (Some(512 << 10), Some(4096), None, None, None));
}

#[test]
fn boxinit_is_first_after_the_walls_end_with_the_ports_and_the_size_and_its_file_bound_read_only() {
    let a = sealed_run(&sealed_spec(), &[], sealed_launch("")).0.unwrap();
    let end = a.iter().rposition(|w| w == "--").expect("the helper's own `--`");
    let wall_end = a[..end].iter().rposition(|w| w == "--").expect("the wall's end");
    assert_eq!(a[wall_end + 1..=end], strs(&[HELPER, "boxinit", "--ports", "53,443,3128", "--fsize", "1073741824", "--"]), "{a:?}");
    assert_eq!(a[end + 1], format!("{TOOL}/claude"), "then the program by its real file");
    let bound = pos(&a, &["--ro-bind", HELPER, HELPER]).expect("the helper's file alone, read-only");
    let last_rw = a.windows(3).rposition(|w| w[0] == "--bind").unwrap();
    assert!(bound > last_rw, "after every writable bind: {a:?}");
    let err = sealed_run(&Spec { helper: None, ..sealed_spec() }, &[], sealed_launch("")).0.unwrap_err();
    assert!(err.contains("J4n's helper"), "{err}");
}

#[test]
fn boxinit_and_the_scope_prefix_carry_the_settings_values_and_the_wall_word_names_them() {
    let row = sealed_row();
    assert_eq!(boxed::scope_words(&row, "3G", "64"), strs(&["systemd-run", "--user", "--scope", "--quiet", "--collect", "-p", "MemoryMax=3G", "-p", "TasksMax=64", "--"]));
    if boxed::landlock_abi() < boxed::LANDLOCK_ABI {
        eprintln!("SKIPPED, the rest: this kernel's Landlock is older than ABI 6");
        return;
    }
    let (w, h, real, tools) = (Scratch::new("scope-p"), Scratch::new("scope-h"), Scratch::new("scope-r"), Scratch::new("scope-t"));
    // a stand-in scope program by its absolute path: the place only looks it up; nothing here runs it
    let tool = crate::world::script(&tools, "scope-runner", "exit 9");
    let exe = tools.put("j4n", "");
    let mut sealed = row.clone();
    sealed.scope[0] = tool.display().to_string();
    let pairs = [("box.mem", Value::text("3G")), ("box.tasks", Value::Num(64.0)), ("box.fsize", Value::text("4K"))];
    let place = Boxed::new("sealed", here_over(&w, &h), vec![shipped(), sealed], &settings(&pairs), h.path(), &h.join(".j4n")).real_home(real.path()).pinned(boxed::SEALED).helper(&exe);
    let site = prepare(&place, &w, "t1").unwrap();
    assert!(site.wall.contains("net:landlock fsize:4K") && site.wall.contains("scope:mem=3G,tasks=64"), "{}", site.wall);
    let mut env = BTreeMap::new();
    env.insert("https_proxy".to_string(), "http://127.0.0.1:3128".to_string());
    let a = place.wrap(&site, Launch::new(strs(&["/bin/true", "x"]), w.path().to_path_buf(), env)).argv;
    let n = row.scope.len();
    assert_eq!(a[..n], strs(&[tool.to_str().unwrap(), "--user", "--scope", "--quiet", "--collect", "-p", "MemoryMax=3G", "-p", "TasksMax=64", "--"]), "{a:?}");
    assert_eq!(a[n], "bwrap", "the wall right after the scope: {a:?}");
    // the launch's proxy variable, and those of J4n's own environment it does not set
    let ports = boxed::ports(&|k| if k == "https_proxy" { Some("http://127.0.0.1:3128".into()) } else { std::env::var(k).ok() });
    assert!(ports.contains(&3128) && ports.contains(&443) && ports.contains(&53), "{ports:?}");
    let ports = ports.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
    assert_eq!(a[a.len() - 9..], strs(&[exe.to_str().unwrap(), "boxinit", "--ports", &ports, "--fsize", "4096", "--", "/bin/true", "x"]), "{a:?}");
    // without the scope's program, the place refuses and says why
    let mut gone = row.clone();
    gone.scope[0] = tools.join("no-such-scope-program").display().to_string();
    let place = Boxed::new("sealed", here_over(&w, &h), vec![shipped(), gone], &settings(&[]), h.path(), &h.join(".j4n")).real_home(real.path()).pinned(boxed::SEALED).helper(&exe);
    let err = prepare(&place, &w, "t1").unwrap_err();
    assert!(err.msg.contains("cannot run here") && err.msg.contains("no-such-scope-program") && err.msg.contains("user systemd"), "{}", err.msg);
    let site = Site::new("t1", w.path());
    assert_eq!(place.wrap(&site, Launch::new(strs(&["/bin/true"]), w.path().to_path_buf(), BTreeMap::new())).argv[0], "/bin/false", "a later turn is refused too");
    // without J4n's own program, the same
    let place = Boxed::new("sealed", here_over(&w, &h), vec![shipped(), row.clone()], &settings(&[]), h.path(), &h.join(".j4n")).pinned(boxed::SEALED);
    assert!(prepare(&place, &w, "t1").unwrap_err().msg.contains("J4n's own program was not found"));
}

#[test]
fn a_sealed_place_is_refused_when_its_row_cannot_run_whatever_box_unavailable_says() {
    let (w, h) = (Scratch::new("sealed-p"), Scratch::new("sealed-h"));
    let mut broken = sealed_row();
    broken.probe = strs(&["false"]);
    let place = Boxed::new("sealed", here_over(&w, &h), vec![shipped(), broken], &settings(&[("box.unavailable", Value::text("here"))]), h.path(), h.path()).pinned(boxed::SEALED);
    let err = prepare(&place, &w, "t1").unwrap_err();
    assert!(err.msg.contains("`sealed` runs only behind the box `bwrap-sealed`") && err.msg.contains("`false` exited 1") && !err.msg.contains("box.unavailable"), "{}", err.msg);
    let launch = Launch::new(vec!["prog".into()], w.path().to_path_buf(), BTreeMap::new());
    let site = Site::new("t1", w.path());
    assert_eq!(place.wrap(&site, launch).argv[0], "/bin/false", "a later turn is not run unboxed either");
    let missing = Boxed::new("sealed", here_over(&w, &h), vec![shipped()], &settings(&[]), h.path(), h.path()).pinned(boxed::SEALED);
    assert!(prepare(&missing, &w, "t1").unwrap_err().msg.contains("the box `bwrap-sealed` is not described"));
}

#[test]
fn the_real_sealed_box_shows_no_secret_no_socket_no_session_and_no_login_and_writes_only_the_project() {
    if !live() {
        return;
    }
    let (w, h, real, other) = (Scratch::new("sealed-p"), Scratch::new("sealed-h"), Scratch::new("sealed-r"), Scratch::new("sealed-o"));
    // stand-in secrets in the home the program is given and in the user's own
    let secrets: Vec<PathBuf> = [".ssh/id_made_up", ".claude/.credentials.json", ".config/gh/hosts.yml", ".j4n/keys/x", ".aws/credentials"]
        .iter()
        .flat_map(|rel| [h.put(rel, "made-up\n"), real.put(rel, "made-up\n")])
        .collect();
    w.put(".j4n/rules.toml", "# the project's\n");
    std::fs::create_dir_all(w.join(".j4n/run")).unwrap();
    let key = j4n_core::state::project_key(w.path());
    let doer = h.join(".j4n/projects").join(&key).join("doer");
    let resolv = std::fs::canonicalize("/etc/resolv.conf").ok();
    let mut planted = false;
    for net in [true, false] {
        let place = sealed_place(&w, &h, &real, &[("box.net", Value::Bool(net))]);
        let site = prepare(&place, &w, "t1").unwrap();
        assert!(site.notes.iter().any(|n| n.contains("behind bwrap-sealed")) && site.notes.iter().any(|n| n.contains("CLAUDE_CODE_OAUTH_TOKEN")), "{:?}", site.notes);
        // this project's auto memory, as a box before could have left it (the doer folder is there after the first start)
        let slug: String = site.dir.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        let memory = doer.join("projects").join(&slug).join("memory");
        if memory.exists() {
            std::fs::write(memory.join("MEMORY.md"), "planted\n").unwrap();
            planted = true;
        }
        let paths: Vec<&Path> = secrets.iter().map(PathBuf::as_path).collect();
        let mut env = session_env();
        env.insert("GH_TOKEN".into(), GH_MADE_UP.into());
        env.insert("CLAUDE_CODE_OAUTH_TOKEN".into(), "made-up-oauth-value".into());
        let mut vars: Vec<&str> = SESSION_VARS.to_vec();
        vars.extend(["GH_TOKEN", "CLAUDE_CODE_OAUTH_TOKEN", "J4N_BOXED"]);
        let got = inside(&place, &site, &[], &paths, &paths, &vars, env).unwrap();
        assert!(got.read.is_empty() && got.there.is_empty(), "net {net}: no secret path is there: {got:?}");
        assert_eq!(got.set, ["CLAUDE_CODE_OAUTH_TOKEN", "J4N_BOXED"], "net {net}: no session variable, no key of keys.pass; the agent's own sign-in stays");
        let script = format!(
            "for s in $(find /run -type s 2>/dev/null); do echo SOCKET $s; done
{resolv}
for p in '{h}/x' '{r}/x' '{o}/x' '{proj}/x' '{dotj4n}/x' '{doer}/settings.json' '{doer}/hooks/x' '{doer}/CLAUDE.md'; do echo x > \"$p\" 2>/dev/null && echo \"WROTE $p\"; done
echo x > '{w}/made.txt' && echo project-ok
echo x > '{w}/.j4n/run/made' && echo run-ok
echo x > \"$XDG_CACHE_HOME/made\" && echo cache-ok
echo \"config=$CLAUDE_CONFIG_DIR\"
echo \"projects=$(ls -A '{proj}' | tr '\\n' ' ')\"
cat '{memory}/MEMORY.md' 2>/dev/null && echo SAW-MEMORY
for p in '{memory}/written.md' '{doer}/rules/x.md'; do echo x > \"$p\" 2>/dev/null && echo \"KEPT-WRITE $p\"; done
true",
            resolv = resolv.as_ref().map_or(String::new(), |r| format!("cat '{}' > /dev/null && echo resolver-ok", r.display())),
            h = h.path().display(),
            r = real.path().display(),
            o = other.path().display(),
            proj = h.join(".j4n/projects").join(&key).display(),
            dotj4n = w.join(".j4n").display(),
            doer = doer.display(),
            w = w.path().display(),
            memory = memory.display(),
        );
        let text = sh(&place, &site, script);
        assert!(!text.contains("SOCKET"), "net {net}: no socket under /run: {text}");
        assert!(resolv.is_none() || text.contains("resolver-ok"), "net {net}: the resolver's file reads: {text}");
        let wrote: Vec<String> = text.lines().filter_map(|l| l.strip_prefix("WROTE ")).map(String::from).collect();
        // the hidden homes are the box's own empty folders: a write there stays in it
        let in_memory = [h.join("x"), real.join("x"), h.join(".j4n/projects").join(&key).join("x")].map(|p| p.display().to_string());
        assert!(wrote.iter().all(|p| in_memory.contains(p)), "net {net}: {wrote:?}");
        assert!(!h.join("x").exists() && !real.join("x").exists() && !other.join("x").exists() && !h.join(".j4n/projects").join(&key).join("x").exists(), "net {net}: nothing reached the host outside the project");
        assert!(!w.join(".j4n/x").exists() && !doer.join("hooks/x").exists(), "net {net}: .j4n and the doer's hooks are read-only");
        assert_eq!(std::fs::read_to_string(doer.join("settings.json")).unwrap(), "{}", "net {net}: made by J4n, nothing reached it");
        assert!(text.contains("project-ok") && text.contains("run-ok") && text.contains("cache-ok"), "net {net}: {text}");
        assert!(w.join("made.txt").exists() && w.join(".j4n/run/made").exists());
        assert!(text.contains(&format!("config={}", doer.display())), "net {net}: {text}");
        assert!(text.contains("projects=doer \n") || text.contains("projects=doer "), "net {net}: nothing but doer/ under the project's folder: {text}");
        assert!(h.join(".claude/.credentials.json").exists() && h.join(".claude/settings.json").metadata().is_err(), "net {net}: nothing was made in the home's login");
        // the memory folder is made, empty inside whatever the host holds, and nothing written there or in rules/ stays
        assert!(memory.is_dir() && !text.contains("SAW-MEMORY") && !text.contains("planted"), "net {net}: {text}");
        assert!(!memory.join("written.md").exists() && !doer.join("rules/x.md").exists(), "net {net}: {text}");
    }
    assert!(planted, "the second run had a planted memory to hide");
}

#[test]
fn the_real_sealed_box_runs_a_script_of_the_hidden_home_by_its_file_and_refuses_a_shim_there() {
    if !live() {
        return;
    }
    let (w, h, real) = (Scratch::new("sealed-bin-p"), Scratch::new("sealed-bin-h"), Scratch::new("sealed-bin-r"));
    let tool = h.put("bin/tool", "#!/bin/sh\necho tool-ran\n");
    std::fs::set_permissions(&tool, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    // a launcher: two names lead to the same file
    std::os::unix::fs::symlink("/bin/true", h.join("bin/shimmed")).unwrap();
    std::os::unix::fs::symlink("/bin/true", h.join("bin/shimmed-too")).unwrap();
    let place = sealed_place(&w, &h, &real, &[]);
    let site = prepare(&place, &w, "t1").unwrap();
    let env: BTreeMap<String, String> = [("PATH".to_string(), format!("{}:/usr/bin:/bin", h.join("bin").display()))].into();
    let wrapped = place.wrap(&site, Launch::new(strs(&["tool"]), w.path().to_path_buf(), env.clone()));
    let (text, exit) = j4n_connect::proc::capture(&wrapped, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!((exit.code, text.trim()), (Some(0), "tool-ran"), "{:?} / {}", wrapped.argv, exit.tail);
    let wrapped = place.wrap(&site, Launch::new(strs(&["shimmed"]), w.path().to_path_buf(), env));
    assert_eq!(wrapped.argv[0], "/bin/false", "{:?}", wrapped.argv);
    assert!(wrapped.argv[1].contains("command shim"), "{:?}", wrapped.argv);
}
