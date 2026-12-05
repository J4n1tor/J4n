//! `j4n boxinit`, the sealed box's helper (BOX-FIXES U5): what it parses, and, where the kernel's Landlock is ABI 6 or newer, what it
//! walls when it runs: a TCP connect only to the ports given, no abstract socket made outside, no file past its size. Then the sealed box
//! with the helper, swept: no loopback port but the allowed ones and no abstract socket answers. Every listener a probe connects to that
//! is meant to answer is the test's own; a host listener is only connected to where the wall must refuse it (no packet leaves then).
//! No case makes a scope or a transient unit but the sealed view's, where the user's systemd is reachable: the scope's words are `j4n-connect`'s pure cases.

use j4n::boxinit::{Plan, parse};
use j4n::pack::base;
use j4n_connect::place::Boxed;
use j4n_connect::place::boxed::{self, BoxRow};
use j4n_core::place::checkpoint::Cfg;
use j4n_core::place::{Here, Launch, Place, Prepare};
use j4n_core::setting::Settings;
use j4n_core::table::Tables;
use j4n_core::task::TaskSpec;
use std::collections::BTreeMap;
use std::net::TcpListener;
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::{SocketAddr, UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn strs(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

#[test]
fn boxinit_parses_its_ports_its_size_and_the_program_and_refuses_what_it_does_not_know() {
    assert_eq!(parse(&strs(&["--ports", "53,443", "--fsize", "4096", "--", "prog", "--ports", "x"])), Ok(Plan { ports: vec![53, 443], fsize: Some(4096), program: strs(&["prog", "--ports", "x"]) }));
    assert_eq!(parse(&strs(&["--", "prog"])), Ok(Plan { ports: vec![], fsize: None, program: strs(&["prog"]) }), "no port: every TCP connect is refused");
    for (args, said) in [(&["--ports", "0", "--", "p"][..], "`0` is no port"), (&["--ports", "70000", "--", "p"], "no port"), (&["--fsize", "1G", "--", "p"], "no number of bytes"), (&["--net", "--", "p"], "not an option"), (&["--ports", "53"], "no program")] {
        let err = parse(&strs(args)).unwrap_err();
        assert!(err.contains(said), "{args:?}: {err}");
    }
    let out = Command::new(env!("CARGO_BIN_EXE_j4n")).args(["boxinit", "--ports", "53"]).output().unwrap();
    assert_eq!(out.status.code(), Some(126));
    assert!(String::from_utf8_lossy(&out.stderr).contains("j4n boxinit: there is no program after `--`; the program was not run"));
}

/// The socket filter's verdict for a call, by a small classic-BPF reader of the ops it uses: the filter is proved on any kernel, the
/// live cases below prove the kernel takes it.
fn verdict(nr: u32, arch: u32, args: [u32; 3]) -> u32 {
    let ops = j4n::boxinit::filter::program().expect("this machine's table is known");
    let data = |at: u32| match at {
        0 => nr,
        4 => arch,
        16 | 24 | 32 => args[(at as usize - 16) / 8],
        _ => panic!("the filter reads {at}"),
    };
    let (mut pc, mut a) = (0usize, 0u32);
    loop {
        let o = ops[pc];
        pc += 1;
        match o.code {
            0x20 => a = data(o.k),
            0x54 => a &= o.k,
            0x06 => return o.k,
            0x15 | 0x35 => pc += usize::from(if (o.code == 0x15 && a == o.k) || (o.code == 0x35 && a >= o.k) { o.jt } else { o.jf }),
            c => panic!("op {c:#x}"),
        }
    }
}

#[cfg(target_arch = "aarch64")]
const NATIVE: (u32, u32) = (0xC000_00B7, 198);
#[cfg(target_arch = "x86_64")]
const NATIVE: (u32, u32) = (0xC000_003E, 41);
#[cfg(target_arch = "riscv64")]
const NATIVE: (u32, u32) = (0xC000_00F3, 198);

#[test]
fn boxinit_socket_filter_keeps_plain_tcp_udp_unix_and_netlink_and_refuses_other_stream_protocols_families_io_uring_and_other_tables() {
    let (arch, socket) = NATIVE;
    let (allow, eacces, eafnosupport, enosys) = (0x7fff_0000, 0x0005_0000 | 13, 0x0005_0000 | 97, 0x0005_0000 | 38);
    // (family, type, protocol): SOCK_CLOEXEC and SOCK_NONBLOCK are not the type
    let cases = [
        ((2, 1, 0), allow, "TCP"),
        ((10, 1 | 0o2000000 | 0o4000, 6), allow, "TCP over IPv6, close-on-exec and non-blocking"),
        ((2, 2, 17), allow, "UDP"),
        ((2, 2, 1), allow, "an ICMP datagram (ping)"),
        ((2, 3, 255), allow, "raw (the kernel asks for a privilege the box has not)"),
        ((1, 1, 0), allow, "Unix"),
        ((16, 3, 0), allow, "netlink"),
        ((2, 1, 262), eacces, "MPTCP"),
        ((10, 1 | 0o2000000, 262), eacces, "MPTCP over IPv6, close-on-exec"),
        ((2, 1, 132), eacces, "SCTP as a stream"),
        ((2, 5, 0), eacces, "a sequenced packet (SCTP by protocol 0)"),
        ((10, 5, 132), eacces, "SCTP one-to-many"),
        ((2, 6, 0), eacces, "DCCP"),
        ((38, 5, 0), eafnosupport, "AF_ALG"),
        ((40, 1, 0), eafnosupport, "AF_VSOCK"),
        ((43, 1, 0), eafnosupport, "AF_SMC, which falls back to TCP"),
    ];
    for ((fam, typ, proto), want, what) in cases {
        assert_eq!(verdict(socket, arch, [fam, typ, proto]), want, "{what}");
    }
    assert_eq!(verdict(425, arch, [0, 0, 0]), enosys, "io_uring makes sockets without the socket call");
    assert_eq!(verdict(socket, 0x4000_0003, [2, 1, 262]), enosys, "another table's call (i386's) is refused");
    assert_eq!(verdict(socket + 1, arch, [2, 1, 262]), allow, "another call is not looked at");
    if cfg!(target_arch = "x86_64") {
        assert_eq!(verdict(socket | 0x4000_0000, arch, [2, 1, 262]), enosys, "an x32 call");
    }
}

#[test]
fn the_helpers_path_is_none_when_j4ns_program_cannot_be_told_and_the_upgraded_one_when_it_was_replaced() {
    assert_eq!(j4n::wire::own_exe(Err(std::io::Error::other("gone"))), None);
    assert_eq!(j4n::wire::own_exe(Ok(PathBuf::new())), None, "an empty path is no program");
    assert_eq!(j4n::wire::own_exe(Ok("/home/user/.local/bin/j4n (deleted)".into())), Some(PathBuf::from("/home/user/.local/bin/j4n")));
    assert_eq!(j4n::wire::own_exe(Ok("/home/user/.local/bin/j4n".into())), Some(PathBuf::from("/home/user/.local/bin/j4n")));
}

/// Where Landlock is older than ABI 6 the live cases below cannot run; the helper must then refuse, and run nothing.
#[test]
fn boxinit_refuses_and_runs_nothing_where_landlock_is_older_than_abi_6() {
    if boxed::landlock_abi() >= boxed::LANDLOCK_ABI {
        return;
    }
    let out = Command::new(env!("CARGO_BIN_EXE_j4n")).args(["boxinit", "--ports", "53", "--", "/bin/sh", "-c", "echo ran"]).output().unwrap();
    assert_eq!(out.status.code(), Some(126));
    assert!(out.stdout.is_empty() && String::from_utf8_lossy(&out.stderr).contains("ABI 6 or newer is needed"), "{out:?}");
}

fn on_path(name: &str) -> Option<PathBuf> {
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(name)).find(|p| p.is_file())
}

/// Where the helper's walls can be built: Landlock ABI 6 or newer, and python3 for the probe.
fn walls_here() -> bool {
    let abi = boxed::landlock_abi();
    let why = if abi < boxed::LANDLOCK_ABI {
        format!("this kernel's Landlock is ABI {abi}")
    } else if on_path("python3").is_none() {
        "python3 is not on PATH".into()
    } else {
        return true;
    };
    eprintln!("SKIPPED, not run: {why}");
    false
}

/// Connect-only checks: `t:<port>` a TCP connect to loopback, `m:<port>` the same by MPTCP, `s:<port>` by SCTP, `q:<port>` by a
/// sequenced-packet socket of protocol 0 (SCTP's), `b:<port>` a TCP bind on loopback, `d:` a UDP socket made, `u:` an `io_uring`
/// set up, `f:<family>` a socket of that family made, `a:<name>` an abstract Unix connect, `w:<file>:<n>` a write of n bytes.
/// Each prints its word and `ok` or the error's name.
const PROBE: &str = r#"
import errno, os, socket, sys
def name(e):
    return errno.errorcode.get(e.errno, str(e.errno)) if e.errno else type(e).__name__
for a in sys.argv[1:]:
    kind, what = a[0], a[2:]
    try:
        if kind in "tmsq":
            typ, proto = {"t": (socket.SOCK_STREAM, 0), "m": (socket.SOCK_STREAM, 262), "s": (socket.SOCK_STREAM, 132), "q": (socket.SOCK_SEQPACKET, 0)}[kind]
            s = socket.socket(socket.AF_INET, typ, proto)
            s.settimeout(2)
            try:
                s.connect(("127.0.0.1", int(what)))
            finally:
                s.close()
        elif kind == "b":
            s = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
            try:
                s.bind(("127.0.0.1", int(what)))
            finally:
                s.close()
        elif kind == "d":
            socket.socket(socket.AF_INET, socket.SOCK_DGRAM, socket.IPPROTO_UDP).close()
        elif kind == "f":
            socket.socket(int(what), socket.SOCK_STREAM).close()
        elif kind == "u":
            import ctypes
            libc = ctypes.CDLL(None, use_errno=True)
            params = ctypes.create_string_buffer(256)
            fd = libc.syscall(425, 1, params)
            if fd < 0:
                raise OSError(ctypes.get_errno(), "io_uring_setup")
            os.close(fd)
        elif kind == "a":
            s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
            s.settimeout(2)
            try:
                s.connect("\0" + what)
            finally:
                s.close()
        elif kind == "w":
            path, n = what.rsplit(":", 1)
            with open(path, "wb") as f:
                f.write(b"x" * int(n))
        print(a, "ok")
    except OSError as e:
        print(a, name(e))
"#;

fn abstract_listener(tag: &str) -> (UnixListener, String) {
    let name = format!("j4n-boxinit-{tag}-{}", std::process::id());
    let at = SocketAddr::from_abstract_name(name.as_bytes()).unwrap();
    (UnixListener::bind_addr(&at).unwrap(), name)
}

fn said(text: &str, word: &str) -> String {
    text.lines().find_map(|l| l.strip_prefix(&format!("{word} "))).unwrap_or_else(|| panic!("{word} in {text}")).to_string()
}

#[test]
fn boxinit_live_refuses_a_port_not_given_and_an_abstract_socket_made_outside_and_a_write_past_its_size() {
    if !walls_here() {
        return;
    }
    let (allowed, other) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
    let (a, b) = (allowed.local_addr().unwrap().port(), other.local_addr().unwrap().port());
    let (_abs, abs) = abstract_listener("alone");
    // without the helper each of them answers: what the helper refuses is its wall, not an empty port
    assert!(std::net::TcpStream::connect(("127.0.0.1", b)).is_ok());
    assert!(UnixStream::connect_addr(&SocketAddr::from_abstract_name(abs.as_bytes()).unwrap()).is_ok());
    let python = on_path("python3").unwrap();
    if std::fs::read_to_string("/proc/sys/net/mptcp/enabled").is_ok_and(|v| v.trim() == "1") {
        // MPTCP against a plain TCP listener falls back to TCP: unwalled, it connects
        let out = Command::new(&python).args(["-I", "-c", PROBE, &format!("m:{b}")]).output().unwrap();
        assert_eq!(said(&String::from_utf8_lossy(&out.stdout), &format!("m:{b}")), "ok", "MPTCP answers without the helper");
    }
    let dir = std::env::temp_dir().join(format!("j4n-boxinit-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (small, big) = (dir.join("small"), dir.join("big"));
    let args = [format!("t:{a}"), format!("t:{b}"), format!("a:{abs}"), format!("w:{}:4096", small.display()), format!("w:{}:8192", big.display())];
    // the socket filter and the bind wall: no other stream protocol reaches a port, given or not; a bind takes only a free port
    let socks = [format!("m:{a}"), format!("m:{b}"), format!("s:{b}"), format!("q:{b}"), "b:0".into(), format!("b:{a}"), "d:".into(), "u:".into(), "f:38".into()];
    let out = Command::new(env!("CARGO_BIN_EXE_j4n"))
        .args(["boxinit", "--ports", &format!("53,{a}"), "--fsize", "4096", "--", python.to_str().unwrap(), "-I", "-c", PROBE])
        .args(&args)
        .args(&socks)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text} / {}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(said(&text, &args[0]), "ok", "an allowed port answers: {text}");
    assert_eq!(said(&text, &args[1]), "EACCES", "a port not given is refused by the wall: {text}");
    assert_eq!(said(&text, &args[2]), "EPERM", "an abstract socket made outside is not reached: {text}");
    assert_eq!(said(&text, &args[3]), "ok", "a file up to the size is written: {text}");
    assert_eq!(said(&text, &args[4]), "EFBIG", "a write past it fails, and the program lives on: {text}");
    assert_eq!(std::fs::metadata(&big).map(|m| m.len()).unwrap_or_default(), 4096, "the file stops at the size");
    let seen: Vec<String> = socks.iter().map(|w| said(&text, w)).collect();
    assert_eq!(seen, strs(&["EACCES", "EACCES", "EACCES", "EACCES", "ok", "EACCES", "ok", "ENOSYS", "EAFNOSUPPORT"]), "MPTCP to a given port and another, SCTP, a sequenced packet, a free port bound, a given one, UDP, io_uring, AF_ALG: {text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host's loopback TCP listeners (`/proc/net/tcp` and `tcp6`, state `0A`, on a loopback or every address) and its abstract Unix
/// names (`/proc/net/unix`, `@…`), as the box sees them (it shares the host's network). The probe connects only to the ports the wall
/// must refuse.
const SWEEP: &str = r#"
import errno, socket, sys
allowed = set(int(p) for p in sys.argv[1].split(","))
def name(e):
    return errno.errorcode.get(e.errno, str(e.errno)) if e.errno else type(e).__name__
ports = set()
for f, fam in (("/proc/net/tcp", socket.AF_INET), ("/proc/net/tcp6", socket.AF_INET6)):
    try:
        lines = open(f).read().splitlines()[1:]
    except OSError:
        continue
    for l in lines:
        c = l.split()
        if c[3] != "0A":
            continue
        addr, port = c[1].split(":")
        if fam == socket.AF_INET:
            ip = ".".join(str(b) for b in bytes.fromhex(addr)[::-1])
            at = "127.0.0.1" if ip == "0.0.0.0" else ip if ip.startswith("127.") else None
        else:
            at = "::1" if addr in ("00000000000000000000000001000000", "00000000000000000000000000000000") else None
        if at:
            ports.add((fam, at, int(port, 16)))
names = set()
for l in open("/proc/net/unix").read().splitlines()[1:]:
    c = l.split()
    if len(c) >= 8 and c[7].startswith("@") and c[3] == "00010000":
        names.add(c[7][1:])
print("tcp-seen", len(ports))
print("tcp-allowed", " ".join(sorted(str(p) for f, a, p in ports if p in allowed)))
for fam, at, p in sorted(ports):
    if p in allowed:
        continue
    s = socket.socket(fam, socket.SOCK_STREAM)
    s.settimeout(2)
    try:
        s.connect((at, p))
        print("tcp-answered", p)
    except OSError as e:
        print("tcp-refused", p, name(e))
    finally:
        s.close()
print("abstract-seen", len(names))
for n in sorted(names):
    s = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    s.settimeout(2)
    try:
        s.connect("\0" + n)
        print("abstract-answered", n)
    except OSError as e:
        print("abstract-refused", n, name(e))
    finally:
        s.close()
"#;

fn sealed_row() -> BoxRow {
    let (tables, problems) = Tables::load(vec![base()]);
    assert!(problems.is_empty(), "{problems:?}");
    boxed::rows(&tables).0.into_iter().find(|r| r.id == boxed::SEALED).expect("the sealed row")
}

#[test]
fn boxinit_in_the_sealed_box_leaves_no_loopback_port_but_the_allowed_and_no_abstract_socket_answering() {
    if !walls_here() || !Command::new("bwrap").args(["--ro-bind", "/", "/", "true"]).output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIPPED, not run: no Landlock ABI 6, python3 or bwrap");
        return;
    }
    let tmp = std::env::temp_dir();
    if tmp.starts_with("/tmp") {
        eprintln!("SKIPPED, not run: TMPDIR is under /tmp, which the box empties");
        return;
    }
    let base = tmp.join(format!("j4n-boxinit-sealed-{}", std::process::id()));
    let (w, h) = (base.join("project"), base.join("home"));
    std::fs::create_dir_all(&w).unwrap();
    std::fs::create_dir_all(&h).unwrap();
    // the row as shipped, without its scope: no test makes a transient unit
    let mut row = sealed_row();
    assert_eq!(row.net, "landlock");
    row.scope = Vec::new();
    let inner: Arc<dyn Place> = Arc::new(Here::new(&h, &w, Cfg::default()));
    let place = Boxed::new("sealed", inner, vec![row], &Settings::from_pairs([]), &h, &h.join(".j4n")).pinned(boxed::SEALED).helper(Path::new(env!("CARGO_BIN_EXE_j4n")));
    let spec = TaskSpec::new("go", "d");
    let site = place.prepare(&Prepare { task: "t1", spec: &spec, root: &w }).unwrap();
    assert!(site.wall.contains("net:landlock"), "{}", site.wall);
    // the test's own listeners: the proxy's port (allowed), another port, an abstract socket
    let (proxy, other) = (TcpListener::bind("127.0.0.1:0").unwrap(), TcpListener::bind("127.0.0.1:0").unwrap());
    let (p, q) = (proxy.local_addr().unwrap().port(), other.local_addr().unwrap().port());
    let (_abs, abs) = abstract_listener("sealed");
    let mut env = BTreeMap::new();
    // every proxy variable the launch's own, so J4n's (the run's dead proxy) are not taken
    for k in ["http_proxy", "https_proxy", "HTTP_PROXY", "HTTPS_PROXY"] {
        env.insert(k.to_string(), format!("http://127.0.0.1:{p}"));
    }
    let python = on_path("python3").unwrap().display().to_string();
    let allowed = format!("53,443,{p}");
    let probe = place.wrap(&site, Launch::new(vec![python.clone(), "-I".into(), "-c".into(), PROBE.into(), format!("t:{p}"), format!("t:{q}"), format!("a:{abs}"), format!("m:{q}"), format!("b:{p}")], w.clone(), env.clone()));
    let at = probe.argv.iter().position(|a| a == "boxinit").expect("the helper runs");
    assert_eq!(probe.argv[at + 1..at + 3], strs(&["--ports", &allowed]), "the proxy's port from the launch's variable, then 443 and 53");
    let (text, exit) = j4n_connect::proc::capture(&probe, std::time::Duration::from_secs(30)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    assert_eq!(said(&text, &format!("t:{p}")), "ok", "the proxy's port answers: {text}");
    assert_eq!(said(&text, &format!("t:{q}")), "EACCES", "{text}");
    assert_eq!(said(&text, &format!("a:{abs}")), "EPERM", "{text}");
    assert_eq!(said(&text, &format!("m:{q}")), "EACCES", "MPTCP does not get past the wall: {text}");
    assert_eq!(said(&text, &format!("b:{p}")), "EACCES", "the proxy's port is not bound from inside: {text}");
    let sweep = place.wrap(&site, Launch::new(vec![python, "-I".into(), "-c".into(), SWEEP.into(), allowed], w.clone(), env));
    let (text, exit) = j4n_connect::proc::capture(&sweep, std::time::Duration::from_secs(120)).unwrap();
    assert_eq!(exit.code, Some(0), "{text} / {}", exit.tail);
    // the numbers BOX-FIXES §2 records (with --nocapture)
    eprintln!("sealed sweep with the helper:\n{text}");
    let answered: Vec<&str> = text.lines().filter(|l| l.starts_with("tcp-answered") || l.starts_with("abstract-answered")).collect();
    assert!(answered.is_empty(), "nothing but the allowed ports answers: {answered:?}\n{text}");
    assert!(text.lines().any(|l| l == format!("tcp-refused {q} EACCES")) && text.lines().any(|l| l == format!("abstract-refused {abs} EPERM")), "the test's own were seen and refused: {text}");
    // a TCP port by the wall; an abstract name by the wall, or by no listener there any more (the name is looked up before the wall
    // is asked, and one can close between the read and the connect: another case's of this run)
    assert!(text.lines().filter(|l| l.starts_with("tcp-refused")).all(|l| l.ends_with(" EACCES")), "each port refused by the wall: {text}");
    assert!(text.lines().filter(|l| l.starts_with("abstract-refused")).all(|l| l.ends_with(" EPERM") || l.ends_with(" ECONNREFUSED")), "{text}");
    drop((proxy, other));
    let _ = std::fs::remove_dir_all(&base);
}

/// A view a `here` task makes (`j4n term view`) starts in the sealed box as shipped, J4n's helper first: its own memory scope where the
/// user's systemd is reachable (the one case that makes a transient unit), the network cut, the box's mark, and a resize of its tab
/// reaches the program behind bwrap's own session.
#[test]
fn a_view_of_a_here_task_starts_in_the_sealed_box_and_hears_a_resize() {
    if !walls_here() || !Command::new("bwrap").args(["--ro-bind", "/", "/", "true"]).output().is_ok_and(|o| o.status.success()) {
        eprintln!("SKIPPED, not run: no Landlock ABI 6, python3 or bwrap");
        return;
    }
    let tmp = std::env::temp_dir();
    if tmp.starts_with("/tmp") {
        eprintln!("SKIPPED, not run: TMPDIR is under /tmp, which the box empties");
        return;
    }
    let base = tmp.join(format!("j4n-boxinit-view-{}", std::process::id()));
    let (w, h) = (base.join("project"), base.join("home"));
    std::fs::create_dir_all(&w).unwrap();
    std::fs::create_dir_all(&h).unwrap();
    let mut row = sealed_row();
    let scoped = std::env::var_os("XDG_RUNTIME_DIR").is_some();
    if !scoped {
        eprintln!("no user manager here: the view's case runs without the row's scope");
        row.scope = Vec::new();
    }
    let inner: Arc<dyn Place> = Arc::new(Here::new(&h, &w, Cfg::default()));
    let seal: Arc<dyn Place> = Arc::new(Boxed::new("sealed", inner, vec![row], &Settings::from_pairs([]), &h, &h.join(".j4n")).pinned(boxed::SEALED).helper(Path::new(env!("CARGO_BIN_EXE_j4n"))));
    let near = TcpListener::bind("127.0.0.1:0").unwrap();
    let line = format!(
        "echo boxed=[$J4N_BOXED]; python3 -c 'import socket\ntry:\n socket.create_connection((\"127.0.0.1\", {port}), timeout=2); print(\"net-open\")\nexcept OSError: print(\"net-cut\")'; trap 'echo winch $(stty size)' WINCH; echo ready; while :; do sleep 0.1; done",
        port = near.local_addr().unwrap().port()
    );
    let site = j4n_core::place::Site::new("t1", &w);
    let walls = j4n_drive::term::wall::Walls { mem: None, path: None, manager: j4n_drive::term::wall::Walls::manager() };
    let (argv, launched, env) = j4n_connect::kitsock::view_launch(&|l| l, Some(&seal), &walls, &site, &line).expect("the sealed view's launch");
    assert_eq!(launched.first().map(|w| w.ends_with("systemd-run")), Some(scoped), "{launched:?}");
    let you = j4n_drive::term::Terms::operator(j4n_core::redact::Redactor::new());
    let s = you.view(argv, launched, w.clone(), env).expect("the view starts");
    let (screen, how) = s.wait(&j4n_drive::term::Until::parse("text(ready)").unwrap(), std::time::Duration::from_secs(15));
    let text = screen.rows.join("\n");
    assert_eq!(how, "met", "{text}");
    assert!(text.contains("boxed=[bwrap-sealed]") && text.contains("net-cut"), "{text}");
    s.resize(70, 20);
    let (screen, how) = s.wait(&j4n_drive::term::Until::parse("text(winch)").unwrap(), std::time::Duration::from_secs(5));
    assert!(how == "met" && screen.rows.iter().any(|r| r.contains("winch 20 70")), "{:?}", screen.rows);
    you.end(j4n_drive::term::YOU);
    let _ = std::fs::remove_dir_all(&base);
}
