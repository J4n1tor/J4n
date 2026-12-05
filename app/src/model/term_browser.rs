//! The terminal and the browser link. The `term` topic serves the operator's own terminals (`term.open`) and a task's (the pack
//! `drive`): one session's screen as rows with colour runs in full colour, and every session there is for the picker; `browser`
//! is not served yet (`browser.md` §7): fixture only.

use super::{ModelLabel, Place};
use serde::{Deserialize, Serialize};

/// New, §Data "Terminal": topic `term`, actions `term.input`, `term.take`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TermModel {
    pub place: Place,
    /// Who has the keys: none is the operator (`you`).
    pub keys: Option<ModelLabel>,
    pub blocks: Vec<TermBlock>,
    /// A session J4n holds, live from the `term` topic: when there is one, the panel draws its screen and the keys go to it.
    pub screen: Option<TermScreen>,
    /// The session the operator picked (`you/2`); none: the operator's newest, else a task's.
    pub pick: Option<String>,
    /// The sessions the last value listed; none before the first value.
    #[serde(skip)]
    pub known: Option<Vec<String>>,
    /// Questions the app has no card for, opened as `j4n form` tabs: the asks sent so far, and the tabs still to open.
    #[serde(skip)]
    pub forms: Vec<String>,
    #[serde(skip)]
    pub to_open: Vec<Vec<String>>,
}

impl TermModel {
    /// The operator's session that the newest value lists and the one before did not: it opened while the app watched. None on the
    /// first value, so the tabs there at a start do not jump forward.
    pub fn came(&mut self) -> Option<String> {
        let now: Vec<String> = self.screen.as_ref().map(|s| s.sessions.iter().map(|x| x.id.clone()).collect()).unwrap_or_default();
        let before = self.known.replace(now.clone())?;
        now.into_iter().rev().find(|id| id.starts_with("you/") && !before.contains(id))
    }
}

/// The `term` topic's value: the newest session's screen after the Redactor, and who chose its last move.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermScreen {
    pub task: String,
    pub session: String,
    pub argv: Vec<String>,
    /// Columns and rows.
    pub size: (u16, u16),
    /// Row and column.
    pub cursor: (usize, usize),
    /// Whether the program shows its cursor (a game hides it).
    pub cursor_on: bool,
    pub alt: bool,
    pub exited: bool,
    /// Who drives: `jev`, `code`, `forced`, `late`, `busy`, `none`, `fail`, or `you` once the operator typed.
    pub driver: String,
    pub rows: Vec<String>,
    pub runs: Vec<Vec<TermRun>>,
    pub last_move: Option<TermMove>,
    /// How far the view is scrolled back, of the lines kept above the screen.
    pub offset: usize,
    pub history: usize,
    /// The program asked for bracketed paste.
    pub paste: bool,
    /// Every session there is, the operator's first.
    pub sessions: Vec<TermSession>,
    /// How the session is drawn (`raw`, `blocks`, `compact`), and whether its shell speaks the prompt marks blocks are made from.
    pub look: String,
    pub marks: bool,
    /// The commands that ended, the last of them (`count` in all), and the part of the screen that is live: the prompt, or the command
    /// that runs.
    pub count: usize,
    pub blocks: Vec<ShellBlock>,
    pub live: Option<TermLive>,
}

/// A command the shell ran, copied out when it ended.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct ShellBlock {
    pub prompt: String,
    pub cmd: String,
    pub out: Vec<String>,
    /// Lines of output past those sent.
    pub more: usize,
    pub exit: Option<i32>,
    pub ms: u64,
    pub at_ms: u64,
}

/// Where the live part of the screen starts, and the command when one runs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermLive {
    pub from: usize,
    pub cmd: Option<String>,
    pub at_ms: u64,
}

/// How a session is drawn now: its look while its shell speaks the marks and no full-screen program runs, else the screen as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Raw,
    Blocks,
    Compact,
}

impl Look {
    pub const ALL: [(Look, &'static str); 3] = [(Look::Raw, "raw"), (Look::Blocks, "blocks"), (Look::Compact, "compact")];

    pub fn word(self) -> &'static str {
        Look::ALL.iter().find(|(l, _)| *l == self).map_or("raw", |(_, w)| w)
    }
}

impl TermScreen {
    /// The session's id, as a pick names it.
    pub fn id(&self) -> String {
        format!("{}/{}", self.task, self.session)
    }

    /// One of the operator's own terminals: it scrolls back and has no driver but the operator.
    pub fn yours(&self) -> bool {
        self.task == "you"
    }

    /// The look picked for it.
    pub fn picked(&self) -> Look {
        Look::ALL.iter().find(|(_, w)| *w == self.look).map_or(Look::Raw, |(l, _)| *l)
    }

    /// The look it is drawn in: blocks need the shell's marks, and a full-screen program or an ended one shows as its screen.
    pub fn drawn(&self) -> Look {
        if self.marks && !self.alt && !self.exited { self.picked() } else { Look::Raw }
    }
}

/// A question the app has no card for, as a `j4n form` in a tab of the operator's: a line of text (the card has no field), or a choice
/// with more options than the card's nine keys. The argv of the tab, or none when the card answers it.
pub fn form_argv(asked: &j4n_wire::Asked) -> Option<Vec<String>> {
    use j4n_proto::Shape;
    let v = &asked.view;
    let question = match v.shape {
        Shape::Text => serde_json::json!({ "id": "answer", "kind": "text", "text": v.question }),
        Shape::Choice if v.options.len() > 9 => {
            let options: Vec<_> = v.options.iter().map(|o| serde_json::json!({ "id": o.id, "label": if o.label.is_empty() { &o.id } else { &o.label } })).collect();
            serde_json::json!({ "id": "answer", "kind": "choice", "text": v.question, "options": options })
        }
        _ => return None,
    };
    let title = if v.asker.is_empty() { "J4n asks".to_string() } else { format!("{} asks", v.asker) };
    let spec = serde_json::json!({ "title": title, "questions": [question] });
    Some(["j4n", "form", "--ask", &v.ask, "--json", &spec.to_string()].map(String::from).to_vec())
}

/// The asks open now: each one the app has no card for and has not opened yet becomes a tab to open; asks that went are forgotten.
pub fn route_forms(term: &mut TermModel, open: &[j4n_wire::Asked]) {
    term.forms.retain(|ask| open.iter().any(|a| a.view.ask == *ask));
    for asked in open {
        if !term.forms.contains(&asked.view.ask)
            && let Some(argv) = form_argv(asked)
        {
            term.forms.push(asked.view.ask.clone());
            term.to_open.push(argv);
        }
    }
}

/// A session of the picker.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermSession {
    /// `you/1`, `t4/grid`.
    pub id: String,
    pub task: String,
    pub session: String,
    pub title: String,
    /// `you` or `agent`.
    pub kind: String,
    pub alive: bool,
}

/// A run's colour: an index of the 256 (the first 16 are the palette's ANSI 16), or `#rrggbb` as the program set it.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum TermColour {
    Index(u8),
    Rgb(String),
}

/// Cells `[from, to)` of one look, in characters, in full colour.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermRun {
    pub from: usize,
    pub to: usize,
    pub fg: Option<TermColour>,
    pub bg: Option<TermColour>,
    pub dim: bool,
    pub inv: bool,
    pub ul: bool,
    pub bold: bool,
    /// Italic.
    pub it: bool,
}

impl TermRun {
    /// The colour its text is drawn in. Fragment Mono has no bold face and gpui 0.2.2 makes none (a bold asked of a family with one
    /// weight draws regular), so bold is drawn as the bright colour of the first eight, as terminals long have; italic has its face.
    pub fn text_colour(&self) -> Option<TermColour> {
        match &self.fg {
            Some(TermColour::Index(n)) if self.bold && *n < 8 => Some(TermColour::Index(n + 8)),
            fg => fg.clone(),
        }
    }
}

/// The last move a session got, for the move strip.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermMove {
    pub key: String,
    pub by: String,
    pub p: Option<f64>,
    pub ms: u64,
    /// Moves so far, by who chose them.
    pub counts: std::collections::BTreeMap<String, u64>,
}

/// The `term` topic's value into the model; `null` (no session) clears it.
pub fn from_term_value(term: &mut TermModel, value: &serde_json::Value) {
    term.screen = if value.is_null() { None } else { serde_json::from_value(value.clone()).ok() };
}

/// One command block: the prompt line, its output, and the foot `exit n · 80ms · by`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TermBlock {
    pub cmd: String,
    pub output: Vec<String>,
    /// `you`, or the agent.
    pub by: String,
    /// The agent's colour slot (1–6); 0 is the operator.
    pub slot: u8,
    /// None while it runs.
    pub exit: Option<i32>,
    pub ms: u64,
    /// When a running command started, so its time ticks.
    pub started_ms: u64,
    /// A held line: dashed, with the letter of its card.
    pub held: Option<char>,
}

/// New, §Data "Browser link / strip": topic `browser`, actions `browser.*`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserModel {
    pub account: String,
    pub slot: u8,
    pub place: Place,
    pub url: String,
    pub title: String,
    /// What J4n does now (`reading results 2/3`); empty: J4n is not acting.
    pub acting: String,
    pub paused: bool,
    /// J4n's page actions, newest last.
    pub actions: Vec<PageAction>,
    pub scraped_head: Vec<String>,
    pub scraped: Vec<Vec<String>>,
    /// How many rows the page holds; `scraped` is what J4n has read of them so far.
    pub scraped_total: usize,
    /// The open windows, by account (W1/W2).
    pub windows: Vec<BrowserWindow>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PageAction {
    pub verb: String,
    pub target: String,
    pub done: bool,
    /// When J4n did it.
    pub at_ms: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct BrowserWindow {
    pub account: String,
    pub slot: u8,
    /// open · waiting · signed in · failed
    pub state: String,
    pub signin: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_term_value_fills_the_screen_and_null_clears_it() {
        let mut m = TermModel::default();
        let v = serde_json::json!({"task": "t4", "session": "grid", "argv": ["python3", "grid.py"], "size": [30, 3], "cursor": [0, 6], "alt": true, "exited": false, "driver": "jev",
            "rows": ["..@..G", "", ""], "runs": [[{"from": 2, "to": 3, "fg": 11, "bold": true}], [], []],
            "last_move": {"key": "Right", "by": "jev", "p": 0.9, "ms": 640, "counts": {"jev": 2, "late": 1}}, "seq": 9});
        from_term_value(&mut m, &v);
        let sc = m.screen.as_ref().expect("a screen");
        assert_eq!((sc.session.as_str(), sc.size, sc.cursor, sc.runs[0][0].fg.clone()), ("grid", (30, 3), (0, 6), Some(TermColour::Index(11))));
        assert_eq!(sc.last_move.as_ref().unwrap().counts["late"], 1);
        from_term_value(&mut m, &serde_json::Value::Null);
        assert!(m.screen.is_none());
    }

    /// An RGB a program set and an index past 16 read as themselves, and the sessions as the picker's.
    #[test]
    fn full_colours_and_the_sessions_read() {
        let mut m = TermModel::default();
        let rgb = format!("{}0a141e", '#');
        let v = serde_json::json!({"task": "you", "session": "1", "rows": ["x"], "runs": [[{"from": 0, "to": 1, "fg": rgb, "bg": 200, "it": true}]],
            "offset": 3, "history": 40, "paste": true, "sessions": [{"id": "you/1", "task": "you", "session": "1", "title": "bash", "kind": "you", "alive": true}]});
        from_term_value(&mut m, &v);
        let sc = m.screen.as_ref().expect("a screen");
        assert_eq!((sc.runs[0][0].fg.clone(), sc.runs[0][0].bg.clone(), sc.runs[0][0].it), (Some(TermColour::Rgb(rgb)), Some(TermColour::Index(200)), true));
        assert!(sc.yours() && sc.paste && sc.offset == 3);
        assert_eq!((sc.id(), sc.sessions[0].title.as_str()), ("you/1".to_string(), "bash"));
    }

    /// A line of text and a choice past the card's nine keys open as a form tab, once; a choice the card holds does not.
    #[test]
    fn questions_the_card_cannot_answer_open_as_a_form_once() {
        use j4n_proto::{AskView, Choice, Shape};
        let asked = |ask: &str, shape: Shape, n: usize| j4n_wire::Asked {
            view: AskView { ask: ask.into(), asker: "t3".into(), question: "which?".into(), shape, options: (0..n).map(|i| Choice { id: format!("o{i}"), ..Choice::default() }).collect(), ..AskView::default() },
            ..j4n_wire::Asked::default()
        };
        let mut m = TermModel::default();
        let open = [asked("a", Shape::Text, 0), asked("b", Shape::Choice, 9), asked("c", Shape::Choice, 12), asked("d", Shape::YesNo, 0)];
        route_forms(&mut m, &open);
        assert_eq!(m.forms, vec!["a".to_string(), "c".to_string()]);
        assert_eq!(&m.to_open[0][..4], &["j4n", "form", "--ask", "a"].map(String::from));
        let spec: serde_json::Value = serde_json::from_str(&m.to_open[1][5]).unwrap();
        assert_eq!((spec["title"].clone(), spec["questions"][0]["options"].as_array().map(Vec::len)), (serde_json::json!("t3 asks"), Some(12)));
        m.to_open.clear();
        route_forms(&mut m, &open);
        assert!(m.to_open.is_empty(), "an ask opens one form");
        route_forms(&mut m, &open[1..]);
        assert_eq!(m.forms, vec!["c".to_string()], "an ask that went is forgotten");
    }

    /// Bold is drawn bright: the first eight colours take their bright eight; a bright, a cube colour, an RGB and the default stay.
    #[test]
    fn bold_is_drawn_bright() {
        let run = |fg: Option<TermColour>, bold: bool| TermRun { fg, bold, ..TermRun::default() }.text_colour();
        assert_eq!(run(Some(TermColour::Index(1)), true), Some(TermColour::Index(9)));
        assert_eq!(run(Some(TermColour::Index(1)), false), Some(TermColour::Index(1)));
        assert_eq!(run(Some(TermColour::Index(12)), true), Some(TermColour::Index(12)));
        assert_eq!(run(Some(TermColour::Index(200)), true), Some(TermColour::Index(200)));
        assert_eq!(run(None, true), None);
    }

    /// A tab that opens while the app watches comes forward; the tabs there at the first value do not.
    #[test]
    fn a_new_tab_of_the_operator_s_comes_forward_and_the_first_ones_do_not() {
        let mut m = TermModel::default();
        let v = |ids: &[&str]| serde_json::json!({"task": "you", "session": "1", "rows": [], "sessions": ids.iter().map(|i| serde_json::json!({"id": i, "task": "you", "kind": "you"})).collect::<Vec<_>>()});
        from_term_value(&mut m, &v(&["you/1"]));
        assert_eq!(m.came(), None, "the first value");
        from_term_value(&mut m, &v(&["you/1"]));
        assert_eq!(m.came(), None);
        from_term_value(&mut m, &v(&["you/1", "t4/grid", "you/2"]));
        assert_eq!(m.came().as_deref(), Some("you/2"));
        from_term_value(&mut m, &v(&["you/2"]));
        assert_eq!(m.came(), None, "a tab that closed brings none");
    }
}
