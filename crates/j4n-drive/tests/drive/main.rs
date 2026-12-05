//! The terminal of a task (DRIVE DV2): a real program on a real PTY, behind the real net cut, with no memory scope (a test runs no
//! transient unit; the scope's argv is a case of its own).

use j4n_core::redact::Redactor;
use j4n_drive::term::{Spec, Terms, Until, class, keys, wall};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("j4n-drive-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn terms() -> Arc<Terms> {
    Terms::new(wall::Walls { mem: None, path: None, manager: wall::Walls::manager() }, Redactor::new(), Duration::from_secs(600))
}

fn env() -> Vec<(String, String)> {
    vec![("PATH".into(), std::env::var("PATH").unwrap_or_default()), ("TERM".into(), "xterm-256color".into()), ("LANG".into(), "C.UTF-8".into())]
}

fn start(t: &Arc<Terms>, task: &str, name: &str, dir: &Path, argv: &[&str]) -> Arc<j4n_drive::term::Session> {
    let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
    let spec = Spec { task: task.into(), name: name.into(), argv: argv.clone(), cwd: dir.into(), cols: 40, rows: 10, env: env(), project: true };
    let launched = t.walls.argv(&argv, false).unwrap();
    t.start(&spec, launched).unwrap().0
}

fn py(dir: &Path, file: &str, src: &str) {
    std::fs::write(dir.join(file), src).unwrap();
}

fn wait_text(s: &j4n_drive::term::Session, re: &str) -> Vec<String> {
    let (sc, how) = s.wait(&Until::parse(&format!("text({re})")).unwrap(), Duration::from_secs(5));
    assert_eq!(how, "met", "waiting for {re}: {:?}", sc.rows);
    sc.rows
}

/// A small alt-screen program: draws a marker, moves it on arrow keys (read raw), quits on q.
const GRID: &str = r#"
import sys, os, termios, tty
fd = sys.stdin.fileno()
old = termios.tcgetattr(fd)
tty.setraw(fd)
w = sys.stdout.write
x = 0
def draw():
    w("\x1b[?1049h\x1b[H\x1b[2J" + "\x1b[31mgrid\x1b[0m x=%d\r\n" % x + "." * x + "@" + "\r\n")
    sys.stdout.flush()
draw()
try:
    while True:
        b = os.read(fd, 8)
        if b == b"q":
            break
        if b in (b"\x1b[C", b"\x1bOC"):
            x += 1
        if b in (b"\x1b[D", b"\x1bOD"):
            x = max(0, x - 1)
        draw()
finally:
    termios.tcsetattr(fd, termios.TCSADRAIN, old)
    w("\x1b[?1049l")
    sys.stdout.flush()
"#;

#[test]
fn a_program_on_a_pty_draws_reads_keys_and_ends_with_its_exit() {
    let dir = scratch("grid");
    py(&dir, "grid.py", GRID);
    let t = terms();
    let s = start(&t, "t1", "grid", &dir, &["python3", "grid.py"]);
    let rows = wait_text(&s, "x=0");
    assert!(rows[1].starts_with('@'), "{rows:?}");
    let sc = s.screen();
    assert!(sc.alt, "the program is on the alt screen");
    assert_eq!(sc.runs[0][0].fg, Some(1), "red is ANSI 1: {:?}", sc.runs[0]);
    s.saw(&sc);
    s.write(&keys::encode("Right", s.app_cursor()).unwrap()).unwrap();
    let (sc, how) = s.wait(&Until::Change, Duration::from_secs(3));
    assert_eq!(how, "met");
    let rows = wait_text(&s, "x=1");
    assert!(rows[1].starts_with(".@"), "{rows:?} {sc:?}");
    s.write(b"q").unwrap();
    let (sc, how) = s.wait(&Until::Exit, Duration::from_secs(3));
    assert_eq!((how, sc.exited), ("met", Some(0)));
    // a read after exit is the last screen, and a send is refused
    assert!(s.write(b"x").unwrap_err().contains("ended"));
    assert_eq!(s.screen().exited, Some(0));
}

#[test]
fn a_session_is_found_by_name_the_same_argv_resumes_and_another_argv_is_refused() {
    let dir = scratch("names");
    py(&dir, "grid.py", GRID);
    let t = terms();
    let a = start(&t, "t2", "g", &dir, &["python3", "grid.py"]);
    let argv: Vec<String> = ["python3", "grid.py"].iter().map(|s| s.to_string()).collect();
    let spec = Spec { task: "t2".into(), name: "g".into(), argv: argv.clone(), cwd: dir.clone(), env: env(), ..Spec::default() };
    let (b, resumed) = t.start(&spec, t.walls.argv(&argv, false).unwrap()).unwrap();
    assert!(resumed && Arc::ptr_eq(&a, &b));
    let other = Spec { argv: vec!["python3".into(), "other.py".into()], ..spec.clone() };
    assert!(t.start(&other, other.argv.clone()).unwrap_err().contains("holds another program"));
    assert!(t.get("t3", "g").is_none(), "another task does not find it");
    assert!(t.close("t2", "g"));
    let (sc, _) = a.wait(&Until::Exit, Duration::from_secs(3));
    assert!(sc.exited.is_some(), "the program ended with its session");
}

#[test]
fn four_sessions_a_task_and_eight_in_all() {
    let dir = scratch("caps");
    let t = terms();
    for i in 0..4 {
        start(&t, "c1", &format!("s{i}"), &dir, &["sleep", "30"]);
    }
    let spec = Spec { task: "c1".into(), name: "s4".into(), argv: vec!["sleep".into(), "30".into()], cwd: dir.clone(), env: env(), ..Spec::default() };
    assert!(t.start(&spec, spec.argv.clone()).unwrap_err().contains("at most 4"));
    for i in 0..4 {
        start(&t, "c2", &format!("s{i}"), &dir, &["sleep", "30"]);
    }
    let spec = Spec { task: "c3".into(), ..spec };
    assert!(t.start(&spec, spec.argv.clone()).unwrap_err().contains("at most 8"));
    t.end("c1");
    t.end("c2");
    assert!(t.all().is_empty());
}

#[test]
fn the_net_cut_refuses_tcp_and_keeps_the_uid() {
    let dir = scratch("net");
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = l.local_addr().unwrap().port();
    py(&dir, "dial.py", &format!("import socket, os\ntry:\n    socket.create_connection(('127.0.0.1', {port}), timeout=2)\n    print('CONNECTED')\nexcept OSError as e:\n    print('REFUSED', type(e).__name__)\nprint('uid', os.getuid())\n"));
    let t = terms();
    let s = start(&t, "n1", "dial", &dir, &["python3", "dial.py"]);
    let rows = wait_text(&s, "uid");
    let all = rows.join("\n");
    assert!(all.contains("REFUSED") && !all.contains("CONNECTED"), "{all}");
    // SAFETY: getuid has no preconditions
    let me = unsafe { libc_getuid() };
    assert!(all.contains(&format!("uid {me}")), "the uid stays the operator's: {all}");
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

#[test]
fn osc_52_and_a_title_are_dropped_and_a_utf8_character_split_across_reads_is_whole() {
    let dir = scratch("osc");
    // a store, a load question (no answer may come back), a title, then é in two writes
    py(&dir, "osc.py", "import sys, os, time, select\nw = sys.stdout.buffer\nw.write(b'\\x1b]52;c;aGVsbG8=\\x07\\x1b]52;c;?\\x07\\x1b]0;a title\\x07start\\r\\n'); w.flush()\nr, _, _ = select.select([0], [], [], 0.5)\nw.write(b'GOT\\r\\n' if r else b'NOTHING\\r\\n'); w.flush()\nw.write(b'caf\\xc3'); w.flush(); time.sleep(0.2)\nw.write(b'\\xa9 done\\r\\n'); w.flush()\ntime.sleep(5)\n");
    let t = terms();
    let s = start(&t, "o1", "osc", &dir, &["python3", "osc.py"]);
    let rows = wait_text(&s, "done");
    let all = rows.join("\n");
    assert!(all.contains("NOTHING") && all.contains("café done") && !all.contains("title"), "{all}");
}

#[test]
fn a_child_is_reaped_at_close_and_at_the_end_of_the_terms() {
    let dir = scratch("reap");
    let t = terms();
    let s = start(&t, "r1", "sl", &dir, &["sleep", "60"]);
    let pid = s.pid;
    drop(t);
    let end = Instant::now() + Duration::from_secs(3);
    while s.exited().is_none() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(s.exited().is_some(), "the child ended with the terms");
    assert!(!Path::new(&format!("/proc/{pid}")).exists(), "no zombie: the child was waited for");
}

#[test]
fn an_idle_session_is_closed() {
    let dir = scratch("idle");
    let t = Terms::new(wall::Walls { mem: None, path: None, manager: wall::Walls::manager() }, Redactor::new(), Duration::from_millis(200));
    let s = start(&t, "i1", "sl", &dir, &["sleep", "60"]);
    let end = Instant::now() + Duration::from_secs(4);
    while t.get("i1", "sl").is_some() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(t.get("i1", "sl").is_none());
    std::thread::sleep(Duration::from_millis(400));
    assert!(s.exited().is_some());
}

#[test]
fn a_redacted_row_reads_redacted() {
    let dir = scratch("red");
    py(&dir, "leak.py", "print('key ghp_aB3dE6gH9jK2mN5pQ8sT1vW4yZ7bC0eF3hJ6 end')\nimport time\ntime.sleep(5)\n");
    let t = terms();
    let s = start(&t, "k1", "leak", &dir, &["python3", "leak.py"]);
    let rows = wait_text(&s, "end");
    assert!(!rows.join("").contains("ghp_aB3dE6"), "{rows:?}");
}

#[test]
fn key_names_encode_in_both_cursor_modes() {
    assert_eq!(keys::encode("Up", false).unwrap(), b"\x1b[A");
    assert_eq!(keys::encode("Up", true).unwrap(), b"\x1bOA");
    assert_eq!(keys::encode("Enter", false).unwrap(), b"\r");
    assert_eq!(keys::encode("C-c", false).unwrap(), vec![3]);
    assert_eq!(keys::encode("a", false).unwrap(), b"a");
    assert!(keys::encode("Hyper", false).is_err());
}

#[test]
fn the_never_driven_class() {
    let never = |a: &[&str]| class::never_driven(&a.iter().map(|s| s.to_string()).collect::<Vec<_>>());
    for a in [&["bash"][..], &["env", "bash"], &["busybox", "sh"], &["python3", "-m", "pdb", "x.py"], &["python3", "-m", "code"], &["node", "-i"], &["/usr/bin/env", "python3"], &["less", "f"], &["vim"], &["git", "log"], &["tmux"], &["script"], &["expect"], &["python3"], &["python3", "-c", "print(1)"], &["zsh"]] {
        assert!(never(a).is_some(), "{a:?}");
    }
    for a in [&["python3", "game.py"][..], &["./game"], &["env", "FOO=1", "python3", "game.py"], &["python3", "-u", "game.py"]] {
        assert!(never(a).is_none(), "{a:?}");
    }
}

#[test]
fn the_walls_argv_puts_the_scope_first_with_its_cap_then_the_cut() {
    let bin = scratch("bin");
    for tool in ["systemd-run", "bwrap", "env"] {
        std::fs::write(bin.join(tool), "").unwrap();
    }
    let path = bin.display().to_string();
    let w = wall::Walls { mem: Some("1G".into()), path: Some(path.clone()), manager: vec![("XDG_RUNTIME_DIR".into(), "/run/user/1000".into())] };
    let argv = w.argv(&["python3".into(), "game.py".into()], false).unwrap();
    let sr = bin.join("systemd-run").display().to_string();
    let bw = bin.join("bwrap").display().to_string();
    let env = bin.join("env").display().to_string();
    let at = argv.iter().position(|w| *w == sr).expect("the scope");
    assert_eq!(argv[..at], [env.as_str(), "XDG_RUNTIME_DIR=/run/user/1000"]);
    assert_eq!(argv[at..], [sr.as_str(), "--user", "--scope", "--quiet", "--collect", "-p", "MemoryMax=1G", "-p", "MemorySwapMax=0", "--", env.as_str(), "-u", "XDG_RUNTIME_DIR", "-u", "DBUS_SESSION_BUS_ADDRESS", bw.as_str(), "--unshare-net", "--die-with-parent", "--dev-bind", "/", "/", "--", "python3", "game.py"]);
    // a box cut the network itself: no second cut
    assert!(!w.argv(&["x".into()], true).unwrap().contains(&bw));
    // the fallback cut, and no cut at all
    let un = scratch("bin2");
    std::fs::write(un.join("unshare"), "").unwrap();
    let w2 = wall::Walls { mem: None, path: Some(un.display().to_string()), manager: wall::Walls::manager() };
    assert_eq!(w2.argv(&["x".into()], false).unwrap()[1..4], ["--net", "--map-current-user", "--"]);
    let none = scratch("bin3");
    let w3 = wall::Walls { mem: None, path: Some(none.display().to_string()), manager: wall::Walls::manager() };
    assert!(w3.argv(&["x".into()], false).unwrap_err().contains("no network cut"));
    // no scope's tool: no start
    let w4 = wall::Walls { mem: Some("1G".into()), path: Some(un.display().to_string()), manager: wall::Walls::manager() };
    assert!(w4.argv(&["x".into()], false).unwrap_err().contains("no memory scope"));
    // no way to the user's manager: no start
    let w5 = wall::Walls { mem: Some("1G".into()), path: Some(path), manager: Vec::new() };
    assert!(w5.argv(&["x".into()], false).unwrap_err().contains("XDG_RUNTIME_DIR"));
}

#[test]
fn a_program_started_from_a_thread_that_ends_lives_on() {
    let dir = scratch("thread");
    let t = terms();
    let t2 = t.clone();
    let d = dir.clone();
    std::thread::spawn(move || drop(start(&t2, "th1", "sl", &d, &["sleep", "30"]))).join().unwrap();
    std::thread::sleep(Duration::from_millis(300));
    let s = t.get("th1", "sl").unwrap();
    assert!(s.exited().is_none(), "the net cut's --die-with-parent follows the thread that forked it");
    t.end("th1");
}

/// The real scope, as a start makes it: the program runs in a transient scope with its cap, its environment cleared, and the user
/// manager's names it was reached by are not left to it.
#[test]
fn a_program_runs_in_a_memory_scope_of_its_own_and_sees_no_bus_address() {
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() {
        eprintln!("no user manager here: skipped");
        return;
    }
    let dir = scratch("scope");
    let t = Terms::new(wall::Walls { mem: Some("64M".into()), path: None, manager: wall::Walls::manager() }, Redactor::new(), Duration::from_secs(600));
    let s = start(&t, "sc1", "sc", &dir, &["sh", "-c", "echo bus=[$DBUS_SESSION_BUS_ADDRESS] rt=[$XDG_RUNTIME_DIR]; cat /proc/self/cgroup; sleep 5"]);
    let rows = wait_text(&s, r"\.scope");
    let text = rows.join("\n");
    assert!(text.contains("bus=[] rt=[]"), "{text}");
    assert!(text.contains("run-") && text.contains(".scope"), "{text}");
    t.end("sc1");
}

/// The operator's own terminals: a [`Terms`] apart from the tasks', names `1`…`6`, the screen in full colour (an RGB, an index past
/// 16) beside the ANSI 16 a task reads, and a view that scrolls back over the lines above the screen and comes back on a key.
#[test]
fn the_operators_terminals_are_their_own_in_full_colour_and_scroll_back() {
    let dir = scratch("you");
    py(&dir, "colours.py", "import time\nprint('\\x1b[38;2;10;20;30mrgb\\x1b[0m \\x1b[48;5;200mi200\\x1b[0m', flush=True)\nfor i in range(30):\n    print('line', i, flush=True)\ntime.sleep(30)\n");
    let you = Terms::operator(Redactor::new());
    let s = you.open(vec!["python3".into(), "colours.py".into()], dir.clone(), 40, 10).unwrap();
    assert_eq!((s.task.as_str(), s.name.as_str()), (j4n_drive::term::YOU, "1"));
    wait_text(&s, "line 29");
    s.scroll(100);
    let sc = s.screen();
    assert!(sc.offset > 0 && sc.offset == sc.history, "scrolled to the top: {} of {}", sc.offset, sc.history);
    assert!(sc.rows[0].starts_with("rgb"), "{:?}", sc.rows);
    use j4n_drive::term::Col;
    assert_eq!(sc.full[0][0].fg, Some(Col::Rgb(10, 20, 30)), "{:?}", sc.full[0]);
    assert_eq!(sc.full[0][1].bg, Some(Col::Idx(200)), "{:?}", sc.full[0]);
    assert!(sc.runs[0].iter().all(|r| r.fg.is_none_or(|c| c < 16) && r.bg.is_none_or(|c| c < 16)), "a task reads ANSI 16: {:?}", sc.runs[0]);
    let v = s.value();
    assert_eq!((v["runs"][0][0]["fg"].clone(), v["runs"][0][1]["bg"].clone()), (serde_json::json!("#0a141e"), serde_json::json!(200)), "{v}");
    s.type_in(b"x").unwrap();
    assert_eq!(s.screen().offset, 0, "a key brings the view back");
    let list = you.list();
    assert_eq!((list[0]["id"].clone(), list[0]["kind"].clone(), list[0]["title"].clone()), (serde_json::json!("you/1"), serde_json::json!("you"), serde_json::json!("python3 colours.py")));
    for _ in 1..j4n_drive::term::PER_YOU {
        you.open(vec!["sleep".into(), "30".into()], dir.clone(), 0, 0).unwrap();
    }
    assert!(you.open(vec!["sleep".into(), "30".into()], dir.clone(), 0, 0).unwrap_err().contains("at most 6"));
    // the tasks' sessions are another Terms: the operator's are not found there
    assert!(terms().get(j4n_drive::term::YOU, "1").is_none());
    you.close(j4n_drive::term::YOU, "1");
    assert_eq!(you.open(vec![], dir.clone(), 0, 0).unwrap().name, "1", "a closed name is taken again, by the operator's shell");
    you.end(j4n_drive::term::YOU);
}

/// A program behind a wall that starts it in a session of its own (bwrap `--new-session`, as both box rows do) has no controlling
/// terminal, so the kernel's signal of a resize never reaches it: the session sends it to the processes that left the PTY's session.
#[test]
fn a_program_in_a_session_of_its_own_is_told_of_a_resize() {
    if !std::process::Command::new("bwrap").args(["--new-session", "--dev-bind", "/", "/", "true"]).output().is_ok_and(|o| o.status.success()) {
        eprintln!("no bwrap here: skipped");
        return;
    }
    let dir = scratch("winch");
    let script = "trap 'echo winch $(stty size)' WINCH; echo ready; while :; do sleep 0.1; done";
    let argv: Vec<String> = ["sh", "-c", script].map(String::from).to_vec();
    let launched: Vec<String> = ["bwrap", "--new-session", "--die-with-parent", "--dev-bind", "/", "/", "--", "sh", "-c", script].map(String::from).to_vec();
    let t = terms();
    let spec = j4n_drive::term::Spec { task: "w1".into(), name: "w".into(), argv, cwd: dir.clone(), cols: 40, rows: 10, env: env(), project: true };
    let s = t.start(&spec, launched).unwrap().0;
    wait_text(&s, "ready");
    s.resize(70, 20);
    let rows = wait_text(&s, "winch");
    assert!(rows.iter().any(|r| r.contains("winch 20 70")), "{rows:?}");
    t.end("w1");
}

mod looks;
