//! `j4n py` for an agent that has a shell of its own: the cells of a Claude, a pi or a codex doer reach
//! the task's kernel, the one the own agent's tool `py` uses, so both share its variables.
//!
//! - **The socket is the task's.** While a CLI doer runs, J4n listens on `<task folder>/.j4n/run/<task>.sock` (the folder is 0700, the
//!   socket 0600) and keeps a key, 128 random bits, in `<task>.key` (0600) beside it. A request names the task and gives the key; one that
//!   names another task or gives another key is refused before anything is read from it. The files go when the run is dropped, and a
//!   socket nobody listens on is swept at the next start.
//! - **A cell is a model's cell.** It goes through [`PyTools`] as the tool `py` does: one Gate call (`pyread` decides `read`, else
//!   `exec`), the same kernel in the same walls, the same `py.cell` event (with `via` = `j4n py`) and the same host calls (`kithost`).
//!   What the Gate asks or blocks is refused with its question: a shell has no one to answer it (a grant answers it ahead).
//! - **The doer is told** ([`Kitted`]): any doer that runs a program of its own is wrapped, and its first text of a session ends with the
//!   card `packs/kit/prompts/card-cli.txt`. Doers without a shell (models, HTTP) are given the tool `py` instead. The wrapper has a
//!   second, separate part: the text of an answer turn ends with the one sentence of `brief.plain_answer` when the core marked the turn, kit or no kit.
//! - **The doer finds `j4n`**: while the socket is open, the doer's PATH starts with `<task>.bin` beside the socket, a folder
//!   holding one link, `j4n`, to this J4n's own binary, so no install is needed and no other `j4n` (another version, another protocol)
//!   wins; and its environment says `J4N_IN_TASK=<the task's .j4n folder, canonical>`, which the binary reads to refuse the commands that
//!   would open that same Log, and no other.
//! - **The client** ([`ask`]) is what the command `j4n py` does: find the folder's socket, give the key, print the answer.
//! - **The app's terminal** ([`term`], `j4n term run|read`): while the desktop app is attached, the socket of a doer with a shell is open
//!   with the kit off too, and opens a tab of the operator's own terminals in the app for a command line, in the task's folder and behind
//!   the walls its doer's own shell has (`view`: a view the task made, walled as its programs are, in [`view_launch`]). The shell
//!   line that carries it is the doer's like any other, so the Gate asks about it; what a rule blocks is refused here as well. A doer reads
//!   back only the tabs its task opened, and never types into one.

use crate::kithost;
use crate::model::doer::action;
use j4n_core::front::desk::Desk;
use j4n_core::gate::{Gate, Verb, Verdict};
use j4n_drive::term::{Session, Terms, Until, YOU};
use crate::model::Call;
use crate::model::doer::Tools;
use crate::py::{self, PyTools};
use j4n_core::doer::{Caps, Doer, Emit, Probe, Run, RunCtl, RunEv, StartCx};
use j4n_core::gate::ReadOnly;
use j4n_core::place::{Launch, Place, Site};
use j4n_core::state;
use j4n_core::table::Problem;
use j4n_core::task::Mode;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// What an agent that has the socket is told (`packs/kit/prompts/card-cli.txt`; law 14 reads that file).
pub const CARD: &str = include_str!("../../../packs/kit/prompts/card-cli.txt");
/// Where the sockets of a folder's tasks are.
pub const RUN: &str = ".j4n/run";
const MAX_REQUEST: u64 = 4_000_000;
/// A socket path is at most 108 bytes; a longer one is reached through the folder's descriptor.
const SHORT: usize = 100;

fn fresh() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).map_err(|e| format!("no key could be made: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A path to `name` in `dir` that a socket can name, and the descriptor that keeps it good while it is used.
fn reach(dir: &Path, name: &str) -> std::io::Result<(PathBuf, Option<File>)> {
    let direct = dir.join(name);
    if direct.as_os_str().len() < SHORT {
        return Ok((direct, None));
    }
    let held = File::open(dir)?;
    Ok((PathBuf::from(format!("/proc/self/fd/{}/{name}", held.as_raw_fd())), Some(held)))
}

fn word(task: &str) -> bool {
    !task.is_empty() && task.len() <= 64 && task.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// What the app shows and the operator's terminals in it, for `j4n term`.
#[derive(Clone)]
pub struct DeskTerms {
    pub desk: Arc<Desk>,
    pub you: Arc<Terms>,
    /// The walls of a view a task made (`j4n term view`) round the place's own: the memory scope and the network cut.
    pub walls: j4n_drive::term::wall::Walls,
    /// The sealed box the view of a task that runs unwalled (`here`, a worktree) is put in, set once the places are made. Unset (J4n
    /// has no box rows): such a view has the memory scope and the network cut alone.
    pub seal: Arc<std::sync::OnceLock<Arc<dyn Place>>>,
    /// The views of each task that are open or starting: when a task's last one ends, what the sealed box made for them (the covers of
    /// its secret files) is let go, as no settle of the task reaches the sealed box.
    pub views: Arc<Mutex<HashMap<String, usize>>>,
}

impl DeskTerms {
    /// One view of `task` ended, or did not start.
    fn view_ended(&self, task: &str) {
        let mut open = self.views.lock().unwrap_or_else(|e| e.into_inner());
        let left = open.get_mut(task).map(|n| {
            *n = n.saturating_sub(1);
            *n
        });
        if left == Some(0) {
            open.remove(task);
            if let Some(seal) = self.seal.get() {
                seal.let_go(task);
            }
        }
    }
}

/// The most lines of a tab's screen `j4n term` prints.
const TERM_LINES: usize = 30;

/// What a task's socket answers with: the task, its key, and the place its cells run in.
struct Serving {
    /// The kit's kernel; none: the kit is off and the socket serves `j4n term` only.
    py: Option<Arc<PyTools>>,
    desk: Option<DeskTerms>,
    gate: Option<Gate>,
    doer: String,
    /// The tabs this task opened, by name and start: only they are read back.
    opened: Mutex<Vec<(String, u64)>>,
    task: String,
    key: String,
    site: Site,
    read_only: ReadOnly,
    /// The kernel's launch as the place's walls make it (made once, when the run began).
    ready: Option<Launch>,
    /// The place's walls, for a program a tool of the bridge runs: a copy of the run's start that outlives it.
    walls: StartCx,
    out: Emit,
}

impl Serving {
    /// [`Serving::answer`] for a client that may go away while its cell runs: `gone` is set then, and the cell gets no further call.
    fn answer_held(&self, line: &str, gone: Arc<AtomicBool>) -> Json {
        let refuse = |why: &str| json!({ "ok": false, "error": why });
        let Ok(req) = serde_json::from_str::<Json>(line) else { return refuse("that is not a request") };
        if req["task"].as_str() != Some(&self.task) || req["key"].as_str() != Some(&self.key) {
            return refuse("this socket is another task's: the task and its key must be the ones it was opened with");
        }
        if let Some(t) = req.get("term") {
            return self.term(t);
        }
        let (Some(py), Some(ready)) = (&self.py, &self.ready) else { return refuse("j4n py works while the setting kit.mode is on") };
        let code = req["code"].as_str().unwrap_or_default();
        let call = Call { id: "j4n-py".into(), name: "py".into(), args: json!({ "code": code, "timeout": req["timeout"] }), bad: None };
        if let Some(held) = py.gate(&call, &self.task, &self.site, self.read_only) {
            return refuse(&format!("not run: the Gate does not let this through ({}), and a shell has no one to answer it; grant it ahead", held.question));
        }
        let kernel = py.kernel(&self.site);
        let out = py.run_held(&call, &self.site, &|l| if l == kernel { ready.clone() } else { self.walls.wrap(l) }, gone);
        if !out.changed.is_empty() {
            self.out.send(RunEv::Changed(out.changed.clone()));
        }
        if let Some(mut cell) = out.py {
            cell["via"] = json!("j4n py");
            if let Some(m) = kithost::spend(&cell) {
                self.out.send(RunEv::Metrics(m));
            }
            self.out.send(RunEv::Py(cell));
        }
        json!({ "ok": !out.error, "text": out.text })
    }

    /// `j4n term`: `run` opens a tab of the operator's terminals in the app for a command line, in this task's folder; `view` opens one
    /// for a program the task made to show the operator something, walled as the task's own terminal programs are (the place's walls
    /// with no network, then a memory scope and the network cut); `read` shows the screen of a tab this task opened. Only while the app
    /// is attached, and never in a turn that only reads.
    fn term(&self, t: &Json) -> Json {
        let refuse = |why: String| json!({ "ok": false, "error": why });
        let Some(d) = self.desk.as_ref().filter(|d| d.desk.attached()) else {
            return refuse("no app is attached to J4n now, so nobody would see a terminal: run the program in your own shell".into());
        };
        let opened = || self.opened.lock().unwrap_or_else(|e| e.into_inner());
        let verb = t["do"].as_str().unwrap_or_default();
        match verb {
            "run" | "view" => {
                if self.read_only != ReadOnly::No {
                    return refuse("this turn only reads: it starts no program".into());
                }
                let line = t["line"].as_str().unwrap_or_default().trim();
                // the line runs on the operator's yes to the shell line that carries it; what a rule blocks is not run, whatever was said
                if let Some(Verdict::Block { why, .. }) = self.gate.as_ref().map(|g| g.check(&action(&self.doer, Verb::Shell, line, &self.task, &self.site, self.read_only))) {
                    return refuse(format!("not run: the Gate blocks `{line}` ({why})"));
                }
                let started = if verb == "run" { self.run(d, line) } else { self.view(d, line) };
                match started {
                    Ok(s) => {
                        opened().push((s.name.clone(), s.born));
                        let (screen, _) = s.wait(&Until::Idle(Duration::from_millis(500)), Duration::from_secs(3));
                        json!({ "ok": true, "text": format!("opened tab {} of the app's Terminal panel, the operator sees it: {}\n{}", s.name, s.title(), shown(&s, &screen.rows)) })
                    }
                    Err(why) => refuse(why),
                }
            }
            "read" => {
                let id = t["id"].as_str().unwrap_or_default();
                let name = id.rsplit('/').next().unwrap_or(id);
                let s = d.you.get(YOU, name).filter(|s| opened().contains(&(s.name.clone(), s.born)));
                match s {
                    Some(s) => json!({ "ok": true, "text": format!("tab {}: {}\n{}", s.name, s.title(), shown(&s, &s.screen().rows)) }),
                    None => refuse(format!("`{id}` is no tab this task opened that is still there")),
                }
            }
            other => refuse(format!("`{other}` is no terminal request: run, view or read")),
        }
    }

    /// A line run where the operator sees it, behind the walls the doer's own shell has (the tool `run`): the place's, so a boxed task's
    /// line runs in its box, the project writable and the network as the task has it; a task that runs unwalled runs it unwalled.
    fn run(&self, d: &DeskTerms, line: &str) -> Result<Arc<Session>, String> {
        let cwd = self.site.dir.clone();
        d.you.run_walled(line, cwd.clone(), &|argv| {
            let placed = self.walls.wrap(Launch::new(argv, cwd.clone(), Default::default()));
            refused(&placed)?;
            Ok((placed.argv, placed.env.into_iter().collect()))
        })
    }

    /// A view this task made, walled as [`view_launch`] says, in a tab of the operator's.
    fn view(&self, d: &DeskTerms, line: &str) -> Result<Arc<Session>, String> {
        let task = self.site.task.clone();
        *d.views.lock().unwrap_or_else(|e| e.into_inner()).entry(task.clone()).or_default() += 1;
        let started = view_launch(&|l| self.walls.wrap(l), d.seal.get(), &d.walls, &self.site, line).and_then(|(argv, launched, env)| d.you.view(argv, launched, self.site.dir.clone(), env));
        match &started {
            Ok(s) => {
                let (s, d) = (s.clone(), d.clone());
                // looked at, not waited on: a wait would count as use and keep an idle tab from being let go
                std::thread::spawn(move || {
                    while s.exited().is_none() {
                        std::thread::sleep(Duration::from_millis(500));
                    }
                    d.view_ended(&task);
                });
            }
            Err(_) => d.view_ended(&task),
        }
        started
    }

    fn handle(&self, stream: UnixStream) {
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
        let mut line = String::new();
        if BufReader::new((&stream).take(MAX_REQUEST)).read_line(&mut line).is_err() {
            return;
        }
        // the client waits for its answer and sends nothing more: a read that ends means it went away
        let (gone, done) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        if let Ok(mut watch) = stream.try_clone() {
            let (gone, done) = (gone.clone(), done.clone());
            let _ = watch.set_read_timeout(Some(Duration::from_millis(200)));
            std::thread::spawn(move || {
                let mut b = [0u8; 64];
                while !done.load(Ordering::SeqCst) {
                    match watch.read(&mut b) {
                        Ok(0) => {
                            gone.store(true, Ordering::SeqCst);
                            break;
                        }
                        Ok(_) => {}
                        Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => {}
                        Err(_) => {
                            gone.store(true, Ordering::SeqCst);
                            break;
                        }
                    }
                }
            });
        }
        let reply = self.answer_held(&line, gone);
        done.store(true, Ordering::SeqCst);
        let _ = writeln!(&stream, "{reply}");
    }
}

/// How a view a task made (`j4n term view LINE`) starts, as the drive tool starts a task's program: `place` (the task's place's walls)
/// asked for no network (a box cuts it itself; a task that runs unwalled gets `seal`, the sealed box), then the memory scope and, where
/// the place cut nothing, the network cut of `walls`; the task's environment, not the operator's. The argv a picker names, the argv that
/// starts it, its environment.
#[allow(clippy::type_complexity)]
pub fn view_launch(place: &dyn Fn(Launch) -> Launch, seal: Option<&Arc<dyn Place>>, walls: &j4n_drive::term::wall::Walls, site: &Site, line: &str) -> Result<(Vec<String>, Vec<String>, Vec<(String, String)>), String> {
    if line.is_empty() {
        return Err("no command line to run".into());
    }
    let argv: Vec<String> = vec!["/bin/sh".into(), "-c".into(), line.into()];
    let launch = Launch { no_net: true, ..Launch::new(argv.clone(), site.dir.clone(), Default::default()) };
    let mut placed = place(launch.clone());
    if placed.argv == argv
        && let Some(seal) = seal
    {
        placed = seal.wrap(site, launch);
    }
    refused(&placed)?;
    let (launched, more) = crate::drivetool::walled(&placed, &argv, walls)?;
    let mut env = crate::drivetool::child_env(site);
    env.extend(more);
    Ok((argv, launched, env))
}

/// Why a launch the place's walls made does not run: a wall that cannot be put up here gives `/bin/false` with its reason.
fn refused(placed: &Launch) -> Result<(), String> {
    match placed.argv.as_slice() {
        [f, why, ..] if f == "/bin/false" => Err(format!("not started: {}", why.trim_start_matches("j4n: "))),
        _ => Ok(()),
    }
}

/// A tab's screen as `j4n term` prints it: its rows without the empty ones at the end, at most [`TERM_LINES`], and whether it ended.
fn shown(s: &Session, rows: &[String]) -> String {
    let rows: Vec<&str> = rows.iter().map(|r| r.trim_end()).collect();
    let (from, to) = (rows.iter().position(|r| !r.is_empty()).unwrap_or(0), rows.iter().rposition(|r| !r.is_empty()).map_or(0, |i| i + 1));
    let mut out = rows[from..to.max(from)].iter().take(TERM_LINES).copied().collect::<Vec<_>>().join("\n");
    if let Some(code) = s.exited() {
        out.push_str(&format!("\n(the program ended: exit {code})"));
    }
    out
}

/// Set in the environment of a doer while its task has a socket, to the `.j4n` folder of the task (canonical): a command run in the folder
/// whose `.j4n` is that one would open the Log the running J4n holds; a command in any other folder opens its own.
pub const IN_TASK: &str = "J4N_IN_TASK";

/// An open socket; the files go with it.
pub struct Socket {
    dir: PathBuf,
    task: String,
    /// The folder with the link `j4n` the doer's PATH starts with.
    bin: PathBuf,
    stop: Arc<AtomicBool>,
}

impl Drop for Socket {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        for ext in ["sock", "key"] {
            let _ = fs::remove_file(self.dir.join(format!("{}.{ext}", self.task)));
        }
        let _ = fs::remove_dir_all(&self.bin);
    }
}

/// The sockets nobody listens on, left by a J4n that ended badly.
fn sweep(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        if path.extension().is_some_and(|x| x == "sock") && UnixStream::connect(&path).is_err() {
            let _ = fs::remove_file(&path);
            let _ = fs::remove_file(path.with_extension("key"));
            // its binary too, a copy of the build when the build was gone
            let _ = fs::remove_dir_all(path.with_extension("bin"));
        }
    }
}

/// A folder of the task's with one file in it, `j4n`, the binary that is running: a hard link to the file it was started from, so a build
/// that replaces or removes that file while the task runs leaves this one as it was. Where a hard link cannot be made (another filesystem,
/// a binary the user does not own), a symbolic one: a copy of the whole binary for every task would cost more than the rebuild it guards.
/// When that file is gone already, a copy of the process's own image, which no other process may read once J4n is not dumpable. The folder, not the binary's own, so nothing else that sits beside the binary is exposed.
fn link_bin(dir: &Path, task: &str) -> Result<PathBuf, String> {
    let bin = dir.join(format!("{task}.bin"));
    let _ = fs::remove_dir_all(&bin);
    let to = bin.join("j4n");
    let made = state::private_dir(&bin).and_then(|()| match std::env::current_exe().ok().filter(|p| p.is_file()) {
        Some(exe) => fs::hard_link(&exe, &to).or_else(|_| std::os::unix::fs::symlink(&exe, &to)),
        None => copy_bin(Path::new("/proc/self/exe"), &to),
    });
    made.map_err(|e| format!("{}: {e}", bin.display()))?;
    Ok(bin)
}

fn copy_bin(from: &Path, to: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    fs::copy(from, to)?;
    fs::set_permissions(to, fs::Permissions::from_mode(0o700))
}

fn open(py: Option<&Arc<PyTools>>, (desk, gate): (Option<DeskTerms>, Option<Gate>), cx: &StartCx) -> Result<Socket, String> {
    let (task, site) = (cx.task.clone(), cx.site.clone());
    if !word(&task) {
        return Err(format!("`{task}` cannot name a socket"));
    }
    let dir = site.dir.join(RUN);
    state::ensure_root(&site.dir.join(".j4n"), true).and_then(|()| state::private_dir(&dir)).map_err(|e| format!("{}: {e}", dir.display()))?;
    sweep(&dir);
    let key = fresh()?;
    let key_file = dir.join(format!("{task}.key"));
    drop(fs::remove_file(&key_file));
    // made 0600, never narrowed after: no moment exists in which it is readable by others
    let made = fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(&key_file);
    made.and_then(|mut f| f.write_all(key.as_bytes())).map_err(|e| format!("{}: {e}", key_file.display()))?;
    let name = format!("{task}.sock");
    drop(fs::remove_file(dir.join(&name)));
    let (path, held) = reach(&dir, &name).map_err(|e| e.to_string())?;
    let listener = UnixListener::bind(&path).map_err(|e| format!("{}: {e}", dir.join(&name).display()))?;
    drop(held);
    fs::set_permissions(dir.join(&name), fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let read_only = if cx.spec.tune.mode == Mode::Read { ReadOnly::Explicit } else { ReadOnly::No };
    let ready = py.map(|p| cx.wrap(p.kernel(&site)));
    let serving = Arc::new(Serving { py: py.cloned(), desk, gate, doer: cx.spec.doer.clone(), opened: Mutex::default(), task: task.clone(), key, ready, walls: cx.nested("", cx.out.clone()), site, read_only, out: cx.out.clone() });
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    std::thread::spawn(move || {
        while !flag.load(Ordering::SeqCst) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let me = serving.clone();
                    std::thread::spawn(move || me.handle(stream));
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
    });
    let bin = link_bin(&dir, &task)?;
    Ok(Socket { dir, task, bin, stop })
}

/// One request to the socket of `name` in `dir`, as the client of any task would send it.
pub fn send(dir: &Path, name: &str, req: &Json, wait: Duration) -> Result<Json, String> {
    if !word(name) {
        return Err(format!("`{name}` is not a task"));
    }
    let (path, held) = reach(dir, &format!("{name}.sock")).map_err(|e| e.to_string())?;
    let stream = UnixStream::connect(&path).map_err(|e| format!("task {name} has no kernel socket here ({e})"))?;
    drop(held);
    stream.set_read_timeout(Some(wait)).map_err(|e| e.to_string())?;
    writeln!(&stream, "{req}").map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).map_err(|e| format!("no answer: {e}"))?;
    serde_json::from_str(&line).map_err(|_| "the answer could not be read".into())
}

/// `j4n py`: run `code` in the kernel of the task whose socket is in `from` or above it. `task` names it when the folder has several.
/// `(ok, text)`: whether the cell ran without an error, and what to print.
pub fn ask(from: &Path, task: Option<&str>, code: &str, timeout: Option<u64>) -> Result<(bool, String), String> {
    let secs = timeout.unwrap_or(60);
    request(from, task, json!({ "code": code, "timeout": secs }), Duration::from_secs(secs.min(600) + 60))
}

/// `j4n term run|read`: `req` is `{"do": "run", "line": …}` or `{"do": "read", "id": …}`, to the socket of the task in `from` or above it.
pub fn term(from: &Path, task: Option<&str>, req: Json) -> Result<(bool, String), String> {
    request(from, task, json!({ "term": req }), Duration::from_secs(30))
}

/// One request to the socket of the task in `from` or above it, the task and its key added: `(ok, text)`.
fn request(from: &Path, task: Option<&str>, mut req: Json, wait: Duration) -> Result<(bool, String), String> {
    let dir = from.ancestors().map(|a| a.join(RUN)).find(|d| d.is_dir()).ok_or("no task here has a socket: j4n py and j4n term work inside a task of a doer that J4n started (j4n py while the setting kit.mode is on, j4n term while the app is attached)")?;
    let mut tasks: Vec<String> = fs::read_dir(&dir).map_err(|e| e.to_string())?.flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".sock").map(String::from)).collect();
    tasks.sort();
    let task = match (task, tasks.as_slice()) {
        (Some(t), _) => t.to_string(),
        (None, [one]) => one.clone(),
        (None, []) => return Err("no task here has a kernel socket open".into()),
        (None, many) => return Err(format!("more than one task has a kernel here ({}): say which with --task", many.join(", "))),
    };
    let key = fs::read_to_string(dir.join(format!("{task}.key"))).map_err(|e| format!("the key of task {task} cannot be read: {e}"))?;
    (req["task"], req["key"]) = (json!(task), json!(key.trim()));
    let a = send(&dir, &task, &req, wait)?;
    match a["ok"].as_bool() {
        Some(ok) if a["text"].is_string() => Ok((ok, a["text"].as_str().unwrap_or_default().to_string())),
        _ => Err(a["error"].as_str().unwrap_or("the answer was not one").to_string()),
    }
}

/// A doer that runs a program of its own, told about the kit and given the task's socket while it runs.
pub struct Kitted {
    inner: Arc<dyn Doer>,
    /// The kit; none: the wrapper only carries the sentence of `brief.plain_answer` (the kit is off).
    py: Option<Arc<PyTools>>,
    /// Whether the doer has a shell (the socket and the card of `j4n py`); a model has the tool `py` and its card is in its system text.
    socket: bool,
    /// Whether it runs a program of its own: it is given the socket for `j4n term` while the app is attached, kit or no kit.
    shell: bool,
    desk: Option<DeskTerms>,
    gate: Option<Gate>,
}

impl Kitted {
    pub fn new(inner: Arc<dyn Doer>, py: Arc<PyTools>) -> Kitted {
        Kitted { inner, py: Some(py), socket: true, shell: true, desk: None, gate: None }
    }

    /// A doer that runs a program, with no kit: its answer turns can still be asked for words.
    pub fn plain(inner: Arc<dyn Doer>) -> Kitted {
        Kitted { inner, py: None, socket: false, shell: true, desk: None, gate: None }
    }

    /// A model that is given the tool `py`: told nothing but the offer line, after the goal of its first text.
    /// The app's terminals for `j4n term`, and the Gate that refuses what a rule blocks there.
    pub fn with_desk(mut self, desk: Option<DeskTerms>, gate: Option<Gate>) -> Kitted {
        (self.desk, self.gate) = (desk, gate);
        self
    }

    pub fn offering(inner: Arc<dyn Doer>, py: Arc<PyTools>) -> Kitted {
        Kitted { inner, py: Some(py), socket: false, shell: false, desk: None, gate: None }
    }
}

struct Kept {
    run: Box<dyn Run>,
    _socket: Option<Socket>,
}

impl Run for Kept {
    fn ctl(&mut self, ctl: RunCtl) -> Result<(), Problem> {
        self.run.ctl(ctl)
    }
}

impl Doer for Kitted {
    fn id(&self) -> &str {
        self.inner.id()
    }

    fn probe(&self) -> Probe {
        self.inner.probe()
    }

    fn caps(&self) -> Caps {
        self.inner.caps()
    }

    fn shutdown(&self) {
        self.inner.shutdown();
    }

    fn start(&self, mut cx: StartCx) -> Result<Box<dyn Run>, Problem> {
        let kit = self.py.as_ref().filter(|_| self.socket);
        let desk = self.desk.clone().filter(|d| self.shell && d.desk.attached());
        let wanted = kit.is_some() || desk.is_some();
        let socket = match wanted.then(|| open(kit, (desk, self.gate.clone()), &cx)) {
            Some(Ok(s)) => Some(s),
            Some(Err(why)) => {
                cx.out.send(RunEv::Notice(format!("j4n py is not there for this run: {why}")));
                None
            }
            None => None,
        };
        // the doer's shell finds this run's own `j4n` first and knows it is inside the task
        if let Some(s) = &socket {
            let log = cx.site.dir.join(".j4n");
            let (bin, log, kernel) = (s.bin.display().to_string(), log.canonicalize().unwrap_or(log).display().to_string(), self.py.as_ref().map_or_else(|| py::kernel_launch(&cx.site), |p| p.kernel(&cx.site)));
            cx = cx.also(move |mut launch| {
                if launch == kernel {
                    return launch; // the task's kernel is one process for the own agent and the shell: its launch must not differ
                }
                let path = launch.env.get("PATH").cloned().or_else(|| std::env::var("PATH").ok()).filter(|p| !p.is_empty());
                launch.env.insert("PATH".into(), path.map_or(bin.clone(), |p| format!("{bin}:{p}")));
                launch.env.insert(IN_TASK.into(), log.clone());
                launch
            });
        }
        // the first words of a session carry the offer line and the card; a later turn of it has them already
        if let Some(py) = &self.py
            && (socket.is_some() || !self.socket)
            && cx.resume.is_none()
            && !cx.compacting
        {
            let text = cx.text.take().unwrap_or_else(|| cx.spec.goal.clone());
            let offer = crate::kitoffer::line_with(&text, &cx.site.dir, &py.offered(), py.off());
            if let Some(line) = &offer {
                cx.out.send(RunEv::Notice(format!("kit: {line}")));
            }
            let card = if self.socket { Some(py.card(CARD)) } else { None };
            cx.text = Some([Some(text.as_str()), offer.as_deref(), card.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("\n\n"));
        }
        // the answer turn is asked for words (`brief.plain_answer`): a doer with a Brief has it in the contract already
        if cx.spec.input.get("plain_answer") == Some(&Json::Bool(true)) && !self.inner.caps().brief && !cx.compacting {
            let text = cx.text.take().unwrap_or_else(|| cx.spec.goal.clone());
            cx.text = Some(format!("{text}\n\n{}", j4n_core::brief::PLAIN));
        }
        let run = self.inner.start(cx)?;
        Ok(Box::new(Kept { run, _socket: socket }))
    }
}
