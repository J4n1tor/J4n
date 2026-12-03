//! `j4n boxinit [--ports a,b] [--fsize N] -- <program…>`: the helper the sealed box runs first, inside the wall, before its program.
//! It is not a command for people (`j4n help` does not list it).
//!
//! In order, before it runs the program in its place (`exec`):
//! - no program it starts can gain privileges (`no_new_privs`, which Landlock needs);
//! - Landlock: a TCP `connect` reaches only the ports given (the proxy's, 443 and 53, as the core says them), and a TCP `bind` takes
//!   only a free port the kernel picks (port 0), so nothing in the box answers on a port another program expects; an abstract Unix
//!   socket made outside the box is not reached, and no process outside it is sent a signal;
//! - a socket filter (seccomp): Landlock's TCP rules cover plain TCP only, and a stream socket of another protocol (MPTCP, which falls
//!   back to TCP against a plain listener, or SCTP) would reach any port. So an IPv4 or IPv6 socket is plain TCP, UDP or raw (raw needs
//!   a privilege the box lacks), a socket of another family than Unix, IPv4, IPv6 or netlink is refused, `io_uring` (which makes sockets
//!   without the `socket` call) is not there, and a system call of another architecture's table (a 32-bit call) is refused;
//! - a file is written up to `--fsize` bytes: a write past it fails with `EFBIG` (the signal that would end the program is ignored, so
//!   it gets the error instead and can say so).
//!
//! It refuses, and runs nothing, on a kernel whose Landlock is older than ABI 6 or when a step fails: a program is never run with a
//! weaker wall than the place promised. The rules are raw system calls, so J4n needs no new dependency.

use std::os::unix::process::CommandExt;

/// What the helper was asked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub ports: Vec<u16>,
    pub fsize: Option<u64>,
    pub program: Vec<String>,
}

/// The arguments after `boxinit`.
pub fn parse(args: &[String]) -> Result<Plan, String> {
    let mut plan = Plan { ports: Vec::new(), fsize: None, program: Vec::new() };
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--" => {
                plan.program = args[i + 1..].to_vec();
                break;
            }
            "--ports" => {
                let list = args.get(i + 1).ok_or("--ports needs a list of ports")?;
                for p in list.split(',').filter(|p| !p.is_empty()) {
                    plan.ports.push(p.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(|| format!("`{p}` is no port"))?);
                }
                i += 2;
            }
            "--fsize" => {
                let n = args.get(i + 1).ok_or("--fsize needs a number of bytes")?;
                plan.fsize = Some(n.parse::<u64>().ok().filter(|n| *n > 0).ok_or_else(|| format!("`{n}` is no number of bytes"))?);
                i += 2;
            }
            other => return Err(format!("`{other}` is not an option of boxinit")),
        }
    }
    if plan.program.is_empty() {
        return Err("there is no program after `--`".into());
    }
    Ok(plan)
}

/// Run `j4n boxinit`: the walls, then the program in this process's place. It returns only when it refused (exit 126).
pub fn main(args: &[String]) -> i32 {
    let refuse = |why: String| {
        eprintln!("j4n boxinit: {why}; the program was not run");
        126
    };
    let plan = match parse(args) {
        Ok(p) => p,
        Err(why) => return refuse(why),
    };
    if let Err(why) = wall(&plan) {
        return refuse(why);
    }
    // the environment as the wall gave it, no more: the core outside already unset every variable the box does not keep (the operator's
    // keys of `keys.pass` among them), and kept the doer's own sign-in, which a scrub here would take
    let err = std::process::Command::new(&plan.program[0]).env_clear().envs(std::env::vars_os()).args(&plan.program[1..]).exec();
    refuse(format!("{} cannot run: {err}", plan.program[0]))
}

#[cfg(target_os = "linux")]
mod sys {
    // SAFETY: the declarations match libc's `prctl(2)`, the variadic `syscall(2)`, `setrlimit(2)` (`struct rlimit` is two
    // `unsigned long`s, `u64` on the 64-bit Linux this runs on), `signal(2)` (the handler as a plain address) and `close(2)`, and the
    // process links libc.
    unsafe extern "C" {
        pub fn prctl(option: i32, arg2: u64, arg3: u64, arg4: u64, arg5: u64) -> i32;
        pub fn syscall(num: i64, ...) -> i64;
        pub fn setrlimit(resource: i32, limit: *const [u64; 2]) -> i32;
        pub fn signal(sig: i32, handler: usize) -> usize;
        pub fn close(fd: i32) -> i32;
    }
    pub const PR_SET_NO_NEW_PRIVS: i32 = 38;
    // the same numbers on every architecture (`asm-generic/unistd.h`)
    pub const LANDLOCK_CREATE_RULESET: i64 = 444;
    pub const LANDLOCK_ADD_RULE: i64 = 445;
    pub const LANDLOCK_RESTRICT_SELF: i64 = 446;
    pub const LANDLOCK_RULE_NET_PORT: u32 = 2;
    pub const ACCESS_NET_BIND_TCP: u64 = 1 << 0;
    pub const ACCESS_NET_CONNECT_TCP: u64 = 1 << 1;
    pub const SCOPE_ABSTRACT_UNIX_SOCKET: u64 = 1 << 0;
    pub const SCOPE_SIGNAL: u64 = 1 << 1;
    pub const RLIMIT_FSIZE: i32 = 1;
    pub const SIGXFSZ: i32 = 25;
    pub const SIG_IGN: usize = 1;
    pub const PR_SET_SECCOMP: i32 = 22;
    pub const SECCOMP_MODE_FILTER: u64 = 2;
}

/// The socket filter, as classic BPF over `struct seccomp_data` (`nr` at 0, `arch` at 4, `args[i]` at 16 + 8i; the low 32 bits of an
/// argument are at that offset on these little-endian machines). The numbers of this machine's table, from its kernel headers.
#[cfg(target_os = "linux")]
pub mod filter {
    #[cfg(target_arch = "aarch64")]
    const TABLE: Option<(u32, u32, bool)> = Some((0xC000_00B7, 198, false));
    #[cfg(target_arch = "riscv64")]
    const TABLE: Option<(u32, u32, bool)> = Some((0xC000_00F3, 198, false));
    // the x32 calls share x86_64's `arch` and set bit 30 of the number
    #[cfg(target_arch = "x86_64")]
    const TABLE: Option<(u32, u32, bool)> = Some((0xC000_003E, 41, true));
    #[cfg(not(any(target_arch = "aarch64", target_arch = "riscv64", target_arch = "x86_64")))]
    const TABLE: Option<(u32, u32, bool)> = None;
    // `io_uring_setup`: the same number on these three
    const IO_URING_SETUP: u32 = 425;
    const ALLOW: u32 = 0x7fff_0000;
    const ERRNO: u32 = 0x0005_0000;
    const EACCES: u32 = 13;
    const EAFNOSUPPORT: u32 = 97;
    const ENOSYS: u32 = 38;
    const AF_UNIX: u32 = 1;
    const AF_INET: u32 = 2;
    const AF_INET6: u32 = 10;
    const AF_NETLINK: u32 = 16;
    const SOCK_STREAM: u32 = 1;
    const SOCK_DGRAM: u32 = 2;
    const SOCK_RAW: u32 = 3;
    const IPPROTO_IP: u32 = 0;
    const IPPROTO_TCP: u32 = 6;

    /// `struct sock_filter`.
    #[repr(C)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Op {
        pub code: u16,
        pub jt: u8,
        pub jf: u8,
        pub k: u32,
    }

    fn op(code: u16, jt: u8, jf: u8, k: u32) -> Op {
        Op { code, jt, jf, k }
    }
    // BPF_LD|BPF_W|BPF_ABS, BPF_JMP|BPF_JEQ|BPF_K, BPF_JMP|BPF_JGE|BPF_K, BPF_ALU|BPF_AND|BPF_K, BPF_RET|BPF_K
    fn load(at: u32) -> Op {
        op(0x20, 0, 0, at)
    }
    fn ret(k: u32) -> Op {
        op(0x06, 0, 0, k)
    }

    /// The program, or None on a machine whose table J4n does not know (the helper then refuses).
    pub fn program() -> Option<Vec<Op>> {
        let (arch, socket, x32) = TABLE?;
        // jumps are counted from the next op; each test below falls through on "no" and jumps over the ops between it and its target
        let mut p = vec![load(4), op(0x15, 1, 0, arch), ret(ERRNO | ENOSYS), load(0)];
        if x32 {
            p.push(op(0x35, 0, 1, 0x4000_0000));
            p.push(ret(ERRNO | ENOSYS));
        }
        p.extend([
            op(0x15, 0, 1, IO_URING_SETUP),
            ret(ERRNO | ENOSYS),
            op(0x15, 1, 0, socket),
            ret(ALLOW),
            // the family: Unix and netlink as they are, IPv4 and IPv6 on, any other refused
            load(16),
            op(0x15, 5, 0, AF_INET),
            op(0x15, 4, 0, AF_INET6),
            op(0x15, 1, 0, AF_UNIX),
            op(0x15, 0, 1, AF_NETLINK),
            ret(ALLOW),
            ret(ERRNO | EAFNOSUPPORT),
            // the type, without SOCK_NONBLOCK and SOCK_CLOEXEC: UDP and raw as they are, a stream on, any other refused
            load(24),
            op(0x54, 0, 0, 0xf),
            op(0x15, 5, 0, SOCK_DGRAM),
            op(0x15, 4, 0, SOCK_RAW),
            op(0x15, 0, 4, SOCK_STREAM),
            // a stream is plain TCP (protocol 0 is TCP for a stream), or refused
            load(32),
            op(0x15, 1, 0, IPPROTO_IP),
            op(0x15, 0, 1, IPPROTO_TCP),
            ret(ALLOW),
            ret(ERRNO | EACCES),
        ]);
        Some(p)
    }
}

/// `no_new_privs`, the Landlock rules, the file size cap.
#[cfg(target_os = "linux")]
fn wall(plan: &Plan) -> Result<(), String> {
    use sys::*;
    let abi = j4n_connect::place::boxed::landlock_abi();
    if abi < j4n_connect::place::boxed::LANDLOCK_ABI {
        return Err(format!("this kernel's Landlock is {} and ABI {} or newer is needed to wall the network", if abi == 0 { "off or missing".into() } else { format!("ABI {abi}") }, j4n_connect::place::boxed::LANDLOCK_ABI));
    }
    let last = || std::io::Error::last_os_error();
    // SAFETY: integer arguments only.
    if unsafe { prctl(PR_SET_NO_NEW_PRIVS, 1, 0, 0, 0) } != 0 {
        return Err(format!("no_new_privs: {}", last()));
    }
    // `struct landlock_ruleset_attr`: handled_access_fs, handled_access_net, scoped (the kernel takes a shorter struct as it is)
    let attr: [u64; 3] = [0, ACCESS_NET_BIND_TCP | ACCESS_NET_CONNECT_TCP, SCOPE_ABSTRACT_UNIX_SOCKET | SCOPE_SIGNAL];
    // SAFETY: the attributes live through the call and their size is given; the kernel only reads them.
    let fd = unsafe { syscall(LANDLOCK_CREATE_RULESET, attr.as_ptr(), std::mem::size_of_val(&attr), 0u32) };
    if fd < 0 {
        return Err(format!("the Landlock ruleset: {}", last()));
    }
    let fd = fd as i32;
    let done = (|| {
        // `struct landlock_net_port_attr`: allowed_access, port. A bind to port 0 is the kernel's pick of a free port; no given port is
        // bound (a server in the box taking the proxy's port while none is up)
        let rules = plan.ports.iter().map(|p| (ACCESS_NET_CONNECT_TCP, *p)).chain([(ACCESS_NET_BIND_TCP, 0)]);
        for (access, port) in rules {
            let rule: [u64; 2] = [access, u64::from(port)];
            // SAFETY: as above, the rule lives through the call and the kernel only reads it.
            if unsafe { syscall(LANDLOCK_ADD_RULE, fd, LANDLOCK_RULE_NET_PORT, rule.as_ptr(), 0u32) } != 0 {
                return Err(format!("the Landlock rule for port {port}: {}", last()));
            }
        }
        // SAFETY: integer arguments only.
        if unsafe { syscall(LANDLOCK_RESTRICT_SELF, fd, 0u32) } != 0 {
            return Err(format!("Landlock: {}", last()));
        }
        Ok(())
    })();
    // SAFETY: the ruleset's descriptor is this function's own, closed once.
    unsafe { close(fd) };
    done?;
    let ops = filter::program().ok_or("J4n does not know this machine's system call table, so the socket filter cannot be built")?;
    // `struct sock_fprog`: the count, then the ops' address
    #[repr(C)]
    struct Prog {
        len: u16,
        ops: *const filter::Op,
    }
    let prog = Prog { len: ops.len() as u16, ops: ops.as_ptr() };
    // SAFETY: the program and its ops live through the call; the kernel copies them.
    if unsafe { prctl(PR_SET_SECCOMP, SECCOMP_MODE_FILTER, &prog as *const Prog as u64, 0, 0) } != 0 {
        return Err(format!("the socket filter: {}", last()));
    }
    if let Some(n) = plan.fsize {
        // SAFETY: the limit lives through the call; a lowered hard limit cannot be raised again inside.
        if unsafe { setrlimit(RLIMIT_FSIZE, &[n, n]) } != 0 {
            return Err(format!("the file size cap: {}", last()));
        }
        // ignored, which stays so across `exec`: a write past the cap fails with EFBIG instead of ending the program
        // SAFETY: an integer signal and the SIG_IGN disposition.
        unsafe { signal(SIGXFSZ, SIG_IGN) };
    }
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn wall(_: &Plan) -> Result<(), String> {
    Err("the sealed box's helper runs on Linux only".into())
}
