//! The doer `check` (pack `code`'s `lane_check`): it runs the project's own
//! tests where the work was done, with a clock on it and a cleared environment, and says what they came to.
//!
//! Which command is the first `check` row, in the order of the ids, whose `files` exist in the folder and whose `needs` text is
//! there. A `*` in the last name of a path in `files` matches any run of characters (`test_*.py`); a row with `top` applies only in
//! the folder the check is given, never in a folder above a write that is looked in for a project. A row run in such a folder has its parent on
//! `PYTHONPATH` after its own value, so the tests of a package import it by its name.
//! The command is a program with its arguments as words, never a line given to a shell. It runs as `env -i …`, so the
//! machine's keys are not in its environment: only `PATH`, `HOME`, `LANG` and the names the row lets through.
//!
//! **The project's own interpreter**: a row whose `files` name the project's own tools (`.venv/bin/python`, `uv.lock`) sorts before the
//! row that uses the machine's `python3`, which under `env -i` never sees a virtual environment. A row with `if_found` applies only where its
//! program is on the `PATH`, so a `uv` row gives way to the next one when there is no `uv`; a relative program (`.venv/bin/python`) is the
//! folder's own and is found when the file is there. The environment stays cleared: no `VIRTUAL_ENV`, nothing of the operator's.
//!
//! **Pass, fail, and neither**: exit 0 is a pass; a failure is an error carrying the end of its output; a check that cannot run
//! here (the clock ran out, the program is not there, its output says so) is no evidence either way, and the task ends well
//! saying that, so a missing toolchain does not read as a red project. It ends with `RunEv::NotRun`, so that `task.settled` carries `not_run` and no
//! screen draws it as a tick.
//!
//! **Already green**: a check started for a task is given the lines that task ran with exit 0 after its last change
//! (`input.green`, from `task.settled.green`). When one of them ran the row's own command and its exit is that command's (`report::proves`: no pipe, `;` or `||` lets another exit stand for it) in the check's own folder (a line run in a folder below is no proof of the check at the top), the check passes on that
//! run and the command is not run a second time; the answer and a notice name the line that proved it.
//!
//! **The project's own script**: a row that runs one of the files it is found by (`05-script`: `./run_tests.sh` at the top of the folder,
//! before every runner's row) is the project's own way to run its suite, so a doer's green run of the script proves it. A check started for a
//! task is given the commit the task began at (`input.base`): a script the task added or changed since is passed over, and the next row
//! applies, as a changed script proves nothing of the work.
//!
//! **The mode**: the setting `check.mode` is `auto` (the rows above), `deploy` (the project is checked by deploying it: nothing runs here) or
//! `off`; under the last two every check the doer is given ends at once, not run, and says why. Before a command runs its task is told
//! which command, in which folder, from which row of which file. A row written to the operator's own folders while J4n runs is read
//! before the next check.

use crate::proc;
use j4n_core::doer::{Caps, Doer, Emit, Probe, Run, RunCtl, RunEv, StartCx};
use j4n_core::expr::Expr;
use j4n_core::place::Launch;
use j4n_core::table::{Kind, Problem, Tables};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

pub const ID: &str = "check";

/// How much of the end of the output is kept and shown.
const TAIL: usize = 4000;
/// The most output held while the check runs: its end.
const HELD: usize = 64 * 1024;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Needs {
    pub file: String,
    pub contains: String,
}

/// An entry of kind `check`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CheckRow {
    pub id: String,
    pub doc: Option<String>,
    pub files: Vec<String>,
    /// Files that must all be there as well as one of `files`: the project's own `.venv/bin/python`, its `uv.lock`.
    #[serde(default)]
    pub also: Vec<String>,
    pub needs: Option<Needs>,
    pub argv: Vec<String>,
    pub timeout: Option<String>,
    #[serde(default)]
    pub pass_env: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    #[serde(default)]
    pub unrunnable: Vec<String>,
    /// Run only when something names it (a chore of `offload`): never the check a folder has by default, and not one a plan item may name.
    #[serde(default)]
    pub named: bool,
    /// `false`: the check runs with the network cut where a box can cut it (place `box`), whatever `box.net` says.
    #[serde(default)]
    pub net: Option<bool>,
    /// The row applies only where its program is found: on the `PATH`, or, for a program named by a path, in the folder.
    #[serde(default)]
    pub if_found: bool,
    /// The row applies only in the folder the check is given (a worktree, the project), never in a folder above a write that the check looks for a project
    /// in: a pattern such as `test_*.py` marks the top of a folder of scripts, and a package inside a project has such files as well.
    #[serde(default)]
    pub top: bool,
}

impl Kind for CheckRow {
    const NAME: &'static str = "check";
}

/// What a check came to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    Fail(i32),
    /// Neither: why it could not run.
    Unrunnable(String),
}

/// `exit` and `out` of one run, judged. A failing exit whose output holds one of the row's words did not run: it was not the work
/// that was wrong.
pub fn judge(row: &CheckRow, code: Option<i32>, timed_out: bool, out: &str) -> Verdict {
    if timed_out {
        return Verdict::Unrunnable(format!("it did not finish in {}", crate::check::clock(row)));
    }
    match code {
        Some(0) => Verdict::Pass,
        Some(c @ (126 | 127)) => Verdict::Unrunnable(format!("the program could not be run (exit {c})")),
        Some(c) => {
            let lower = out.to_lowercase();
            match row.unrunnable.iter().find(|w| lower.contains(&w.to_lowercase())) {
                Some(w) => Verdict::Unrunnable(format!("its output says `{w}`")),
                None => Verdict::Fail(c),
            }
        }
        None => Verdict::Unrunnable("it was ended by a signal".into()),
    }
}

fn clock(row: &CheckRow) -> String {
    row.timeout.clone().unwrap_or_else(|| "10m".into())
}

/// The clock of a row in milliseconds: ten minutes when it names none that is more than zero.
pub fn timeout_ms(row: &CheckRow) -> u64 {
    row.timeout.as_deref().and_then(Expr::dur).filter(|ms| *ms > 0).unwrap_or(600_000)
}

/// The tail of `text`, whole characters.
fn tail(text: &str, max: usize) -> String {
    if text.len() <= max {
        return text.trim().to_string();
    }
    let mut cut = text.len() - max;
    while !text.is_char_boundary(cut) {
        cut += 1;
    }
    format!("…{}", text[cut..].trim())
}

/// Whether `name` names the row: its short name, or for a row that only a name runs, the first words of it (`lint` is `lint-cargo`).
fn is_named(r: &CheckRow, name: &str) -> bool {
    let id = short(&r.id);
    id == name || (r.named && !name.is_empty() && id.starts_with(&format!("{name}-")))
}

/// Whether the program of a row is there: a path in the folder, or a name on the `PATH` the check is run with.
fn found(row: &CheckRow, dir: &std::path::Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(program) = row.argv.first() else { return false };
    let runs = |p: std::path::PathBuf| p.metadata().is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0);
    if program.contains('/') {
        return runs(dir.join(program));
    }
    std::env::var("PATH").is_ok_and(|path| std::env::split_paths(&path).any(|d| runs(d.join(program))))
}

/// Whether a row runs one of the files it is found by: the project's own script (`./run_tests.sh`).
fn own_file(row: &CheckRow) -> bool {
    row.argv.first().map(|p| p.trim_start_matches("./")).is_some_and(|p| row.files.iter().any(|f| f == p))
}

/// A row that runs one of the files it is found by (the project's own test script, `./run_tests.sh`) checks the work only as the project had
/// it: where the check is given the commit its task began at (`base`), the file must be there at that commit and unchanged since, or the
/// row is passed over and the next one applies. A change of the script is no proof of the work; a check given no commit runs it as it is.
fn as_it_was(row: &CheckRow, dir: &std::path::Path, base: Option<&str>) -> bool {
    let Some(file) = row.argv.first().map(|p| p.trim_start_matches("./")) else { return true };
    let Some(base) = base.filter(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_hexdigit())) else { return true };
    if !own_file(row) {
        return true;
    }
    let git = |args: &[&str]| {
        let mut cmd = std::process::Command::new("git");
        crate::proc::scrub(&mut cmd);
        cmd.arg("-C").arg(dir).args(args).env("GIT_TERMINAL_PROMPT", "0").output().is_ok_and(|o| o.status.success())
    };
    git(&["cat-file", "-e", &format!("{base}:./{file}")]) && git(&["diff", "--quiet", "--no-ext-diff", base, "--", file])
}

/// A `*` matches any run of characters within one name.
fn glob(pattern: &str, name: &str) -> bool {
    match pattern.split_once('*') {
        None => pattern == name,
        Some((head, rest)) => name.strip_prefix(head).is_some_and(|tail| (0..=tail.len()).filter(|i| tail.is_char_boundary(*i)).any(|i| glob(rest, &tail[i..]))),
    }
}

/// Whether `file` of a row is in `dir`: the path itself, or, with a `*` in its last part, a name of that folder that the pattern matches.
pub fn present(dir: &std::path::Path, file: &str) -> bool {
    let (folder, last) = file.rsplit_once('/').map_or((dir.to_path_buf(), file), |(d, l)| (dir.join(d), l));
    if !last.contains('*') {
        return dir.join(file).exists();
    }
    std::fs::read_dir(folder).is_ok_and(|rd| rd.flatten().any(|e| e.file_name().to_str().is_some_and(|n| glob(last, n))))
}

/// A row's name: its id without the digits and dash that order it.
fn short(id: &str) -> String {
    id.trim_start_matches(|c: char| c.is_ascii_digit()).trim_start_matches('-').to_string()
}

/// The files of the folders a check row may be written to while J4n runs, as they are now.
type Stamp = Vec<(std::path::PathBuf, std::time::SystemTime, u64)>;

/// How the rows are read again: the tables as the files are now, and the folders whose files are watched.
struct Reload {
    fresh: Arc<dyn Fn() -> Tables + Send + Sync>,
    watch: Vec<std::path::PathBuf>,
    seen: Mutex<Stamp>,
}

/// The rows, and the layer and file each was read from (`home:checks/project.toml`).
#[derive(Default)]
struct Rows {
    list: Vec<CheckRow>,
    from: BTreeMap<String, String>,
}

/// What the project's notes say it is checked with, read when a check starts.
pub type HintOf = Arc<dyn Fn() -> Option<j4n_core::front::checkmode::Hint> + Send + Sync>;

pub struct Check {
    rows: RwLock<Rows>,
    settings: Option<j4n_core::setting::Live>,
    reload: Option<Reload>,
    hint: Option<HintOf>,
    /// Nobody is there to say how the project is checked: J4n's own rows run, and nothing is asked.
    headless: bool,
}

fn stamp(watch: &[std::path::PathBuf]) -> Stamp {
    let mut out: Stamp = watch.iter().flat_map(|d| std::fs::read_dir(d).into_iter().flatten().flatten()).filter_map(|e| e.metadata().ok().map(|m| (e.path(), m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len()))).collect();
    out.sort();
    out
}

impl Check {
    /// The rows of the Table, in the order of their ids. A row that cannot be used is a problem and no row.
    pub fn load(tables: &Tables) -> (Check, Vec<Problem>) {
        let (rows, problems) = Check::read(tables);
        (Check { rows: RwLock::new(rows), settings: None, reload: None, hint: None, headless: false }, problems)
    }

    /// The setting `check.mode` is read from `settings` at each start; without it the mode is `auto`.
    pub fn with_settings(mut self, settings: impl Into<j4n_core::setting::Live>) -> Check {
        self.settings = Some(settings.into());
        self
    }

    /// The rows are read again from `fresh` before a check starts when a file in one of `watch` changed since they were read.
    pub fn with_reload(mut self, fresh: Arc<dyn Fn() -> Tables + Send + Sync>, watch: Vec<std::path::PathBuf>) -> Check {
        let seen = Mutex::new(stamp(&watch));
        self.reload = Some(Reload { fresh, watch, seen });
        self
    }

    /// What the project's notes name as its check; `headless`: no one can be asked, so a check that differs runs J4n's own row.
    pub fn with_hint(mut self, hint: HintOf, headless: bool) -> Check {
        (self.hint, self.headless) = (Some(hint), headless);
        self
    }

    /// Why the check is not run: nobody set `check.mode` for this project or above the packs, no row of the operator's applies,
    /// and the command the notes name is not the one that would run. None when it may run.
    fn undecided(&self, row: Option<&CheckRow>, from: Option<&String>) -> Option<String> {
        if self.headless {
            return None;
        }
        let hint = (self.hint.as_ref()?)()?;
        let theirs = from.is_some_and(|f| f.starts_with("here:") || f.starts_with("home:"));
        // the notes' words in the row's, in order (`cargo test` is `cargo test --quiet`, `pytest` is `python3 -m pytest -q`): the same check
        let same = |r: &CheckRow| {
            let mut words = r.argv.iter();
            hint.argv.iter().all(|h| words.any(|w| w == h))
        };
        if theirs || row.is_some_and(same) {
            return None;
        }
        let tables = (self.reload.as_ref()?.fresh)();
        let set = [j4n_core::change::Where::User, j4n_core::change::Where::Home, j4n_core::change::Where::Session].into_iter().any(|w| tables.layer_entry(w, "setting", "check.mode").is_some());
        (!set).then(|| j4n_core::front::checkmode::undecided(&hint, row.map(|r| r.argv.join(" ")).as_deref()))
    }

    /// The rows as they are now: read again first when a watched file changed. A row that does not load leaves the rows as they were.
    fn now(&self) -> std::sync::RwLockReadGuard<'_, Rows> {
        if let Some(r) = &self.reload {
            let now = stamp(&r.watch);
            let mut seen = r.seen.lock().unwrap_or_else(|e| e.into_inner());
            if *seen != now {
                *seen = now;
                let (rows, problems) = Check::read(&(r.fresh)());
                if problems.is_empty() {
                    *self.rows.write().unwrap_or_else(|e| e.into_inner()) = rows;
                }
            }
        }
        self.rows.read().unwrap_or_else(|e| e.into_inner())
    }

    /// `auto`, `deploy` or `off`.
    fn mode(&self) -> String {
        self.settings.as_ref().map_or_else(|| "auto".into(), |s| s.word("check.mode", "auto"))
    }

    fn read(tables: &Tables) -> (Rows, Vec<Problem>) {
        let (mut rows, mut problems) = (Vec::new(), Vec::new());
        for id in tables.ids(CheckRow::NAME) {
            match tables.get::<CheckRow>(id) {
                Ok(row) => match row.timeout.as_deref().map(|t| (t, Expr::dur(t))) {
                    Some((t, None | Some(0))) => problems.push(Problem::refused(format!("check {id}"), format!("`timeout` is a duration more than zero, such as `10m`, not `{t}`"))),
                    _ if row.argv.is_empty() || row.files.is_empty() => problems.push(Problem::refused(format!("check {id}"), "`argv` and `files` have words")),
                    _ if row.files.iter().chain(&row.also).any(|f| f.rsplit_once('/').is_some_and(|(d, _)| d.contains('*'))) => problems.push(Problem::refused(format!("check {id}"), "a `*` matches within the last name of a path only")),
                    _ => rows.push(row),
                },
                Err(p) => problems.push(p),
            }
        }
        let from = rows.iter().filter_map(|r| tables.said_in(CheckRow::NAME, &r.id, "").map(|f| (r.id.clone(), f))).collect();
        (Rows { list: rows, from }, problems)
    }

    /// The check that applies to the folder.
    pub fn row_for(&self, dir: &std::path::Path) -> Option<CheckRow> {
        rows_in(&self.now().list, dir, true).find(|r| !r.named).cloned()
    }

    /// The layer and file a row was read from (`home:checks/project.toml`).
    pub fn from(&self, id: &str) -> Option<String> {
        self.now().from.get(id).cloned()
    }
}

/// The rows that apply in `dir`; `top`: it is the folder the check is given, not one found above a write.
fn rows_in<'a>(rows: &'a [CheckRow], dir: &'a std::path::Path, top: bool) -> impl Iterator<Item = &'a CheckRow> + 'a {
    rows.iter().filter(move |r| {
        (top || !r.top)
            && r.files.iter().any(|f| present(dir, f))
            && r.also.iter().all(|f| present(dir, f))
            && (!r.if_found || found(r, dir))
            && r.needs.as_ref().is_none_or(|n| std::fs::read_to_string(dir.join(&n.file)).is_ok_and(|t| t.contains(&n.contains)))
    })
}

impl Check {
    /// The folder a plan item's check runs in. The nearest folder at or above each of its `writes` (inside `root`) where a row applies,
    /// the first write that has one first; else `root`, as it was before. A path that leaves `root` is not looked at.
    fn project_dir(rows: &[CheckRow], root: &std::path::Path, writes: &[String]) -> std::path::PathBuf {
        for w in writes.iter().filter(|w| !w.starts_with('/') && !w.split('/').any(|c| c == "..")) {
            // a write that is a folder (`cli`, as a brief names the folder a chat makes) is looked in first, a file from its folder on
            let mut dir = root.join(w);
            if !dir.is_dir() {
                dir.pop();
            }
            while dir != root && dir.starts_with(root) {
                if rows_in(rows, &dir, false).next().is_some() {
                    return dir;
                }
                dir.pop();
            }
        }
        root.to_path_buf()
    }

    /// The names a plan item may give as its `check`: a row's id without its order digits (`1-cargo` is `cargo`).
    pub fn names(&self) -> Vec<String> {
        let mut names: Vec<String> = Vec::new();
        // the rows that name the project's own interpreter share the name of the row they come before
        for n in self.now().list.iter().filter(|r| !r.named).map(|r| short(&r.id)) {
            if !names.contains(&n) {
                names.push(n);
            }
        }
        names
    }

    /// The command line of each row a folder has by default, as a line of words: what a shell approval for one of the project's checks reads as.
    /// A row that runs one of the files it is found by (the project's own `./run_tests.sh`) is none: what that file does is the project's, and
    /// a task may have written it.
    pub fn lines(&self) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        for l in self.now().list.iter().filter(|r| !r.named && !own_file(r)).map(|r| r.argv.join(" ")) {
            if !lines.contains(&l) {
                lines.push(l);
            }
        }
        lines
    }

    /// The command as it is run: `env -i` with what the row lets through. `top`: `dir` is the folder the check is given.
    fn launch(&self, row: &CheckRow, cx: &StartCx, dir: std::path::PathBuf, top: bool) -> Launch {
        let mut argv: Vec<String> = vec!["env".into(), "-i".into()];
        let mut set = |k: &str, v: String| argv.push(format!("{k}={v}"));
        for (k, fallback) in [("PATH", "/usr/local/bin:/usr/bin:/bin"), ("HOME", "/"), ("LANG", "C.UTF-8")] {
            set(k, std::env::var(k).unwrap_or_else(|_| fallback.into()));
        }
        set("TERM", "dumb".into());
        for name in &row.pass_env {
            if let Ok(v) = std::env::var(name) {
                set(name, v);
            }
        }
        for (k, v) in &row.env {
            // a folder found above a write is a package its `tests` import by its own name (`from chess import pieces`): its parent, still inside the
            // folder the check is given, is on Python's path too
            set(k, if k == "PYTHONPATH" && !top { format!("{v}:..") } else { v.clone() });
        }
        argv.extend(row.argv.iter().cloned());
        cx.wrap(Launch { no_net: row.net == Some(false), ..Launch::new(argv, dir, BTreeMap::new()) })
    }
}

enum Msg {
    Ctl(RunCtl),
    Exit(proc::Exit),
}

struct CheckRun {
    tx: Sender<Msg>,
}

impl Run for CheckRun {
    fn ctl(&mut self, ctl: RunCtl) -> Result<(), Problem> {
        self.tx.send(Msg::Ctl(ctl)).map_err(|_| Problem::refused(ID, "the run is over"))
    }
}

impl Doer for Check {
    fn id(&self) -> &str {
        ID
    }

    fn probe(&self) -> Probe {
        Probe { installed: true, version: None, authed: true, detail: format!("{} checks described", self.now().list.len()) }
    }

    fn caps(&self) -> Caps {
        Caps::default()
    }

    fn code(&self) -> bool {
        true
    }

    fn start(&self, cx: StartCx) -> Result<Box<dyn Run>, Problem> {
        let (tx, rx) = mpsc::channel::<Msg>();
        let out = cx.out.clone();
        // the project is checked by deploying it, or not at all: nothing runs here, and the piece reads unproven
        let mode = self.mode();
        if mode != "auto" {
            let what = if mode == "deploy" { "checked by deploying (check.mode = deploy): nothing runs here".to_string() } else { "not checked here (check.mode = off): nothing runs".to_string() };
            not_run(out, what);
            return Ok(Box::new(CheckRun { tx }));
        }
        let rows = self.now();
        // a plan item names its check; the row of that name wins where it applies, else the first row that does
        let named = cx.spec.input.get("check").and_then(|c| c.as_str()).unwrap_or_default();
        let writes: Vec<String> = cx.spec.input.get("writes").and_then(|w| w.as_array()).into_iter().flatten().filter_map(|w| w.as_str().map(String::from)).collect();
        let dir = Check::project_dir(&rows.list, &cx.site.dir, &writes);
        // a chore says `strict`: the check it names, or none, and never the folder's tests in its place
        let strict = cx.spec.input.get("strict").and_then(|c| c.as_bool()).unwrap_or(false);
        // a row for the top of a folder applies in the folder the check is given only
        let top = dir == cx.site.dir;
        // a row that runs the project's own script applies only to the script as the task found it (`input.base`, the commit it began at)
        let base = cx.spec.input.get("base").and_then(|b| b.as_str());
        let rows_here = || rows_in(&rows.list, &dir, top).filter(|r| as_it_was(r, &dir, base));
        let found = rows_here().find(|r| is_named(r, named)).or_else(|| rows_here().find(|r| !r.named).filter(|_| !strict)).cloned();
        // the notes name another command and nobody said which is this project's: not run until a person picks
        if let Some(why) = (!strict).then(|| self.undecided(found.as_ref(), found.as_ref().and_then(|r| rows.from.get(&r.id)))).flatten() {
            not_run(out, why);
            return Ok(Box::new(CheckRun { tx }));
        }
        let Some(row) = found else {
            let dir = cx.site.dir.display().to_string();
            let what = if strict { format!("no `{named}` check applies in {dir}") } else { format!("no check applies in {dir}: none of the described projects is there") };
            not_run(out, what);
            return Ok(Box::new(CheckRun { tx }));
        };
        let from = rows.from.get(&row.id).map(|f| format!(", from {f}")).unwrap_or_default();
        // the task it checks already ran this command green after its last change (`input.green`): that run is the proof, and it is not run again
        let line = row.argv.join(" ");
        // where it runs, as the task's lines say it: a check in a folder below the task's is that `cd` and its command
        let at = match dir.strip_prefix(&cx.site.dir) {
            Ok(rel) if rel.as_os_str().is_empty() => line.clone(),
            Ok(rel) => format!("cd {} && {line}", rel.display()),
            Err(_) => format!("cd {} && {line}", dir.display()),
        };
        let green = cx.spec.input.get("green").and_then(|g| g.as_array()).into_iter().flatten().filter_map(|g| g.as_str());
        if let Some(ran) = green.into_iter().find(|g| j4n_core::report::proves(g, &at)).map(String::from) {
            let said = format!("`{line}` ({}): passed, not run again: the task ran `{ran}` with exit 0 after its last change", row.id);
            std::thread::spawn(move || {
                out.send(RunEv::Notice(format!("not run: `{ran}` already passed in the task after its last change (row {}{from})", row.id)));
                out.send(RunEv::End { answer: Some(said) });
            });
            return Ok(Box::new(CheckRun { tx }));
        }
        // what is about to run is said before it runs, not only after
        out.send(RunEv::Notice(format!("runs `{}` in {} (row {}{from})", row.argv.join(" "), dir.display(), row.id)));
        drop(rows);
        let launch = self.launch(&row, &cx, dir, top);
        let exit_tx = tx.clone();
        std::thread::spawn(move || run(&row, &launch, &rx, exit_tx, &out));
        Ok(Box::new(CheckRun { tx }))
    }
}

/// The check ends at once, not run, saying why.
fn not_run(out: Emit, what: String) {
    std::thread::spawn(move || {
        out.send(RunEv::NotRun(what.clone()));
        out.send(RunEv::End { answer: Some(what) });
    });
}

fn run(row: &CheckRow, launch: &Launch, rx: &mpsc::Receiver<Msg>, exit_tx: Sender<Msg>, out: &Emit) {
    let held = Arc::new(Mutex::new(String::new()));
    let sink = held.clone();
    let on_line = move |l: &str| {
        let mut s = sink.lock().unwrap_or_else(|e| e.into_inner());
        s.push_str(l);
        s.push('\n');
        // the end of the output is what says why a check failed: the beginning goes when there is too much
        if s.len() > 2 * HELD {
            let mut cut = s.len() - HELD;
            while !s.is_char_boundary(cut) {
                cut += 1;
            }
            s.drain(..cut);
        }
    };
    let (child, _) = match proc::spawn(launch, false, on_line, move |e| drop(exit_tx.send(Msg::Exit(e)))) {
        Ok(c) => c,
        Err(e) => {
            let said = format!("{}: not run — it could not be started ({e})", row.id);
            out.send(RunEv::NotRun(said.clone()));
            out.send(RunEv::End { answer: Some(said) });
            return;
        }
    };
    let (started, limit) = (Instant::now(), Duration::from_millis(timeout_ms(row)));
    let (mut timed_out, mut ended) = (false, None);
    while ended.is_none() {
        let left = limit.saturating_sub(started.elapsed());
        match rx.recv_timeout(left) {
            Ok(Msg::Exit(e)) => ended = Some(e),
            Ok(Msg::Ctl(RunCtl::Abort | RunCtl::Kill)) => {
                child.kill();
                return;
            }
            Ok(Msg::Ctl(_)) => {}
            Err(RecvTimeoutError::Timeout) => {
                timed_out = true;
                child.kill();
                // the end of the child still comes, and says how it went
                limit_is_over(rx, &mut ended);
            }
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
    let exit = ended.unwrap_or(proc::Exit { code: None, signal: None, tail: String::new(), killed: true, broken: false });
    let text = {
        let held = held.lock().unwrap_or_else(|e| e.into_inner());
        if exit.tail.trim().is_empty() { held.clone() } else { format!("{held}{}", exit.tail) }
    };
    let verdict = judge(row, exit.code, timed_out, &text);
    out.send(RunEv::Shell { cmd: row.argv.join(" "), out: tail(&text, TAIL), exit: exit.code.unwrap_or(-1) });
    match verdict {
        Verdict::Pass => out.send(RunEv::End { answer: Some(format!("`{}` ({}): passed", row.argv.join(" "), row.id)) }),
        Verdict::Unrunnable(why) => {
            out.send(RunEv::NotRun(why.clone()));
            out.send(RunEv::End { answer: Some(format!("`{}` ({}): not run — {why}; that is no evidence either way", row.argv.join(" "), row.id)) })
        }
        Verdict::Fail(code) => out.send(RunEv::Error(format!("{} check failed (exit {code}):\n{}", row.id, tail(&text, TAIL)))),
    };
}

/// After the clock ran out and the child was killed: wait for its end.
fn limit_is_over(rx: &mpsc::Receiver<Msg>, ended: &mut Option<proc::Exit>) {
    while let Ok(msg) = rx.recv_timeout(Duration::from_secs(10)) {
        if let Msg::Exit(e) = msg {
            *ended = Some(e);
            return;
        }
    }
}
