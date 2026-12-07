//! The data socket, driven from outside as the desktop app drives it: `j4n serve` with the scripted `test` doer in a fresh project, and
//! clients of `j4n-wire`'s blocking `Link` on its socket. A client says hello with the key, watches, says a line and reads its chat to the
//! end; a second client sees the first's line; a wrong key is refused; the socket and its files go when a SIGTERM ends the process. What
//! a client is told (the hello, the answers, the questions and the chat it holds at the end) is a golden, with seqs, times and ids
//! normalised; the changes that bring it there are not, since how many there are is a matter of timing.

use crate::run_cases::{Dirs, connector, log_events, program};
use crate::support::{PATIENCE, read_text, root};
use j4n_proto::Row;
use j4n_wire::{Client, Link, Place, Server, Topic};
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Instant;

const GOLDEN: &str = "crates/j4n/tests/wire_cases/transcript.jsonl";

// SAFETY: the declaration matches libc's `kill(2)` (two integers in, one out), and the test links libc.
unsafe extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
}

/// `j4n serve` in a project of its own; the process is ended with the test when it is still there.
struct Serving {
    child: Child,
    d: Dirs,
}

impl Drop for Serving {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

/// `nohup`: started with SIGHUP ignored, as `nohup j4n serve &` starts it.
fn start(tag: &str, on: bool, nohup: bool) -> Serving {
    start_in(Dirs::new(tag), "test", on, nohup)
}

/// [`start`] in folders made ready, with `doer` doing the work.
fn start_in(d: Dirs, doer: &str, on: bool, nohup: bool) -> Serving {
    if on {
        fs::write(d.j4n_home().join("settings/wire-on.toml"), "api = 1\n[[setting]]\nid = \"wire.on\"\nvalue = true\n").unwrap();
    }
    fs::create_dir_all(d.dir.join("tmp")).unwrap();
    let mut cmd = if nohup { Command::new("sh") } else { Command::new(env!("CARGO_BIN_EXE_j4n")) };
    if nohup {
        cmd.args(["-c", &format!("trap '' HUP; exec \"$0\" serve --doer {doer}"), env!("CARGO_BIN_EXE_j4n")]);
    } else {
        cmd.args(["serve", "--doer", doer]);
    }
    let child = within(&mut cmd, &d)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(fs::File::create(d.dir.join("serve.err")).unwrap())
        .spawn()
        .expect("j4n starts");
    Serving { child, d }
}

/// `cmd` run in the project of `d`, with its homes and nothing else of this test's environment.
fn within<'a>(cmd: &'a mut Command, d: &Dirs) -> &'a mut Command {
    cmd.current_dir(d.project())
        .env_clear()
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .env("HOME", d.home())
        .env("J4N_HOME", d.j4n_home())
        .env("TMPDIR", d.dir.join("tmp"))
        .env("https_proxy", "http://127.0.0.1:9")
}

impl Serving {
    fn err(&self) -> String {
        read_text(&self.d.dir.join("serve.err")).unwrap_or_default()
    }

    fn run_dir(&self) -> PathBuf {
        self.d.j4n_home().join("run")
    }

    /// The served project, once its place file is there: the place, the socket and the key.
    fn place(&mut self) -> (Place, PathBuf, String) {
        let t = Instant::now();
        loop {
            if let Some((place, sock, key)) = Place::list(&self.run_dir()).into_iter().next() {
                return (place, sock, read_text(&key).expect("the key file is there with the place"));
            }
            assert!(self.child.try_wait().unwrap().is_none(), "j4n serve ended before it served: {}", self.err());
            assert!(t.elapsed() < PATIENCE, "no socket in {:?}: {}", PATIENCE, self.err());
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    fn signal(&self, sig: i32) {
        // SAFETY: a signal to this test's own child, by its pid.
        unsafe { kill(self.child.id() as i32, sig) };
    }

    fn term(&mut self) -> std::process::ExitStatus {
        self.signal(15);
        self.child.wait().unwrap()
    }
}

/// A client: what it holds of each topic, and the lines of what it was told that the golden keeps.
struct Side {
    link: Link,
    rows: Vec<(Topic, Vec<Row>)>,
    told: Vec<String>,
    answers: Vec<Server>,
    /// A list of the questions came.
    asked: bool,
    /// What the core waits on, as last told.
    busy: Option<Value>,
}

impl Side {
    fn connect(sock: &Path, key: &str) -> Side {
        let (link, hello) = Link::connect(sock, key, "j4n-test 0.0.0").expect("the hello is answered");
        // one long bound, never a short one: a read cut off by a timeout loses the part of the line it had read
        link.wait(Some(PATIENCE)).unwrap();
        let mut side = Side { link, rows: Vec::new(), told: Vec::new(), answers: Vec::new(), asked: false, busy: None };
        side.keep(&Server::Hello(hello));
        side
    }

    fn send(&mut self, c: Client) {
        self.told.push(format!("> {}", normal(serde_json::to_value(&c).unwrap())));
        self.link.send(&c).unwrap();
    }

    fn held(&self, topic: Topic) -> Option<&Vec<Row>> {
        self.rows.iter().find(|(t, _)| *t == topic).map(|(_, r)| r)
    }

    fn chat_says(&self, words: &str) -> bool {
        self.held(Topic::Chat).is_some_and(|rows| rows.iter().any(|r| r.cells.iter().any(|c| c.text.contains(words))))
    }

    fn answered(&self, id: u64) -> Option<&Server> {
        self.answers.iter().find(|a| matches!(a, Server::Ack { id: i, .. } | Server::Error { id: i, .. } if *i == json!(id)))
    }

    /// The golden keeps what is not a matter of timing: the hello, the answers, the notes, each new list of questions, and the first
    /// word of what the core waits on (its later ones come as the line is taken, a matter of timing).
    fn keep(&mut self, line: &Server) {
        if let Server::Value { topic: Topic::Busy, value, .. } = line {
            if self.busy.is_none() {
                self.told.push(format!("< {}", normal(serde_json::to_value(line).unwrap())));
            }
            self.busy = Some(value.clone());
        }
        if matches!(line, Server::Hello(_) | Server::Ack { .. } | Server::Error { .. } | Server::Note { .. } | Server::Asks { .. }) {
            let text = format!("< {}", normal(serde_json::to_value(line).unwrap()));
            if self.told.last() != Some(&text) {
                self.told.push(text);
            }
        }
        if matches!(line, Server::Ack { .. } | Server::Error { .. }) {
            self.answers.push(line.clone());
        }
        self.asked |= matches!(line, Server::Asks { .. });
        let Server::Rows { topic, reset, rows, put, drop, order, .. } = line else { return };
        if !self.rows.iter().any(|(t, _)| t == topic) {
            self.rows.push((*topic, Vec::new()));
        }
        let held = self.rows.iter_mut().find(|(t, _)| t == topic).map(|(_, r)| r).unwrap();
        if *reset {
            *held = rows.clone();
            return;
        }
        held.retain(|r| !drop.contains(&r.key));
        for p in put {
            match held.iter_mut().find(|r| r.key == p.key) {
                Some(r) => *r = p.clone(),
                None => held.push(p.clone()),
            }
        }
        if let Some(order) = order {
            held.sort_by_key(|r| order.iter().position(|k| *k == r.key));
        }
    }

    /// Read until `done` holds of what the client holds; J4n closing the connection first is a failure.
    fn until(&mut self, what: &str, done: impl Fn(&Side) -> bool) {
        while !done(self) {
            match self.link.take() {
                Ok(Some(line)) => self.keep(&line),
                other => panic!("waiting for {what}: {other:?}; told so far:\n{}", self.told.join("\n")),
            }
        }
    }

    /// Read until J4n closes the connection.
    fn until_closed(&mut self) {
        loop {
            match self.link.take() {
                Ok(Some(line)) => self.keep(&line),
                Ok(None) => return,
                Err(e) => panic!("the connection did not end cleanly: {e}"),
            }
        }
    }
}

/// A line of the golden: every run of digits is `#` (seqs, times, ids, the version), and the paths of the test's folders are gone.
fn normal(v: Value) -> String {
    fn walk(v: Value) -> Value {
        match v {
            Value::Number(_) => json!("#"),
            Value::String(s) => Value::String(digits(&s)),
            Value::Array(a) => Value::Array(a.into_iter().map(walk).collect()),
            // the build is the number, then the commit and its date, which change with every commit: the number stays
            Value::Object(o) => Value::Object(o.into_iter().map(|(k, v)| match (k.as_str(), v) {
                ("version", Value::String(s)) => (k, Value::String(digits(s.split(' ').next().unwrap_or_default()))),
                (_, v) => (k, walk(v)),
            }).collect()),
            other => other,
        }
    }
    // a time the chat words as a duration is one word whatever its size: `850ms`, `4s` and `1m05s` alike
    fn digits(s: &str) -> String {
        let d = digit_runs(s);
        if ["#ms", "#s", "#m#s", "#h#m", "#d#h"].contains(&d.as_str()) { "#dur".into() } else { d }
    }
    fn digit_runs(s: &str) -> String {
        let mut out = String::new();
        for c in s.chars() {
            if !c.is_ascii_digit() {
                out.push(c);
            } else if !out.ends_with('#') {
                out.push('#');
            }
        }
        out
    }
    walk(v).to_string()
}

fn watch(id: u64, topic: Topic) -> Client {
    Client::Watch { id: json!(id), topic, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: String::new(), session: String::new() }
}

fn mode(path: &Path) -> u32 {
    fs::metadata(path).unwrap().permissions().mode() & 0o777
}

#[test]
fn a_client_of_another_process_says_a_line_reads_its_chat_and_the_socket_goes_with_the_process() {
    let mut s = start("wire", true, false);
    let (place, sock, key) = s.place();
    assert_eq!((place.pid, place.api), (s.child.id(), j4n_wire::API));
    assert_eq!(Path::new(&place.project), s.d.project().canonicalize().unwrap());
    assert_eq!(mode(&s.run_dir()), 0o700);
    let files: Vec<PathBuf> = ["sock", "key", "json"].iter().map(|ext| sock.with_extension(ext)).collect();
    for f in &files {
        assert_eq!(mode(f), 0o600, "{}", f.display());
    }
    assert_eq!(key.len(), 32, "128 bits in hex");

    let wrong = Link::connect(&sock, &"0".repeat(32), "j4n-test 0.0.0").err().expect("a wrong key is refused");
    assert!(wrong.to_string().contains("Refused"), "{wrong}");

    // a line that is no message is answered and the connection goes on; one past the cap closes it
    let raw = std::os::unix::net::UnixStream::connect(&sock).unwrap();
    raw.set_read_timeout(Some(PATIENCE)).unwrap();
    let mut lines = std::io::BufReader::new(raw.try_clone().unwrap());
    let mut next = || j4n_wire::line(&mut lines, 1 << 20).unwrap().map(|l| Server::read(&l).unwrap());
    writeln!(&raw, "{}", json!({"t": "hello", "api": 1, "client": "raw", "key": key})).unwrap();
    assert!(matches!(next(), Some(Server::Hello(_))));
    writeln!(&raw, "not json").unwrap();
    assert!(matches!(next(), Some(Server::Error { code: j4n_wire::Code::BadJson, .. })));
    writeln!(&raw, "{}", json!({"t": "sing", "id": 9})).unwrap();
    assert!(matches!(next(), Some(Server::Error { code: j4n_wire::Code::UnknownAction, id, .. }) if id == json!(9)));
    let _ = (&raw).write_all(&vec![b'x'; j4n_wire::MAX_LINE as usize + 10]);
    assert!(matches!(next(), Some(Server::Error { code: j4n_wire::Code::TooLong, .. })));
    assert!(next().is_none(), "the connection is closed after a line past the cap");

    let mut a = Side::connect(&sock, &key);
    let mut b = Side::connect(&sock, &key);
    a.send(watch(1, Topic::Chat));
    a.send(watch(2, Topic::Asks));
    a.send(watch(3, Topic::Busy));
    a.until("the snapshots", |c| c.held(Topic::Chat).is_some() && c.asked && c.busy.is_some());
    b.send(watch(1, Topic::Chat));
    b.until("the chat", |c| c.held(Topic::Chat).is_some());

    let words = "hello from the socket";
    a.send(Client::Say { id: json!(4), text: format!("say {words}"), with: Vec::new(), thread: String::new() });
    a.until("the line's answer and its chat", |c| c.answered(4).is_some() && c.chat_says(words));
    assert!(matches!(a.answered(4), Some(Server::Ack { said: j4n_wire::Said::Started { .. }, .. })), "{:?}", a.answered(4));
    // the turn is over once the Log says the task settled; what the chat holds after it is the end
    let t = Instant::now();
    while !log_events(&s.d).iter().any(|e| e["kind"] == "task.settled") {
        assert!(t.elapsed() < PATIENCE, "the task did not settle: {}", s.err());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // and the chat says so: the lane's row is done (its change may wait its turn behind the last one)
    a.until("the lane done", |c| c.held(Topic::Chat).is_some_and(|rows| rows.iter().any(|r| r.cells.first().is_some_and(|c| c.icon == "done"))));
    b.until("the first client's line", |c| c.chat_says(words));
    // once the line was taken and its work is over, nothing is waited on
    a.until("nothing waited on", |c| c.busy.as_ref().is_some_and(|v| v["taking"].is_null() && v["work"] == json!([])));

    a.send(Client::Bye);
    a.until_closed();
    let status = s.term();
    assert!(status.success(), "{status:?}: {}", s.err());
    b.until_closed();
    for f in &files {
        assert!(!f.exists(), "{} is left after the end", f.display());
    }
    let ended: Vec<Value> = log_events(&s.d).into_iter().filter(|e| e["kind"] == "j4n.ended").collect();
    assert_eq!(ended.last().map(|e| e["data"]["how"].clone()), Some(json!("term")), "{ended:?}");

    let mut lines = a.told.clone();
    for r in a.held(Topic::Chat).unwrap() {
        lines.push(format!("= {}", normal(serde_json::to_value(r).unwrap())));
    }
    let got = lines.join("\n") + "\n";
    if std::env::var_os("J4N_BLESS").is_some_and(|v| !v.is_empty()) {
        fs::create_dir_all(root().join(GOLDEN).parent().unwrap()).unwrap();
        fs::write(root().join(GOLDEN), &got).unwrap();
    }
    assert_eq!(fs::read_to_string(root().join(GOLDEN)).ok().as_deref(), Some(got.as_str()), "{GOLDEN}: not its golden; J4N_BLESS=1 writes it");
}

#[test]
fn with_the_switch_off_serve_says_so_and_leaves_no_socket() {
    let mut s = start("wire-off", false, false);
    let status = s.child.wait().unwrap();
    assert_eq!(status.code(), Some(1), "{}", s.err());
    assert!(s.err().contains("wire.on"), "{}", s.err());
    assert!(Place::list(&s.run_dir()).is_empty());
    assert!(fs::read_dir(s.run_dir()).map_or(true, |mut d| d.next().is_none()), "nothing is made in the run folder");
}

#[test]
fn started_with_hangups_ignored_serve_keeps_serving_through_one() {
    let mut s = start("wire-nohup", true, true);
    let (_, sock, key) = s.place();
    s.signal(1);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(s.child.try_wait().unwrap().is_none(), "a hang-up ignored at the start ended it: {}", s.err());
    let mut a = Side::connect(&sock, &key);
    a.send(Client::Bye);
    a.until_closed();
    assert!(s.term().success(), "{}", s.err());
    assert!(!sock.exists());
}

#[test]
fn a_second_serve_of_a_served_project_is_refused_and_names_the_one_that_serves() {
    let mut s = start("wire-twice", true, false);
    let (place, sock, _) = s.place();
    let second = within(Command::new(env!("CARGO_BIN_EXE_j4n")).args(["serve", "--doer", "test"]), &s.d)
        .stdin(Stdio::null())
        .output()
        .expect("j4n starts");
    let err = String::from_utf8_lossy(&second.stderr);
    assert_eq!(second.status.code(), Some(1), "{err}");
    assert!(err.contains("another J4n has this log open"), "the Log's own refusal is kept: {err}");
    let them = format!("J4n already runs here (pid {}); the app attaches to it", place.pid);
    assert!(err.contains(&them), "{err}");
    assert_eq!(place.pid, s.child.id());
    assert!(sock.exists() && s.child.try_wait().unwrap().is_none(), "the first still serves: {}", s.err());
    assert!(s.term().success(), "{}", s.err());
}

/// A client in the manner of any program: a raw hello with the key read from the run folder, and the first line the server answers,
/// added to a file. `python3 -I` so that nothing of the folder it runs in is loaded.
const RAW_HELLO: &str = r#"import glob, json, os, socket, sys
run, out = sys.argv[1], sys.argv[2]
os.chdir(run)
key = open(glob.glob("p-*.key")[0]).read().strip()
s = socket.socket(socket.AF_UNIX)
s.connect(glob.glob("p-*.sock")[0])
s.sendall((json.dumps({"t": "hello", "api": 1, "client": "raw", "key": key}) + "\n").encode())
line = s.makefile().readline()
open(out, "a").write(line if line else "closed\n")
"#;

/// The lines of `path`, once there are `n` of them.
fn lines_of(path: &Path, n: usize, s: &Serving) -> Vec<Value> {
    let t = Instant::now();
    loop {
        let text = fs::read_to_string(path).unwrap_or_default();
        if text.lines().count() >= n {
            return text.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|_| json!(l))).collect();
        }
        assert!(t.elapsed() < PATIENCE, "{} has {:?} after {:?}: {}", path.display(), text, PATIENCE, s.err());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[test]
fn a_program_a_task_runs_is_refused_with_the_right_key_and_the_same_program_outside_is_served() {
    // a client of the wire knows a task's shell by the name the kit gives it
    assert_eq!(j4n_wire::IN_TASK, j4n_connect::kitsock::IN_TASK);
    let d = Dirs::new("wire-peer");
    let (client, seen) = (d.dir.join("bin/raw-hello.py"), d.dir.join("bin/seen.jsonl"));
    fs::write(&client, RAW_HELLO).unwrap();
    let run = d.j4n_home().join("run");
    // the doer is a program J4n starts in a process group of its own; at its turn it says hello on the socket, as any program of the
    // operator's user may, with the key it can read: the server is the wall
    program(&d, "plain", &format!(
        "#!/bin/sh\n[ \"$1\" = --version ] && {{ echo plain 1.0; exit 0; }}\npython3 -I '{}' '{}' '{}'\necho plain done\n",
        client.display(), run.display(), seen.display()
    ));
    connector(&d, "plain.toml", "api = 1\n[[connector]]\nid = \"plain\"\nis = \"agent\"\ndialect = \"text\"\nprogram = \"{bin}/plain\"\nprobe = { argv = [\"{bin}/plain\", \"--version\"] }\nstart = [\"{prompt}\"]\n");
    let mut s = start_in(d, "plain", true, false);
    let (_, sock, key) = s.place();
    let mut a = Side::connect(&sock, &key);
    a.send(Client::Say { id: json!(1), text: "say hello".into(), with: Vec::new(), thread: String::new() });
    let inside = lines_of(&seen, 1, &s);
    assert_eq!(inside[0]["t"], "error", "a program of a task was served: {inside:?}");
    assert_eq!(inside[0]["code"], "refused", "{inside:?}");
    // refused for where it runs, not for its key
    assert!(inside[0]["why"].as_str().is_some_and(|w| w.contains("task")), "{inside:?}");
    let t = Instant::now();
    while !log_events(&s.d).iter().any(|e| e["kind"] == "task.settled") {
        assert!(t.elapsed() < PATIENCE, "the task did not settle: {}", s.err());
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    // the same program, started by the test and not by a task, is served
    let o = Command::new("python3").args(["-I", &client.display().to_string(), &run.display().to_string(), &seen.display().to_string()]).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    let outside = lines_of(&seen, 2, &s);
    assert_eq!(outside[1]["t"], "hello", "{outside:?}");
    a.send(Client::Bye);
    a.until_closed();
    assert!(s.term().success(), "{}", s.err());
}
