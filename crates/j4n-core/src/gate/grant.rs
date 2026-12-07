//! Grants: the operator's yes that lasts. An approval offers *once*, *this task*,
//! *this session* and *always here*; the last three only for a line that is plain enough that the operator saw all of it.
//!
//! - A grant is the operator's word for one action: the same verb on exactly the same target (a shell line, a path, a host).
//!   What the operator saw is what is allowed, never more, but for `Allow` below, which code matches. A shell line is covered only while it is
//!   still one plain command, so a grant for `make build` never covers `make build; rm -rf ~`.
//! - `Once` is used up by the first thing it covers; `Task` ends with its task; `Session` is the process's (a grant of another
//!   session does not cover); `Here` is a `gate` row in the operator's own file for this project,
//!   `<home>/projects/<project key>/gates.toml` ([`write_here`]), which counts in every project (a project's own files are never trusted) and, like every
//!   allow, never overrides an ask or a block.
//! - Not offered beyond *once*: a compound line, a program that can run anything, a line the matcher thinks dangerous, an
//!   apply, a setting, spending or sending data out. A write to a path is offered (the path and what is below it).
//!   Only the operator makes a grant; a `grant` event written by anyone else is not read, so a rule a machine wrote is not a gate
//!   a machine loosened.
//! - Two grants widen a yes by *where* and not by *which line*, both for this session only: `Folder` (a write of a
//!   file inside the project allows the writes below its folder) and `Program` (a shell line of a program that was allowed in this
//!   session, in this folder, allows the lines of that program here: [`program_of`] says which lines). Neither is ever read by
//!   [`Covers`], so a rule that asks or blocks is not overridden; [`Grants::reaches`] answers only where no rule had a say.
//! - `Said` is the operator's yes in words, typed in the chat after the doer was told it needs one: for exactly the action the Gate recorded
//!   (same verb, same target) and for the one task that line starts. It answers what a rule asks, for any line a rule does not block,
//!   because it is that line and no other; it is never offered on a card, and it ends with its task.
//! - One grant widens a yes by *which lines* and answers what a rule asks: `Allow`, for this task only, offered on the approval of a shell line
//!   that reaches another machine (`ssh`) or sets its variables from one command first (`eval "$(CMD)" && …`). It names that head, the hosts and
//!   the programs of the line, and covers a later line of the task only when code reads it as the same kind of line ([`Allow::covers`]): never
//!   what a rule blocks, nor a task that read untrusted content, a delete, a wipe, a secret, a write outside, another host or head. What the line
//!   runs on the granted host is not read whole (a remote script of Python is not), so the card says the doer may run any code there.
//! - [`Grants`] is a fold (`grants`) of the events `grant`, `grant.used`, `grant.revoked` and the end of a task.

use super::danger::{Danger, Remote, danger, danger_scoped, eval_head};
use super::{Action, Covers, Verb, Verdict};
use crate::change::{Actor, Where, digest};
use crate::fold::Fold;
use crate::log::{Ev, New};
use crate::state::project_key;
use crate::table::{Layer, LayerKind, Problem, Tables};
use crate::value::{Key, Value};
use crate::write::{Applied, Journal, Writer};
use serde::{Deserialize, Serialize};
use serde_json::{Value as Json, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};

/// How long a target may be and still be granted.
const TARGET_MAX: usize = 400;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    Once,
    Task,
    Session,
    Here,
    /// The folder of a write inside the project, for this session.
    Folder,
    /// The program of a shell line, in this folder, for this session.
    Program,
    /// The lines of this task that are read as the one approved: its head, its hosts, its programs ([`Allow`]).
    Allow,
    /// The operator's yes in the chat's words, for exactly this action in the task their line started.
    Said,
}

impl Scope {
    pub fn word(self) -> &'static str {
        match self {
            Scope::Once => "once",
            Scope::Task => "task",
            Scope::Session => "session",
            Scope::Here => "here",
            Scope::Folder => "folder",
            Scope::Program => "program",
            Scope::Allow => "allow",
            Scope::Said => "said",
        }
    }
}

/// How much of what runs on a granted host an `Allow` grant takes: `run` any code (what J4n cannot read too), `look` only a remote script that J4n
/// reads and that only reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    Run,
    Look,
}

/// What an `Allow` grant holds, drafted by code from the line the operator approved ([`Allow::draft`]).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Allow {
    /// The exact `eval "$(CMD)"` the line starts with, if it does.
    #[serde(default)]
    pub head: Option<String>,
    /// The machines the line reaches: literal names, or a `$VAR` the head sets.
    #[serde(default)]
    pub hosts: Vec<String>,
    #[serde(default)]
    pub level: Level,
    /// The programs the line runs on this machine.
    #[serde(default)]
    pub programs: Vec<String>,
}

/// What a remote script must never do under an `Allow` grant, at either level: these are asked about every time.
const FLOOR: [&str; 14] = ["delete", "wipe", "secret", "handed", "elevate", "discard", "force-push", "push", "kill", "power", "disk", "prune", "install", "uninstall"];

impl Allow {
    /// The grant for `action` (as the Gate tells it): a shell line of a task, whose head (if any) [`eval_head`] reads, that reaches another machine
    /// or has a head, and that this grant would cover itself; or why not.
    pub fn draft(action: &Action, level: Level) -> Result<Allow, String> {
        if action.verb != Verb::Shell || action.task.is_none() {
            return Err("only a shell line of a task is allowed for the task".into());
        }
        let (head, d) = Allow::read(action).ok_or("a line J4n cannot read is asked about every time")?;
        if head.is_none() && d.remote_hosts.is_empty() {
            return Err("only a line that reaches another machine, or starts with `eval \"$(…)\"`, is allowed for the task".into());
        }
        // what it allows here is `ssh` and the readers: a copy's options and another program are never read, so they are asked about every time
        let readers = super::danger::read_programs();
        if let Some(p) = d.programs.iter().find(|p| p.as_str() != "ssh" && !readers.contains(&p.as_str())) {
            return Err(format!("`{p}` on the line is asked about every time"));
        }
        let a = Allow { head: head.map(str::to_string), hosts: d.remote_hosts.clone(), level, programs: d.programs.clone() };
        a.why_not(action).map_or(Ok(a), Err)
    }

    /// The head of the line, and what the rest of it is (the whole line when it has no head); `None` for a line whose rest cannot be read.
    fn read(action: &Action) -> Option<(Option<&str>, Danger)> {
        let scope = scope_of(action);
        let (head, rest) = match eval_head(&action.target, &scope) {
            Some((head, _, rest)) => (Some(head), rest),
            None => (None, action.target.as_str()),
        };
        let d = danger_scoped(rest, &scope);
        (!d.classes.iter().any(|c| c == "unknown")).then_some((head, d))
    }

    /// Why this grant does not cover `action` (as the Gate tells it), in words; `None` when it does.
    pub fn why_not(&self, action: &Action) -> Option<String> {
        if action.verb != Verb::Shell {
            return Some("only a shell line".into());
        }
        if let Some(from) = &action.taint {
            return Some(format!("the task read content from {from}"));
        }
        if action.read_only != super::ReadOnly::No {
            return Some("the task only reads".into());
        }
        let Some((head, d)) = Allow::read(action) else { return Some("the line cannot be read".into()) };
        if head.is_some() && head != self.head.as_deref() {
            return Some("another head".into());
        }
        // a line of the kind approved: it reaches a granted machine, or it has the granted head
        if head.is_none() && d.remote_hosts.is_empty() {
            return Some("a line that reaches no other machine and has no head".into());
        }
        if let Some(c) = d.classes.iter().find(|c| !matches!(c.as_str(), "safe" | "write")) {
            return Some(format!("a `{c}` line"));
        }
        let whole = danger_scoped(&action.target, &scope_of(action));
        if d.files {
            return Some("it writes a file on this machine".into());
        }
        if d.outside || whole.outside {
            return Some("it writes outside the project".into());
        }
        if d.remote == Remote::Cannot || whole.remote == Remote::Cannot {
            return Some("what the remote side prints goes where J4n cannot redact it".into());
        }
        if d.remote_odd {
            return Some("it reaches a machine J4n cannot name".into());
        }
        if let Some(c) = d.remote_classes.iter().find(|c| FLOOR.contains(&c.as_str())) {
            return Some(format!("the remote side would {c}"));
        }
        if self.level == Level::Look && !d.remote_classes.iter().all(|c| matches!(c.as_str(), "safe" | "read")) {
            return Some("the remote side does more than read".into());
        }
        for h in &d.remote_hosts {
            let bound = h.strip_prefix('$').is_none_or(|v| head.is_some() && !sets(v, d.programs.as_slice(), &action.target));
            if !self.hosts.contains(h) || !bound {
                return Some(format!("another host ({h})"));
            }
        }
        // a reader in a form that runs a command or writes (`awk` with `system`, `rg --pre`, `find -exec`) is code on this machine, not a reader
        if let Some(p) = d.bent.first() {
            return Some(format!("`{p}` in a form that does more than read"));
        }
        // the programs of the line approved, and the readers (`sleep`, `tail`, `sed -n` …) whose class the line's already says
        let readers = super::danger::read_programs();
        if let Some(p) = d.programs.iter().find(|p| !self.programs.contains(p) && !readers.contains(&p.as_str())) {
            return Some(format!("another program ({p})"));
        }
        None
    }

    /// The card's words for this grant: what the task may do, in plain words.
    pub fn says(&self) -> String {
        let on = if self.hosts.is_empty() { "this machine".to_string() } else { self.hosts.join(", ") };
        let via = self.head.as_deref().and_then(|h| h.strip_prefix("eval \"$(")).and_then(|h| h.strip_suffix(")\"")).map(|c| format!(" (after `{}`)", crate::text::clip(c, 40))).unwrap_or_default();
        let what = match self.level {
            Level::Run => format!("any code on {on} for this task, even code J4n cannot read"),
            Level::Look => format!("reads on {on} for this task, as J4n reads them"),
        };
        format!("yes · {what}{via}; deletes, secrets, other hosts and writes outside still ask")
    }
}

/// The line, as the matcher is told where the task may change things.
fn scope_of(action: &Action) -> super::danger::Scope {
    super::danger::Scope { site: action.site.clone(), tmp: action.tmp.clone(), access: action.access.clone(), own: action.own.clone(), state: action.state.clone() }
}

/// The line may give `var` another value after its head: an assignment, `export`, `read`, a `for` loop or `unset` of it, or a program that can set it.
fn sets(var: &str, programs: &[String], line: &str) -> bool {
    let words: Vec<&str> = line.split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '\'' | '"')).collect();
    words.iter().any(|w| w.starts_with(&format!("{var}=")) || w.starts_with(&format!("{var}+=")))
        || words.windows(2).any(|p| matches!(p[0], "for" | "read" | "unset" | "export" | "declare" | "typeset" | "local" | "readonly" | "-r" | "-p" | "-a") && p[1] == var)
        || programs.iter().any(|p| matches!(p.as_str(), "source" | "." | "eval" | "read" | "export" | "declare" | "typeset" | "local" | "readonly" | "mapfile" | "readarray" | "printf"))
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Grant {
    pub id: String,
    pub scope: Scope,
    pub verb: Verb,
    /// Exactly what was approved.
    pub target: String,
    #[serde(default)]
    pub task: Option<String>,
    pub session: String,
    pub at_ms: u64,
    #[serde(default)]
    pub used: bool,
    /// For a `Program` grant: the folder the lines run in.
    #[serde(default)]
    pub site: Option<String>,
    /// For an `Allow` grant: what it covers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow: Option<Allow>,
    /// For a `Said` grant: the chat the operator said it in. With no `task` yet, the next task that chat starts takes it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<String>,
}

fn plain(t: &str) -> Result<(), String> {
    if t.trim().is_empty() || t.chars().count() > TARGET_MAX || t.chars().any(char::is_control) {
        return Err("only a short line of plain text is remembered".into());
    }
    Ok(())
}

/// The program a `Program` grant would be for, when `action` (as the Gate tells it, with the folders the task may reach) may have one:
/// one plain command that starts with the program itself (no `VAR=` prefix, no `sudo`), of the class `safe`, `read` or `write`, that
/// writes nothing outside the project, in a task with a folder. A program that can run anything is refused (`sh`, `sudo`, `env`,
/// `curl`, `xargs` …) except an interpreter (`python3`, `node` …), which the operator's own scripts need; for an interpreter, no
/// code on the line (`-c`, `-e`, `--eval`, `-` or a here-document), so what runs is a file that a write of the task made.
pub fn program_of(action: &Action) -> Result<String, String> {
    plain(&action.target)?;
    if action.verb != Verb::Shell {
        return Err("only a shell line has a program".into());
    }
    let Some(site) = action.site.clone() else { return Err("the line has no folder to be allowed in".into()) };
    let d = super::danger::danger_scoped(&action.target, &super::danger::Scope { site: Some(site), tmp: action.tmp.clone(), access: action.access.clone(), own: action.own.clone(), state: action.state.clone() });
    let first = action.target.split_whitespace().next().unwrap_or_default();
    if d.compound || d.program.is_empty() || first.rsplit('/').next() != Some(d.program.as_str()) {
        return Err("a line of several commands, or one that does not start with its program, is asked about every time".into());
    }
    if !matches!(d.class.as_str(), "safe" | "read" | "write") || d.outside {
        return Err(format!("a `{}` line, or one that writes outside the project, is asked about every time", d.class));
    }
    let interp = super::danger::interpreter(&d.program);
    if d.broad && !interp {
        return Err(format!("`{}` can run anything, so it is asked about every time", d.program));
    }
    let code = |w: &str| matches!(w, "-" | "-c" | "-e" | "-E" | "-p" | "--eval" | "--print" | "--exec") || w.starts_with("<<");
    if interp && (action.target.contains("<<") || action.target.split_whitespace().skip(1).any(code)) {
        return Err(format!("code written on the line of `{}` is asked about every time", d.program));
    }
    Ok(d.program)
}

/// `path` is `root` or below it, by its folders.
fn below(root: &str, path: &str) -> bool {
    path == root || path.strip_prefix(root.trim_end_matches('/')).is_some_and(|r| r.starts_with('/'))
}

/// The folder a `Folder` grant for the write of `path` is for: its folder, when that is a folder of the project below the root of the file system.
pub fn folder_of(path: &str) -> Option<&str> {
    path.rsplit_once('/').map(|(dir, _)| dir).filter(|d| d.starts_with('/') && d.len() > 1)
}

/// Why a grant was not made, in words the operator can read.
pub fn grantable(action: &Action) -> Result<(), String> {
    let t = &action.target;
    plain(t)?;
    match action.verb {
        Verb::Shell => {
            let d = danger(t);
            if d.compound {
                return Err("a line of several commands is asked about every time".into());
            }
            if d.broad {
                return Err(format!("`{}` can run anything, so it is asked about every time", d.program));
            }
            if !matches!(d.class.as_str(), "safe" | "read" | "write") {
                return Err(format!("a `{}` command is asked about every time", d.class));
            }
            Ok(())
        }
        Verb::Net | Verb::Read | Verb::Spawn | Verb::Connect => Ok(()),
        // access to a place outside the project: the operator's word for this path and what is below it, an absolute one or `~/…`
        // never J4n's own folder: what the operator keeps there is asked about every time (an account's removal)
        Verb::Write if t.starts_with(['/', '~']) && !t.split('/').any(|c| c == ".." || c == ".j4n") => Ok(()),
        v => Err(format!("a `{}` is asked about every time", v.word())),
    }
}

/// The scopes the operator may be offered for an approval whose verdict is `verdict`: none unless it asks.
pub fn offered(action: &Action, verdict: &Verdict) -> Vec<Scope> {
    match verdict {
        Verdict::Ask { .. } => {}
        Verdict::Allow { by } if by == super::check::DEFAULT => {}
        _ => return Vec::new(),
    }
    let mut scopes = vec![Scope::Once];
    if grantable(action).is_ok() {
        scopes.extend([Scope::Task, Scope::Session]);
        // a row in the operator's file never overrides an ask, so it keeps nothing a rule asks about
        if matches!(verdict, Verdict::Allow { .. }) || action.verb == Verb::Write {
            scopes.push(Scope::Here);
        }
    }
    scopes
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Inner {
    grants: BTreeMap<String, Grant>,
    /// The chat turns the operator's own line started, while they work: what each does inside the project is what the operator ordered
    /// (`approval.order`, read by the Gate's `inside`).
    #[serde(default)]
    ordered: std::collections::BTreeSet<String>,
}

/// The fold `grants`. A clone is a second handle on the same state: add one to the fold host and give the other to the Gate.
#[derive(Clone)]
pub struct Grants {
    session: String,
    inner: Arc<Mutex<Inner>>,
}

impl Grants {
    /// `session` names this process's run: a grant of another session no longer covers.
    pub fn new(session: &str) -> Grants {
        Grants { session: session.to_string(), inner: Arc::new(Mutex::new(Inner::default())) }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn session(&self) -> &str {
        &self.session
    }

    /// Whether `task` is a chat turn the operator's own line started and that still works: its effects inside the project are the operator's order.
    pub fn ordered(&self, task: &str) -> bool {
        self.lock().ordered.contains(task)
    }

    /// The grants that are still worth showing: not used up, not revoked.
    pub fn list(&self) -> Vec<Grant> {
        self.lock().grants.values().filter(|g| !g.used).cloned().collect()
    }

    /// The `grant` event for approving `action` at `scope`, to be appended by the caller. Only the operator makes one, only for
    /// a scope [`offered`] for the action.
    pub fn event(&self, by: &Actor, scope: Scope, action: &Action) -> Result<New, String> {
        if *by != Actor::Operator {
            return Err("only the operator gives a grant".into());
        }
        if scope == Scope::Said {
            return Err("a yes in words is made by `said`, for the task the line starts".into());
        }
        // a program is judged by [`program_of`], which lets an interpreter through that [`grantable`] refuses; a task's lines by [`Allow::draft`]
        if !matches!(scope, Scope::Once | Scope::Program | Scope::Allow) {
            grantable(action)?;
        }
        let task = action.task.clone();
        let allow = if scope == Scope::Allow { Some(Allow::draft(action, Level::Run)?) } else { None };
        // a `Folder` or a `Program` grant is for a place, so what it names is not the line the operator saw but the folder or the program
        let (verb, target, site) = match scope {
            Scope::Folder if action.verb == Verb::Write => (Verb::Write, folder_of(&action.target).ok_or("this file has no folder to be allowed")?.to_string(), None),
            Scope::Folder => return Err("only a write has a folder".into()),
            Scope::Program => (Verb::Shell, program_of(action)?, action.site.clone()),
            // what it names is the head, or the hosts: the lines it covers are many
            Scope::Allow => (Verb::Shell, allow.as_ref().map(|a| a.head.clone().unwrap_or_else(|| format!("ssh {}", a.hosts.join(" ")))).unwrap_or_default(), None),
            _ => (action.verb, action.target.clone(), None),
        };
        // two `allow` grants of one task with one head differ by what they cover
        let what = allow.as_ref().map(|a| format!("|{}|{}", a.hosts.join(","), a.programs.join(","))).unwrap_or_default();
        let id = format!("g{}", &digest(&format!("{}|{}|{}|{:?}|{}{}{what}", scope.word(), verb.word(), target, task, self.session, site.as_ref().map(|s| format!("|{s}")).unwrap_or_default()))[..10]);
        let mut data = json!({ "id": id, "scope": scope, "verb": verb, "target": target, "task": task, "session": self.session });
        if let (Some(site), Some(into)) = (site, data.as_object_mut()) {
            into.insert("site".into(), json!(site));
        }
        if let (Some(allow), Some(into)) = (allow, data.as_object_mut()) {
            into.insert("allow".into(), json!(allow));
        }
        let mut n = New::of("grant", Actor::Operator, data);
        n.task = task;
        Ok(n)
    }

    /// The `grant` event for the operator's yes in words to `verb` on `target`, an effect the Gate recorded as waiting in `thread`: for `task`, the
    /// chat's task that still works, or else the next one the chat starts (the operator's line starts it right after). Code made it from what the
    /// Gate recorded; the reading of the line only said which recorded effect it was about. `n`: the operator's line it came from, for its id.
    pub fn said(&self, (verb, target): (Verb, &str), thread: &str, task: Option<&str>, n: u64) -> New {
        let id = format!("g{}", &digest(&format!("said|{}|{target}|{thread}|{n}|{}", verb.word(), self.session))[..10]);
        let data = json!({ "id": id, "scope": Scope::Said, "verb": verb, "target": target, "task": task, "thread": thread, "session": self.session, "via": "words" });
        New::of("grant", Actor::Operator, data).thread(thread)
    }

    /// The event that says `id` was used (a `Once` grant is then spent).
    pub fn used(id: &str) -> New {
        New::of("grant.used", Actor::Core, json!({ "id": id }))
    }

    pub fn revoke(by: &Actor, id: &str) -> Result<New, String> {
        if *by != Actor::Operator {
            return Err("only the operator takes a grant back".into());
        }
        Ok(New::of("grant.revoked", Actor::Operator, json!({ "id": id })))
    }
}

impl Grants {
    /// The folders the operator gave J4n access to, for `task`: a grant of a write to a path that is not used up, for this task, this session or
    /// this project (`Here`: the grant event stays in the project's Log). What a write or a delete may reach besides the project and the task's tmp.
    pub fn access(&self, task: Option<&str>) -> Vec<String> {
        self.lock()
            .grants
            .values()
            .filter(|g| !g.used && g.verb == Verb::Write && g.target.starts_with(['/', '~']))
            .filter(|g| match g.scope {
                Scope::Once => false,
                Scope::Task => g.task.is_some() && g.task.as_deref() == task,
                Scope::Session => g.session == self.session,
                Scope::Here => true,
                // inside the project already: no more reach than the project has; a task's lines reach no folder
                Scope::Folder | Scope::Program | Scope::Allow | Scope::Said => false,
            })
            .map(|g| g.target.clone())
            .collect()
    }
}

impl Covers for Grants {
    fn covers(&self, action: &Action) -> Option<String> {
        // a task's lines: read by code, never by being the same text, so before the test of a plain line
        if let Some(id) = self.allowed(action) {
            return Some(id);
        }
        // the yes in words: exactly this line, in the task it was said for, whatever the line is (a rule that blocks is read before any grant)
        if let Some(task) = action.task.as_ref()
            && let Some(g) = self.lock().grants.values().find(|g| g.scope == Scope::Said && g.task.as_ref() == Some(task) && g.verb == action.verb && g.target == action.target)
        {
            return Some(g.id.clone());
        }
        if !matches!(action.verb, Verb::Shell | Verb::Net | Verb::Read | Verb::Spawn | Verb::Connect) || grantable(action).is_err() {
            return None;
        }
        self.lock()
            .grants
            .values()
            .find(|g| {
                !g.used
                    && g.verb == action.verb
                    && g.target == action.target
                    && match g.scope {
                        Scope::Once => true,
                        Scope::Task => g.task.is_some() && g.task == action.task,
                        Scope::Session => g.session == self.session,
                        Scope::Here | Scope::Folder | Scope::Program | Scope::Allow | Scope::Said => false,
                    }
            })
            .map(|g| g.id.clone())
    }
}

impl Grants {
    /// The id of an `Allow` grant of `action`'s task that covers it. A line of a task that holds none costs no read.
    fn allowed(&self, action: &Action) -> Option<String> {
        if action.verb != Verb::Shell {
            return None;
        }
        let task = action.task.as_ref()?;
        let held: Vec<(String, Allow)> = self.lock().grants.values().filter(|g| g.scope == Scope::Allow && !g.used && g.task.as_ref() == Some(task)).filter_map(|g| g.allow.clone().map(|a| (g.id.clone(), a))).collect();
        held.into_iter().find(|(_, a)| a.why_not(action).is_none()).map(|(id, _)| id)
    }
}

impl Grants {
    /// The id of a grant that lets `action` (as the Gate tells it) go on, for an action that no rule had a say about: what [`Covers`] says,
    /// and what it does not say, because no rule asked about it: a write of a file the operator allowed for this task or session (or of a
    /// file below a folder allowed for this session), inside the project, and a line of a program allowed for this session in this folder.
    pub fn reaches(&self, action: &Action) -> Option<String> {
        if let Some(id) = self.covers(action) {
            return Some(id);
        }
        let inner = self.lock();
        match action.verb {
            Verb::Write if grantable(action).is_ok() && action.inside == Some(true) => inner
                .grants
                .values()
                .filter(|g| g.verb == Verb::Write && !g.used)
                .find(|g| match g.scope {
                    Scope::Once => g.target == action.target,
                    Scope::Task => g.task.is_some() && g.task == action.task && below(&g.target, &action.target),
                    Scope::Session | Scope::Folder => g.session == self.session && below(&g.target, &action.target),
                    Scope::Here | Scope::Program | Scope::Allow | Scope::Said => false,
                })
                .map(|g| g.id.clone()),
            Verb::Shell => {
                let program = program_of(action).ok()?;
                inner.grants.values().find(|g| g.scope == Scope::Program && g.session == self.session && g.target == program && g.site == action.site).map(|g| g.id.clone())
            }
            _ => None,
        }
    }
}

fn text(ev: &Ev, field: &str) -> Option<String> {
    ev.data.get(field).and_then(Json::as_str).map(str::to_string)
}

impl Fold for Grants {
    fn id(&self) -> &str {
        "grants"
    }

    fn version(&self) -> u64 {
        2
    }

    fn wants(&self, kind: &str) -> bool {
        matches!(kind, "grant" | "grant.used" | "grant.revoked" | "task.queued" | "task.settled" | "task.stopped")
    }

    fn apply(&mut self, ev: &Ev) {
        let mut inner = self.lock();
        match ev.kind.as_str() {
            "grant" if ev.by == Actor::Operator => {
                let Ok(scope) = serde_json::from_value::<Scope>(ev.data.get("scope").cloned().unwrap_or_default()) else { return };
                let Ok(verb) = serde_json::from_value::<Verb>(ev.data.get("verb").cloned().unwrap_or_default()) else { return };
                let (Some(id), Some(target)) = (text(ev, "id"), text(ev, "target")) else { return };
                let allow = ev.data.get("allow").and_then(|a| serde_json::from_value::<Allow>(a.clone()).ok());
                // a task's lines are for a task, and say what they cover
                if scope == Scope::Allow && (allow.is_none() || text(ev, "task").is_none()) {
                    return;
                }
                if scope == Scope::Said && text(ev, "thread").is_none() {
                    return;
                }
                let g = Grant { id: id.clone(), scope, verb, target, task: text(ev, "task"), session: text(ev, "session").unwrap_or_default(), at_ms: ev.at_ms, used: false, site: text(ev, "site"), allow, thread: text(ev, "thread") };
                inner.grants.insert(id, g);
            }
            "grant.used" => {
                if let Some(g) = text(ev, "id").and_then(|id| inner.grants.get_mut(&id)).filter(|g| g.scope == Scope::Once) {
                    g.used = true;
                }
            }
            "grant.revoked" if ev.by == Actor::Operator => {
                if let Some(id) = text(ev, "id") {
                    inner.grants.remove(&id);
                }
            }
            // a yes in words that waits for its chat's next task: the first top-level task the chat starts takes it
            "task.queued" => {
                let (Some(task), Some(thread)) = (ev.task.as_ref(), ev.thread.as_ref()) else { return };
                let turn = ev.data.get("spec").and_then(|s| serde_json::from_value::<crate::task::TaskSpec>(s.clone()).ok()).is_some_and(|mut s| {
                    s.thread.get_or_insert_with(|| thread.clone());
                    s.chat_turn()
                });
                if !turn {
                    return;
                }
                if ev.by == Actor::Operator {
                    inner.ordered.insert(task.clone());
                }
                for g in inner.grants.values_mut().filter(|g| g.scope == Scope::Said && g.task.is_none() && g.thread.as_ref() == Some(thread)) {
                    g.task = Some(task.clone());
                }
            }
            "task.settled" | "task.stopped" => {
                if let Some(t) = &ev.task {
                    inner.grants.retain(|_, g| !(matches!(g.scope, Scope::Task | Scope::Allow | Scope::Said) && g.task.as_ref() == Some(t)));
                    inner.ordered.remove(t);
                }
            }
            _ => {}
        }
    }

    fn read(&self, path: &[Key], _now_ms: u64) -> Value {
        let inner = self.lock();
        let map = inner.grants.iter().map(|(id, g)| {
            let m = BTreeMap::from([
                ("scope".to_string(), Value::text(g.scope.word())),
                ("verb".to_string(), Value::text(g.verb.word())),
                ("target".to_string(), Value::text(&g.target)),
                ("used".to_string(), Value::Bool(g.used)),
                ("says".to_string(), Value::text(says(g.scope))),
                ("counts".to_string(), Value::Bool(!matches!(g.scope, Scope::Session | Scope::Folder | Scope::Program) || g.session == self.session)),
            ]);
            (id.clone(), Value::Map(m))
        });
        Value::Map(map.collect()).at(path)
    }

    fn save(&self) -> Json {
        serde_json::to_value(&*self.lock()).unwrap_or_default()
    }

    fn load(&mut self, state: Json) -> Result<(), String> {
        *self.lock() = serde_json::from_value(state).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn reset(&mut self) {
        self.lock().ordered.clear();
        self.lock().grants.clear();
    }
}

// ---- always here ----

/// The folder of the operator's own rules for this project, outside the project: `<home>/projects/<key>`.
pub fn here_dir(home: &Path, root: &Path) -> PathBuf {
    home.join("projects").join(project_key(root))
}

/// The layer those rules make (kind `User`), to load above the packs and the home layer.
pub fn here_layer(home: &Path, root: &Path) -> (Layer, Vec<Problem>) {
    Layer::from_dir(LayerKind::User, "here", &here_dir(home, root))
}

/// The id of the row that allows `action` here.
pub fn here_id(action: &Action) -> String {
    here_id_of(action.verb.word(), &action.target)
}

/// The id of the row that allows `verb` on exactly `target` here.
pub fn here_id_of(verb: &str, target: &str) -> String {
    format!("here-{}", &digest(&format!("{verb}|{target}"))[..8])
}

/// The words a grant's scope is said in on a row: `once`, `this task`, `this session`, `always here`.
pub fn says(scope: Scope) -> &'static str {
    match scope {
        Scope::Once => "once",
        Scope::Task => "this task",
        Scope::Session => "this session",
        Scope::Here => "always here",
        Scope::Folder => "this folder, this session",
        Scope::Program => "this program here, this session",
        Scope::Allow => "this task",
        Scope::Said => "said in the chat",
    }
}

/// Write the row that allows exactly `action` in this project, through the Table writer, recording the change in `journal`
/// first. The same action twice is the same row. Refused for anything but the operator, and for an action
/// [`grantable`] refuses.
pub fn write_here(home: &Path, root: &Path, action: &Action, by: &Actor, at_ms: u64, journal: &mut dyn Journal) -> Result<Applied, Problem> {
    let at = format!("grant {}", action.target);
    if *by != Actor::Operator {
        return Err(Problem::refused(at, "only the operator gives a grant"));
    }
    grantable(action).map_err(|m| Problem::refused(at.clone(), m))?;
    let (layer, mut problems) = here_layer(home, root);
    problems.retain(|p| p.level == crate::table::Level::Refused);
    if let Some(p) = problems.pop() {
        return Err(p);
    }
    let (tables, problems) = Tables::load(vec![layer]);
    if let Some(p) = problems.into_iter().find(|p| p.level == crate::table::Level::Refused) {
        return Err(p);
    }
    let quoted = action.target.replace('\\', "\\\\").replace('\'', "\\'");
    let row = toml::toml! {
        on = [(action.verb.word())]
        when = (format!("target == '{quoted}'"))
        verdict = "allow"
        why = "always here"
    };
    let w = crate::table::Write {
        to: Where::User,
        file: Some("gates.toml".into()),
        kind: "gate".into(),
        id: here_id(action),
        op: crate::table::Op::Set(row),
        by: by.clone(),
        cause: None,
        at_ms,
    };
    let planned = tables.plan(&w)?;
    Writer::new(Some(here_dir(home, root)), None).apply(&tables, &planned.change, planned.file_hash.as_deref(), journal)
}
