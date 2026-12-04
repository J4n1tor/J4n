//! The yardstick of the real start and the real line: a Log of a project's size written through the real Log writer, a Decider on the
//! loopback that answers after a fixed wait, a Claude Code that plays a paced recording, the real screen loop drawn into memory with the
//! time of each frame, and the miner that finds, in the events of a line, the task that does its work.
//!
//! Everything here is made up: the words are placeholders, the folders are scratch ones, the key is made at run time.

use j4n::cli::Opts;
use j4n::wire::{self, Setup, World};
use j4n_core::change::Actor;
use j4n_core::clock::ManualClock;
use j4n_core::log::{Ev, Log, New, Opts as LogOpts, Scope};
use j4n_core::redact::Redactor;
use j4n_core::task::Mode;
use j4n_tui::term::{Core, Msg, attach, drive};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::Rect;
use ratatui::{Terminal, TerminalOptions, Viewport};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

// ---- the Log of a project's size ----

/// When the generated Log begins: a day well in the past, so nothing in it is due or fresh.
pub const BASE_MS: u64 = 1_767_225_600_000;

/// How many events the generated Log holds, at least: about the size of a project worked in for weeks.
pub const EVENTS: u64 = 4_000;

/// The word the paced Claude Code says first. No generated event holds it, so the frame that shows it is the turn's.
pub const FIRST_WORD: &str = "zebrafinch";

const WORDS: [&str; 24] = [
    "parser", "module", "config", "table", "check", "build", "error", "line", "field", "route", "server", "client", "value", "record",
    "folder", "update", "window", "output", "header", "status", "branch", "report", "option", "sample",
];

/// A fixed sequence of numbers, so the same Log is written each time.
struct Seq(u64);

impl Seq {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    /// About `bytes` of placeholder words.
    fn words(&mut self, bytes: usize) -> String {
        let mut s = String::with_capacity(bytes + 8);
        while s.len() < bytes {
            if !s.is_empty() {
                s.push(' ');
            }
            s.push_str(WORDS[(self.next() % WORDS.len() as u64) as usize]);
        }
        s
    }
}

/// The kinds the generated Log holds, and how many of each (of one Log written by [`write_log`]).
pub fn kinds(events: &[Ev]) -> BTreeMap<String, usize> {
    let mut out = BTreeMap::new();
    for e in events {
        *out.entry(e.kind.clone()).or_insert(0) += 1;
    }
    out
}

/// Write the Log of a project worked in for weeks into `project/.j4n`, through the real Log writer (so the chain of `prev` is the
/// writer's own), with a clock that steps a fixed way: the same bytes each time. The chat `main` is bound to Claude Code on haiku;
/// with `fresh_main` the last event lets the binding go (`thread.fresh`), so the next line there is a first line. Each turn is
/// settled: a start finds nothing to stop or resume. The mix of kinds and their sizes is like a real project's: the operator's
/// lines, the Decider's steps, the look, the intake, the tasks, the doer's messages, tool calls and shell output, the spend.
/// `events` is how many events it holds at least ([`EVENTS`] for a project's size; none: the binding alone). Returns the head.
pub fn write_log(project: &Path, fresh_main: bool, events: u64) -> u64 {
    let clock = Arc::new(ManualClock::at(BASE_MS));
    let opts = LogOpts { clock: clock.clone(), ..LogOpts::default() };
    let (log, problems) = Log::open(&project.join(".j4n"), Scope::Project, opts, Redactor::new()).expect("a scratch Log opens");
    assert!(problems.is_empty(), "a new Log: {problems:?}");
    let mut seq = Seq(7);
    let doer = || Actor::Doer("claude".into());
    let put = |n: New, step: u64| {
        clock.advance(step);
        log.append(n).expect("the Log takes the event");
    };
    put(New::of("thread.bound", Actor::Core, json!({ "doer": "claude", "model": "haiku", "endpoint": null, "how": "elected", "route": null, "answer": null })).thread("main"), 1);
    let mut turn = 0u64;
    while log.head() < events {
        turn += 1;
        let task = format!("t{turn}");
        let line = format!("look at the {} {} and {} it", seq.words(12), seq.words(20), seq.words(6));
        put(New::of("chat.say", Actor::Operator, json!({ "text": line })).thread("main"), 60_000);
        if turn % 7 == 1 {
            let read = json!({ "asked": { "by": "rule", "pick": null }, "chat": { "by": "rule", "pick": null }, "kind": { "by": "decider:jev", "pick": "work" }, "open": ["main"], "put": ["main"] });
            put(New::of("orchestrate.looked", Actor::Core, json!({ "chats": 1, "decision": "go on", "features": [], "line": line, "ms": 900 + seq.next() % 400, "read": read, "taken": "main", "why": seq.words(240) })).thread("main"), 900);
        }
        if turn % 11 == 1 {
            put(New::of("intake.decided", Actor::Core, json!({ "pick": "task", "by": "decider:jev", "why": seq.words(60) })).thread("main"), 40);
        }
        for point in ["read:kind", "read:chat", "who:work"] {
            let data = json!({ "answerer": "decider:jev", "ask": format!("{point}#{turn}"), "kind": "decider", "ms": 600 + seq.next() % 700, "outcome": "answered", "why": seq.words(110) });
            put(New::of("ask.step", Actor::Core, data).thread("main"), 700);
        }
        let brief = seq.words(1_900);
        let spec = json!({ "doer": "claude", "goal": line, "input": { "cli_text": format!("{line}\n\n{brief}") }, "limits": {}, "place": "here", "role": "work", "thread": "main", "tune": { "mode": "write" } });
        put(New::of("task.queued", Actor::Core, json!({ "spec": spec })).thread("main").task(&task), 20);
        put(New::of("task.started", Actor::Core, json!({ "doer": "claude", "parent": null, "place": "here", "resumed": false, "session": null })).thread("main").task(&task), 30);
        for _ in 0..2 {
            put(New::of("run.tool_call", doer(), json!({ "detail": format!("src/{}.rs", seq.words(30).replace(' ', "_")), "name": "Read" })).thread("main").task(&task), 2_000);
            put(New::of("run.shell", doer(), json!({ "cmd": format!("grep -rn {} src", seq.words(10)), "exit": 0, "out": seq.words(1_500) })).thread("main").task(&task), 3_000);
        }
        put(New::of("run.message", doer(), json!({ "final": true, "role": "assistant", "text": seq.words(640) })).thread("main").task(&task), 4_000);
        let metrics = json!({ "cached": 12_000, "first": 900, "last": 9_000, "model": "claude-haiku-5-5", "plan": "pro", "share": 0.004, "share_of": "5h", "source": "stream", "tokens_in": 15_000 + seq.next() % 5_000, "tokens_out": 400 + seq.next() % 600, "usd": 0.02, "wrote": 0 });
        put(New::of("run.metrics", doer(), metrics).thread("main").task(&task), 10);
        let settled = json!({ "answer": seq.words(200), "changed": { "created": [], "deleted": [], "modified": [], "more": 0, "not_restorable": [] }, "ctx": { "cold": false, "cold_usd": 0.03, "floor": 9_000, "hist": 4_000, "in": 15_000, "warm_usd": 0.01 }, "ok": true, "reason": null, "todo_left": 0, "window": 0.4 });
        put(New::of("task.settled", Actor::Core, settled).thread("main").task(&task), 10);
        put(New::of("chat.note", Actor::Core, json!({ "text": seq.words(180), "tone": "dim" })).thread("main"), 10);
    }
    if fresh_main {
        put(New::of("thread.fresh", Actor::Operator, json!({})).thread("main"), 60_000);
    }
    log.sync();
    log.head()
}

/// Copy a folder and all that is in it (the scratch project or J4n home of a round, from its template).
pub fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a scratch folder");
    for entry in std::fs::read_dir(from).expect("the template").flatten() {
        let (src, dst) = (entry.path(), to.join(entry.file_name()));
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            copy_dir(&src, &dst);
        } else {
            std::fs::copy(&src, &dst).expect("a template file");
        }
    }
}

// ---- a Decider on the loopback ----

/// What the Decider says, and after how long.
#[derive(Default)]
struct Answers {
    wait: Duration,
    /// The right answer of each probe case, by point and question: a yes/no as `yes`/`no`, a choice as the option.
    cases: BTreeMap<(String, String), (bool, String)>,
    asked: Vec<String>,
}

/// A Decider (`systemone`) on the loopback: each request is answered after the wait it is set to, a probe case rightly, any other
/// yes/no with yes, and any other choice with `task` where that is offered, else the first option. A connection is kept for the next
/// request, as a pooled client keeps it; each is served on a thread of its own, so a stalled answer holds no other. A `HEAD` (a client
/// that opens its connections early) is answered at once with no body and is not an ask.
pub struct StandIn {
    url: String,
    answers: Arc<Mutex<Answers>>,
    stop: Arc<AtomicBool>,
    conns: Arc<std::sync::atomic::AtomicUsize>,
}

impl StandIn {
    pub fn start() -> StandIn {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a loopback port");
        let url = format!("http://{}", listener.local_addr().expect("its address"));
        let answers: Arc<Mutex<Answers>> = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let conns: Arc<std::sync::atomic::AtomicUsize> = Arc::default();
        let (a, s, c) = (answers.clone(), stop.clone(), conns.clone());
        thread::spawn(move || {
            for conn in listener.incoming() {
                if s.load(Ordering::SeqCst) {
                    return;
                }
                let Ok(conn) = conn else { continue };
                c.fetch_add(1, Ordering::SeqCst);
                let a = a.clone();
                thread::spawn(move || serve(conn, &a));
            }
        });
        StandIn { url, answers, stop, conns }
    }

    /// The connections it has taken so far.
    pub fn connections(&self) -> usize {
        self.conns.load(Ordering::SeqCst)
    }

    pub fn url(&self) -> &str {
        &self.url
    }

    /// From now on each answer comes after `wait`.
    pub fn wait(&self, wait: Duration) {
        self.answers.lock().expect("the answers").wait = wait;
    }

    /// Answer each probe case of `world`'s Decider rightly.
    pub fn learn(&self, world: &World) {
        let asks = world.front.asks();
        let prober = asks.prober.as_ref().expect("a prober");
        let mut a = self.answers.lock().expect("the answers");
        for point in asks.points.keys() {
            for c in prober.set().cases(point) {
                a.cases.insert((point.clone(), c.question().text), (c.offered.is_empty(), c.expect.clone()));
            }
        }
    }

    /// Answer the probe cases as `other` does.
    pub fn copy_cases(&self, other: &StandIn) {
        let cases = other.answers.lock().expect("the answers").cases.clone();
        self.answers.lock().expect("the answers").cases = cases;
    }

    /// The points asked so far, in order.
    pub fn asked(&self) -> Vec<String> {
        self.answers.lock().expect("the answers").asked.clone()
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(self.url.trim_start_matches("http://"));
    }
}

fn serve(conn: TcpStream, answers: &Mutex<Answers>) {
    let mut out = match conn.try_clone() {
        Ok(c) => c,
        Err(_) => return,
    };
    let mut reader = BufReader::new(conn);
    loop {
        let mut length = 0usize;
        let mut close = false;
        let mut first = true;
        let mut head_only = false;
        loop {
            let mut line = String::new();
            match reader.read_line(&mut line) {
                Ok(0) | Err(_) => return,
                Ok(_) => {}
            }
            let l = line.trim_end();
            if l.is_empty() {
                if first {
                    continue;
                }
                break;
            }
            head_only |= first && l.starts_with("HEAD ");
            first = false;
            let low = l.to_ascii_lowercase();
            if let Some(v) = low.strip_prefix("content-length:") {
                length = v.trim().parse().unwrap_or(0);
            }
            close |= low.starts_with("connection:") && low.contains("close");
        }
        let mut body = vec![0u8; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        if head_only {
            if out.write_all(b"HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n").and_then(|()| out.flush()).is_err() || close {
                return;
            }
            continue;
        }
        let asked: Json = serde_json::from_slice(&body).unwrap_or(Json::Null);
        let (wait, said) = {
            let mut a = answers.lock().expect("the answers");
            let point = asked["state"]["point"].as_str().unwrap_or_default().to_string();
            a.asked.push(point);
            (a.wait, reply(&a, &asked))
        };
        thread::sleep(wait);
        let text = said.to_string();
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{}\r\n", text.len(), if close { "Connection: close\r\n" } else { "" });
        if out.write_all(head.as_bytes()).and_then(|()| out.write_all(text.as_bytes())).and_then(|()| out.flush()).is_err() || close {
            return;
        }
    }
}

/// The body of the answer to `asked`.
fn reply(a: &Answers, asked: &Json) -> Json {
    let at = (asked["state"]["point"].as_str().unwrap_or_default().to_string(), asked["state"]["question"].as_str().unwrap_or_default().to_string());
    let mut out = serde_json::Map::new();
    for (key, q) in asked["questions"].as_object().into_iter().flatten() {
        let answer = match (a.cases.get(&at), q["type"].as_str()) {
            (Some((true, expect)), _) => json!({ "type": "noul", "noul": if expect == "yes" { 0.97 } else { 0.03 } }),
            (Some((false, expect)), _) => json!({ "type": "choice", "choice": expect, "confidence": 0.95 }),
            (None, Some("choice")) => {
                let options: Vec<&String> = q["criteria"].as_object().map(|c| c.keys().collect()).unwrap_or_default();
                let pick = options.iter().find(|o| o.as_str() == "task").or_else(|| options.first()).map_or_else(String::new, |o| (*o).clone());
                json!({ "type": "choice", "choice": pick, "confidence": 0.95 })
            }
            _ => json!({ "type": "noul", "noul": 0.97 }),
        };
        out.insert(key.clone(), answer);
    }
    json!({ "model": "jev-latest", "answers": out, "usage": { "input_tokens": 10, "output_tokens": 1, "cost_usd": 0.0001 } })
}

// ---- a J4n home and a Claude Code ----

/// A key for the loopback Decider, made at run time: long enough for the redactor to keep it out of the Log.
pub fn standin_key() -> String {
    format!("standin-{}", "k".repeat(24))
}

/// A J4n home as an operator who answered the Setup card has it, with Claude Code to hand; with `decider`, the pack `jev` on, its
/// Decider at that address and its key kept.
pub fn home(dir: &Path, decider: Option<&str>) {
    let settings = dir.join("settings");
    std::fs::create_dir_all(&settings).expect("the settings folder");
    std::fs::write(settings.join("setup-card.toml"), "api = 1\n[[setting]]\nid = \"setup.card\"\nvalue = false\n").expect("a setting");
    // the bench times J4n's own work on a line: the intake read is a model's turn of its own (seconds, shown as a row), and the recorded
    // Claude Code would play its turns to the read instead of the line
    std::fs::write(settings.join("intake-read.toml"), "api = 1\n[[setting]]\nid = \"intake.read\"\nvalue = false\n").expect("a setting");
    if let Some(url) = decider {
        std::fs::write(dir.join("packs-on.toml"), "api = 1\n[[enable]]\nid = \"jev\"\n").expect("the pack row");
        std::fs::create_dir_all(dir.join("connectors")).expect("the connectors folder");
        std::fs::write(dir.join("connectors/jev.toml"), format!("api = 1\n[[connector]]\nid = \"jev\"\nurl = \"{url}\"\n")).expect("the connector row");
        j4n_core::keys::Keys::new(dir).set(&Redactor::new(), "typesafe", &standin_key()).expect("the key is kept");
    }
}

/// Point the home's Decider at another address.
pub fn decider_at(dir: &Path, url: &str) {
    std::fs::write(dir.join("connectors/jev.toml"), format!("api = 1\n[[connector]]\nid = \"jev\"\nurl = \"{url}\"\n")).expect("the connector row");
}

/// A Claude Code that plays `frames` (one turn per line it is sent, as the recordings are played), saying each word after 20 ms, and
/// sleeping where a frame says `#sleep <seconds>`: the program to start, in `bin`.
pub fn claude(bin: &Path, frames: &str) -> String {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(bin).expect("the bin folder");
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let script = std::fs::read_to_string(root.join("fixtures/claude-frames/fake-claude.sh")).expect("the recording player");
    let paced = script.replace(
        "        case \"$f\" in '#'*|'') continue;; esac\n",
        "        case \"$f\" in '#sleep '*) sleep \"${f#\\#sleep }\"; continue;; '#'*|'') continue;; esac\n",
    );
    let paced = paced.replace("        printf '%s\\n' \"$f\"\n", "        printf '%s\\n' \"$f\"; case \"$f\" in *text_delta*) sleep 0.02;; esac\n");
    assert!(paced.contains("#sleep") && paced.contains("sleep 0.02"), "the player changed: the pacing is not in it");
    let (player, recording, wrapper) = (bin.join("claude-player"), bin.join("turns.jsonl"), bin.join("claude"));
    std::fs::write(&player, paced).expect("the player");
    std::fs::write(&recording, frames).expect("the recording");
    std::fs::write(&wrapper, format!("#!/bin/sh\nFAKE_FIXTURE='{}' exec '{}' \"$@\"\n", recording.display(), player.display())).expect("the wrapper");
    for p in [&player, &wrapper] {
        std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o755)).expect("made runnable");
    }
    wrapper.display().to_string()
}

/// One turn of Claude Code: after `pause` seconds (none: at once), the first word, then a few more, then its end.
pub fn turn(pause: Option<f64>) -> String {
    let id = "00000000-0000-4000-8000-0000000000c1";
    let mut out = format!("{{\"type\":\"system\",\"subtype\":\"init\",\"cwd\":\"/work\",\"session_id\":\"{id}\",\"model\":\"claude-haiku-5-5\",\"permissionMode\":\"default\",\"tools\":[\"Read\"]}}\n");
    if let Some(p) = pause {
        out.push_str(&format!("#sleep {p}\n"));
    }
    let words = [FIRST_WORD, " has", " looked", " and", " found", " it."];
    for w in words {
        out.push_str(&format!("{{\"type\":\"stream_event\",\"event\":{{\"type\":\"content_block_delta\",\"index\":0,\"delta\":{{\"type\":\"text_delta\",\"text\":\"{w}\"}}}},\"session_id\":\"{id}\"}}\n"));
    }
    let all: String = words.concat();
    out.push_str(&format!("{{\"type\":\"assistant\",\"message\":{{\"role\":\"assistant\",\"content\":[{{\"type\":\"text\",\"text\":\"{all}\"}}]}},\"session_id\":\"{id}\"}}\n"));
    out.push_str(&format!("{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"{all}\",\"session_id\":\"{id}\",\"total_cost_usd\":0.01,\"usage\":{{\"input_tokens\":3,\"output_tokens\":9}}}}\n"));
    out
}

/// Open the world of `project` and `home` as the binary does, on the screen's thread.
pub fn open(project: &Path, home: &Path, claude: &str) -> World {
    let opts = Opts { doer: None, model: None, approval: None, wall: None, usd: None, mode: Mode::Write, place: None, shape: false, anywhere: false };
    wire::open(Setup { root: project.to_path_buf(), home: home.to_path_buf(), claude: Some(claude.to_string()) }, &opts, true, "main").unwrap_or_else(|e| panic!("the world opens: {e}"))
}

// ---- the screen loop, drawn into memory ----

const BEGIN: &[u8] = b"\x1b[?2026h";
const END: &[u8] = b"\x1b[?2026l";

/// What the frames sent to the terminal are watched for: each frame's end, and the end of the first frame that shows a text.
#[derive(Default)]
struct Seen {
    tail: Vec<u8>,
    frames: usize,
    last_end: Option<Instant>,
    first_end: Option<Instant>,
    /// A text, whether a frame has shown it since it was armed, and the end of that frame.
    looks: Vec<(Vec<u8>, bool, Option<Instant>)>,
}

/// The terminal's side: what it was sent, with the time of each frame's end.
#[derive(Clone, Default)]
pub struct Sink(Arc<Mutex<Seen>>);

fn find_all(hay: &[u8], needle: &[u8]) -> Vec<usize> {
    if needle.is_empty() || hay.len() < needle.len() {
        return Vec::new();
    }
    (0..=hay.len() - needle.len()).filter(|i| &hay[*i..*i + needle.len()] == needle).collect()
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let now = Instant::now();
        let mut s = self.0.lock().expect("the sink");
        let keep = s.tail.len();
        let mut hay = std::mem::take(&mut s.tail);
        hay.extend_from_slice(bytes);
        // a match counts once: where it ends past what was kept from the last write
        let fresh = |at: usize, len: usize| at + len > keep;
        let ends: Vec<usize> = find_all(&hay, END).into_iter().filter(|at| fresh(*at, END.len())).collect();
        for look in &mut s.looks {
            if !look.1 {
                look.1 = find_all(&hay, &look.0).iter().any(|at| fresh(*at, look.0.len()));
            }
        }
        for _ in &ends {
            s.frames += 1;
            s.last_end = Some(now);
            s.first_end.get_or_insert(now);
            for look in &mut s.looks {
                if look.1 && look.2.is_none() {
                    look.2 = Some(now);
                }
            }
        }
        let cut = hay.len().saturating_sub(32);
        s.tail = hay[cut..].to_vec();
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Sink {
    pub fn frames(&self) -> usize {
        self.0.lock().expect("the sink").frames
    }

    pub fn last_end(&self) -> Option<Instant> {
        self.0.lock().expect("the sink").last_end
    }

    pub fn first_end(&self) -> Option<Instant> {
        self.0.lock().expect("the sink").first_end
    }

    /// From now on, watch for the first frame that shows `text`.
    pub fn arm(&self, text: &str) {
        self.0.lock().expect("the sink").looks.push((text.as_bytes().to_vec(), false, None));
    }

    /// The end of the first frame that showed `text` since it was armed.
    pub fn shown(&self, text: &str) -> Option<Instant> {
        self.0.lock().expect("the sink").looks.iter().rev().find(|l| l.0 == text.as_bytes()).and_then(|l| l.2)
    }
}

/// The screen loop of the binary on a thread of its own, drawing 160×48 into a [`Sink`], wired to the front as the binary wires it.
pub struct Screen {
    tx: Sender<Msg>,
    pub sink: Sink,
    /// The id of the thread that draws, once the first frame is out.
    pub tid: Arc<Mutex<String>>,
    run: Option<JoinHandle<io::Result<()>>>,
}

impl Screen {
    /// The screen as the binary starts it, before the core is built: it draws while it waits, watching from its first frame for each
    /// of `looks` (see [`Sink::shown`]), and takes the core when it is sent on the channel returned beside it ([`attach`]).
    pub fn launch(looks: &[&str]) -> (Screen, Sender<Core>) {
        let (give, core) = mpsc::channel();
        let (tx, rx) = mpsc::channel();
        let up = attach(core, tx.clone(), false);
        let sink = Sink::default();
        looks.iter().for_each(|l| sink.arm(l));
        let tid: Arc<Mutex<String>> = Arc::default();
        let (writer, told) = (sink.clone(), tid.clone());
        let run = thread::spawn(move || {
            let backend = CrosstermBackend::new(writer);
            let mut terminal = Terminal::with_options(backend, TerminalOptions { viewport: Viewport::Fixed(Rect::new(0, 0, 160, 48)) }).expect("a memory terminal");
            drive(&mut terminal, &rx, &up, move || {
                *told.lock().expect("the id") = std::fs::read_link("/proc/thread-self").ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default();
            })
        });
        (Screen { tx, sink, tid, run: Some(run) }, give)
    }

    /// The core of `world`, handed to a screen that waits for it, as the binary hands it over.
    pub fn give(give: &Sender<Core>, world: &World) {
        let (up, down) = world.front.connect();
        give.send(Core { down, up, hold: j4n::keys_hold(&world.front) }).expect("the screen waits for its core");
    }

    pub fn send(&self, m: Msg) {
        let _ = self.tx.send(m);
    }

    pub fn keys(&self, keys: Vec<crossterm::event::KeyEvent>) {
        keys.into_iter().for_each(|k| self.send(Msg::Input(crossterm::event::Event::Key(k))));
    }

    /// Wait until `cond` holds of the sink, or fail after `max`.
    pub fn until(&self, what: &str, max: Duration, cond: impl Fn(&Sink) -> bool) {
        let end = Instant::now() + max;
        while !cond(&self.sink) {
            assert!(Instant::now() < end, "the screen never showed {what}");
            thread::sleep(Duration::from_micros(200));
        }
    }

    /// Wait until no frame has been drawn for `quiet`.
    pub fn settle(&self, quiet: Duration) {
        let mut frames = self.sink.frames();
        let mut since = Instant::now();
        while since.elapsed() < quiet {
            thread::sleep(Duration::from_millis(5));
            let now = self.sink.frames();
            if now != frames {
                (frames, since) = (now, Instant::now());
            }
        }
    }

    /// How long the drawing thread has been on a CPU, in nanoseconds.
    pub fn cpu_ns(&self) -> u64 {
        let tid = self.tid.lock().expect("the id").clone();
        std::fs::read_to_string(format!("/proc/self/task/{tid}/schedstat")).ok().and_then(|s| s.split_whitespace().next().and_then(|n| n.parse().ok())).expect("the drawing thread's time on the CPU")
    }

    pub fn close(mut self) {
        self.send(Msg::Closed);
        if let Some(run) = self.run.take() {
            let _ = run.join();
        }
    }
}

// ---- the miner ----

/// The cost of one line the operator typed: from its `chat.say` to the start of the task that does its work.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub say_seq: u64,
    pub say_ms: u64,
    pub text: String,
    /// The `task.started` of the work, and when it was.
    pub work: Option<(u64, u64)>,
    /// The line was sent to another chat, and typed again: its cost runs from the first time it was said.
    pub again: bool,
    /// The Decider rounds asked on the way (`ask.step` of kind `decider` that was not skipped), with how long each took.
    pub rounds: Vec<u64>,
}

impl Line {
    pub fn ms(&self) -> Option<u64> {
        self.work.map(|(_, at)| at.saturating_sub(self.say_ms))
    }
}

/// The doers whose task is not the line's work: the operator's own question, a step of a check, a flow, a connector's or an account's form.
fn not_work(doer: &str) -> bool {
    matches!(doer, "human" | "spot" | "check") || doer.starts_with("flow:") || doer.starts_with("connect") || doer.starts_with("account")
}

/// The words of a line, without the `@chat` it was sent to.
fn words(text: &str) -> &str {
    let t = text.trim();
    match t.strip_prefix('@') {
        Some(rest) => rest.split_once(' ').map_or("", |(_, w)| w.trim()),
        None => t,
    }
}

/// Each line the operator typed in `events`, with the start of the task that does its work. A line is one the operator said in a
/// chat (not a `:` or `/` command, and not a word or two); its work is the first task started in that chat after it whose role is
/// `work` (or that has no role, as a turn of Main), not the look (`look`) and not a task of [`not_work`]. A line that is sent to
/// another chat (`chat.routed`) and then typed again is one line, from the first time it was said. A line the operator follows
/// with another before any work started is dropped.
pub fn lines(events: &[Ev]) -> Vec<Line> {
    let mut specs: BTreeMap<String, (Option<String>, String)> = BTreeMap::new();
    let mut open: BTreeMap<String, (Line, bool)> = BTreeMap::new();
    let mut out = Vec::new();
    for e in events {
        let thread = e.thread.clone().unwrap_or_default();
        match e.kind.as_str() {
            "task.queued" => {
                let spec = &e.data["spec"];
                specs.insert(e.task.clone().unwrap_or_default(), (spec["role"].as_str().map(String::from), spec["doer"].as_str().unwrap_or_default().to_string()));
            }
            "chat.say" if e.by == Actor::Operator => {
                let text = e.data["text"].as_str().unwrap_or_default().to_string();
                let routed = open.remove(&thread);
                if text.starts_with([':', '/']) || words(&text).chars().count() < 3 {
                    continue;
                }
                let line = match routed {
                    Some((mut before, true)) if words(&before.text) == words(&text) => {
                        before.again = true;
                        before
                    }
                    _ => Line { say_seq: e.seq, say_ms: e.at_ms, text, work: None, again: false, rounds: Vec::new() },
                };
                open.insert(thread, (line, false));
            }
            "chat.routed" => {
                if let Some(o) = open.get_mut(&thread) {
                    o.1 = true;
                }
            }
            "ask.step" if e.data["kind"] == "decider" && e.data["outcome"] != "skipped" => {
                if let Some(o) = open.get_mut(&thread) {
                    o.0.rounds.push(e.data["ms"].as_u64().unwrap_or(0));
                }
            }
            "task.started" => {
                let (role, doer) = specs.get(e.task.as_deref().unwrap_or_default()).cloned().unwrap_or_default();
                let doer = e.data["doer"].as_str().map_or(doer, String::from);
                if role.as_deref().is_some_and(|r| r != "work") || not_work(&doer) {
                    continue;
                }
                if let Some((mut line, _)) = open.remove(&thread) {
                    line.work = Some((e.seq, e.at_ms));
                    out.push(line);
                }
            }
            _ => {}
        }
    }
    out
}

/// How many events a round's line waits for, at most: the line, the asks, the task.
const LINE_EVENTS: usize = 1 << 16;

/// Say `text` on the screen and time it from the ⏎ to the start of its work, as [`lines`] finds it: the line, when ⏎ was sent, and
/// the time.
pub fn time_line(world: &World, screen: &Screen, text: &str, max: Duration) -> (Line, Instant, Duration) {
    let sub = world.front.log().subscribe("*", LINE_EVENTS);
    screen.keys(j4n_tui::headless::typed(text, false));
    screen.settle(Duration::from_millis(60));
    let t = Instant::now();
    screen.keys(vec![j4n_tui::headless::press(crossterm::event::KeyCode::Enter)]);
    let mut seen: Vec<Ev> = Vec::new();
    let end = t + max;
    loop {
        let left = end.saturating_duration_since(Instant::now());
        assert!(!left.is_zero(), "the line `{text}` never started its work: {:?}", seen.iter().map(|e| e.kind.as_str()).collect::<Vec<_>>());
        let Some(e) = sub.recv_timeout(left.min(Duration::from_millis(100))) else { continue };
        let started = e.kind == "task.started";
        seen.push((*e).clone());
        if started && let Some(l) = lines(&seen).into_iter().find(|l| l.text == text) {
            return (l, t, t.elapsed());
        }
    }
}

/// A count shared by the cases that need a fresh scratch folder each.
pub fn scratch(root: &Path, tag: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = root.join(format!("{tag}-{}", N.fetch_add(1, Ordering::Relaxed)));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch folder");
    dir
}
