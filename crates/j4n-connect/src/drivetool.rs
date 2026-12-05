//! The terminal verbs of the pack `drive` (DRIVE DV2): `term_start`, `term_read`, `term_send`, `term_wait`, `term_close`, over the
//! sessions of `j4n-drive`. They are reached from code only: the bridge offers them while the pack is on, no model's offer holds them.
//!
//! - **One ask, at the open.** `term_start` is a Shell action on its argv, put to the Gate as `run`'s line is; a start by a live name with
//!   the same argv is no new open. Read and wait on the task's own session need no question. Send and close on it are allowed by class
//!   (the start was the consent), except: a program of the never-driven class (a shell, a REPL, a pager, an editor, a debugger, a way to
//!   another shell: [`j4n_drive::term::class`]) asks on every send, and so does a send or close once the task is tainted, outside a box.
//!   Another task's session is not found at all.
//! - **Who chose each move**: a send that names a tick's pick (`pick`) sends that pick's choice, or nothing for `none`, and its row says
//!   `by` (jev, late, busy, fail); raw `keys` or `text` are `by: code`, and `forced: true` (the adapter found one legal move) is refused
//!   when the session's last tick offered `none`. A session whose screen did not change over its last [`STALL`] picks refuses more picks
//!   until it changes (`stalled`).
//! - **The screen is the project's** when its program is a file inside the project (or an interpreter with a script inside it), since
//!   every PTY child has its network cut; any other program's screen is untrusted.

use crate::model::doer::{Gated, ToolOut, Tools, action};
use crate::model::{Call, Tool};
use crate::place::boxed::BEHIND;
use crate::tick::ticks;
use j4n_core::gate::{Gate, ReadOnly, Verb, Verdict};
use j4n_core::place::{Launch, Site};
use j4n_drive::term::{Move, Session, Spec, Terms, Until, class, keys};
use serde_json::{Value as Json, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub const VERBS: [&str; 5] = ["term_start", "term_read", "term_send", "term_wait", "term_close"];
/// Picks in a row that found the screen unchanged before more are refused.
pub const STALL: u32 = 20;
/// The longest wait a verb takes.
const WAIT_MAX: Duration = Duration::from_secs(60);

pub struct DriveTools {
    pub terms: Arc<Terms>,
    pub gate: Option<Gate>,
    /// The label of a screen a call returned that is not the project's, until [`Tools::untrusted`] takes it.
    pub labels: std::sync::Mutex<std::collections::HashMap<String, String>>,
}

impl DriveTools {
    pub fn new(terms: Arc<Terms>, gate: Option<Gate>) -> DriveTools {
        DriveTools { terms, gate, labels: Default::default() }
    }
}

fn s<'a>(call: &'a Call, k: &str) -> Option<&'a str> {
    call.args.get(k).and_then(Json::as_str).filter(|v| !v.is_empty())
}

fn argv_of(call: &Call) -> Result<Vec<String>, String> {
    let a = call.args.get("argv").and_then(Json::as_array).ok_or("term_start needs `argv`: the program and its arguments, as a list")?;
    let v: Vec<String> = a.iter().map(|x| x.as_str().map(String::from).ok_or("every word of argv is a string")).collect::<Result<_, _>>()?;
    if v.is_empty() || v[0].trim().is_empty() {
        return Err("argv is empty".into());
    }
    Ok(v)
}

fn name_of(call: &Call, argv: Option<&[String]>) -> Result<String, String> {
    let n = match s(call, "name").or_else(|| s(call, "session")) {
        Some(n) => n.to_string(),
        None => {
            let a = argv.ok_or("name the session: `session`")?;
            let prog = a.iter().skip(1).find(|w| !w.starts_with('-')).filter(|_| is_interpreter(&a[0])).unwrap_or(&a[0]);
            Path::new(prog).file_stem().map(|f| f.to_string_lossy().to_string()).unwrap_or_else(|| "term".into())
        }
    };
    if n.len() > 40 || !n.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) {
        return Err("a session's name is letters, digits, `-`, `_` and `.`, at most 40".into());
    }
    Ok(n)
}

fn is_interpreter(p: &str) -> bool {
    let b = p.rsplit('/').next().unwrap_or(p);
    ["python", "python3", "node", "ruby", "perl", "lua", "bun", "deno"].iter().any(|i| b == *i || (b.starts_with(i) && b[i.len()..].chars().all(|c| c.is_ascii_digit() || c == '.')))
}

/// The program's file: argv[0], or for an interpreter its script.
fn program_file(argv: &[String], dir: &Path) -> Option<PathBuf> {
    let p = if is_interpreter(&argv[0]) { argv.iter().skip(1).find(|w| !w.starts_with('-'))? } else { &argv[0] };
    let path = if Path::new(p).is_absolute() { PathBuf::from(p) } else { dir.join(p) };
    Some(path)
}

/// Whether `argv`'s program is a file inside the project `dir`.
pub fn in_project(argv: &[String], dir: &Path) -> bool {
    let (Some(f), Ok(root)) = (program_file(argv, dir), dir.canonicalize()) else { return false };
    f.canonicalize().is_ok_and(|f| f.starts_with(root))
}

fn out(v: Json) -> ToolOut {
    ToolOut { text: v.to_string(), ..ToolOut::default() }
}

fn fail(why: impl Into<String>) -> ToolOut {
    ToolOut { text: why.into(), error: true, ..ToolOut::default() }
}

/// The argv that starts a program the place's walls made (`placed`, of `argv`), and what its environment takes beyond the task's: a wall
/// that makes a memory scope of its own (a sealed box row's `systemd-run`) starts as it is, given the names its scope reaches the user's
/// systemd by, which the box takes away from the program; put in the outer scope, it would find them taken away before its own start.
/// Any other gets the scope of `walls` and, where the place cut nothing, its network cut.
pub(crate) fn walled(placed: &Launch, argv: &[String], walls: &j4n_drive::term::wall::Walls) -> Result<j4n_drive::term::Walled, String> {
    let scoped = placed.argv.first().is_some_and(|w| Path::new(w).file_name().is_some_and(|n| n == "systemd-run"));
    let launched = if scoped { placed.argv.clone() } else { walls.argv(&placed.argv, placed.argv != argv)? };
    let mut env = placed.env.clone();
    if scoped {
        env.extend(walls.manager.iter().cloned());
    }
    Ok((launched, env.into_iter().collect()))
}

/// The child's whole environment: a terminal, no pager and no editor (both are ways to a shell), and no key of J4n's.
pub(crate) fn child_env(site: &Site) -> Vec<(String, String)> {
    let path = std::env::var("PATH").unwrap_or_else(|_| "/usr/local/bin:/usr/bin:/bin".into());
    let mut env: Vec<(String, String)> = [("PATH", path.as_str()), ("LANG", "C.UTF-8"), ("TERM", "xterm-256color"), ("COLORTERM", ""), ("PAGER", "cat"), ("GIT_PAGER", "cat"), ("MANPAGER", "cat"), ("EDITOR", "false"), ("VISUAL", "false")].iter().filter(|(_, v)| !v.is_empty()).map(|(k, v)| (k.to_string(), v.to_string())).collect();
    if let Ok(h) = std::env::var("HOME") {
        env.push(("HOME".into(), h));
    }
    env.push(("J4N_IN_TASK".into(), site.dir.join(".j4n").display().to_string()));
    env
}

impl DriveTools {
    fn session(&self, call: &Call, task: &str) -> Result<Arc<Session>, String> {
        let name = name_of(call, None)?;
        self.terms.get(task, &name).ok_or_else(|| format!("this task has no terminal session `{name}`; term_read with no session lists them"))
    }

    fn listing(&self, task: &str) -> Json {
        Json::Array(self.terms.of(task).iter().map(|s| json!({ "session": s.name, "argv": s.argv, "alive": s.exited().is_none(), "idle_s": s.idle_for().as_secs() })).collect())
    }

    fn screen_of(&self, s: &Session, call: &Call) -> Json {
        let sc = s.screen();
        s.saw(&sc);
        let mut v = sc.json(s_as(call) == "cells");
        v["session"] = json!(s.name);
        v
    }

    fn check(&self, call: &Call, task: &str, site: &Site, read_only: ReadOnly, line: &str, question: String) -> Option<Gated> {
        let a = action(&call.name, Verb::Shell, line, task, site, read_only);
        let verdict = self.gate.as_ref().map_or_else(|| Verdict::Ask { risk: 40, why: "no rules are loaded".into(), by: "no gate".into() }, |g| g.check(&a));
        match verdict {
            Verdict::Allow { .. } => None,
            Verdict::Ask { risk, .. } => Some(Gated { action: a, question, risk }),
            Verdict::Block { .. } => Some(Gated { action: a, question, risk: 100 }),
        }
    }

    fn start(&self, call: &Call, site: &Site, wrap: &(dyn Fn(Launch) -> Launch + Send + Sync)) -> ToolOut {
        let argv = match argv_of(call) {
            Ok(a) => a,
            Err(e) => return fail(e),
        };
        let name = match name_of(call, Some(&argv)) {
            Ok(n) => n,
            Err(e) => return fail(e),
        };
        let cwd = match s(call, "cwd") {
            None => site.dir.clone(),
            Some(c) => {
                let p = site.dir.join(c);
                match (p.canonicalize(), site.dir.canonicalize()) {
                    (Ok(p), Ok(root)) if p.starts_with(&root) => p,
                    _ => return fail("cwd is a folder inside the project"),
                }
            }
        };
        let dim = |k: &str| call.args.get(k).and_then(Json::as_u64).map_or(0, |n| n.min(400) as u16);
        let placed = wrap(Launch { no_net: true, ..Launch::new(argv.clone(), cwd.clone(), Default::default()) });
        // a place that changed the launch (a box) cut its network itself, as `no_net` asks; `here` passes it unchanged
        let (launched, more) = match walled(&placed, &argv, &self.terms.walls) {
            Ok(a) => a,
            Err(e) => return fail(e),
        };
        let mut env = child_env(site);
        env.extend(more);
        let project = in_project(&argv, &cwd);
        let spec = Spec { task: site.task.clone(), name: name.clone(), argv: argv.clone(), cwd, cols: dim("cols"), rows: dim("rows"), env, project };
        match self.terms.start(&spec, launched) {
            Err(e) => fail(e),
            Ok((sess, resumed)) => {
                if !resumed {
                    // the first screen, so the start returns what the program drew
                    let _ = sess.wait(&Until::Idle(Duration::from_millis(80)), Duration::from_millis(1500));
                }
                let mut v = self.screen_of(&sess, call);
                v["resumed"] = json!(resumed);
                v["project"] = json!(sess.project);
                out(v)
            }
        }
    }

    fn send(&self, call: &Call, site: &Site) -> ToolOut {
        let task = site.task.as_str();
        let sess = match self.session(call, task) {
            Ok(s) => s,
            Err(e) => return fail(e),
        };
        if sess.taken() {
            return fail("the operator has the keys of this session (they typed into it): code sends no more moves to it");
        }
        let forced = call.args.get("forced").and_then(Json::as_bool).unwrap_or(false);
        let (bytes, mv) = if let Some(id) = s(call, "pick") {
            if forced {
                return fail("a pick is the decider's move: it is not `forced`");
            }
            let pick = match ticks().redeem(task, &sess.name, id) {
                Ok(p) => p,
                Err(e) => return fail(e),
            };
            {
                let mut st = sess.stall.lock().unwrap_or_else(|e| e.into_inner());
                let seq = sess.seq();
                *st = if st.0 == seq { (seq, st.1 + 1) } else { (seq, 1) };
                if st.1 > STALL {
                    return fail(format!("stalled: the screen did not change over the last {STALL} picks, so no more picks are sent until it does"));
                }
            }
            let bytes = if pick.choice == "none" {
                Vec::new()
            } else {
                match keys::encode(&pick.choice, sess.app_cursor()) {
                    Ok(b) => b,
                    Err(e) => return fail(format!("the pick's choice is not a key: {e}")),
                }
            };
            (bytes, Move { key: pick.choice.clone(), by: pick.by.clone(), p: pick.p, ms: pick.ms, ..Move::default() })
        } else {
            let mut bytes = Vec::new();
            let mut names = Vec::new();
            if let Some(ks) = call.args.get("keys") {
                let list: Vec<&str> = match ks {
                    Json::String(k) => vec![k.as_str()],
                    Json::Array(a) => a.iter().filter_map(Json::as_str).collect(),
                    _ => return fail("keys is a key name or a list of them"),
                };
                for k in list {
                    match keys::encode(k, sess.app_cursor()) {
                        Ok(b) => bytes.extend(b),
                        Err(e) => return fail(e),
                    }
                    names.push(k.to_string());
                }
            }
            if let Some(t) = s(call, "text") {
                bytes.extend(t.as_bytes());
                names.push(format!("text({})", t.chars().count()));
            }
            if bytes.is_empty() {
                return fail("term_send needs `keys`, `text` or `pick`");
            }
            if forced && ticks().offered_none(task, &sess.name) {
                return fail("refused: the session's last tick offered `none`, so no move of it is forced; send the tick's pick");
            }
            (bytes, Move { key: names.join(" "), by: if forced { "forced".into() } else { "code".into() }, ..Move::default() })
        };
        if !bytes.is_empty()
            && let Err(e) = sess.write(&bytes)
        {
            return fail(e);
        }
        {
            let mut lm = sess.last_move.lock().unwrap_or_else(|e| e.into_inner());
            let mut counts = lm.take().map(|m| m.counts).unwrap_or_default();
            *counts.entry(mv.by.clone()).or_insert(0) += 1;
            *lm = Some(Move { counts, ..mv.clone() });
        }
        let sent = json!({ "session": sess.name, "key": mv.key, "by": mv.by, "p": mv.p, "ms": mv.ms });
        let mut v = match call.args.get("wait").filter(|w| w.is_object()) {
            Some(w) => {
                let until = match Until::parse(w["until"].as_str().unwrap_or("change")) {
                    Ok(u) => u,
                    Err(e) => return fail(e),
                };
                let (sc, how) = sess.wait(&until, Duration::from_millis(w["timeout_ms"].as_u64().unwrap_or(1000)).min(WAIT_MAX));
                let mut v = sc.json(s_as(call) == "cells");
                v["wait"] = json!(how);
                v
            }
            None => json!({}),
        };
        v["sent"] = sent;
        out(v)
    }
}

fn s_as(call: &Call) -> &str {
    call.args.get("as").and_then(Json::as_str).unwrap_or("rows")
}

impl Tools for DriveTools {
    fn specs(&self) -> Vec<Tool> {
        let t = |name: &str, doc: &str, props: Json, req: &[&str]| Tool { name: name.into(), doc: doc.into(), schema: json!({ "type": "object", "properties": props, "required": req }) };
        vec![
            t("term_start", "Start one program on a terminal J4n holds (no shell in between, no network, a memory cap): asked once. A live session of the same name and argv is returned as it is. Returns the first screen.", json!({ "argv": { "type": "array", "items": { "type": "string" } }, "name": { "type": "string" }, "cwd": { "type": "string" }, "cols": { "type": "integer" }, "rows": { "type": "integer" } }), &["argv"]),
            t("term_read", "The screen of a session of this task: rows, or cells (rows with colour runs); with no session, the task's sessions.", json!({ "session": { "type": "string" }, "as": { "type": "string", "enum": ["rows", "cells"] } }), &[]),
            t("term_send", "Type into a session: key names (Enter, Esc, Tab, Up, Down, Left, Right, C-c, a letter), text, or a tick's pick; with wait, return the next screen.", json!({ "session": { "type": "string" }, "keys": {}, "text": { "type": "string" }, "pick": { "type": "string" }, "forced": { "type": "boolean" }, "wait": { "type": "object" }, "as": { "type": "string" } }), &["session"]),
            t("term_wait", "Wait for a session's screen: until change, idle(ms), text(re) or exit, at most timeout_ms.", json!({ "session": { "type": "string" }, "until": { "type": "string" }, "timeout_ms": { "type": "integer" }, "as": { "type": "string" } }), &["session"]),
            t("term_close", "End a session's program and the session.", json!({ "session": { "type": "string" } }), &["session"]),
        ]
    }

    fn gate(&self, call: &Call, task: &str, site: &Site, read_only: ReadOnly) -> Option<Gated> {
        match call.name.as_str() {
            "term_start" => {
                let argv = argv_of(call).ok()?;
                let name = name_of(call, Some(&argv)).ok()?;
                if self.terms.get(task, &name).is_some_and(|s| s.argv == argv && s.exited().is_none()) {
                    return None;
                }
                let line = argv.iter().map(|w| if w.chars().all(|c| c.is_ascii_alphanumeric() || "-_./=:".contains(c)) { w.clone() } else { format!("'{}'", w.replace('\'', "'\\''")) }).collect::<Vec<_>>().join(" ");
                self.check(call, task, site, read_only, &line, format!("start `{line}` on a terminal J4n holds; keys will be typed into this program without further asks"))
            }
            "term_send" | "term_close" => {
                let sess = self.session(call, task).ok()?;
                let line = sess.argv.join(" ");
                if let Some(why) = class::never_driven(&sess.argv).filter(|_| call.name == "term_send") {
                    let a = action(&call.name, Verb::Shell, &line, task, site, read_only);
                    return Some(Gated { action: a, question: format!("type into `{line}`: {why}, so every send asks"), risk: 70 });
                }
                let boxed = site.notes.iter().any(|n| n.starts_with(BEHIND));
                if let Some(from) = self.gate.as_ref().and_then(|g| g.tainted(task)).filter(|_| !boxed) {
                    let a = action(&call.name, Verb::Shell, &line, task, site, read_only);
                    return Some(Gated { action: a, question: format!("type into `{line}` after this task read from {from}: keys are a way to run things, so outside a box each send asks"), risk: 60 });
                }
                None
            }
            _ => None,
        }
    }

    fn run(&self, call: &Call, site: &Site, wrap: &(dyn Fn(Launch) -> Launch + Send + Sync)) -> ToolOut {
        let done = self.run_verb(call, site, wrap);
        // a screen of a program that is not a file of the project is not the project's words
        if !done.error && matches!(call.name.as_str(), "term_start" | "term_read" | "term_send" | "term_wait")
            && let Some(sess) = name_of(call, argv_of(call).ok().as_deref()).ok().and_then(|n| self.terms.get(&site.task, &n))
            && !sess.project
        {
            let label = format!("terminal:{}", sess.argv[0].rsplit('/').next().unwrap_or("program"));
            self.labels.lock().unwrap_or_else(|e| e.into_inner()).insert(label_key(call), label);
        }
        done
    }

    fn untrusted(&self, call: &Call) -> Option<String> {
        if !VERBS.contains(&call.name.as_str()) {
            return None;
        }
        self.labels.lock().unwrap_or_else(|e| e.into_inner()).remove(&label_key(call))
    }

    fn row(&self, call: &Call, out: &ToolOut) -> Option<Json> {
        (call.name == "term_send" && !out.error).then(|| serde_json::from_str::<Json>(&out.text).ok()).flatten().map(|v| v["sent"].clone()).filter(|v| !v.is_null())
    }
}

impl DriveTools {
    fn run_verb(&self, call: &Call, site: &Site, wrap: &(dyn Fn(Launch) -> Launch + Send + Sync)) -> ToolOut {
        let task = site.task.as_str();
        match call.name.as_str() {
            "term_start" => self.start(call, site, wrap),
            "term_read" => match name_of(call, None) {
                Err(_) => out(json!({ "sessions": self.listing(task) })),
                Ok(_) => match self.session(call, task) {
                    Ok(sess) => out(self.screen_of(&sess, call)),
                    Err(e) => fail(e),
                },
            },
            "term_wait" => match self.session(call, task) {
                Err(e) => fail(e),
                Ok(sess) => match Until::parse(s(call, "until").unwrap_or("change")) {
                    Err(e) => fail(e),
                    Ok(u) => {
                        let (sc, how) = sess.wait(&u, Duration::from_millis(call.args.get("timeout_ms").and_then(Json::as_u64).unwrap_or(1000)).min(WAIT_MAX));
                        let mut v = sc.json(s_as(call) == "cells");
                        (v["wait"], v["session"]) = (json!(how), json!(sess.name));
                        out(v)
                    }
                },
            },
            "term_send" => self.send(call, site),
            "term_close" => match name_of(call, None) {
                Err(e) => fail(e),
                Ok(n) => out(json!({ "session": n, "closed": self.terms.close(task, &n) })),
            },
            other => fail(format!("there is no tool `{other}`")),
        }
    }
}

/// Where a call's label waits for [`Tools::untrusted`]: its id and its arguments.
fn label_key(call: &Call) -> String {
    format!("{}:{}", call.id, call.args)
}
