//! The terminal and the browser link. The `term` topic is served while the pack `drive` is on (DRIVE DV3): a session's screen as
//! rows with colour runs, shown in place of the command blocks; `browser` is not served yet (`browser.md` §7): fixture only.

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
}

/// Cells `[from, to)` of one look, in characters; ANSI 16 colours.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct TermRun {
    pub from: usize,
    pub to: usize,
    pub fg: Option<u8>,
    pub bg: Option<u8>,
    pub dim: bool,
    pub inv: bool,
    pub ul: bool,
    pub bold: bool,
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
        assert_eq!((sc.session.as_str(), sc.size, sc.cursor, sc.runs[0][0].fg), ("grid", (30, 3), (0, 6), Some(11)));
        assert_eq!(sc.last_move.as_ref().unwrap().counts["late"], 1);
        from_term_value(&mut m, &serde_json::Value::Null);
        assert!(m.screen.is_none());
    }
}
