//! The blocking client against a socket the test serves on a thread of its own: the hello both ways, a line and its ack, a
//! wrong key, a newer J4n, a socket path past the 108-byte limit, the line cap and the run folder's list.

use j4n_wire::{API, Client, Code, Hello, Link, MAX_LINE, Place, Said, Server, line};
use serde_json::json;
use std::io::{BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

const KEY: &str = "00112233445566778899aabbccddeeff";

fn folder(depth: usize) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let mut dir = std::env::temp_dir().join(format!("wire-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    for _ in 0..depth {
        dir = dir.join("a-folder-name-long-enough-to-pass-the-limit");
    }
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write(stream: &mut UnixStream, msg: &Server) {
    let mut text = serde_json::to_string(msg).unwrap();
    text.push('\n');
    stream.write_all(text.as_bytes()).unwrap();
}

fn hello(api: u32) -> Server {
    Server::Hello(Hello { api, name: "J4n".into(), version: "0.1.1".into(), project: "app".into(), head: 7, ..Hello::default() })
}

/// Serves one connection as J4n would: the key is checked first, a `say` is acked, `bye` closes. Gives back the lines it read.
fn serve(sock: &Path, api: u32) -> JoinHandle<Vec<Client>> {
    let listener = UnixListener::bind(sock).unwrap();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut read = BufReader::new(stream.try_clone().unwrap());
        let mut seen = Vec::new();
        while let Some(text) = line(&mut read, MAX_LINE).unwrap() {
            let msg = Client::read(&text).unwrap();
            seen.push(msg.clone());
            match msg {
                Client::Hello { key, .. } if key != KEY => {
                    write(&mut stream, &Server::Error { id: json!(null), code: Code::Refused, why: "wrong key".into() });
                    break;
                }
                Client::Hello { .. } => write(&mut stream, &hello(api)),
                Client::Say { id, .. } => write(&mut stream, &Server::Ack { id, said: Said::Started { task: "t1".into() } }),
                Client::Bye => break,
                _ => {}
            }
        }
        seen
    })
}

#[test]
fn a_link_says_hello_sends_a_line_and_reads_its_ack() {
    let sock = folder(0).join("p.sock");
    let server = serve(&sock, API);
    let (mut link, hello) = Link::connect(&sock, KEY, "test 0").unwrap();
    link.wait(Some(Duration::from_secs(10))).unwrap();
    assert_eq!((hello.name.as_str(), hello.head), ("J4n", 7));
    link.send(&Client::Say { id: json!(1), text: "hi".into(), with: vec![], thread: String::new() }).unwrap();
    assert_eq!(link.take().unwrap(), Some(Server::Ack { id: json!(1), said: Said::Started { task: "t1".into() } }));
    link.send(&Client::Bye).unwrap();
    assert_eq!(link.take().unwrap(), None, "the server closed after bye");
    let seen = server.join().unwrap();
    assert!(matches!(&seen[0], Client::Hello { api: 1, client, key } if client == "test 0" && key == KEY));
    assert_eq!(seen.len(), 3);
}

#[test]
fn a_wrong_key_is_refused_with_words() {
    let sock = folder(0).join("p.sock");
    let server = serve(&sock, API);
    let err = Link::connect(&sock, "ffffffffffffffffffffffffffffffff", "test 0").err().expect("refused");
    assert!(err.to_string().contains("wrong key"), "{err}");
    server.join().unwrap();
}

#[test]
fn a_newer_j4n_asks_for_a_newer_app() {
    let sock = folder(0).join("p.sock");
    let server = serve(&sock, API + 1);
    let err = Link::connect(&sock, KEY, "test 0").err().expect("too old");
    assert!(err.to_string().contains("update the app"), "{err}");
    server.join().unwrap();
}

#[test]
fn a_socket_past_the_path_limit_is_reached_through_its_folder() {
    let dir = folder(3);
    let sock = dir.join("p.sock");
    assert!(sock.as_os_str().len() > 108, "{}", sock.display());
    let held = std::fs::File::open(&dir).unwrap();
    let short = PathBuf::from(format!("/proc/self/fd/{}/p.sock", std::os::fd::AsRawFd::as_raw_fd(&held)));
    let server = serve(&short, API);
    let (mut link, _) = Link::connect(&sock, KEY, "test 0").unwrap();
    link.send(&Client::Bye).unwrap();
    server.join().unwrap();
}

#[test]
fn a_line_longer_than_the_cap_is_an_error_and_the_last_line_needs_no_end() {
    let mut text: &[u8] = b"{\"t\":\"bye\"}\n12345678\nlast";
    assert_eq!(line(&mut text, 16).unwrap().as_deref(), Some("{\"t\":\"bye\"}"));
    assert_eq!(line(&mut text, 8).unwrap().as_deref(), Some("12345678"));
    assert_eq!(line(&mut text, 8).unwrap().as_deref(), Some("last"));
    assert_eq!(line(&mut text, 8).unwrap(), None);
    let mut long: &[u8] = b"123456789\n";
    assert_eq!(line(&mut long, 8).unwrap_err().kind(), std::io::ErrorKind::InvalidData);
}

#[test]
fn the_run_folder_lists_each_served_project_with_its_socket_and_key() {
    let run = folder(0);
    let place = Place { project: "/home/user/app".into(), pid: 4242, api: 1, started_ms: 1_700_000_000_000 };
    std::fs::write(run.join("p-00ff.json"), serde_json::to_vec(&place).unwrap()).unwrap();
    std::fs::write(run.join("p-11aa.json"), b"not json").unwrap();
    std::fs::write(run.join("other.json"), b"{}").unwrap();
    let found = Place::list(&run);
    assert_eq!(found, vec![(place, run.join("p-00ff.sock"), run.join("p-00ff.key"))]);
}

/// The child of [`a_client_inside_a_task_does_not_connect_and_says_why`]: it connects only when that test starts it, and prints what came of it.
#[test]
fn a_client_started_inside_a_task() {
    let Some(sock) = std::env::var_os("J4N_WIRE_CHILD_SOCK") else { return };
    match Link::connect(Path::new(&sock), KEY, "test 0") {
        Ok(_) => println!("connect: served"),
        Err(e) => println!("connect: {:?}: {e}", e.kind()),
    }
}

#[test]
fn a_client_inside_a_task_does_not_connect_and_says_why() {
    let sock = folder(0).join("p.sock");
    let listener = UnixListener::bind(&sock).unwrap();
    listener.set_nonblocking(true).unwrap();
    let said = sock.with_file_name("said");
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "link_cases::a_client_started_inside_a_task", "--nocapture", "--test-threads", "1"])
        .env("J4N_WIRE_CHILD_SOCK", &sock)
        .env(j4n_wire::IN_TASK, "/home/user/app/.j4n")
        .stdout(std::fs::File::create(&said).unwrap())
        .spawn()
        .unwrap();
    // a client that connected waits for a hello nobody sends: it is ended, and the test fails below
    let end = std::time::Instant::now() + Duration::from_secs(20);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > end {
            let _ = child.kill();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let out = std::fs::read_to_string(&said).unwrap();
    assert!(out.contains("connect: PermissionDenied: this program runs inside a task of J4n"), "{out}");
    assert!(matches!(listener.accept(), Err(e) if e.kind() == std::io::ErrorKind::WouldBlock), "the client never reached the socket");
}
