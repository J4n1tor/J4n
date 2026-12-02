//! The terminal and the browser link. Both are new topics (`term`, `browser`) the core does not
//! serve yet (`terminal.md` §4, `browser.md` §7): fixture only until wired.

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
