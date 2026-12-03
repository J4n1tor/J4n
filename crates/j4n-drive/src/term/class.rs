//! The programs that are never a driver's target (DRIVE §4.1): a way to a shell is a way around the Gate's reading of lines, so a send
//! to one always asks. `env` and `/usr/bin/env` are read through to the program they start. An interpreter with a script file is a
//! program (its start was the ask); with no script, or with `-c`, `-i` or `-m`, it is a shell of its own.

const SHELLS: [&str; 11] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "csh", "tcsh", "nu", "xonsh", "elvish"];
const INTERPRETERS: [&str; 9] = ["python", "python3", "node", "ruby", "perl", "lua", "php", "deno", "bun"];
const NEVER: [&str; 22] = ["less", "more", "most", "man", "vi", "vim", "nvim", "nano", "emacs", "ed", "gdb", "lldb", "git", "ssh", "telnet", "nc", "ncat", "script", "expect", "tmux", "screen", "zellij"];

fn base(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

/// Why `argv` is never driven, or none for a program that may be.
pub fn never_driven(argv: &[String]) -> Option<String> {
    let mut a: Vec<&str> = argv.iter().map(String::as_str).collect();
    // env reads through to what it starts: its options and NAME=value pairs are skipped
    while a.first().is_some_and(|p| base(p) == "env") {
        a.remove(0);
        while a.first().is_some_and(|w| w.starts_with('-') || w.contains('=')) {
            a.remove(0);
        }
    }
    let Some(prog) = a.first().map(|p| base(p)) else { return Some("there is no program to start".into()) };
    let versioned = |list: &[&str]| list.iter().any(|n| prog == *n || (prog.starts_with(n) && prog[n.len()..].chars().all(|c| c.is_ascii_digit() || c == '.')));
    if versioned(&SHELLS) || prog == "busybox" || prog == "toybox" {
        return Some(format!("`{prog}` is a shell"));
    }
    if NEVER.contains(&prog) {
        return Some(format!("`{prog}` is a pager, an editor, a debugger or a way to another shell"));
    }
    if versioned(&INTERPRETERS) {
        let rest = &a[1..];
        let flags_end = rest.iter().position(|w| !w.starts_with('-')).unwrap_or(rest.len());
        if rest[..flags_end].iter().any(|f| matches!(*f, "-c" | "-i" | "-m" | "-e" | "-r" | "--eval" | "--interactive") || f.starts_with("-c") || f.starts_with("-m")) {
            return Some(format!("`{prog}` with {} runs what it is typed or given, as a shell would", rest[..flags_end].join(" ")));
        }
        if flags_end == rest.len() {
            return Some(format!("`{prog}` with no script is a shell of its own"));
        }
    }
    None
}
