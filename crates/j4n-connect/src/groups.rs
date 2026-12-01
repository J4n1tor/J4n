//! The process groups J4n's children run in, written down while they run, so a start after a J4n that was killed or crashed can
//! stop what that J4n left running (a doer's tool children, a check) and nothing else.
//!
//! The book is a folder (the project's `.j4n/groups`): one folder per running J4n, named by its pid and its start time, with one
//! file per child group in it, named by the group's leader and that leader's start time, holding the boot it was started in and
//! the program's name. A file is removed once its leader is reaped. A start kills a group only when all of these hold:
//! - the J4n that wrote it is gone (no such pid, a zombie, or a pid now someone else's: its start time differs);
//! - the record is of this boot (start times count from the boot, so a reboot can give the same pid and time again);
//! - the leader is still there, with the start time written down, and still leads its own group.
//!
//! A group whose leader is gone is never touched: nothing then tells it from a group a later program made with the same number.
//! J4n's own tools are kept out of `.j4n` by the Gate; a program that can write there anyway (a CLI doer's own shell, unboxed) can
//! signal the operator's processes itself, and a record it forges still has to name a live leader by its start time. Links are not followed.

use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};

/// Where the children of this process are written down, once a world is open.
static BOOK: RwLock<Option<Arc<Book>>> = RwLock::new(None);

struct Book {
    /// This process's own folder in the book (made at its first child).
    mine: PathBuf,
    boot: String,
}

/// A process as `/proc/<pid>/stat` says it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stat {
    pub zombie: bool,
    pub group: u32,
    /// Clock ticks from the boot to its start.
    pub start: u64,
}

/// Read `/proc/<pid>/stat`: the name may hold spaces and brackets, so the fields are counted from its last `)`.
pub fn stat(pid: u32) -> Option<Stat> {
    let text = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rest = &text[text.rfind(')')? + 1..];
    // fields from the third (state): the group is the fifth, the start time the twenty-second
    let f: Vec<&str> = rest.split_whitespace().collect();
    Some(Stat { zombie: *f.first()? == "Z", group: f.get(2)?.parse().ok()?, start: f.get(19)?.parse().ok()? })
}

/// This boot's id: a record of another boot names processes that are all gone.
pub fn boot() -> String {
    std::fs::read_to_string("/proc/sys/kernel/random/boot_id").map(|b| b.trim().to_string()).unwrap_or_default()
}

/// Write the children of this process down in `dir` (the project's `.j4n/groups`) from now on. Nothing is made until a child starts,
/// and nothing at all where the parent of `dir` is not there.
pub fn install(dir: &Path) {
    let me = std::process::id();
    let Some(s) = stat(me) else { return };
    let book = Book { mine: dir.join(format!("{me}.{}", s.start)), boot: boot() };
    *BOOK.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(book));
}

/// Write down the group led by `pid`, a child just started as `program`: the file to remove once it is reaped, or none (no book,
/// the child already gone, a folder that cannot be written).
pub(crate) fn record(pid: u32, program: &str) -> Option<PathBuf> {
    let book = BOOK.read().unwrap_or_else(|e| e.into_inner()).clone()?;
    let start = stat(pid)?.start;
    // only the folders of the book are made: a world whose `.j4n` is gone is not made again
    let _ = std::fs::create_dir(book.mine.parent()?);
    let _ = std::fs::create_dir(&book.mine);
    let name = Path::new(program).file_name().map_or_else(|| program.to_string(), |n| n.to_string_lossy().into_owned());
    let name: String = name.chars().filter(|c| !c.is_control()).take(64).collect();
    let file = book.mine.join(format!("{pid}.{start}"));
    std::fs::write(&file, format!("boot {}\nprogram {name}\n", book.boot)).ok()?;
    Some(file)
}

/// Whether `group` is the group of a child this process started and has not reaped yet (a doer at work, its tools among it).
pub fn ours(group: u32) -> bool {
    let Some(book) = BOOK.read().unwrap_or_else(|e| e.into_inner()).clone() else { return false };
    std::fs::read_dir(&book.mine).into_iter().flatten().flatten().any(|f| f.file_name().to_str().and_then(named).is_some_and(|(leader, _)| leader == group))
}

/// The group's leader is reaped: its record goes.
pub(crate) fn forget(file: Option<PathBuf>) {
    if let Some(f) = file {
        let _ = std::fs::remove_file(f);
    }
}

/// `<pid>.<start>`, as the book names a process; none for anything else.
fn named(name: &str) -> Option<(u32, u64)> {
    let (pid, start) = name.split_once('.')?;
    Some((pid.parse().ok()?, start.parse().ok()?))
}

/// What a start stopped of what a J4n that is gone left running.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Reaped {
    /// The program of each group stopped, by its leader's pid.
    pub groups: Vec<(u32, String)>,
}

impl Reaped {
    /// The one line a start says, when it stopped anything.
    pub fn note(&self) -> Option<String> {
        if self.groups.is_empty() {
            return None;
        }
        let mut names: Vec<&str> = self.groups.iter().map(|(_, p)| p.as_str()).collect();
        names.sort_unstable();
        names.dedup();
        let n = self.groups.len();
        Some(format!(
            "a run of J4n that did not end by `:q` left {n} program{} running ({}): {} stopped now",
            if n == 1 { "" } else { "s" },
            names.join(", "),
            if n == 1 { "it was" } else { "they were" }
        ))
    }
}

/// Stop the groups that a J4n which is gone wrote down in `dir`, by the rules of this module, and take its records away. A folder that
/// is not there (a project of a J4n before the book) stops nothing.
pub fn reap(dir: &Path) -> Reaped {
    let mut out = Reaped::default();
    let Ok(owners) = std::fs::read_dir(dir) else { return out };
    let (me, boot) = (std::process::id(), boot());
    let my_group = stat(me).map(|s| s.group);
    for owner in owners.flatten() {
        let path = owner.path();
        // a link is never followed: only a folder of the book's own is read and emptied
        let Some((pid, start)) = owner.file_name().to_str().and_then(named).filter(|_| owner.file_type().is_ok_and(|t| t.is_dir())) else { continue };
        // a J4n still there (this one after `:restart`, another on the same project) keeps its children
        if stat(pid).is_some_and(|s| !s.zombie && s.start == start) {
            continue;
        }
        for group in std::fs::read_dir(&path).into_iter().flatten().flatten() {
            let file = group.path();
            let plain = group.file_type().is_ok_and(|t| t.is_file());
            if let (Some((leader, start)), Ok(text), true) = (group.file_name().to_str().and_then(named), std::fs::read_to_string(&file), plain) {
                let field = |key: &str| text.lines().find_map(|l| l.strip_prefix(key).and_then(|v| v.strip_prefix(' '))).unwrap_or("");
                let (this_boot, program) = (field("boot"), field("program"));
                let ours = !boot.is_empty() && this_boot == boot;
                let safe = leader > 1 && leader != me && Some(leader) != my_group;
                if ours && safe && stat(leader).is_some_and(|s| s.start == start && s.group == leader) {
                    crate::proc::kill_group(leader);
                    out.groups.push((leader, if program.is_empty() { "a program".into() } else { program.to_string() }));
                }
            }
            let _ = std::fs::remove_file(&file);
        }
        let _ = std::fs::remove_dir(&path);
    }
    out.groups.sort();
    out
}
