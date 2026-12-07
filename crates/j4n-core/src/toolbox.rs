//! J4n's toolbox: the tools a doer is given to work the chat with J4n's own means — the history and the Log, a plan of parts, the
//! parts' state, a panel of the app, a setting, a question to the operator, the chat's doer, the app's terminal. One table: the MCP
//! server (`j4n mcp`) lists it to a program that takes MCP servers, and the own model doer is given it in-process. What a call may do is
//! decided by code here and in the front, never by the doer's words: a turn that only reads gets the tools that read, a key or a secret is
//! never set, and an edit that widens what J4n may do becomes a proposal the operator accepts.

use crate::ask::{AskShape, AskSpec, Answer, OPTIONS_MAX, Opt, QUESTION_MAX};
use serde_json::{Value as Json, json};
use std::sync::{Arc, OnceLock};

/// The name the server is known by: a program names the tools `mcp__j4n__<tool>`.
pub const SERVER: &str = "j4n";

/// Who answers a call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Via {
    /// The front ([`Toolbox::call`]).
    Front,
    /// A question to the operator, put as the task's own ask: the task waits, and the answer comes back as the result.
    Ask,
    /// The app's terminal, through the task's socket and its Gate.
    Term,
}

/// One tool of the table.
#[derive(Debug, Clone, Copy)]
pub struct Def {
    pub name: &'static str,
    pub doc: &'static str,
    /// Its arguments, a JSON schema.
    pub schema: &'static str,
    /// It changes something (starts work, edits, switches, runs): a turn that only reads is refused it.
    pub acts: bool,
    pub via: Via,
}

pub const TOOLS: &[Def] = &[
    Def {
        name: "history_search",
        doc: "Search this project's past chats, the operator's lines, notes and task answers (the Log) for words; returns the best matches with their chat and task.",
        schema: r#"{"type":"object","properties":{"query":{"type":"string"},"limit":{"type":"integer","minimum":1,"maximum":30}},"required":["query"]}"#,
        acts: false,
        via: Via::Front,
    },
    Def {
        name: "history_read",
        doc: "Read the last turns of a chat from the Log: what the operator said and what each turn answered. `thread` defaults to this chat.",
        schema: r#"{"type":"object","properties":{"thread":{"type":"string"},"turns":{"type":"integer","minimum":1,"maximum":20}}}"#,
        acts: false,
        via: Via::Front,
    },
    Def {
        name: "plan",
        doc: "Split the work into parts that run beside you, each a chat with its own doer session. Each part: id (lowercase-dashes), goal, done (how to tell it is done), mode (read|write), writes (paths, for write), paths (read), doer, model, effort (low|medium|high|xhigh). J4n clamps what it may not start, shows the plan card, starts the parts, and their ends gather in this chat; returns what started and what stays yours.",
        schema: r#"{"type":"object","properties":{"parts":{"type":"array","minItems":1,"maxItems":8,"items":{"type":"object","properties":{"id":{"type":"string"},"goal":{"type":"string"},"done":{"type":"string"},"mode":{"type":"string","enum":["read","write"]},"writes":{"type":"array","items":{"type":"string"}},"paths":{"type":"array","items":{"type":"string"}},"doer":{"type":"string"},"model":{"type":"string"},"effort":{"type":"string"}},"required":["goal","done","mode","doer"]}},"keep":{"type":"string"}},"required":["parts"]}"#,
        acts: true,
        via: Via::Front,
    },
    Def {
        name: "part_status",
        doc: "The parts of this chat's plan: each part's id, state and goal.",
        schema: r#"{"type":"object","properties":{}}"#,
        acts: false,
        via: Via::Front,
    },
    Def {
        name: "part_result",
        doc: "What one part of this chat's plan came to: its state and its result.",
        schema: r#"{"type":"object","properties":{"part":{"type":"string"}},"required":["part"]}"#,
        acts: false,
        via: Via::Front,
    },
    Def {
        name: "open",
        doc: "Open a panel of the operator's app for them to see: terminal, browser, tasks, log, usage, settings or logins.",
        schema: r#"{"type":"object","properties":{"panel":{"type":"string","enum":["terminal","browser","tasks","log","usage","settings","logins"]}},"required":["panel"]}"#,
        acts: false,
        via: Via::Front,
    },
    Def {
        name: "setting",
        doc: "Change one of J4n's settings (id as Settings shows it, value as its type takes). It is an edit the operator can undo; one that widens what J4n may do waits for the operator's yes. Keys, secrets and the settings of what J4n may do, reach or spend (approvals, trust, the box, keys, the web, caps) are never set here: ask the operator.",
        schema: r#"{"type":"object","properties":{"id":{"type":"string"},"value":{}},"required":["id","value"]}"#,
        acts: true,
        via: Via::Front,
    },
    Def {
        name: "ask_operator",
        doc: "Ask the operator a question and wait for the answer. With options it is a pick card: each option a short `label` (at most 40 characters) and an optional `detail` line; the operator may also type an answer. Without options it is a text card. Returns the picked label or the typed words.",
        schema: r#"{"type":"object","properties":{"question":{"type":"string"},"options":{"type":"array","maxItems":12,"items":{"type":"object","properties":{"label":{"type":"string"},"detail":{"type":"string"}},"required":["label"]}}},"required":["question"]}"#,
        acts: false,
        via: Via::Ask,
    },
    Def {
        name: "switch",
        doc: "Switch the doer (and model) this chat runs on: scope `chat` keeps it for the chat, `once` for its next turn only, then back. Takes effect from the next turn.",
        schema: r#"{"type":"object","properties":{"doer":{"type":"string"},"model":{"type":"string"},"scope":{"type":"string","enum":["chat","once"]}},"required":["doer","scope"]}"#,
        acts: true,
        via: Via::Front,
    },
    Def {
        name: "term_run",
        doc: "Run a command line in a new tab of the app's terminal, where the operator sees it; returns the first screen. Only while the app is attached.",
        schema: r#"{"type":"object","properties":{"line":{"type":"string"}},"required":["line"]}"#,
        acts: true,
        via: Via::Term,
    },
    Def {
        name: "term_view",
        doc: "Show the operator a program this task made (a TUI, a viewer) in a tab of the app's terminal, walled as the task's own programs are.",
        schema: r#"{"type":"object","properties":{"line":{"type":"string"}},"required":["line"]}"#,
        acts: true,
        via: Via::Term,
    },
    Def {
        name: "term_read",
        doc: "Read the screen of a terminal tab this task opened (its id as term_run said).",
        schema: r#"{"type":"object","properties":{"id":{"type":"string"}},"required":["id"]}"#,
        acts: false,
        via: Via::Term,
    },
];

/// The tool of the table called `name`.
pub fn def(name: &str) -> Option<&'static Def> {
    TOOLS.iter().find(|d| d.name == name)
}

/// A tool's arguments as a JSON schema.
pub fn schema(d: &Def) -> Json {
    serde_json::from_str(d.schema).unwrap_or_else(|_| json!({ "type": "object" }))
}

/// Why a call is refused before anything runs: no such tool, or one that acts in a turn that only reads.
pub fn refused(name: &str, read_only: bool) -> Option<String> {
    match def(name) {
        None => Some(format!("there is no J4n tool `{name}`")),
        Some(d) if d.acts && read_only => Some(format!("this turn only reads: `{name}` changes something, and is not run")),
        _ => None,
    }
}

/// The longest label of an option the card shows whole.
pub const LABEL_MAX: usize = 40;

/// The question of a call of `ask_operator`, put as the task's ask `local`, and the labels its picks come back as.
pub fn ask_spec(local: &str, args: &Json) -> Result<(AskSpec, Vec<String>), String> {
    let q = args.get("question").and_then(Json::as_str).map(str::trim).filter(|q| !q.is_empty()).ok_or("`ask_operator` needs a `question`")?;
    let list = args.get("options").and_then(Json::as_array).cloned().unwrap_or_default();
    if list.len() > OPTIONS_MAX {
        return Err(format!("`ask_operator` takes at most {OPTIONS_MAX} options, and has {}", list.len()));
    }
    let mut labels = Vec::new();
    let mut options = Vec::new();
    for (n, o) in list.iter().enumerate() {
        // a bare word is a label with no detail
        let (label, detail) = match o {
            Json::String(s) => (s.trim().to_string(), String::new()),
            o => (o.get("label").and_then(Json::as_str).unwrap_or_default().trim().to_string(), o.get("detail").and_then(Json::as_str).unwrap_or_default().trim().to_string()),
        };
        if label.is_empty() {
            return Err(format!("option {} has no `label`", n + 1));
        }
        // a label too long for the card keeps its start; the rest is said under it
        let (shown, more) = if label.chars().count() > LABEL_MAX { (crate::text::line(&label, LABEL_MAX), label.clone()) } else { (label.clone(), String::new()) };
        let note = [more, detail].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" — ");
        options.push(Opt { id: (n + 1).to_string(), label: shown, recommended: false, note: crate::text::line(&note, 240) });
        labels.push(label);
    }
    let shape = if options.is_empty() { AskShape::Text } else { AskShape::Choice { options } };
    let question: String = q.chars().take(QUESTION_MAX).collect();
    Ok((AskSpec { local: local.to_string(), question, shape, inband: true, point: None, act: None }, labels))
}

/// The answer as the doer is told it: a pick is its label, words are the words.
pub fn answered(labels: &[String], answer: &Answer) -> String {
    match answer {
        Answer::Pick { id } => id.parse::<usize>().ok().and_then(|n| labels.get(n.wrapping_sub(1))).cloned().unwrap_or_else(|| id.clone()),
        Answer::Text { text } => text.clone(),
        other => other.render(),
    }
}

/// What answers the calls the front answers ([`Via::Front`]). `task` is the calling task, taken from its socket's key or its run, never
/// from the call's arguments.
pub trait Toolbox: Send + Sync {
    fn call(&self, task: &str, name: &str, args: &Json, read_only: bool) -> Result<String, String>;
}

/// The toolbox, set once the front is made; the doers are made before it.
#[derive(Clone, Default)]
pub struct Slot(Arc<OnceLock<Arc<dyn Toolbox>>>);

impl Slot {
    pub fn put(&self, tools: Arc<dyn Toolbox>) {
        let _ = self.0.set(tools);
    }

    pub fn get(&self) -> Option<&Arc<dyn Toolbox>> {
        self.0.get()
    }

    /// A call of the front's: refused as [`refused`] says, else answered by the toolbox once there is one.
    pub fn call(&self, task: &str, name: &str, args: &Json, read_only: bool) -> Result<String, String> {
        if let Some(why) = refused(name, read_only) {
            return Err(why);
        }
        self.get().ok_or("J4n's toolbox is not ready yet")?.call(task, name, args, read_only)
    }
}

/// What `history_search` asks of the memory: the matches for words, as lines; nothing private.
pub trait Search: Send + Sync {
    fn search(&self, words: &str, limit: usize) -> Result<Vec<String>, String>;
}
