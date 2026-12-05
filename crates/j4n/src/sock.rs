//! The data socket of a project: a client of another process (the desktop app) attaches to the J4n that holds the project's Log and
//! speaks `j4n-wire` to it, each connection a [`Front::feed`] of its own.
//!
//! - **Where**: `$J4N_HOME/run/p-<id>.sock`, `<id>` the project's key (the first 16 hex of the hash of its folder), with `p-<id>.key`
//!   (128 random bits, new at each start) and `p-<id>.json` (the [`Place`], written last: a client that reads it finds the socket ready)
//!   beside it. The folder is 0700 and every file 0600; the files go when the J4n that made them stops serving, and the files of a J4n
//!   that ended badly are swept by the next one.
//! - **Who**: a peer of another user is refused, and so is a peer in the process group of a doer this J4n runs (a doer's shell is the
//!   same user); then the first line must be the hello with the key, or the connection is refused before anything else is read.
//! - **How**: one thread reads the client's lines into the feed, one writes the feed's lines; a line past [`MAX_LINE`] closes the
//!   connection with `too_long`, a line that is no message is answered with its error and the connection goes on.

use j4n_core::front::Front;
use j4n_core::front::feed::Outbox;
use j4n_drive::term::{Session, Terms, YOU};
use j4n_wire::{Client, Code, MAX_LINE, Place, Said, Server, Topic};
use serde_json::Value as Json;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A socket path is at most 108 bytes; a longer one is reached through the folder's descriptor.
const SHORT: usize = 100;
/// How long a client has to say its hello.
const HELLO: Duration = Duration::from_secs(10);
/// The `term` topic's pace: at most 20 values a second.
const TERM_EVERY: Duration = Duration::from_millis(50);

/// The folder of the sockets in J4n's own folder.
pub fn run_dir(home: &Path) -> PathBuf {
    home.join("run")
}

/// What a J4n refused this project's Log is told when the J4n that holds it serves the project: its pid, and that the app attaches
/// to it. None when nothing answers on the socket (that J4n does not serve, `wire.on` off: there is nothing to attach to).
pub fn running(home: &Path, root: &Path) -> Option<String> {
    let [sock, _, place] = files(home, root);
    let about: Place = serde_json::from_slice(&fs::read(place).ok()?).ok()?;
    reach(&sock).and_then(|(path, _held)| UnixStream::connect(path)).ok()?;
    Some(format!("J4n already runs here (pid {}); the app attaches to it", about.pid))
}

/// A project's socket, its key file and its place file.
pub fn files(home: &Path, root: &Path) -> [PathBuf; 3] {
    let id = j4n_core::state::project_key(&root.canonicalize().unwrap_or_else(|_| root.to_path_buf()));
    ["sock", "key", "json"].map(|ext| run_dir(home).join(format!("p-{id}.{ext}")))
}

/// The socket while it serves; dropped, it stops taking connections and its files go. A connection made goes on until its client leaves
/// or the core's duties stop.
pub struct Served {
    files: [PathBuf; 3],
    stop: Arc<AtomicBool>,
}

impl Served {
    pub fn sock(&self) -> &Path {
        &self.files[0]
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // the listener waits in `accept`: one connection wakes it to find the stop
        let _ = reach(&self.files[0]).and_then(|(path, _held)| UnixStream::connect(path));
        for f in &self.files {
            let _ = fs::remove_file(f);
        }
    }
}

fn fresh() -> Result<String, String> {
    let mut bytes = [0u8; 16];
    File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut bytes)).map_err(|e| format!("no key could be made: {e}"))?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

/// A path the socket can be named by, and the folder's descriptor that keeps it good while it is used.
fn reach(sock: &Path) -> io::Result<(PathBuf, Option<File>)> {
    match (sock.parent(), sock.file_name()) {
        (Some(dir), Some(name)) if sock.as_os_str().len() >= SHORT => {
            let held = File::open(dir)?;
            Ok((PathBuf::from(format!("/proc/self/fd/{}", held.as_raw_fd())).join(name), Some(held)))
        }
        _ => Ok((sock.to_path_buf(), None)),
    }
}

/// The files of the sockets nobody listens on, left by a J4n that ended badly.
fn sweep(dir: &Path) {
    for e in fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = e.path();
        let ours = e.file_name().to_str().is_some_and(|n| n.starts_with("p-") && n.ends_with(".sock"));
        if ours && reach(&path).and_then(|(p, _held)| UnixStream::connect(p)).is_err() {
            for ext in ["sock", "key", "json"] {
                let _ = fs::remove_file(path.with_extension(ext));
            }
        }
    }
}

/// A file only its owner reads, made so from its first byte.
fn private_file(path: &Path, text: &str) -> io::Result<()> {
    let _ = fs::remove_file(path);
    fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?.write_all(text.as_bytes())
}

/// Serve `front` on the socket of the project in `root`, in J4n's folder `home`. The caller holds the project's Log, so the files of a
/// socket there before are a J4n's that is gone.
/// `terms`: the pack `drive`'s sessions while it is on; `you`: the operator's own terminals. The socket serves their `term` topic and
/// the operator's `term.*` actions beside the feed.
pub fn serve(front: &Front, home: &Path, root: &Path, terms: Option<Arc<Terms>>, you: Arc<Terms>) -> Result<Served, String> {
    let dir = run_dir(home);
    let made = j4n_core::state::private_dir(&dir).and_then(|()| fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)));
    made.map_err(|e| format!("{}: {e}", dir.display()))?;
    sweep(&dir);
    let files = files(home, root);
    let [sock, key_file, place] = &files;
    let key = fresh()?;
    private_file(key_file, &key).map_err(|e| format!("{}: {e}", key_file.display()))?;
    let _ = fs::remove_file(sock);
    let bound = reach(sock).and_then(|(path, _held)| UnixListener::bind(path));
    let listener = bound.map_err(|e| {
        let _ = fs::remove_file(key_file);
        format!("{}: {e}", sock.display())
    })?;
    fs::set_permissions(sock, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
    let started_ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64);
    let about = Place { project: root.canonicalize().unwrap_or_else(|_| root.to_path_buf()).to_string_lossy().into_owned(), pid: std::process::id(), api: j4n_wire::API, started_ms };
    // the place is written last, and whole: a client that reads it finds the socket and the key there
    let part = place.with_extension("part");
    let text = serde_json::to_string(&about).map_err(|e| e.to_string())?;
    private_file(&part, &text).and_then(|()| fs::rename(&part, place)).map_err(|e| format!("{}: {e}", place.display()))?;
    let stop = Arc::new(AtomicBool::new(false));
    let (flag, front, key) = (stop.clone(), front.clone(), Arc::new(key));
    let terms = Terminals { agents: terms, you, root: Arc::new(root.to_path_buf()) };
    std::thread::Builder::new()
        .name("j4n-sock".into())
        .spawn(move || {
            for stream in listener.incoming() {
                if flag.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(stream) = stream else { continue };
                let (front, key, terms) = (front.clone(), key.clone(), terms.clone());
                let _ = std::thread::Builder::new().name("j4n-sock-in".into()).spawn(move || attend(&front, &key, stream, terms));
            }
        })
        .map_err(|e| e.to_string())?;
    Ok(Served { files, stop })
}

fn refuse(mut stream: &UnixStream, id: Json, why: &str) {
    let _ = writeln!(stream, "{}", line_of(&Server::Error { id, code: Code::Refused, why: why.into() }));
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

fn line_of(s: &Server) -> String {
    serde_json::to_string(s).unwrap_or_default()
}

/// One connection: the peer and its key checked, then its lines to a feed and the feed's lines back, until either end leaves.
fn attend(front: &Front, key: &str, stream: UnixStream, terms: Terminals) {
    if let Err(why) = peer(&stream) {
        return refuse(&stream, Json::Null, &why);
    }
    let Ok(read) = stream.try_clone() else { return };
    let mut read = BufReader::new(read);
    let _ = stream.set_read_timeout(Some(HELLO));
    let hello = match take(&mut read) {
        Ok(Some(text)) => Client::read(&text).ok(),
        _ => None,
    };
    let Some(hello @ Client::Hello { .. }) = hello.filter(|h| matches!(h, Client::Hello { key: k, .. } if same(k, key))) else {
        return refuse(&stream, Json::Null, "this J4n is reached with the key of its socket's key file, in the first line, the hello");
    };
    let _ = stream.set_read_timeout(None);
    let (up, out) = front.feed();
    let _ = up.send(hello);
    let Ok(write) = stream.try_clone() else { return };
    let lines = out.clone();
    let Ok(writer) = std::thread::Builder::new().name("j4n-sock-out".into()).spawn(move || send(&lines, write)) else { return };
    let fault = |code: Code, id: Json, why: String| out.push(vec![Server::Error { id, code, why }]);
    // the `term` topic's watcher, while one is watched on this connection
    let mut watching: Option<Arc<AtomicBool>> = None;
    loop {
        match take(&mut read) {
            Ok(Some(text)) if text.trim().is_empty() => {}
            Ok(Some(text)) => match Client::read(&text) {
                Ok(c) if is_term(&c) => {
                    // a watch or an unwatch ends the watcher before it; the operator's keys and a resize leave it running
                    let stop = |w: &mut Option<Arc<AtomicBool>>| {
                        if let Some(stop) = w.take() {
                            stop.store(true, Ordering::SeqCst);
                        }
                    };
                    match c {
                        Client::Watch { session, .. } => {
                            stop(&mut watching);
                            watching = Some(watch_term(terms.clone(), session, out.clone()));
                        }
                        Client::Unwatch { .. } => stop(&mut watching),
                        other => out.push(vec![term_action(&terms, other)]),
                    }
                }
                Ok(c) => {
                    if up.send(c).is_err() {
                        break;
                    }
                }
                Err(f) => fault(f.code, f.id, f.why),
            },
            Err(e) if e.kind() == io::ErrorKind::InvalidData => fault(Code::BadJson, Json::Null, "a line is UTF-8 text".into()),
            Err(e) if e.kind() == io::ErrorKind::FileTooLarge => {
                fault(Code::TooLong, Json::Null, format!("a line is at most {MAX_LINE} bytes: the connection is closed"));
                break;
            }
            Ok(None) | Err(_) => break,
        }
    }
    if let Some(stop) = watching {
        stop.store(true, Ordering::SeqCst);
    }
    // the feed ends with its sender and closes its outbox; the writer sends what is left and closes the connection
    drop(up);
    let _ = writer.join();
}

/// Whether a client's line is the terminal's, which the socket serves beside the feed.
fn is_term(c: &Client) -> bool {
    matches!(
        c,
        Client::Watch { topic: Topic::Term, .. }
            | Client::Unwatch { topic: Topic::Term }
            | Client::TermInput { .. }
            | Client::TermResize { .. }
            | Client::TermOpen { .. }
            | Client::TermClose { .. }
            | Client::TermScroll { .. }
            | Client::TermLook { .. }
    )
}

/// The terminals a socket serves: a task's (the pack `drive`, while it is on) and the operator's own, which are apart. A session of
/// the task [`YOU`] is found among the operator's only, any other among the tasks' only.
#[derive(Clone)]
struct Terminals {
    agents: Option<Arc<Terms>>,
    you: Arc<Terms>,
    /// Where an operator's terminal starts when the client names no folder.
    root: Arc<PathBuf>,
}

impl Terminals {
    fn get(&self, task: &str, name: &str) -> Option<Arc<Session>> {
        if task == YOU { self.you.get(task, name) } else { self.agents.as_ref()?.get(task, name) }
    }

    /// The session a watch of `want` (`task/name`) shows: that one while it is held, else the operator's newest, else a task's.
    fn pick(&self, want: &str) -> Option<Arc<Session>> {
        let named = want.split_once('/').and_then(|(task, name)| self.get(task, name));
        named.or_else(|| self.you.newest()).or_else(|| self.agents.as_ref().and_then(|a| a.newest()))
    }

    /// Every session, the operator's first.
    fn list(&self) -> Vec<Json> {
        let mut all = self.you.list();
        all.extend(self.agents.as_ref().map(|a| a.list()).unwrap_or_default());
        all
    }
}

/// What a terminal watch sent last: the session, its change counter, its moves, and the list of sessions.
type Sent = (Option<(u64, u64, u64, u64)>, Vec<Json>);

/// The `term` topic on this connection: the value of the session `want` names (else the operator's newest, else a task's newest) each
/// time its screen, its last move, the session or the list of sessions changes, at most [`TERM_EVERY`] apart, until `stop` (an
/// unwatch, another watch, the connection's end).
fn watch_term(terms: Terminals, want: String, out: Arc<Outbox>) -> Arc<AtomicBool> {
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let _ = std::thread::Builder::new().name("j4n-sock-term".into()).spawn(move || {
        // what was sent last: the session, its change counter, its moves, the list; none sent yet
        let mut last: Option<Sent> = None;
        while !flag.load(Ordering::SeqCst) && !out.done() {
            let now = terms.pick(&want);
            let list = terms.list();
            let mark = (now.as_ref().map(|s| (s.born, s.seq(), moves(s), s.typed.load(Ordering::SeqCst))), list);
            // a client that reads slowly gets the newest screen when it has room, never a queue of old ones
            if last.as_ref() != Some(&mark) && out.fits(1) {
                let value = now.map_or(Json::Null, |s| {
                    let mut v = s.value();
                    v["sessions"] = Json::Array(mark.1.clone());
                    v
                });
                out.push(vec![Server::Value { topic: Topic::Term, seq: 0, value }]);
                last = Some(mark);
            }
            std::thread::sleep(TERM_EVERY);
        }
    });
    stop
}

/// How many moves a session has had, by anyone.
fn moves(s: &Session) -> u64 {
    s.last_move.lock().map(|m| m.as_ref().map_or(0, |m| m.counts.values().sum())).unwrap_or(0)
}

/// The question a tab of `j4n form --ask ID …` answers.
fn form_ask(argv: &[String]) -> Option<&str> {
    if argv.get(1).map(String::as_str) != Some("form") {
        return None;
    }
    argv.windows(2).find(|w| w[0] == "--ask").map(|w| w[1].as_str())
}

/// The operator's terminal actions: open and close one, type into it, size and scroll it.
fn term_action(terms: &Terminals, c: Client) -> Server {
    if let Client::TermOpen { id, mut argv, cwd } = c {
        let cwd = if cwd.trim().is_empty() { terms.root.to_path_buf() } else { PathBuf::from(cwd) };
        // `j4n` is this J4n (its `form` for a question the app has no card for), whatever is on the operator's PATH
        if let (Some(first), Ok(me)) = (argv.first_mut().filter(|w| *w == "j4n"), std::env::current_exe()) {
            *first = me.display().to_string();
        }
        // a form for a question is opened once: a client that started again asks for the one already open
        if let Some(ask) = form_ask(&argv)
            && let Some(s) = terms.you.of(YOU).into_iter().find(|s| s.exited().is_none() && form_ask(&s.argv) == Some(ask))
        {
            return Server::Ack { id, said: Said::Term { task: s.task.clone(), session: s.name.clone() } };
        }
        return match terms.you.open(argv, cwd, 0, 0) {
            Ok(s) => Server::Ack { id, said: Said::Term { task: s.task.clone(), session: s.name.clone() } },
            Err(why) => Server::Error { id, code: Code::SaidNo, why },
        };
    }
    let (id, task, session) = match &c {
        Client::TermInput { id, task, session, .. }
        | Client::TermResize { id, task, session, .. }
        | Client::TermClose { id, task, session }
        | Client::TermScroll { id, task, session, .. }
        | Client::TermLook { id, task, session, .. } => {
            (id.clone(), task.clone(), session.clone())
        }
        _ => return Server::Error { id: Json::Null, code: Code::UnknownAction, why: "not a terminal action".into() },
    };
    let Some(s) = terms.get(&task, &session) else {
        return Server::Error { id, code: Code::SaidNo, why: format!("no terminal session `{session}` in task {task}") };
    };
    let done = match c {
        Client::TermInput { keys: names, text, .. } => {
            let mut bytes = Vec::new();
            let mut bad = None;
            for k in &names {
                match j4n_drive::term::keys::encode(k, s.app_cursor()) {
                    Ok(b) => bytes.extend(b),
                    Err(e) => bad = Some(e),
                }
            }
            bytes.extend(text.as_bytes());
            match bad {
                Some(e) => Err(e),
                None if bytes.is_empty() => Err("term.input carries keys or text".into()),
                None => s.type_in(&bytes),
            }
        }
        Client::TermResize { cols, rows, .. } => {
            if task == YOU {
                terms.you.sized(cols, rows);
            }
            s.resize(cols, rows);
            Ok(())
        }
        // a task's screen is what its verbs read: only the operator's own terminals scroll back
        Client::TermScroll { .. } if task != YOU => Err("only your own terminals scroll back; a task's screen stays as its program drew it".into()),
        Client::TermScroll { lines, .. } => {
            s.scroll(lines);
            Ok(())
        }
        Client::TermLook { look, .. } => s.set_look(&look),
        Client::TermClose { .. } => {
            if task == YOU { terms.you.close(&task, &session) } else { terms.agents.as_ref().is_some_and(|a| a.close(&task, &session)) };
            Ok(())
        }
        _ => Ok(()),
    };
    match done {
        Ok(()) => Server::Ack { id, said: Said::Nothing },
        Err(why) => Server::Error { id, code: Code::SaidNo, why },
    }
}

/// The feed's lines to the client, until the feed has ended and every line is sent, or the client is gone. The hello lists the `term`
/// topic and its actions, which this socket serves beside the feed.
fn send(out: &Outbox, mut stream: UnixStream) {
    while !out.done() {
        let Some(mut line) = out.take(Duration::from_secs(1)) else { continue };
        if let Server::Hello(h) = &mut line {
            h.topics.push("term".into());
            h.actions.extend(["term.input", "term.resize", "term.open", "term.close", "term.scroll", "term.look"].map(String::from));
        }
        let mut text = line_of(&line);
        text.push('\n');
        if stream.write_all(text.as_bytes()).is_err() {
            break;
        }
    }
    // the reader is woken by the end of the stream, and the feed ends with it
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

/// A client's next line, without its end; none at the end of the stream. Past [`MAX_LINE`] it is a `FileTooLarge` error, and a line
/// that is not UTF-8 an `InvalidData` one.
fn take(read: &mut impl BufRead) -> io::Result<Option<String>> {
    let mut bytes = Vec::new();
    let n = read.take(MAX_LINE + 1).read_until(b'\n', &mut bytes)?;
    if n == 0 {
        return Ok(None);
    }
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    } else if n as u64 > MAX_LINE {
        return Err(io::Error::new(io::ErrorKind::FileTooLarge, "too long"));
    }
    String::from_utf8(bytes).map(Some).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

/// The key given is the key, compared in a time that does not tell how much of it was right.
fn same(given: &str, key: &str) -> bool {
    given.len() == key.len() && given.bytes().zip(key.bytes()).fold(0u8, |d, (a, b)| d | (a ^ b)) == 0
}

/// Why the process at the other end is not served: another user's, one whose process cannot be read, or one inside a doer's process
/// group (a doer's own shell is the same user, and may not answer its own questions).
fn peer(stream: &UnixStream) -> Result<(), String> {
    admit(cred(stream), me(), |pid| j4n_connect::groups::stat(pid).map(|s| s.group), j4n_connect::groups::ours)
}

/// [`peer`]'s walls on what the kernel said of the peer (its pid and uid) and this process's uid; `group` reads a pid's process group,
/// `ours` says whether it is a doer's. Apart from the socket, so that a peer of another user has a case without being one.
fn admit(cred: Option<(u32, u32)>, me: u32, group: impl FnOnce(u32) -> Option<u32>, ours: impl FnOnce(u32) -> bool) -> Result<(), String> {
    let (pid, uid) = cred.ok_or("the process at the other end cannot be told")?;
    if uid != me {
        return Err("this J4n serves its own user only".into());
    }
    let group = group(pid).ok_or("the process at the other end cannot be read")?;
    if ours(group) {
        return Err("a program a task of this J4n runs is not served: the operator answers where J4n was started".into());
    }
    Ok(())
}

#[cfg(target_os = "linux")]
mod sys {
    // SAFETY: the declarations match libc's `getsockopt(2)` and `getuid(2)` (`socklen_t` is `u32`), and the process links libc.
    unsafe extern "C" {
        pub fn getsockopt(fd: i32, level: i32, name: i32, value: *mut u8, len: *mut u32) -> i32;
        pub fn getuid() -> u32;
    }
    pub const SOL_SOCKET: i32 = 1;
    pub const SO_PEERCRED: i32 = 17;
}

/// The pid and the uid of the process at the other end of `stream`, as the kernel says them (`SO_PEERCRED`).
#[cfg(target_os = "linux")]
fn cred(stream: &UnixStream) -> Option<(u32, u32)> {
    // `struct ucred`: pid, uid, gid
    let mut cred = [0u32; 3];
    let mut len = std::mem::size_of_val(&cred) as u32;
    // SAFETY: the buffer and its length live through the call, and the kernel writes at most `len` bytes into it.
    let done = unsafe { sys::getsockopt(stream.as_raw_fd(), sys::SOL_SOCKET, sys::SO_PEERCRED, cred.as_mut_ptr().cast(), &mut len) };
    (done == 0 && len as usize == std::mem::size_of_val(&cred) && cred[0] > 0).then_some((cred[0], cred[1]))
}

#[cfg(target_os = "linux")]
fn me() -> u32 {
    // SAFETY: no arguments, and it cannot fail.
    unsafe { sys::getuid() }
}

#[cfg(not(target_os = "linux"))]
fn cred(_: &UnixStream) -> Option<(u32, u32)> {
    None
}

#[cfg(not(target_os = "linux"))]
fn me() -> u32 {
    u32::MAX
}

// ---- `j4n serve`: the end asked for by a signal ----

const SIGHUP: i32 = 1;
const SIGINT: i32 = 2;
const SIGTERM: i32 = 15;

/// The signal that asked `j4n serve` to end, or 0.
static LEAVE: AtomicI32 = AtomicI32::new(0);

const SIG_DFL: usize = 0;
const SIG_IGN: usize = 1;

// SAFETY: the declarations match libc's `signal(2)` and `raise(3)` (integer arguments, the handler as a plain address), and the process
// links libc.
unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn raise(sig: i32) -> i32;
}

/// The first signal asks the process to end; one after it is the same ask (a closed window sends two SIGHUPs).
extern "C" fn asked(sig: i32) {
    let _ = LEAVE.compare_exchange(0, sig, Ordering::SeqCst, Ordering::SeqCst);
}

/// From now on SIGTERM, SIGINT (Ctrl-C) and SIGHUP ask the process to end; [`left`] says whether one did, and in the word of the Log's
/// `j4n.ended`. A SIGHUP that was ignored when J4n started (a `nohup` before it) stays ignored.
pub fn hold_signals() {
    // SAFETY: `asked` makes only an atomic exchange, which a signal handler may make; `signal` takes integers.
    unsafe {
        for sig in [SIGTERM, SIGINT, SIGHUP] {
            if signal(sig, asked as *const () as usize) == SIG_IGN && sig == SIGHUP {
                signal(sig, SIG_IGN);
            }
        }
    }
}

/// How the process was asked to end: `term`, `hup`, `quit` (Ctrl-C, the operator's own), or none yet.
pub fn left() -> Option<&'static str> {
    match LEAVE.load(Ordering::SeqCst) {
        0 => None,
        SIGTERM => Some("term"),
        SIGHUP => Some("hup"),
        _ => Some(j4n_core::runs::QUIT),
    }
}

/// The way out asked for by a signal is bounded as the screen's is: past `grace` the signal ends the process by its default action.
pub fn bound_the_way_out(grace: Duration) {
    let sig = LEAVE.load(Ordering::SeqCst);
    if sig == 0 {
        return;
    }
    let _ = std::thread::Builder::new().name("j4n-grace".into()).spawn(move || {
        std::thread::sleep(grace);
        // SAFETY: the default action is put back and the signal sent again; both take integers.
        unsafe {
            signal(sig, SIG_DFL);
            raise(sig);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// This process's real uid, as the kernel says it in `/proc/self/status`, not as `me()` does.
    fn uid() -> u32 {
        let status = fs::read_to_string("/proc/self/status").unwrap();
        let line = status.lines().find_map(|l| l.strip_prefix("Uid:")).unwrap();
        line.split_whitespace().next().unwrap().parse().unwrap()
    }

    /// A client that starts again asks for the form of a question it opened before: the tab already open is the answer, not a second.
    #[test]
    fn a_form_for_a_question_opens_once() {
        let dir = std::env::temp_dir().join(format!("j4n-sock-form-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let prog = dir.join("j4n-stand-in");
        fs::write(&prog, "#!/bin/sh\nsleep 30\n").unwrap();
        fs::set_permissions(&prog, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        let you = Terms::operator(j4n_core::redact::Redactor::new());
        let terms = Terminals { agents: None, you: you.clone(), root: Arc::new(dir.clone()) };
        let form = |ask: &str| vec![prog.display().to_string(), "form".into(), "--ask".into(), ask.into(), "--json".into(), "{}".into()];
        let open = |argv: Vec<String>| match term_action(&terms, Client::TermOpen { id: Json::Null, argv, cwd: String::new() }) {
            Server::Ack { said: Said::Term { session, .. }, .. } => session,
            other => panic!("{other:?}"),
        };
        assert_eq!(open(form("a1")), "1");
        assert_eq!(open(form("a1")), "1", "the same question: the tab already open");
        assert_eq!(open(form("a2")), "2", "another question: a tab of its own");
        assert_eq!(you.of(YOU).len(), 2);
        you.end(YOU);
        assert_eq!(form_ask(&["j4n".into(), "term".into(), "--ask".into(), "x".into()]), None);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_peer_of_another_user_is_refused_before_its_process_is_read() {
        let read = Cell::new(false);
        let group = |_| {
            read.set(true);
            Some(4242)
        };
        let why = admit(Some((4242, uid() + 1)), uid(), group, |_| false).unwrap_err();
        assert!(why.contains("its own user"), "{why}");
        assert!(!read.get(), "the process of a peer of another user was read");
    }

    #[test]
    fn a_peer_of_this_user_is_served_outside_a_task_and_refused_inside_one() {
        assert_eq!(admit(Some((4242, uid())), uid(), |_| Some(77), |_| false), Ok(()));
        let why = admit(Some((4242, uid())), uid(), |_| Some(77), |g| g == 77).unwrap_err();
        assert!(why.contains("a task"), "{why}");
    }

    #[test]
    fn a_peer_the_kernel_says_nothing_of_or_whose_process_cannot_be_read_is_refused() {
        assert!(admit(None, uid(), |_| Some(1), |_| false).unwrap_err().contains("cannot be told"));
        assert!(admit(Some((4242, uid())), uid(), |_| None, |_| false).unwrap_err().contains("cannot be read"));
    }

    #[test]
    fn the_kernel_tells_the_pid_and_uid_of_the_peer_and_this_process_is_its_own_user() {
        let (a, _b) = UnixStream::pair().unwrap();
        assert_eq!(cred(&a), Some((std::process::id(), uid())));
        assert_eq!(me(), uid());
        assert_eq!(peer(&a), Ok(()), "this process, outside any task, is served");
    }
}
