//! Place `box`: the program of a
//! task run behind a wall that no prompt can talk its way past. An agent is untrusted code with a shell, and the same wall holds
//! for every connector, because every connector starts its program through the place's `wrap`.
//!
//! What the wall shows (`packs/base/boxes/`): the host read-only, the task's folder (and the git directory of a worktree)
//! writable unless the task only reads, the folders its program keeps its login and state in writable (`login` of the connector,
//! and what the row's `write_home` names), credentials and J4n's own home empty. The network stays on: the agents are API clients.
//!
//! What would run later outside the box stays read-only inside it, so code in the box cannot leave a program for the host to run:
//! the parts of a login its connector walls (a settings file, hooks, agents), and the project's git `config`, `hooks/` and `info/`.
//! A folder that holds such a wall is bound onto itself, so it cannot be renamed away and made again. The home's caches are read-only;
//! each project gets caches of its own in J4n's home (`XDG_CACHE_HOME`, `XDG_STATE_HOME`). Credentials are hidden in the home the
//! program is given and in the user's own home (the passwd entry) when they differ.
//!
//! A box **fails closed**: a wall that cannot run here (a container has no user namespaces) is found by a probe before the task,
//! and the task is refused with the way out, unless `box.unavailable` is `here`, which runs it unboxed and says so.

use super::view::{self, Cover, Mount};
use crate::manifest::Login;
use j4n_core::place::{Launch, Place, Prepare, Settled, Site, Take, Taken};
use j4n_core::redact::Redactor;
use j4n_core::setting::Settings;
use j4n_core::table::{Kind, Problem, Tables};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

/// How the note of a site that is behind a wall begins: what the tools of a model look for to know it (`py`).
pub use j4n_core::place::BEHIND;

/// An entry of kind `box`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxRow {
    pub id: String,
    pub doc: Option<String>,
    pub probe: Vec<String>,
    pub pre: Vec<String>,
    pub ro: Vec<String>,
    pub rw: Vec<String>,
    #[serde(default)]
    pub mounts: Vec<String>,
    pub hide_dir: Vec<String>,
    pub hide_file: Vec<String>,
    #[serde(default)]
    pub cwd: Vec<String>,
    #[serde(default)]
    pub no_net: Vec<String>,
    pub end: Vec<String>,
    #[serde(default = "root_only")]
    pub read_only: Vec<String>,
    #[serde(default)]
    pub hide: Vec<String>,
    #[serde(default)]
    pub write_home: Vec<String>,
    /// Paths of the user's own home that are empty to the program as well when it is given another home (a throwaway `HOME`): it then
    /// reads its config from the home it is given, and the user's own config folder holds what the user keeps for themselves.
    #[serde(default)]
    pub hide_real: Vec<String>,
    /// Mounts the view of a secret file (`{src}`, the copy) over the real one (`{p}`): read-only, and writable for a task that may write.
    #[serde(default)]
    pub view: Vec<String>,
    #[serde(default)]
    pub view_rw: Vec<String>,
    /// The args that hide the desktop session (`{uid}`: the user's id), applied unless `box.session` is `shown`: a path of them that is
    /// not here is left out with the flag before it, and `--unsetenv NAME` of a variable a `box.show` word keeps is left out. With them,
    /// every other path socket of the host that listens or takes datagrams is hidden when the box is built (`hide_file` over the socket;
    /// `hide_dir` over the `run/` folder of another J4n core). Abstract sockets and loopback TCP are not paths: with the network shared they
    /// stay reachable.
    #[serde(default)]
    pub session: Vec<String>,
    /// The args that set a variable inside (`{k}` its name, `{v}` its value; a path, never a secret): the project's own caches.
    #[serde(default)]
    pub setenv: Vec<String>,
    /// Parts of the home's state folder (`~/.local/state/<part>`) the project's own state folder shows read-only at the same place,
    /// with the `view` words: a version manager's list of the configs the user trusted, so a tool started through it still starts
    /// inside, and nothing inside can add to it. Not when the launch names its own state folder.
    #[serde(default)]
    pub state_ro: Vec<String>,
    /// `hide`: the user's home (and the one the program is given, when another) is an empty folder of the box's own; what the box shows
    /// of it is bound back. Refused when a folder of the task's holds a home.
    #[serde(default)]
    pub home: String,
    /// `resolve`: a program found on `PATH` (or named by an absolute path) whose file lies under a hidden home is run by its real path,
    /// with its folder bound read-only (refused when that folder holds a home or what the box hides); a command shim there (a launcher
    /// that runs by the name it is called by) is refused. A script's interpreter is found and bound the same way.
    #[serde(default)]
    pub bin: String,
    /// The variables kept inside (a name, or a prefix ending in `*`): every other one of J4n's environment and the launch's is unset by
    /// name (`--unsetenv`), but the program's own key variables the launch sets and those `box.pass` names. None: the environment is left as it is.
    #[serde(default)]
    pub env_keep: Option<Vec<String>>,
    /// `project`: no connector's login is bound; the program keeps its config in J4n's folder for the project
    /// (`projects/<key>/doer/`, as `CLAUDE_CONFIG_DIR`), whose parts that run later are made empty and read-only, and whose auto memory
    /// is the box's own, empty.
    #[serde(default)]
    pub login: String,
    /// `ro`: the project's `.j4n` is read-only inside and its `run/` (the task's own sockets) writable.
    #[serde(default)]
    pub dot_j4n: String,
    /// `landlock`: J4n's own helper (`j4n boxinit`, its file bound read-only) runs first inside the box and, before it runs the
    /// program, lets TCP `connect` reach only the proxy's ports, 443 and 53, keeps abstract Unix sockets and signals inside the box,
    /// and caps a file's size (`box.fsize`). Refused on a kernel whose Landlock is older than ABI 6. Empty: no helper.
    #[serde(default)]
    pub net: String,
    /// The words put before the wall, from outside it, that start it in a scope with caps (`{mem}`: `box.mem`, `{tasks}`:
    /// `box.tasks`). Its program must be on J4n's `PATH`, or the place refuses. Empty: no scope.
    #[serde(default)]
    pub scope: Vec<String>,
}

/// The parts of the doer's config folder that run or are read as instructions later: made empty and bound read-only, as the claude
/// login's are (a part named `x?` is walled when it is there and never made). Each project's auto memory is emptied besides.
const CONFIG_PARTS: [&str; 12] =
    ["settings.json", "settings.local.json", "CLAUDE.md", "rules/", "hooks/", "plugins/", "agents/", "commands/", "skills/", "output-styles/", "local/?", "statusline-command.sh?"];

/// The name claude files a folder's sessions and auto memory under (`projects/<name>/`): every letter or digit kept, all else `-`.
fn claude_slug(p: &Path) -> String {
    p.to_string_lossy().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect()
}

/// A program as the box runs it (row `bin = "resolve"`): the words that take the place of `argv[0]`, and the folders bound read-only
/// for it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Program {
    pub words: Vec<String>,
    pub binds: Vec<PathBuf>,
}

fn root_only() -> Vec<String> {
    vec!["/".into()]
}

impl Kind for BoxRow {
    const NAME: &'static str = "box";
}

/// What one task may touch.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub dir: PathBuf,
    /// Folders beside `dir` that must be writable too (the git directory of a worktree).
    pub also: Vec<PathBuf>,
    /// A task that only reads gets no writable folder of its own.
    pub read_only: bool,
    /// Where the program keeps its login and its state, as `~/…` paths.
    pub login: Vec<String>,
    /// The user's home (what `~` means).
    pub home: PathBuf,
    /// J4n's own home: its checkpoints hold copies of the project's ignored files, so a task does not see it.
    pub j4n_home: PathBuf,
    pub net: bool,
    /// Absolute paths the program may read that the wall would hide: bound read-only after the `mounts` (a private `/tmp`), before the hiding.
    pub reads: Vec<PathBuf>,
    /// The user's id, for `{uid}` in the row's `session`.
    pub uid: u32,
    pub session: Session,
    /// The user's own home, from the passwd entry: its credentials and its J4n home are hidden too when it is not `home` (a program
    /// given a throwaway home). Empty: `home`.
    pub real_home: PathBuf,
    /// The project's own folder in J4n's home (`box/<project key>`): its `cache` and `state` are the program's caches, and the copies a
    /// login shows are made in its `login`.
    pub box_dir: Option<PathBuf>,
    /// The connectors' logins, by path: a launch's `login` that names a walled one gets its walls, and when `real_home` is not `home`
    /// each `~/` one is hidden in it.
    pub forms: Vec<Login>,
    /// The program as [`resolve`] found it, for a row with `bin = "resolve"`.
    pub bin: Option<Program>,
    /// The names of J4n's own environment, for a row with `env_keep`.
    pub env: Vec<String>,
    /// Names kept besides the row's `env_keep`: those `box.pass` names.
    pub keep: Vec<String>,
    /// The names of `keys.pass`: a launch's variable of that list is not its row's own, and is kept only when `keep` names it.
    pub pass_all: Vec<String>,
    /// The doer's config folder in J4n's home, for a row with `login = "project"`.
    pub config: Option<PathBuf>,
    /// J4n's own helper, for a row with `net = "landlock"`.
    pub helper: Option<Helper>,
}

/// J4n's helper as a box runs it (`j4n boxinit`): its file, the TCP ports a program inside may connect to, and the largest file it
/// may write, in bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Helper {
    pub exe: PathBuf,
    pub ports: Vec<u16>,
    pub fsize: u64,
}

impl Helper {
    /// The words between the wall's `end` and the program.
    pub fn words(&self) -> Vec<String> {
        let ports = self.ports.iter().map(u16::to_string).collect::<Vec<_>>().join(",");
        vec![self.exe.to_string_lossy().into_owned(), "boxinit".into(), "--ports".into(), ports, "--fsize".into(), self.fsize.to_string(), "--".into()]
    }
}

/// The TCP ports a program in a box with J4n's helper may connect to: the port of each proxy variable (`http_proxy`, `https_proxy` and
/// their upper-case names; a URL without one has its scheme's, 80 or 443), then 443 and 53. Only the port is taken from a URL: what
/// else it holds (a user and password) never reaches a command line.
pub fn ports(env: &dyn Fn(&str) -> Option<String>) -> Vec<u16> {
    let mut out: Vec<u16> = ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"].iter().filter_map(|k| env(k)).filter_map(|url| port_of(url.trim())).collect();
    out.extend([443, 53]);
    out.sort_unstable();
    out.dedup();
    out
}

fn port_of(url: &str) -> Option<u16> {
    if url.is_empty() {
        return None;
    }
    let (scheme, rest) = url.split_once("://").unwrap_or(("", url));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = host.rsplit_once('@').map_or(host, |(_, h)| h);
    let port = match host.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && (!h.contains(':') || h.ends_with(']')) => Some(p),
        _ => None,
    };
    match port {
        Some(p) => p.parse().ok().filter(|p| *p > 0),
        None if scheme.eq_ignore_ascii_case("https") => Some(443),
        None => Some(80),
    }
}

/// A size as `box.fsize` says it: a number of bytes, or one with `K`, `M`, `G` or `T` after it (powers of 1024).
pub fn bytes(word: &str) -> Option<u64> {
    let w = word.trim();
    let (num, unit) = match w.char_indices().last() {
        Some((i, c)) if c.is_ascii_alphabetic() => (&w[..i], c.to_ascii_uppercase()),
        _ => (w, 'B'),
    };
    let shift = match unit {
        'B' => 0,
        'K' => 10,
        'M' => 20,
        'G' => 30,
        'T' => 40,
        _ => return None,
    };
    num.parse::<u64>().ok().filter(|n| *n > 0)?.checked_mul(1u64 << shift)
}

/// The scope a box is started in, from outside it: the row's `scope` with `{mem}` and `{tasks}` filled.
pub fn scope_words(row: &BoxRow, mem: &str, tasks: &str) -> Vec<String> {
    row.scope.iter().map(|w| w.replace("{mem}", mem).replace("{tasks}", tasks)).collect()
}

/// The Landlock ABI this kernel has, 0 where it has none (`landlock_create_ruleset` asked for its version).
#[cfg(target_os = "linux")]
pub fn landlock_abi() -> i64 {
    // SAFETY: the declaration matches libc's variadic `syscall(2)`, and the process links libc.
    unsafe extern "C" {
        fn syscall(num: i64, ...) -> i64;
    }
    const LANDLOCK_CREATE_RULESET: i64 = 444;
    const VERSION: u32 = 1;
    // SAFETY: with the version flag the kernel reads no attributes (a null pointer, size 0), and it returns a number or -1.
    let abi = unsafe { syscall(LANDLOCK_CREATE_RULESET, std::ptr::null::<u8>(), 0usize, VERSION) };
    abi.max(0)
}

#[cfg(not(target_os = "linux"))]
pub fn landlock_abi() -> i64 {
    0
}

/// The Landlock ABI J4n's helper needs: TCP connect by port (4) and the abstract-socket and signal scopes (6).
pub const LANDLOCK_ABI: i64 = 6;

/// What of the desktop session a box hides, and what `box.show` brings back (the sockets, as real paths, and the variables kept).
#[derive(Debug, Clone, Default)]
pub struct Session {
    /// `box.session = shown`: the row's `session` is not applied and no socket is hidden.
    pub shown: bool,
    /// The host's listening and datagram path sockets when the box is built, as [`listeners`] reads them.
    pub listening: Vec<PathBuf>,
    pub show: Vec<PathBuf>,
    pub keep: Vec<String>,
}

/// The path sockets of `/proc/net/unix` that another process can reach by their path, of other processes, each once, by its real path:
/// a listening one (state `01`, flag `00010000`) and a bound datagram one (type `0002`, which never listens: the journal's, `notify`).
/// `real` gives it for a socket that is there (so `/var/run/x` and `/run/x` are one), none for one that is gone. A name that is not
/// absolute (an abstract `@` name), or is reached through `/proc` (a long path bound through a folder's descriptor, J4n's own sockets of
/// 100 bytes or more among them), names no place the box can cover and is left out.
/// `held` are the inodes of the sockets this J4n listens on itself (a task's kit socket, the core's own): they are the task's own or
/// under J4n's emptied home, and they come and go with tasks, so one that closed as a box starts would stop that box from starting.
pub fn listeners(text: &str, held: &[u64], real: &dyn Fn(&Path) -> Option<PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for line in text.lines().skip(1) {
        // Num RefCount Protocol Flags Type St Inode Path: the path is the rest of the line, and may hold spaces
        let mut rest = line;
        let mut fields = Vec::new();
        for _ in 0..7 {
            rest = rest.trim_start();
            let end = rest.find(' ').unwrap_or(rest.len());
            fields.push(&rest[..end]);
            rest = &rest[end..];
        }
        let path = rest.strip_prefix(' ').unwrap_or(rest);
        let mine = fields[6].parse::<u64>().is_ok_and(|inode| held.contains(&inode));
        let reached = (fields[3] == "00010000" && fields[5] == "01") || fields[4] == "0002";
        if !reached || mine || !path.starts_with('/') || path.starts_with("/proc/") {
            continue;
        }
        if let Some(p) = real(Path::new(path))
            && !out.contains(&p)
        {
            out.push(p);
        }
    }
    out
}

/// The sockets the words of `box.show` bring back (real paths) and the variables they keep: `ssh-agent` the agent's socket and
/// `SSH_AUTH_SOCK`; `wayland` the compositor's and `WAYLAND_DISPLAY` with `XDG_RUNTIME_DIR` (a display name is found in that folder);
/// an absolute path that socket. `env` is J4n's own environment.
pub fn shown(words: &str, env: &dyn Fn(&str) -> Option<String>, real: &dyn Fn(&Path) -> Option<PathBuf>) -> (Vec<PathBuf>, Vec<String>) {
    let (mut sockets, mut keep): (Vec<PathBuf>, Vec<String>) = (Vec::new(), Vec::new());
    for word in words.split_whitespace() {
        let at = match word {
            "ssh-agent" => {
                keep.push("SSH_AUTH_SOCK".into());
                env("SSH_AUTH_SOCK").map(PathBuf::from)
            }
            "wayland" => {
                keep.extend(["WAYLAND_DISPLAY".into(), "XDG_RUNTIME_DIR".into()]);
                env("WAYLAND_DISPLAY").and_then(|d| if d.starts_with('/') { Some(PathBuf::from(d)) } else { env("XDG_RUNTIME_DIR").map(|r| Path::new(&r).join(d)) })
            }
            p if p.starts_with('/') => Some(PathBuf::from(p)),
            _ => None,
        };
        if let Some(p) = at.filter(|p| p.is_absolute()).and_then(|p| real(&p))
            && !sockets.contains(&p)
        {
            sockets.push(p);
        }
    }
    (sockets, keep)
}

/// The row's `session` for this box: `{uid}` filled, a path that is not here left out with its flag, a kept variable not unset.
fn session_args(row: &BoxRow, spec: &Spec, fs: &Fs) -> Vec<String> {
    let words: Vec<String> = row.session.iter().map(|w| w.replace("{uid}", &spec.uid.to_string())).collect();
    let (mut out, mut i) = (Vec::new(), 0);
    while i < words.len() {
        if let Some(next) = words.get(i + 1)
            && words[i].starts_with("--")
            && ((next.starts_with('/') && !(fs.exists)(Path::new(next))) || (words[i] == "--unsetenv" && spec.session.keep.contains(next)))
        {
            i += 2;
            continue;
        }
        out.push(words[i].clone());
        i += 1;
    }
    out
}

/// Another J4n core's socket (`run/p-<id>.sock` with `p-<id>.key` beside it): its `run/` folder and its key. The folder is hidden whole
/// where it can be (see `argv_with`), so the key and the place file go with the socket.
fn core_run(sock: &Path, fs: &Fs) -> Option<(PathBuf, PathBuf)> {
    let name = sock.file_name()?.to_str()?;
    let run = sock.parent()?;
    let key = sock.with_extension("key");
    let ours = name.starts_with("p-") && name.ends_with(".sock") && run.file_name()? == "run" && run.parent() != Some(Path::new("/"));
    (ours && (fs.exists)(&key)).then(|| (run.to_path_buf(), key))
}

/// What the pure [`argv`] asks about the filesystem, so it can be tested exactly.
pub struct Fs<'a> {
    pub exists: &'a dyn Fn(&Path) -> bool,
    pub is_dir: &'a dyn Fn(&Path) -> bool,
    /// A path with its links resolved, as the sockets' paths are (the path itself where it cannot be).
    pub real: &'a dyn Fn(&Path) -> PathBuf,
    /// What a folder holds, as paths (none for what is no folder).
    pub list: &'a dyn Fn(&Path) -> Vec<PathBuf>,
    /// Whether a path is itself a symbolic link (not followed).
    pub link: &'a dyn Fn(&Path) -> bool,
}

/// What a wall needs made before the box starts, so a part it walls is there to be bound over.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Made {
    Dir,
    /// A file with this text: `{}` for a settings file (an empty file is no JSON), `.` for a git folder's `commondir` (an empty one
    /// stops git), else nothing.
    File(&'static str),
}

/// How one part is walled.
#[derive(Debug, Clone, Copy, Default)]
struct How {
    dir: bool,
    /// Made first when missing, with this text when it is a file (`None`: the text its name says).
    make: bool,
    text: Option<&'static str>,
    private: bool,
    /// A link in its place refuses the launch. A part that is made first, or always there, cannot have been left a link by code in a
    /// box (it is walled at every start), so a link there is the user's own, and walling it would wall its target while the link
    /// itself could be replaced. A part found by listing a folder the box writes can be: it is passed over, never a refusal the box
    /// could cause.
    strict: bool,
}

/// The walls inside what the box makes writable: folders bound onto themselves (so a folder holding a wall cannot be renamed away),
/// parts bound read-only, folders made private (empty and the box's own), what must be made first, and why the launch is refused.
#[derive(Debug, Default)]
struct Walls {
    held: Vec<PathBuf>,
    ro: Vec<PathBuf>,
    private: Vec<PathBuf>,
    make: Vec<(PathBuf, Made)>,
    refuse: Option<String>,
}

/// Whether a link lies on the way from `base` (not counted) to `t` (counted): a bind, a hold or a make there would follow it.
fn linked(base: &Path, t: &Path, fs: &Fs) -> bool {
    t.ancestors().take_while(|p| *p != base && p.starts_with(base)).any(|p| (fs.link)(p))
}

impl Walls {
    /// Bind every folder between `base` (a bind already) and `t` onto itself.
    fn hold(&mut self, base: &Path, t: &Path) {
        let mut at = t.parent();
        while let Some(p) = at {
            if p == base || !p.starts_with(base) {
                break;
            }
            if !self.held.iter().any(|h| h == p) {
                self.held.push(p.to_path_buf());
            }
            at = p.parent();
        }
    }

    /// A part to wall at `t`: there, it is walled; not there, it is made first when `how` says so. Nothing is walled, held or made
    /// through a link.
    fn part(&mut self, base: &Path, t: PathBuf, how: How, fs: &Fs) {
        if linked(base, &t, fs) {
            if how.strict && self.refuse.is_none() {
                self.refuse = Some(format!("{} is a link, and a box cannot wall a link: code in the box could replace it. Make it a plain file or folder, or run the task in the place `here`", t.display()));
            }
            return;
        }
        if (fs.exists)(&t) {
            self.hold(base, &t);
            let list = if how.private { &mut self.private } else { &mut self.ro };
            if !list.contains(&t) {
                list.push(t);
            }
        } else if how.make && !self.make.iter().any(|(m, _)| *m == t) {
            let what = match how.text {
                _ if how.dir || how.private => Made::Dir,
                Some(text) => Made::File(text),
                None if t.extension().is_some_and(|e| e == "json") => Made::File("{}"),
                None => Made::File(""),
            };
            self.make.push((t, what));
        }
    }
}

/// The paths a part names under `base`: a `*` part is each folder there that is no link.
fn targets(base: &Path, part: &str, fs: &Fs) -> Vec<PathBuf> {
    let mut at = vec![base.to_path_buf()];
    for c in part.trim_end_matches('/').split('/') {
        at = if c == "*" { at.iter().flat_map(|a| (fs.list)(a)).filter(|p| !(fs.link)(p) && (fs.is_dir)(p)).collect() } else { at.iter().map(|a| a.join(c)).collect() };
    }
    at
}

/// The forms of the logins this launch names, once each; none where the program keeps its config in J4n's folder (no login is bound,
/// so nothing of one is walled, made or copied).
fn forms<'a>(spec: &'a Spec, launch: &Launch) -> Vec<&'a Login> {
    let mut out: Vec<&Login> = Vec::new();
    if spec.config.is_some() {
        return out;
    }
    for p in spec.login.iter().chain(&launch.login) {
        if let Some(f) = spec.forms.iter().find(|f| f.path == *p && f.walled())
            && !out.iter().any(|o| o.path == f.path)
        {
            out.push(f);
        }
    }
    out
}

/// The git folders of the task's own folders: `.git` in its folder (bound onto itself too, as it lies in a writable one), and a folder
/// beside it that is one (a worktree's common git folder, a bind already).
fn git_folders(spec: &Spec, fs: &Fs) -> Vec<(PathBuf, bool)> {
    let git = |p: &Path| (fs.exists)(p) && (fs.is_dir)(p) && (fs.exists)(&p.join("HEAD"));
    let mut out: Vec<(PathBuf, bool)> = Vec::new();
    // a `.git` that is a link is no git folder of the task: code in an earlier box could have left it, pointing at another repository
    let inner = spec.dir.join(".git");
    if !(fs.link)(&inner) && git(&inner) {
        out.push((inner, true));
    }
    for a in spec.also.iter().filter(|a| git(a)) {
        if !out.iter().any(|(g, _)| g == a) {
            out.push((a.clone(), false));
        }
    }
    out
}

/// The walls of this launch: the walled parts of its logins, and, for a task that writes, what in its git folders git reads as config or
/// runs: `config`, `config.worktree`, `commondir` (it names the folder config and hooks are read from), `hooks/`, `info/`, the
/// submodules' folders (`modules/`), each lane's `commondir`, `gitdir` and `config.worktree`, and a lane's own `.git` file. A login that
/// is not a folder here walls nothing.
fn walls(spec: &Spec, fs: &Fs, launch: &Launch) -> Walls {
    let mut w = Walls::default();
    for form in forms(spec, launch) {
        let base = expand(&form.path, &spec.home);
        if !(fs.exists)(&base) || !(fs.is_dir)(&base) {
            continue;
        }
        // a part named `x?` is walled when it is there and never made
        let parts = form.ro.iter().map(|p| (p, false)).chain(form.private.iter().map(|p| (p, true)));
        for (part, private) in parts {
            let (part, there) = part.strip_suffix('?').map_or((part.as_str(), false), |p| (p, true));
            let make = form.make && !there;
            let how = How { dir: private || part.ends_with('/'), make, text: None, private, strict: make && !part.contains('*') };
            for t in targets(&base, part, fs) {
                w.part(&base, t, how, fs);
            }
        }
    }
    // the doer's own config folder (a bind root): what in it runs or instructs later, whatever scope the doer is started with
    if let Some(base) = spec.config.as_ref().filter(|c| (fs.exists)(c) && (fs.is_dir)(c)) {
        for part in CONFIG_PARTS {
            let (part, there) = part.strip_suffix('?').map_or((part, false), |p| (p, true));
            let how = How { dir: part.ends_with('/'), make: !there, text: None, private: false, strict: !there };
            w.part(base, base.join(part.trim_end_matches('/')), how, fs);
        }
        // the auto memory is loaded by every later task of the project, so each one there is emptied (the box's own, never kept), and
        // the one of this launch's folder (and of its repository, for a lane) is made first, so a first run cannot leave one either; a
        // link there refuses the launch, though code in an earlier box of the project could leave one (the doer folder is writable):
        // passed over, it would carry what it points at in as memory
        let empty = |make: bool| How { dir: true, make, text: None, private: true, strict: make };
        for t in targets(base, "projects/*/memory", fs) {
            w.part(base, t, empty(false), fs);
        }
        let roots = std::iter::once(spec.dir.as_path()).chain(spec.also.iter().filter(|a| a.file_name().is_some_and(|n| n == ".git")).filter_map(|a| a.parent()));
        for root in roots {
            let at = base.join("projects").join(claude_slug(root));
            for d in [base.join("projects"), at.clone()] {
                if !(fs.exists)(&d) && !linked(base, &d, fs) && !w.make.iter().any(|(m, _)| *m == d) {
                    w.make.push((d, Made::Dir));
                }
            }
            w.part(base, at.join("memory"), empty(true), fs);
        }
    }
    if !spec.read_only {
        let fixed = |dir: bool, text: Option<&'static str>| How { dir, make: true, text, private: false, strict: true };
        for (g, inner) in git_folders(spec, fs) {
            if inner && !w.held.contains(&g) {
                w.held.push(g.clone());
            }
            // always there
            w.part(&g, g.join("config"), How { strict: true, ..How::default() }, fs);
            // read when the config says `extensions.worktreeConfig`: made empty, as git reads an empty one as no settings
            w.part(&g, g.join("config.worktree"), fixed(false, Some("")), fs);
            // `.` names the folder itself, as no `commondir` does
            w.part(&g, g.join("commondir"), fixed(false, Some(".\n")), fs);
            for d in ["hooks", "info", "modules"] {
                w.part(&g, g.join(d), fixed(true, None), fs);
            }
            // each lane (one the box made itself may be a link: passed over, as it is the box's own)
            for lane in (fs.list)(&g.join("worktrees")).into_iter().filter(|p| !(fs.link)(p) && (fs.is_dir)(p)) {
                for f in ["commondir", "gitdir"] {
                    w.part(&g, lane.join(f), How::default(), fs);
                }
                w.part(&g, lane.join("config.worktree"), How { make: true, text: Some(""), ..How::default() }, fs);
            }
        }
        // a lane's `.git` file names its git folder
        let dot = spec.dir.join(".git");
        if !(fs.link)(&dot) && (fs.exists)(&dot) && !(fs.is_dir)(&dot) {
            w.part(&spec.dir, dot, How { strict: true, ..How::default() }, fs);
        }
    }
    // a folder before what it holds
    w.held.sort_by_key(|p| p.components().count());
    w
}

/// What must be made before this launch's box starts, so each of its walls has a target: a part of a login that is missing (when the
/// login says `make`), and a git folder's missing `hooks/` or `info/`.
pub fn needs(spec: &Spec, fs: &Fs, launch: &Launch) -> Vec<(PathBuf, Made)> {
    // a launch that is refused makes nothing
    let w = walls(spec, fs, launch);
    if w.refuse.is_some() { Vec::new() } else { w.make }
}

/// The parts of the home's state the box's own state folder shows (the row's `state_ro`), as (the host's part, where it is shown):
/// only a part that is there, over a target that is there, with no link from the state folder down to it (that folder is the box's
/// to write, so a link in it could point anywhere), and not when the launch names a state folder of its own.
fn shown_state(row: &BoxRow, spec: &Spec, launch: &Launch, fs: &Fs) -> Vec<(PathBuf, PathBuf)> {
    let Some(state) = spec.box_dir.as_ref().map(|b| b.join("state")) else { return Vec::new() };
    if launch.env.contains_key("XDG_STATE_HOME") || row.view.is_empty() || !(fs.exists)(&state) {
        return Vec::new();
    }
    let host = spec.home.join(".local/state");
    let plain = |p: &Path| p.components().all(|c| matches!(c, std::path::Component::Normal(_)));
    let unlinked = |at: &Path| at.strip_prefix(&state).is_ok_and(|rel| rel.ancestors().filter(|a| !a.as_os_str().is_empty()).all(|a| !(fs.link)(&state.join(a))));
    row.state_ro
        .iter()
        .map(Path::new)
        .filter(|p| plain(p))
        .map(|p| (host.join(p), state.join(p)))
        .filter(|(src, at)| (fs.exists)(src) && (fs.exists)(at) && !(fs.link)(&state) && unlinked(at))
        .collect()
}

/// Where the copy a login shows (`copy`) is made.
pub fn copy_of(box_dir: &Path, at: &Path) -> PathBuf {
    box_dir.join("login").join(at.file_name().unwrap_or_default())
}

fn expand(p: &str, home: &Path) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None if p == "~" => home.to_path_buf(),
        None => PathBuf::from(p),
    }
}

fn each(template: &[String], p: &Path, out: &mut Vec<String>) {
    out.extend(template.iter().map(|t| t.replace("{p}", &p.to_string_lossy())));
}

/// The command line that runs `launch` behind the wall, or why this wall cannot run it. A path that does not exist is left out
/// (a bind of nothing is an error to the wall). The order is the kind's: `pre`, read-only paths, `mounts`, hidden paths, writable
/// paths, the network switch, `end`, the program.
pub fn argv(row: &BoxRow, spec: &Spec, fs: &Fs, launch: Launch) -> Result<Launch, String> {
    argv_with(row, spec, fs, launch, &[])
}

/// [`argv`] with the views of secret files, which are mounted **last**: after every path a later bind could cover (a login folder
/// that holds the project) and just before the network switch.
pub fn argv_with(row: &BoxRow, spec: &Spec, fs: &Fs, launch: Launch, views: &[Mount]) -> Result<Launch, String> {
    if !spec.net && row.no_net.is_empty() {
        return Err(format!("{} cannot cut the network", row.id));
    }
    let w = walls(spec, fs, &launch);
    if let Some(why) = &w.refuse {
        return Err(why.clone());
    }
    let real_home = if spec.real_home.as_os_str().is_empty() { &spec.home } else { &spec.real_home };
    let homes: Vec<&Path> = if *real_home == spec.home { vec![&spec.home] } else { vec![&spec.home, real_home] };
    let hide_home = row.home == "hide";
    let own: Vec<PathBuf> = std::iter::once(spec.dir.clone()).chain(spec.also.iter().cloned()).collect();
    // a task's folder that holds a home would bind the whole home back, its credentials with it
    // by the real paths too: a project reached through a link to a home's parent holds it as well
    if let Some(o) = own.iter().find(|o| hide_home && homes.iter().any(|h| h.starts_with(o) || (fs.real)(h).starts_with((fs.real)(o)))) {
        return Err(format!("{} hides the home, and the task's folder {} holds it; work in a project folder of its own", row.id, o.display()));
    }
    let program = match (row.bin.as_str(), &spec.bin) {
        ("resolve", Some(p)) => Some(p),
        ("resolve", None) => return Err(format!("{} runs a program by its real file, and it was not looked up", row.id)),
        _ => None,
    };
    let helper = match (row.net.as_str(), &spec.helper) {
        ("landlock", Some(h)) => Some(h),
        ("landlock", None) => return Err(format!("{} runs J4n's helper first, and it was not found", row.id)),
        ("", _) => None,
        (other, _) => return Err(format!("{} names the network wall `{other}`, which J4n does not know (`landlock`)", row.id)),
    };
    if row.login == "project" && (spec.config.is_none() || row.setenv.is_empty()) {
        return Err(format!("{} keeps the program's config in J4n's folder for the project, and has no folder or no way to name it", row.id));
    }
    let mut out: Vec<String> = row.pre.clone();
    // the environment's names, never a value: first, so what the box sets itself after stays set
    if let Some(keep) = &row.env_keep {
        out.extend(unset(keep, spec, &launch, row).into_iter().flat_map(|n| ["--unsetenv".to_string(), n]));
    }
    for p in row.read_only.iter().map(|p| expand(p, &spec.home)).filter(|p| (fs.exists)(p)) {
        each(&row.ro, &p, &mut out);
    }
    out.extend(row.mounts.iter().cloned());
    // the resolver's file, where `/etc/resolv.conf` points into a folder the row's mounts empty (`/run`)
    let tmpfs = |w: &[String]| w.windows(2).filter(|w| w[0] == "--tmpfs").map(|w| PathBuf::from(&w[1])).collect::<Vec<_>>();
    let resolv = (fs.real)(Path::new("/etc/resolv.conf"));
    if resolv.as_path() != Path::new("/etc/resolv.conf") && (fs.exists)(&resolv) && tmpfs(&row.mounts).iter().any(|t| resolv.starts_with(t)) {
        each(&row.ro, &resolv, &mut out);
    }
    // what the step lists in `reads`: over a private `/tmp` and the like, and before the hiding, so a credentials folder stays hidden whatever is listed
    for p in spec.reads.iter().filter(|p| p.is_absolute() && (fs.exists)(p)) {
        each(&row.ro, p, &mut out);
    }
    // hidden before writable: a folder of the task's that lives under a hidden one (the worktrees are filed in J4n's home) is bound back
    // in the home the program is given and in the user's own (a program given a throwaway home still finds the real one), with the
    // J4n home of each: the running one and the user's default
    // and, under another home, the agents' logins of the user's own (the program is given the logins of the home it runs in)
    let logins = homes.iter().skip(1).flat_map(|h| spec.forms.iter().filter(|f| f.path.starts_with("~/")).map(|f| expand(&f.path, h)));
    // a hidden home first, and nothing under it again
    let mut hidden: Vec<PathBuf> = if hide_home { homes.iter().map(|h| h.to_path_buf()).collect() } else { Vec::new() };
    // under another home, what of the user's own the program has no use for: it reads its config from the home it is given
    // (never one that holds the home it is given or J4n's: their parts would go with it)
    let away = homes.iter().skip(1).flat_map(|h| row.hide_real.iter().map(|p| expand(p, h))).filter(|p| !spec.home.starts_with(p) && !spec.j4n_home.starts_with(p));
    for p in homes.iter().flat_map(|h| row.hide.iter().map(|p| expand(p, h))).chain([spec.j4n_home.clone(), real_home.join(".j4n")]).chain(logins).chain(away) {
        if !hidden.contains(&p) && !(hide_home && homes.iter().any(|h| p.starts_with(h))) {
            hidden.push(p);
        }
    }
    for p in hidden.iter().filter(|p| (fs.exists)(p)) {
        each(if (fs.is_dir)(p) { &row.hide_dir } else { &row.hide_file }, p, &mut out);
    }
    let session = if spec.session.shown { Vec::new() } else { session_args(row, spec, fs) };
    out.extend(session.iter().cloned());
    // after the hiding, so a folder under J4n's home (the kit's packages) is bound back, read-only
    // and the folder of the program's real file (and its interpreter's), under a hidden home
    let bins: Vec<PathBuf> = program.map(|p| p.binds.iter().filter(|b| (fs.exists)(b)).cloned().collect()).unwrap_or_default();
    // a program's folder bound back after the hiding must not bring back what is hidden: a home, J4n's home, a login or a credential
    // the row names (each of every home, hidden by the home's own emptying or not), nor lie in a credential's folder
    let creds: Vec<PathBuf> = homes.iter().flat_map(|h| row.hide.iter().map(|p| expand(p, h))).collect();
    let guarded: Vec<PathBuf> = homes.iter().map(|h| h.to_path_buf()).chain(creds.iter().cloned()).chain([spec.j4n_home.clone(), real_home.join(".j4n")]).chain(homes.iter().flat_map(|h| spec.forms.iter().filter(|f| f.path.starts_with("~/")).map(|f| expand(&f.path, h)))).collect();
    for b in &bins {
        let rb = (fs.real)(b);
        let holds = guarded.iter().find(|g| g.starts_with(b) || (fs.real)(g).starts_with(&rb)).or_else(|| creds.iter().find(|c| b.starts_with(c) || rb.starts_with((fs.real)(c))));
        if let Some(g) = holds {
            return Err(format!(
                "the program's folder {} would be bound back into the box, and {} with it, which the box hides; install the program in a folder of its own and give its file as the absolute `program` of its connector's row in your J4n home (`connectors/<id>.toml`)",
                b.display(),
                g.display()
            ));
        }
    }
    for p in launch.ro.iter().filter(|p| (fs.exists)(p)).chain(&bins) {
        each(&row.ro, p, &mut out);
    }
    // a login shown as a copy is not bound itself: without its copy it stays read-only, as the host is; with the config in J4n's folder, no
    // login is bound at all
    let copied: Vec<&Login> = forms(spec, &launch).into_iter().filter(|f| f.copy).collect();
    let logins: Vec<&String> = if spec.config.is_some() { Vec::new() } else { spec.login.iter().chain(&launch.login).collect() };
    let mut writable: Vec<PathBuf> = row.write_home.iter().chain(logins).filter(|p| !copied.iter().any(|f| f.path == **p)).map(|p| expand(p, &spec.home)).collect();
    writable.extend(spec.config.iter().cloned());
    // the project's own caches, J4n's: nothing the user runs reads them
    let caches: Vec<(&str, PathBuf)> = spec.box_dir.iter().flat_map(|b| [("XDG_CACHE_HOME", b.join("cache")), ("XDG_STATE_HOME", b.join("state"))]).collect();
    writable.extend(caches.iter().map(|(_, p)| p.clone()));
    if spec.read_only {
        // a task that only reads still sees its folder, which may be filed under a hidden one
        for p in own.iter().filter(|p| (fs.exists)(p)) {
            each(&row.ro, p, &mut out);
        }
    } else {
        writable.extend(own.iter().cloned());
    }
    let mut seen: Vec<PathBuf> = Vec::new();
    for p in writable.into_iter().filter(|p| (fs.exists)(p)) {
        if !seen.contains(&p) {
            each(&row.rw, &p, &mut out);
            seen.push(p);
        }
    }
    // the project's `.j4n` read-only after the project's bind (its rules, its settings and its Log are J4n's), its `run/` writable (the
    // task's own sockets); a link there is passed over, as code in an earlier box could have left it
    let dot = spec.dir.join(".j4n");
    if row.dot_j4n == "ro" && !spec.read_only && !(fs.link)(&dot) && (fs.exists)(&dot) && (fs.is_dir)(&dot) {
        each(&row.ro, &dot, &mut out);
        let run = dot.join("run");
        if !(fs.link)(&run) && (fs.exists)(&run) && (fs.is_dir)(&run) {
            each(&row.rw, &run, &mut out);
        }
    }
    // after every writable bind, which would uncover them: the folders that hold a wall onto themselves (a folder before what it holds),
    // then the walls, then the private folders
    for p in &w.held {
        each(&row.rw, p, &mut out);
    }
    for p in &w.ro {
        each(&row.ro, p, &mut out);
    }
    for p in &w.private {
        each(&row.hide_dir, p, &mut out);
    }
    // the host's trust lists over the project's own state folder, after its writable bind: read, never written
    for (src, at) in shown_state(row, spec, &launch, fs) {
        out.extend(row.view.iter().map(|t| t.replace("{src}", &src.to_string_lossy()).replace("{p}", &at.to_string_lossy())));
    }
    // J4n's helper: its file alone, read-only, after every writable bind (it may lie under a hidden home, or in the project)
    if let Some(h) = helper {
        if !(fs.exists)(&h.exe) {
            return Err(format!("J4n's helper {} is not there", h.exe.display()));
        }
        each(&row.ro, &h.exe, &mut out);
    }
    for f in &copied {
        let at = expand(&f.path, &spec.home);
        if let Some(src) = spec.box_dir.as_ref().map(|b| copy_of(b, &at))
            && (fs.exists)(&at)
            && (fs.exists)(&src)
        {
            out.extend(row.view_rw.iter().map(|t| t.replace("{src}", &src.to_string_lossy()).replace("{p}", &at.to_string_lossy())));
        }
    }
    // a variable the launch sets itself (an account's own caches) is its own
    for (k, p) in caches.iter().filter(|(k, p)| (fs.exists)(p) && !launch.env.contains_key(*k)) {
        out.extend(row.setenv.iter().map(|t| t.replace("{k}", k).replace("{v}", &p.to_string_lossy())));
    }
    // the config folder is the box's, whatever the launch says (an account's folder is under J4n's hidden home)
    if let Some(c) = spec.config.as_ref().filter(|c| (fs.exists)(c)) {
        out.extend(row.setenv.iter().map(|t| t.replace("{k}", "CLAUDE_CONFIG_DIR").replace("{v}", &c.to_string_lossy())));
    }
    if !spec.session.shown && !row.session.is_empty() {
        // after every bind a socket could lie under (a writable `~/.cache` holds other J4n homes), so no later bind uncovers one
        // the sockets' paths are real ones: so are these, or a project reached through a link would have its own sockets covered
        // the folders the row's own `session` empties (as applied: one not here is not emptied), not a fixed list
        let emptied: Vec<PathBuf> = tmpfs(&row.mounts).into_iter().chain(hidden).chain(tmpfs(&session)).map(|p| (fs.real)(&p)).collect();
        let bound: Vec<PathBuf> = spec.reads.iter().chain(&launch.ro).chain(&seen).chain(&bins).map(|p| (fs.real)(p)).collect();
        let own: Vec<PathBuf> = own.iter().map(|p| (fs.real)(p)).collect();
        // a folder tmpfs must not cover a path the box shows: the task's folders, a path bound back, a shown socket, the working folder, a view
        let shows: Vec<PathBuf> = own.iter().chain(&bound).cloned().chain(spec.session.show.iter().cloned()).chain([(fs.real)(&launch.cwd)]).chain(views.iter().map(|m| (fs.real)(&m.at))).collect();
        let mut runs: Vec<PathBuf> = Vec::new();
        let mut sockets: Vec<PathBuf> = Vec::new();
        for s in &spec.session.listening {
            let covered = emptied.iter().any(|e| s.starts_with(e)) && !bound.iter().any(|b| s.starts_with(b));
            if own.iter().any(|o| s.starts_with(o)) || spec.session.show.contains(s) || covered {
                continue;
            }
            match core_run(s, fs) {
                Some((run, _)) if !shows.iter().any(|p| p.starts_with(&run)) => {
                    if !runs.contains(&run) {
                        runs.push(run);
                    }
                }
                // a run folder that holds or is above what the box shows: the socket and its key are covered one by one
                Some((_, key)) => sockets.extend([s.clone(), key]),
                None => sockets.push(s.clone()),
            }
        }
        sockets.dedup();
        for s in sockets.iter().filter(|s| !runs.iter().any(|r| s.starts_with(r))) {
            each(&row.hide_file, s, &mut out);
        }
        for r in &runs {
            each(&row.hide_dir, r, &mut out);
        }
        for s in &spec.session.show {
            each(&row.ro, s, &mut out);
        }
    }
    each(&row.cwd, &launch.cwd, &mut out);
    for m in views {
        let template = if m.writable { &row.view_rw } else { &row.view };
        if template.is_empty() {
            return Err(format!("{} has no way to mount a view of {}", row.id, m.at.display()));
        }
        out.extend(template.iter().map(|t| t.replace("{src}", &m.src.to_string_lossy()).replace("{p}", &m.at.to_string_lossy())));
    }
    if !spec.net {
        out.extend(row.no_net.iter().cloned());
    }
    out.extend(row.end.iter().cloned());
    if launch.argv.is_empty() {
        return Err("there is no program to put behind the wall".into());
    }
    // the helper first after the wall: it walls the network and caps the file size, then runs the program
    if let Some(h) = helper {
        out.extend(h.words());
    }
    match program {
        Some(p) => out.extend(p.words.iter().chain(&launch.argv[1..]).cloned()),
        None => out.extend(launch.argv.iter().cloned()),
    }
    Ok(Launch { argv: out, ..launch })
}

/// The names `--unsetenv` is given (sorted, each once): every name of J4n's environment and of the launch's that the row's `env_keep`
/// does not keep, but one `box.pass` names (`spec.keep`), a variable the launch sets that is not one of `keys.pass` (the program's own:
/// its row's `pass` and `secrets`), a variable the row's `pre` sets, and the session's variables `box.show` keeps.
pub fn unset(keep: &[String], spec: &Spec, launch: &Launch, row: &BoxRow) -> Vec<String> {
    let kept = |n: &str| keep.iter().any(|k| k.strip_suffix('*').map_or(k == n, |p| n.starts_with(p)));
    let set_by_row: Vec<&String> = row.pre.windows(2).filter(|w| w[0] == "--setenv").map(|w| &w[1]).collect();
    let mut out: Vec<String> = spec
        .env
        .iter()
        .chain(launch.env.keys())
        .filter(|n| !kept(n) && !spec.keep.contains(n) && !set_by_row.contains(n) && !spec.session.keep.contains(n))
        .filter(|n| !(launch.env.contains_key(*n) && !spec.pass_all.contains(n)))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// What [`resolve`] reads of the host: the filesystem, and the first line of a file (`#!` and the interpreter).
pub struct Look<'a> {
    pub fs: &'a Fs<'a>,
    pub head: &'a dyn Fn(&Path) -> Option<String>,
}

/// Where `name` is found: itself when it holds a `/`, else the first file of that name in a folder of `path`.
fn find(name: &str, path: &str, fs: &Fs) -> Option<PathBuf> {
    if name.contains('/') {
        return Some(PathBuf::from(name)).filter(|p| p.is_absolute() && (fs.exists)(p));
    }
    path.split(':').filter(|d| d.starts_with('/')).map(|d| Path::new(d).join(name)).find(|p| (fs.exists)(p) && !(fs.is_dir)(p))
}

/// Launchers that run the tool named by the name they are called by (a version manager's or a toolchain's, a multi-call program).
const LAUNCHERS: [&str; 6] = ["mise", "rtx", "rustup", "volta-shim", "proto-shim", "busybox"];

/// Whether `found`, a link to `real` (a file of another name), is a command shim: a launcher that runs by the name it was called by, as
/// another name in its folder that leads to the same file, or a known launcher's name, says. A link to a script, to a file named by
/// its version (an npm or installer install) or to a file whose name begins with the link's (`python3` → `python3.12`) is an alias,
/// run by its real file.
fn shim(found: &Path, real: &Path, fs: &Fs) -> bool {
    let named = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if LAUNCHERS.contains(&named(real).as_str()) {
        return true;
    }
    if named(real).starts_with(&named(found)) {
        return false;
    }
    let folder = found.parent().unwrap_or(found);
    (fs.list)(folder).iter().any(|o| o != found && named(o) != named(real) && (fs.real)(o) == real)
}

/// One program by its name or path: the word it runs by and the folder bound for it. Found under a hidden home (by its path or its
/// real file), it runs by its real file, and a command shim ([`shim`]: a launcher that runs by the name it was called by) is refused,
/// as the box cannot follow it. Found elsewhere, it keeps its word: the same lookup finds it inside.
fn one(name: &str, path: &str, homes: &[&Path], shown: &[&Path], fs: &Fs) -> Result<(String, Option<PathBuf>), String> {
    let Some(found) = find(name, path, fs) else { return Ok((name.to_string(), None)) };
    let real = (fs.real)(&found);
    // under a hidden home and not in a folder the box binds back (the project's own `.venv/bin/python` is found inside as outside)
    let under = |p: &Path| homes.iter().any(|h| p.starts_with(h)) && !shown.iter().any(|s| p.starts_with(s));
    if !under(&found) && !under(&real) {
        return Ok((name.to_string(), None));
    }
    let base = |p: &Path| p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    if base(&real) != base(&found) && shim(&found, &real, fs) {
        return Err(format!(
            "`{name}` is {}, a link to `{}` ({}): a command shim, a launcher that runs the tool named by the name it is called by, so the box cannot run its real file. Give the program's own file as the absolute `program` of its connector's row in your J4n home (`connectors/<id>.toml`), or use the place `box`",
            found.display(),
            base(&real),
            real.display()
        ));
    }
    Ok((real.to_string_lossy().to_string(), real.parent().filter(|p| under(p)).map(Path::to_path_buf)))
}

/// The program `argv0` as a box that hides `homes` and binds `shown` back runs it: by [`one`], and for a script (`#!`) its interpreter too. An interpreter the
/// box finds otherwise than the script names it (through `env`, or by a link under a hidden home) is run with the script as its argument.
pub fn resolve(argv0: &str, path: &str, homes: &[&Path], shown: &[&Path], look: &Look) -> Result<Program, String> {
    let (word, bind) = one(argv0, path, homes, shown, look.fs)?;
    let mut binds: Vec<PathBuf> = bind.into_iter().collect();
    let script = find(argv0, path, look.fs).map(|f| (look.fs.real)(&f));
    let line = script.as_ref().and_then(|s| (look.head)(s)).unwrap_or_default();
    let Some(rest) = line.strip_prefix("#!") else { return Ok(Program { words: vec![word], binds }) };
    let mut words = rest.split_whitespace();
    let Some(named) = words.next() else { return Ok(Program { words: vec![word], binds }) };
    // `#!/usr/bin/env NAME args`: NAME is looked up on PATH; else the path is the interpreter and the rest one argument
    let (interp, args): (String, Vec<String>) = if Path::new(named).file_name().is_some_and(|n| n == "env") {
        let mut rest = words.skip_while(|w| w.starts_with('-') || w.contains('='));
        match rest.next() {
            Some(n) => (n.to_string(), rest.map(String::from).collect()),
            None => return Ok(Program { words: vec![word], binds }),
        }
    } else {
        let arg = words.collect::<Vec<_>>().join(" ");
        (named.to_string(), if arg.is_empty() { Vec::new() } else { vec![arg] })
    };
    let (run, bind) = one(&interp, path, homes, shown, look.fs).map_err(|why| format!("the interpreter of {argv0}: {why}"))?;
    binds.extend(bind.filter(|b| !binds.contains(b)));
    if run == interp {
        return Ok(Program { words: vec![word], binds });
    }
    let file = script.map_or(word, |s| s.to_string_lossy().to_string());
    Ok(Program { words: std::iter::once(run).chain(args).chain([file]).collect(), binds })
}

/// What a task's folders and its `reads` are, to tell what the wall hides of what its goal names.
pub struct Seen<'a> {
    /// The folders the task works in: they are bound, whatever is under them.
    pub own: Vec<PathBuf>,
    pub reads: &'a [PathBuf],
}

/// The notice, if there is one, that the wall hides a path the goal names: an absolute path that exists on the host, lies under a folder the wall makes
/// empty by a `--tmpfs` mount (a private `/tmp`) and is neither under the task's folders nor under a `reads` path. The task would look for it and not
/// find it, which is not what the wall is for: it is told, and how to have it seen. Credentials and J4n's own home stay hidden whatever is listed, so
/// they are not offered.
pub fn hidden_in_goal(row: &BoxRow, goal: &str, seen: &Seen, exists: &dyn Fn(&Path) -> bool) -> Option<String> {
    let walls: Vec<PathBuf> = row.mounts.windows(2).filter(|w| w[0] == "--tmpfs").map(|w| PathBuf::from(&w[1])).collect();
    let mut named: Vec<PathBuf> = Vec::new();
    for word in goal.split(|c: char| c.is_whitespace() || "\"'`()[]{}<>,;".contains(c)) {
        let word = word.trim_end_matches(['.', ':', '!', '?']);
        let p = Path::new(word);
        if !word.starts_with('/') || word.len() < 2 || p.components().any(|c| matches!(c, std::path::Component::ParentDir)) {
            continue;
        }
        let hidden = walls.iter().any(|w| p.starts_with(w));
        let shown = seen.own.iter().chain(seen.reads).any(|o| p.starts_with(o));
        if hidden && !shown && exists(p) && !named.contains(&p.to_path_buf()) {
            named.push(p.to_path_buf());
        }
    }
    if named.is_empty() {
        return None;
    }
    named.truncate(5);
    let list = named.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ");
    Some(format!("the box hides {list}; list {} in the step's `reads` to see {}", if named.len() == 1 { "it" } else { "them" }, if named.len() == 1 { "it" } else { "them" }))
}

/// Run the probe of a wall: a trivial program behind it. The error says what the wall said.
fn probe(row: &BoxRow) -> Result<(), String> {
    let (cmd, args) = row.probe.split_first().ok_or_else(|| format!("box `{}` has no probe", row.id))?;
    match j4n_core::host::keyless(&mut Command::new(cmd)).args(args).stdin(Stdio::null()).output() {
        Ok(o) if o.status.success() => Ok(()),
        Ok(o) => {
            let said = String::from_utf8_lossy(&o.stderr);
            let said = said.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("").trim();
            Err(format!("`{}` exited {}{}", row.probe.join(" "), o.status.code().map_or("by signal".into(), |c| c.to_string()), if said.is_empty() { String::new() } else { format!(": {said}") }))
        }
        Err(e) => Err(format!("`{cmd}` cannot run: {e}")),
    }
}

/// What to do when no wall can run here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unavailable {
    /// The task is refused, with the way out.
    Refuse,
    /// It runs where its inner place puts it, unboxed, and says so.
    Here,
}

impl Unavailable {
    pub fn parse(word: &str) -> Unavailable {
        if word.trim() == "here" { Unavailable::Here } else { Unavailable::Refuse }
    }
}

/// The rows of the Table, by id.
pub fn rows(tables: &Tables) -> (Vec<BoxRow>, Vec<Problem>) {
    let (mut list, mut problems) = (Vec::new(), Vec::new());
    for id in tables.ids(BoxRow::NAME) {
        match tables.get::<BoxRow>(id) {
            Ok(row) => list.push(row),
            Err(p) => problems.push(p),
        }
    }
    (list, problems)
}

/// Which wall `box.use` names (`auto`: the first row whose probe passes), proven once and kept.
enum Wall {
    Unproven,
    Found(Arc<BoxRow>),
    None(String),
}

pub struct Boxed {
    id: String,
    inner: Arc<dyn Place>,
    rows: Vec<BoxRow>,
    choice: String,
    unavailable: Unavailable,
    net: bool,
    /// `box.session = shown`: the desktop session and the host's sockets are not hidden.
    session_shown: bool,
    /// `box.show`: the words that bring back one socket each.
    show: String,
    home: PathBuf,
    /// The user's own home (the passwd entry), when the program is given another.
    real_home: PathBuf,
    j4n_home: PathBuf,
    /// The connectors' logins whose parts are walled.
    forms: Vec<Login>,
    /// The names `box.pass` keeps (of `keys.pass`) in a row with `env_keep`, and the names of `keys.pass`.
    keep: Vec<String>,
    pass_all: Vec<String>,
    /// The place needs the one row it names (`choice`): no other is tried, and when it cannot run the task is refused.
    pinned: bool,
    /// The project the tasks are of, as the last prepare said: its caches are filed by its key.
    root: Mutex<Option<PathBuf>>,
    wall: Mutex<Wall>,
    /// The redactor and the name globs of the pack `guard` when it is on; none, and nothing below runs.
    guard: Option<(Redactor, Vec<String>)>,
    covers: Mutex<HashMap<String, Vec<Cover>>>,
    checked: Mutex<HashSet<String>>,
    /// J4n's own program, run as its helper (`boxinit`) by a row with `net = "landlock"`.
    helper: Option<PathBuf>,
    /// `box.mem`, `box.tasks` and `box.fsize`: the caps of a row with a `scope` and of the helper.
    mem: String,
    tasks: String,
    fsize: String,
    /// `box.all` is on: the refusal names it, not `box.unavailable`.
    all: bool,
}

/// Whether `box.all` puts every task of the folder in a box.
pub fn all_boxed(settings: &Settings) -> bool {
    matches!(settings.word("box.all", "off"), "box" | "sealed")
}

impl Boxed {
    pub fn new(id: &str, inner: Arc<dyn Place>, rows: Vec<BoxRow>, settings: &Settings, home: &Path, j4n_home: &Path) -> Boxed {
        Boxed {
            id: id.to_string(),
            inner,
            rows,
            choice: settings.word("box.use", "auto").to_string(),
            // with every task of the folder boxed (`box.all`), a box that cannot run refuses the task, whatever `box.unavailable` says
            unavailable: if all_boxed(settings) { Unavailable::Refuse } else { Unavailable::parse(settings.word("box.unavailable", "refuse")) },
            all: all_boxed(settings),
            net: !matches!(settings.get("box.net"), Some(j4n_core::value::Value::Bool(false))),
            session_shown: settings.word("box.session", "hidden") == "shown",
            show: settings.word("box.show", "").split_whitespace().collect::<Vec<_>>().join(" "),
            home: home.to_path_buf(),
            real_home: home.to_path_buf(),
            j4n_home: j4n_home.to_path_buf(),
            forms: Vec::new(),
            keep: settings.word("box.pass", "").split_whitespace().map(String::from).collect(),
            pass_all: Vec::new(),
            pinned: false,
            root: Mutex::new(None),
            wall: Mutex::new(Wall::Unproven),
            guard: None,
            covers: Mutex::default(),
            checked: Mutex::default(),
            helper: None,
            mem: settings.word("box.mem", "2G").trim().to_string(),
            tasks: (settings.num("box.tasks", 512.0).max(1.0) as u64).to_string(),
            fsize: settings.word("box.fsize", "1G").trim().to_string(),
        }
    }

    /// J4n's own program (its file), which a row with `net = "landlock"` runs inside the box as its helper. Without it such a row
    /// refuses.
    pub fn helper(mut self, exe: &Path) -> Boxed {
        self.helper = Some(exe.to_path_buf());
        self
    }

    /// What a row with a helper or a scope needs here, or why it cannot run: the kernel's Landlock, J4n's helper, a valid `box.fsize`
    /// and the scope's program on J4n's `PATH`. The scope's words, with that program as found, when the row has one.
    fn caps(&self, row: &BoxRow) -> Result<Vec<String>, String> {
        if row.net == "landlock" {
            let abi = landlock_abi();
            if abi < LANDLOCK_ABI {
                return Err(format!("{} walls the network with Landlock, and this kernel's Landlock is {} (ABI {LANDLOCK_ABI} or newer is needed)", row.id, if abi == 0 { "off or missing".to_string() } else { format!("ABI {abi}") }));
            }
            if self.helper.is_none() {
                return Err(format!("{} runs J4n's helper first, and J4n's own program was not found", row.id));
            }
            if bytes(&self.fsize).is_none() {
                return Err(format!("`box.fsize` is `{}`, which is no size (a number, or one with K, M, G or T after it)", self.fsize));
            }
        }
        if row.scope.is_empty() {
            return Ok(Vec::new());
        }
        if self.mem.is_empty() || self.mem.contains(char::is_whitespace) || self.tasks.is_empty() || self.tasks.contains(char::is_whitespace) {
            return Err(format!("`box.mem` (`{}`) and `box.tasks` (`{}`) must each be one word", self.mem, self.tasks));
        }
        let tool = &row.scope[0];
        let path = std::env::var("PATH").unwrap_or_default();
        let found = if tool.contains('/') { Some(PathBuf::from(tool)).filter(|p| p.is_file()) } else { std::env::split_paths(&path).map(|d| d.join(tool)).find(|p| p.is_file()) };
        let Some(found) = found else {
            return Err(format!("{} starts the box in a scope with caps, and `{tool}` is not on J4n's PATH (a user systemd is needed); use the place `box` or `here`", row.id));
        };
        let mut words = scope_words(row, &self.mem, &self.tasks);
        words[0] = found.to_string_lossy().into_owned();
        Ok(words)
    }

    /// The user's own home, when it is not the one the program is given: its credentials, its agents' logins and its J4n home are hidden
    /// as well.
    pub fn real_home(mut self, real: &Path) -> Boxed {
        self.real_home = real.to_path_buf();
        self
    }

    /// The connectors' logins: a launch that names one in its table form gets its walls, and under another home each is hidden in the
    /// user's own.
    pub fn logins(mut self, forms: Vec<Login>) -> Boxed {
        // the plain ones too: under another home, every login of the user's own is hidden
        self.forms = forms;
        self
    }

    /// The names of `keys.pass`: a row that keeps only some of the environment (`env_keep`) drops one the launch carries unless
    /// `box.pass` names it. The launch's other variables are its program's own (its row's `pass` and `secrets`) and stay.
    pub fn keys(mut self, pass_all: Vec<String>) -> Boxed {
        self.pass_all = pass_all;
        self
    }

    /// The place runs behind this one row, whatever `box.use` says, and refuses a task when it cannot run, whatever `box.unavailable`
    /// says: a place that promises a stricter wall never runs with a weaker one or none.
    pub fn pinned(mut self, row: &str) -> Boxed {
        self.choice = row.to_string();
        self.unavailable = Unavailable::Refuse;
        self.pinned = true;
        self
    }

    /// The pack `guard` is on: the secret files `guard.files` names (and the redactor changes) are shown as their view.
    pub fn guarded(mut self, red: &Redactor, settings: &Settings) -> Boxed {
        self.guard = Some((red.clone(), settings.word("guard.files", "").split_whitespace().map(String::from).collect()));
        self
    }

    /// Make the views of the secret files of the task's folder, and keep them for `wrap` and `settle`.
    fn cover(&self, site: &Site, row: &BoxRow, writable: bool) -> Result<Vec<String>, String> {
        let Some((red, globs)) = &self.guard else { return Ok(Vec::new()) };
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        std::hash::Hash::hash(&site.dir, &mut hash);
        let keep = self.j4n_home.join("views").join(format!("{}-{:x}", site.task, std::hash::Hasher::finish(&hash)));
        drop(std::fs::remove_dir_all(&keep));
        let (covers, left) = view::find(red, globs, &site.dir, &keep, writable)?;
        if !covers.is_empty() && row.view.is_empty() {
            return Err(format!("`{}` has no way to mount a view, so the secret files of {} would show as they are. Use a box that can, or turn the pack `guard` off", row.id, site.dir.display()));
        }
        let notes = view::notes(&covers, &left);
        self.covers.lock().unwrap_or_else(|e| e.into_inner()).insert(site.task.clone(), covers);
        Ok(notes)
    }

    /// Put what the program wrote into the views back into the real files, and let go of the copies.
    fn write_back(&self, site: &Site) -> Vec<String> {
        let covers = self.covers.lock().unwrap_or_else(|e| e.into_inner()).remove(&site.task).unwrap_or_default();
        let mut notes = Vec::new();
        for c in covers.iter().filter(|c| c.writable) {
            let Ok(edited) = std::fs::read_to_string(&c.src) else { continue };
            if edited == c.view {
                continue;
            }
            let said = match std::fs::read_to_string(&c.canon) {
                Ok(now) if now == c.real => view::merge(c, &edited).and_then(|text| std::fs::write(&c.canon, text).map_err(|e| e.to_string())),
                _ => Err("it was changed on the host meanwhile".into()),
            };
            notes.push(match said {
                Ok(()) => format!("guard: {} was edited, and its values are back in it", c.name),
                Err(why) => format!("guard: the edits to {} were not applied ({why}); the file is as it was", c.name),
            });
        }
        if let Some(c) = covers.first() {
            drop(std::fs::remove_dir_all(c.src.parent().unwrap_or(&c.src)));
        }
        notes
    }

    /// The mounts of the views of this task's secret files. A site `prepare` did not make (a later task that works there) gets
    /// them read-only.
    fn mounts(&self, site: &Site, row: &BoxRow) -> Result<Vec<Mount>, String> {
        if self.guard.is_none() {
            return Ok(Vec::new());
        }
        if !self.covers.lock().unwrap_or_else(|e| e.into_inner()).contains_key(&site.task) {
            self.cover(site, row, false)?;
        }
        let covers = self.covers.lock().unwrap_or_else(|e| e.into_inner());
        Ok(covers.get(&site.task).into_iter().flatten().flat_map(Cover::mounts).collect())
    }

    /// The wall, proven; or why there is none.
    fn wall(&self) -> Result<Arc<BoxRow>, String> {
        let mut wall = self.wall.lock().unwrap_or_else(|e| e.into_inner());
        if matches!(*wall, Wall::Unproven) {
            let named: Vec<&BoxRow> = self.rows.iter().filter(|r| self.choice == "auto" || r.id == self.choice).collect();
            *wall = if named.is_empty() {
                Wall::None(match (self.choice.as_str(), self.pinned) {
                    ("auto", _) => "no box is described (kind `box`)".into(),
                    (row, true) => format!("the box `{row}` is not described"),
                    (row, false) => format!("`box.use` names `{row}`, which is no box"),
                })
            } else {
                let mut why = Vec::new();
                match named.iter().find(|r| probe(r).map_err(|e| why.push(format!("{}: {e}", r.id))).is_ok()) {
                    Some(r) => Wall::Found(Arc::new((*r).clone())),
                    None => Wall::None(why.join("; ")),
                }
            };
        }
        match &*wall {
            Wall::Found(r) => Ok(r.clone()),
            Wall::None(why) => Err(why.clone()),
            Wall::Unproven => Err("no box".into()),
        }
    }
}

/// Make what the walls of this launch need before its box starts: the project's caches (and the targets of the home's state parts
/// they show), each missing part a wall binds over, and the
/// copy a login shows. A part is made new and never written through a link; nothing that is there is changed.
fn ready(spec: &Spec, fs: &Fs, launch: &Launch, state_ro: &[String]) -> Result<(), String> {
    use std::io::Write;
    use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
    // the doer's config folder first, so its parts are made in it
    if let Some(c) = &spec.config {
        j4n_core::state::private_dir(c).map_err(|e| format!("the doer's config folder {}: {e}", c.display()))?;
    }
    let Some(box_dir) = &spec.box_dir else { return Ok(()) };
    for sub in ["cache", "state"] {
        j4n_core::state::private_dir(&box_dir.join(sub)).map_err(|e| format!("the project's box cache {}: {e}", box_dir.join(sub).display()))?;
    }
    // the targets of the host's state parts the box shows, one folder at a time and never through a link (an earlier box wrote here):
    // a part whose way down is a link is not made, and so not shown
    let state = box_dir.join("state");
    if !launch.env.contains_key("XDG_STATE_HOME") && !std::fs::symlink_metadata(&state).is_ok_and(|m| m.file_type().is_symlink()) {
        for part in state_ro.iter().map(Path::new).filter(|p| p.components().all(|c| matches!(c, std::path::Component::Normal(_)))) {
            let src = spec.home.join(".local/state").join(part);
            if !src.exists() {
                continue;
            }
            let mut at = state.clone();
            for c in part.components() {
                at.push(c);
                if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
                    break;
                }
                let last = at == state.join(part);
                let made = if last && !src.is_dir() {
                    std::fs::OpenOptions::new().write(true).create_new(true).open(&at).map(drop)
                } else {
                    std::fs::DirBuilder::new().mode(0o700).create(&at)
                };
                if made.is_err() && !at.exists() {
                    break;
                }
            }
        }
    }
    for (at, what) in needs(spec, fs, launch) {
        // the last part only, and never through a link: the folder it is made in is there (`needs` names no part under a link)
        let made = match what {
            Made::Dir => std::fs::create_dir(&at),
            Made::File(text) => std::fs::OpenOptions::new().write(true).create_new(true).open(&at).and_then(|mut f| f.write_all(text.as_bytes())),
        };
        // there already is fine; a link to nothing in its place is not, as the wall would have nothing to bind over
        match made {
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists || !at.exists() => return Err(format!("{} could not be made to wall it in the box: {e}", at.display())),
            _ => {}
        }
    }
    for f in forms(spec, launch).into_iter().filter(|f| f.copy) {
        let at = expand(&f.path, &spec.home);
        if !at.is_file() {
            continue;
        }
        let to = copy_of(box_dir, &at);
        let dir = to.parent().unwrap_or(box_dir);
        j4n_core::state::private_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        // made beside and renamed in: a program started before keeps the copy it was given
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let tmp = dir.join(format!(".{}-{n}.{}", std::process::id(), to.file_name().unwrap_or_default().to_string_lossy()));
        let copied = std::fs::read(&at).and_then(|bytes| {
            let mut out = std::fs::OpenOptions::new().write(true).create(true).truncate(true).mode(0o600).open(&tmp)?;
            out.write_all(&bytes)?;
            std::fs::rename(&tmp, &to)
        });
        copied.map_err(|e| format!("the copy of {} for the box could not be made: {e}", at.display()))?;
    }
    Ok(())
}

/// The first line of a file, as far as its first 256 bytes go: a script's `#!`.
fn head(p: &Path) -> Option<String> {
    use std::io::Read;
    let mut buf = [0u8; 256];
    let n = std::fs::File::open(p).and_then(|mut f| f.read(&mut buf)).ok()?;
    let text = String::from_utf8_lossy(&buf[..n]);
    Some(text.lines().next().unwrap_or_default().to_string())
}

/// The id of the sealed box's row: the places `sealed` and `worktree-sealed` are pinned to it, and the places `box` and `worktree-box`
/// never pick it.
pub const SEALED: &str = "bwrap-sealed";

/// The real path of a socket that is there.
fn real_socket(p: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::FileTypeExt;
    std::fs::canonicalize(p).ok().filter(|r| std::fs::metadata(r).is_ok_and(|m| m.file_type().is_socket()))
}

// SAFETY: the declaration matches libc's `getuid(2)` (no arguments, a `uid_t`, `u32` on the Linux this runs on), and the process links libc.
unsafe extern "C" {
    fn getuid() -> u32;
}

fn uid() -> u32 {
    // SAFETY: no arguments, and it cannot fail.
    unsafe { getuid() }
}

impl Boxed {
    /// What of the session this box hides, read now: the box is built from the sockets that listen at its start. A host whose sockets
    /// cannot be read is no box that hides them: the task is refused rather than run with every socket shown.
    fn session(&self, row: &BoxRow) -> Result<Session, String> {
        if self.session_shown || row.session.is_empty() {
            return Ok(Session { shown: self.session_shown, ..Session::default() });
        }
        let (show, keep) = shown(&self.show, &|k| std::env::var(k).ok(), &real_socket);
        // the inodes of this process's own sockets, from its descriptors (`socket:[N]`)
        let held: Vec<u64> = std::fs::read_dir("/proc/self/fd")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| std::fs::read_link(e.path()).ok()?.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok())
            .collect();
        let text = std::fs::read_to_string("/proc/net/unix").map_err(|e| format!("the host's sockets cannot be read to hide them (/proc/net/unix: {e}); set `box.session` to `shown` to run with them shown"))?;
        Ok(Session { shown: false, listening: listeners(&text, &held, &real_socket), show, keep })
    }

    /// The words of the wall a site's programs run behind, as `wrap` reads them: the box's row, whether the folder is read-only, the paths
    /// the task's `reads` shows through it, and the task whose views of secret files it mounts (those are its own copies, gone at its
    /// settle, so no other task's turn shares them; with the guard on and no views made yet, it may mount some). Empty when no box can run
    /// (the task then runs unboxed). It makes nothing: a site looked up is not covered by it.
    fn wall_word(&self, site: &Site) -> String {
        let Ok(row) = self.wall() else { return String::new() };
        let mut word = format!("{}:{}", row.id, if site.read_only { "ro" } else { "rw" });
        for read in &site.reads {
            word.push_str(&format!(" reads:{}", read.display()));
        }
        let views = self.guard.is_some() && self.covers.lock().unwrap_or_else(|e| e.into_inner()).get(&site.task).is_none_or(|c| !c.is_empty());
        if views {
            word.push_str(&format!(" views:{}", site.task));
        }
        if self.session_shown {
            word.push_str(" session:shown");
        }
        if !self.show.is_empty() {
            word.push_str(&format!(" show:{}", self.show.replace(' ', ",")));
        }
        // a child started with other caps or another network wall is not the same child
        if !row.net.is_empty() {
            word.push_str(&format!(" net:{} fsize:{}", row.net, self.fsize));
        }
        if !row.scope.is_empty() {
            word.push_str(&format!(" scope:mem={},tasks={}", self.mem, self.tasks));
        }
        word
    }

    /// The site the inner place gives (`inner`: its prepare, or its reopen), with the walls put up around it.
    fn walled(&self, cx: &Prepare, inner: &dyn Fn(&Prepare) -> Result<Site, Problem>) -> Result<Site, Problem> {
        *self.root.lock().unwrap_or_else(|e| e.into_inner()) = Some(cx.root.to_path_buf());
        let mut site = match (self.wall(), self.unavailable) {
            (Ok(row), _) => {
                if let Err(why) = self.caps(&row) {
                    return Err(Problem::refused("box", format!("the place `{}` cannot run here: {why}", self.id)));
                }
                let mut site = inner(cx)?;
                let session = if self.session_shown || row.session.is_empty() { "" } else { ", and so are the desktop session and the host's other path sockets (not abstract ones, nor loopback ports while the network is on)" };
                site.notes.push(format!("{BEHIND}{}: {} is {}; the host is read-only, credentials and J4n's own folder are hidden{session}", row.id, site.dir.display(), if site.read_only { "read-only" } else { "writable" }));
                if row.login == "project" {
                    site.notes.push("the home is hidden: the doer keeps its config in J4n's folder for this project and sees no sign-in of yours; claude signs in here by a token in J4n's environment (`CLAUDE_CODE_OAUTH_TOKEN`), and every key variable of its row (`pass`: the sign-in tokens and Bedrock's three AWS keys) that is set there is kept, for its Bash's children too".into());
                }
                site
            }
            (Err(why), Unavailable::Here) => {
                let mut site = inner(cx)?;
                site.notes.push(format!("no box can run here ({why}), so this task runs unboxed{}", if self.guard.is_some() { " and its secret files are not covered" } else { "" }));
                site
            }
            (Err(why), _) if self.pinned => {
                return Err(Problem::refused("box", format!("the place `{}` runs only behind the box `{}`, which cannot run here ({why}). Use the place `box` or `here`", self.id, self.choice)));
            }
            (Err(why), _) if self.all => {
                return Err(Problem::refused("box", format!("no box can run here ({why}), and `box.all` puts every task of this folder in a box, so it does not run unboxed, whatever `box.unavailable` says. Turn `box.all` off in J4n's home to run it elsewhere")));
            }
            (Err(why), Unavailable::Refuse) => {
                return Err(Problem::refused("box", format!("no box can run here ({why}). Use the place `here`, or set `box.unavailable` to `here` to run unboxed")));
            }
        };
        site.read_only = cx.spec.tune.mode == j4n_core::task::Mode::Read;
        site.reads = cx.spec.reads.iter().map(PathBuf::from).collect();
        if let Ok(row) = self.wall() {
            let seen = Seen { own: std::iter::once(site.dir.clone()).chain(site.also.iter().cloned()).collect(), reads: &site.reads };
            site.notes.extend(hidden_in_goal(&row, &cx.spec.goal, &seen, &|p| p.exists()));
        }
        if let (Some(_), Ok(row)) = (&self.guard, self.wall()) {
            site.notes.extend(self.cover(&site, &row, !site.read_only).map_err(|why| Problem::refused("box", why))?);
        }
        // after the views are made, so the word sees them
        site.wall = self.wall_word(&site);
        Ok(site)
    }
}

impl Place for Boxed {
    fn id(&self) -> &str {
        &self.id
    }

    fn prepare(&self, cx: &Prepare) -> Result<Site, Problem> {
        self.walled(cx, &|cx| self.inner.prepare(cx))
    }

    /// The inner place takes the task back, and the walls are put up again as at its start.
    fn reopen(&self, cx: &Prepare) -> Result<Site, Problem> {
        self.walled(cx, &|cx| self.inner.reopen(cx))
    }

    fn wrap(&self, site: &Site, launch: Launch) -> Launch {
        let launch = self.inner.wrap(site, launch);
        // a program that cannot be put behind the wall is not run outside it: what runs instead says why
        let refused = |why: String| Launch { argv: vec!["/bin/false".into(), format!("j4n: {why}")], ..launch.clone() };
        let row = match self.wall() {
            Ok(row) => row,
            Err(why) if self.pinned => return refused(why),
            Err(_) => return launch,
        };
        let scope = match self.caps(&row) {
            Ok(s) => s,
            Err(why) => return refused(why),
        };
        let session = match self.session(&row) {
            Ok(s) => s,
            Err(why) => return refused(why),
        };
        let root = self.root.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_else(|| site.dir.clone());
        let box_dir = self.j4n_home.join("box").join(j4n_core::state::project_key(&root));
        let spec = Spec {
            dir: site.dir.clone(),
            also: site.also.clone(),
            read_only: site.read_only,
            login: Vec::new(),
            home: self.home.clone(),
            j4n_home: self.j4n_home.clone(),
            net: self.net && !launch.no_net,
            reads: site.reads.clone(),
            uid: uid(),
            session,
            real_home: self.real_home.clone(),
            box_dir: Some(box_dir),
            forms: self.forms.clone(),
            bin: None,
            env: if row.env_keep.is_some() { std::env::vars_os().filter_map(|(k, _)| k.into_string().ok()).collect() } else { Vec::new() },
            keep: self.keep.clone(),
            pass_all: self.pass_all.clone(),
            config: (row.login == "project").then(|| self.j4n_home.join("projects").join(j4n_core::state::project_key(&root)).join("doer")),
            helper: (row.net == "landlock").then(|| self.helper.clone()).flatten().map(|exe| Helper {
                exe,
                ports: ports(&|k| launch.env.get(k).cloned().or_else(|| std::env::var(k).ok())),
                fsize: bytes(&self.fsize).unwrap_or(u64::MAX),
            }),
        };
        let list = |p: &Path| std::fs::read_dir(p).map(|d| d.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        let link = |p: &Path| p.symlink_metadata().is_ok_and(|m| m.file_type().is_symlink());
        let fs = Fs { exists: &|p| p.exists(), is_dir: &|p| p.is_dir(), real: &|p| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()), list: &list, link: &link };
        let mut spec = spec;
        if row.bin == "resolve" {
            let homes: Vec<&Path> = [self.home.as_path(), self.real_home.as_path()].into_iter().filter(|h| !h.as_os_str().is_empty()).collect();
            let path = launch.env.get("PATH").cloned().or_else(|| std::env::var("PATH").ok()).unwrap_or_default();
            let look = Look { fs: &fs, head: &head };
            let shown: Vec<&Path> = std::iter::once(site.dir.as_path()).chain(site.also.iter().map(PathBuf::as_path)).collect();
            match launch.argv.first().map(|a| resolve(a, &path, &homes, &shown, &look)) {
                Some(Ok(p)) => spec.bin = Some(p),
                Some(Err(why)) => return refused(why),
                None => {}
            }
        }
        if let Err(why) = ready(&spec, &fs, &launch, &row.state_ro) {
            return refused(why);
        }
        let mounts = match self.mounts(site, &row) {
            Ok(m) => m,
            Err(why) => return refused(why),
        };
        let wrapped = match argv_with(&row, &spec, &fs, launch.clone(), &mounts) {
            Ok(w) => w,
            Err(why) => return refused(why),
        };
        // the check after mounting, once for each command line: a reader inside the wall must get the view (the wall's words end where
        // the program's begin, which a resolved program may have made more)
        let program = spec.bin.as_ref().map_or(1, |p| p.words.len()) + spec.helper.as_ref().map_or(0, |h| h.words().len());
        let prefix = &wrapped.argv[..wrapped.argv.len() - (launch.argv.len() - 1 + program).min(wrapped.argv.len())];
        let key = prefix.join("\0");
        if !mounts.is_empty() && !self.checked.lock().unwrap_or_else(|e| e.into_inner()).contains(&key) {
            if let Err(why) = view::verify(prefix, &mounts) {
                return refused(why);
            }
            self.checked.lock().unwrap_or_else(|e| e.into_inner()).insert(key);
        }
        // the scope from outside the wall, after the check (which makes no scope)
        if scope.is_empty() { wrapped } else { Launch { argv: scope.into_iter().chain(wrapped.argv).collect(), ..wrapped } }
    }

    fn settle(&self, site: &Site) -> Settled {
        // before the inner place looks at what changed: a file written back is a change
        let notes = self.write_back(site);
        let mut settled = self.inner.settle(site);
        settled.notes.extend(notes);
        settled
    }

    fn let_go(&self, task: &str) {
        // a view's covers are read-only: nothing was written into them to put back
        let covers = self.covers.lock().unwrap_or_else(|e| e.into_inner()).remove(task).unwrap_or_default();
        if let Some(c) = covers.first() {
            drop(std::fs::remove_dir_all(c.src.parent().unwrap_or(&c.src)));
        }
    }

    fn site_of(&self, task: &str) -> Option<Site> {
        self.inner.site_of(task).map(|mut site| {
            site.wall = self.wall_word(&site);
            site
        })
    }

    fn take(&self, task: &str, how: Take) -> Result<Taken, Problem> {
        self.inner.take(task, how)
    }

    fn share(&self, task: &str, rel: &str, from: &std::path::Path) -> Result<j4n_core::place::Shared, String> {
        self.inner.share(task, rel, from)
    }
}
