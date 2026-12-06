//! Connect (with each model's verified standing), Packs and the first run. None of these has a topic of
//! its own: the packs come from the `bind` `packs:all`, the agents and the deciders from the views `connector-agents` and
//! `connector-deciders` (STAGE4B §2.8 step 3; `screens/connect/live.rs` watches them). What those rows do not carry is read
//! from the fixture until the core sends it; each such field names its §Data row.

use super::RunState;
use j4n_proto::{Intent, Row};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ConnectModel {
    pub agents: Vec<Agent>,
    /// The deciders, as one line, efforts named (`claude · haiku · low, then the rules`).
    pub deciders: String,
    /// The standing row opened to its "why this model" lines: `agent · model · effort`.
    pub open: Option<String>,
}

/// One agent card.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Agent {
    pub name: String,
    pub slot: u8,
    /// New, §Data "Connect": the agent row's version.
    pub version: String,
    /// New, §Data "Connect": where the program was found (`found on PATH`); empty when it was not.
    pub found: String,
    /// New, §Data "Connect": the agent row's health.
    pub health: Health,
    /// What failed, in a few words, when `health` is `failing`.
    pub why: String,
    /// New, §Data "Connect": when the agent was last tested (a moment, ms; 0 never).
    pub at_ms: u64,
    /// New, §Data "Connect": `efforts` per model in the agent row `data`.
    pub models: Vec<ModelEfforts>,
    pub accounts: Vec<AccountRow>,
    /// New, §Data "Standing" (OP5): per model · effort × kind of work, proved / finished, 30 days.
    pub standing: Vec<Standing>,
    /// False: the agent has no stop point and is "checked at the end". New, §Data "Standing" (OP5).
    pub stop_point: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Health {
    #[default]
    Ready,
    NeedsSignIn,
    Missing,
    Failing,
    /// Not tested: what a live agent row says until the core sends its health.
    Unknown,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ModelEfforts {
    pub model: String,
    pub efforts: Vec<String>,
    /// The effort used when none is named.
    pub default: String,
}

/// A quarantined account under its agent (the sign-in windows W1/W2).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AccountRow {
    pub name: String,
    pub slot: u8,
    pub plan: String,
    pub window_pct: f32,
    pub quarantined: bool,
    /// Maybe new, §Data "Sign-in window": `accounts` rows `data.signin`.
    pub signin: SignIn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignIn {
    #[default]
    SignedIn,
    Open,
    Waiting,
    Failed,
    SignedOut,
}

/// One row of the standing grid: `model · effort`, a cell per kind of work.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Standing {
    pub model: String,
    pub effort: String,
    /// write · review · read · quick, in that order.
    pub cells: Vec<StandingCell>,
}

impl Standing {
    /// The key a row is opened by: `agent · model · effort`.
    pub fn key(&self, agent: &str) -> String {
        format!("{agent} · {} · {}", self.model, self.effort)
    }

    /// The cell of a kind of work; none when nothing of that kind ran.
    pub fn cell(&self, kind: &str) -> Option<&StandingCell> {
        self.cells.iter().find(|c| c.kind == kind)
    }
}

/// The kinds of work the grid's columns name, in order.
pub const KINDS: [&str; 4] = ["write", "review", "read", "quick"];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StandingCell {
    pub kind: String,
    pub proved: u32,
    pub finished: u32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PacksModel {
    pub packs: Vec<Pack>,
    /// The pack whose parts are shown.
    pub open: Option<String>,
    /// A `widens` pack being turned on, and which of its two asks shows.
    pub asking: Option<Asking>,
}

impl PacksModel {
    /// The switch of a pack is pressed. Off is said at once, and so is on for a pack that does not widen; a `widens` pack
    /// asks first. Returns the pack to say the command for now, if any.
    pub fn press(&mut self, name: &str) -> Option<Pack> {
        let pack = self.packs.iter().find(|p| p.name == name && !p.locked)?;
        if pack.widens && !pack.on {
            self.asking = Some(Asking { pack: name.to_string(), step: 1 });
            return None;
        }
        self.asking = None;
        Some(pack.clone())
    }

    /// An answer to a `widens` ask: the first yes asks again, the second turns it on; a no at either leaves it off.
    pub fn answer(&mut self, yes: bool) -> Option<Pack> {
        let asking = self.asking.take()?;
        if !yes {
            return None;
        }
        if asking.step < 2 {
            self.asking = Some(Asking { step: 2, ..asking });
            return None;
        }
        self.packs.iter().find(|p| p.name == asking.pack).cloned()
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Asking {
    pub pack: String,
    /// 1 or 2.
    pub step: u8,
}

/// One pack row: name, tags, switch; what it adds; part counts; its parts, each to its source.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pack {
    pub name: String,
    pub on: bool,
    /// Turning it on asks twice.
    pub widens: bool,
    pub experimental: bool,
    /// The switch does nothing: `base` is never off, a pack left out says why in `note`.
    pub locked: bool,
    /// What it adds, one sentence.
    pub line: String,
    pub counts: Vec<PartCount>,
    /// What the core says beside on and off: `2 unmet`, why it was left out.
    pub note: String,
    /// What it needs that is not there, in the core's words (`lanes needs the quick look and Main`): its detail's `needs …`.
    pub needs: Vec<String>,
    /// From the fixture only: the `bind` `packs:all` sends no part list (a §Data "Packs" field to add to the row's `data`).
    pub parts: Vec<PartRef>,
    /// The core's own command for the switch (a live row's `enter` act): `pack on accounts yes`.
    #[serde(skip)]
    pub flip: Option<(String, Vec<String>)>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PartCount {
    pub kind: String,
    /// 0: `kind` holds the words as the core sent them.
    pub n: u32,
}

impl PartCount {
    /// `2 views`, `1 check`: the kind is named in the plural, and one of it reads singular.
    pub fn words(&self) -> String {
        match self.n {
            0 => self.kind.clone(),
            1 => format!("1 {}", singular(&self.kind)),
            n => format!("{n} {}", self.kind),
        }
    }
}

/// The singular of a part kind as packs name them (`checks`, `ask points`, `phrases`): the last word loses its `s`.
fn singular(kind: &str) -> &str {
    match kind.strip_suffix('s') {
        Some(one) if !one.ends_with('s') && !one.is_empty() => one,
        _ => kind,
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PartRef {
    pub name: String,
    pub source: String,
}

/// New, §Data "First run": a `firstrun` value or `bind`. F2's checklist while the checks run; F1's sentences after.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FirstRunModel {
    pub checks: Vec<Check>,
    /// F1: a value the operator can change is in backticks: ``New chats start on `claude · sonnet · medium`.``
    pub sentences: Vec<String>,
    pub running: bool,
    /// *Start now* was pressed: the sentences show while the rest of the checks finish behind.
    pub started: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Check {
    /// agents · default chat model · places · test run · browser accounts · skips
    pub name: String,
    pub state: RunState,
    pub detail: String,
    /// What the operator can do about it (`sign in personal ↗`), shown in place of the detail.
    pub act: String,
    /// When a running check began (a moment, ms).
    pub since_ms: u64,
}

/// A sentence cut into plain runs and values (the backticked parts).
pub fn sentence_runs(s: &str) -> Vec<(String, bool)> {
    s.split('`').enumerate().filter(|(_, part)| !part.is_empty()).map(|(n, part)| (part.to_string(), n % 2 == 1)).collect()
}

/// The packs as the `bind` `packs:all` sends them: cells `id`, state, version, marks, adds; detail the summary first.
pub fn packs_from_rows(rows: &[Row], old: &[Pack]) -> Vec<Pack> {
    rows.iter()
        .map(|row| {
            let cell = |n: usize| row.cells.get(n).map(|c| c.text.as_str()).unwrap_or("");
            let name = cell(0).to_string();
            let state = cell(1);
            let marks: Vec<&str> = cell(3).split(" · ").map(str::trim).collect();
            let flip = row.actions.iter().find(|a| a.key == "enter").and_then(|a| match &a.intent {
                Intent::Run { command, args } => Some((command.clone(), args.clone())),
                _ => None,
            });
            // `on · 2 unmet`; `left out`, its reason last in the detail. `on ↻` (acting once J4n starts again) says nothing: the
            // served J4n starts again by itself once no task works, so there is nothing for the operator to do or wait for.
            let note = if state.starts_with("left out") {
                row.detail.get(1..).and_then(<[_]>::last).map(|c| c.text.clone()).unwrap_or_else(|| "left out".into())
            } else if state.contains('↻') {
                String::new()
            } else {
                state.split_once(" · ").map(|(_, rest)| rest.to_string()).unwrap_or_default()
            };
            Pack {
                on: state.starts_with("on"),
                widens: marks.contains(&"widens"),
                // the core names a pack's stability in its marks only where it is not the one most packs have
                experimental: marks.contains(&"experimental"),
                locked: flip.is_none(),
                line: row.detail.first().map(|c| c.text.clone()).unwrap_or_default(),
                counts: counts(cell(4)),
                note,
                needs: row.detail.iter().filter_map(|c| c.text.strip_prefix("needs ")).map(str::to_string).collect(),
                parts: old.iter().find(|p| p.name == name).map(|p| p.parts.clone()).unwrap_or_default(),
                flip,
                name,
            }
        })
        .collect()
}

/// `3 flows, 3 phrases` as counts; a part that is not a number and a word is kept as it was said.
fn counts(adds: &str) -> Vec<PartCount> {
    adds.split([',', '·'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| match s.split_once(' ').and_then(|(n, kind)| Some((n.parse::<u32>().ok()?, kind))) {
            Some((n, kind)) => PartCount { kind: kind.to_string(), n },
            None => PartCount { kind: s.to_string(), n: 0 },
        })
        .collect()
}

/// The agents as the view `connector-agents` sends them: cells `id`, dialect, roles, models. What the view lacks (version,
/// health, efforts, accounts, standing) is kept from what the app held for the agent of that name.
pub fn agents_from_rows(rows: &[Row], old: &[Agent]) -> Vec<Agent> {
    rows.iter()
        .enumerate()
        .map(|(n, row)| {
            let name = row.cells.first().map(|c| c.text.clone()).unwrap_or_default();
            let mut agent = old
                .iter()
                .find(|a| a.name == name)
                .cloned()
                .unwrap_or_else(|| Agent { slot: (n % 6) as u8 + 1, health: Health::Unknown, stop_point: true, ..Agent::default() });
            if agent.models.is_empty() {
                let models = row.cells.get(3).map(|c| c.text.as_str()).unwrap_or("");
                agent.models = models
                    .split([',', '·'])
                    .map(str::trim)
                    .filter(|m| !m.is_empty() && *m != "—")
                    .map(|model| ModelEfforts { model: model.to_string(), ..ModelEfforts::default() })
                    .collect();
            }
            if agent.found.is_empty() {
                agent.found = row.detail.iter().find(|c| c.text.starts_with("runs ") && c.text != "runs —").map(|c| c.text.clone()).unwrap_or_default();
            }
            agent.name = name;
            agent
        })
        .collect()
}

/// The deciders as the view `connector-deciders` sends them (cells `id`, dialect or `off`, url), in its order, as one line.
pub fn deciders_from_rows(rows: &[Row]) -> String {
    rows.iter()
        .filter_map(|r| {
            let id = r.cells.first().map(|c| c.text.as_str()).filter(|s| !s.is_empty())?;
            Some(if r.cells.get(1).is_some_and(|c| c.text == "off") { format!("{id} · off") } else { id.to_string() })
        })
        .collect::<Vec<_>>()
        .join(", then ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use j4n_proto::{Act, Cell, Tone};

    /// One of a kind reads singular, more plural, and an uncounted kind as the core worded it.
    #[test]
    fn counts_take_the_singular_for_one() {
        let c = |n, kind: &str| PartCount { kind: kind.into(), n }.words();
        assert_eq!(c(1, "checks"), "1 check");
        assert_eq!(c(2, "views"), "2 views");
        assert_eq!(c(1, "ask points"), "1 ask point");
        assert_eq!(c(0, "a browser"), "a browser");
    }

    fn row(key: &str, cells: &[&str], detail: &[&str], actions: Vec<Act>) -> Row {
        Row {
            key: key.into(),
            cells: cells.iter().map(|c| Cell::new(*c, Tone::Plain)).collect(),
            detail: detail.iter().map(|c| Cell::new(*c, Tone::Dim)).collect(),
            actions,
            ..Row::default()
        }
    }

    fn flip(args: &[&str]) -> Act {
        let args = args.iter().map(|a| a.to_string()).collect();
        Act { key: "enter".into(), label: "turn on".into(), intent: Intent::Run { command: "pack".into(), args }, risk: 60 }
    }

    #[test]
    fn pack_rows_as_the_core_sends_them() {
        let rows = [
            row("base", &["base", "on", "0.1.0", "widens", "9 pages, 31 views"], &["The core pages.", "experimental"], Vec::new()),
            row(
                "accounts",
                &["accounts", "off", "0.1.0", "experimental · widens", "2 commands · 1 connector"],
                &["Several logins.", "experimental"],
                vec![flip(&["on", "accounts", "yes"])],
            ),
            row("code", &["code", "on ↻", "0.1.0", "", "test after edits"], &["Flows for coding."], vec![flip(&["off", "code"])]),
        ];
        let old = [Pack { name: "base".into(), parts: vec![PartRef { name: "main".into(), source: "packs/base/pages/main.toml".into() }], ..Pack::default() }];
        let packs = packs_from_rows(&rows, &old);
        assert!(packs[0].on && packs[0].locked && packs[0].widens && !packs[0].experimental && packs[0].parts.len() == 1);
        assert_eq!(packs[0].counts[1].words(), "31 views");
        assert!(!packs[1].on && packs[1].widens && packs[1].experimental && !packs[1].locked);
        assert_eq!(packs[1].flip, Some(("pack".into(), vec!["on".into(), "accounts".into(), "yes".into()])));
        assert_eq!(packs[1].line, "Several logins.");
        assert!(packs[2].on && packs[2].note.is_empty(), "nothing is said of the restart");
        assert_eq!(packs[2].counts[0].words(), "test after edits");
    }

    #[test]
    fn agents_keep_what_the_view_lacks() {
        let rows = [
            row("claude", &["claude", "claude-stream", "plan, work", "opus, sonnet, haiku"], &["Claude Code.", "runs claude"], Vec::new()),
            row("codex", &["codex", "jsonl-map", "—", "—"], &["Codex CLI.", "runs codex"], Vec::new()),
        ];
        let old = [Agent { name: "claude".into(), version: "2.1.4".into(), stop_point: true, ..Agent::default() }];
        let agents = agents_from_rows(&rows, &old);
        assert_eq!(agents[0].version, "2.1.4");
        assert_eq!(agents[0].models.iter().map(|m| m.model.as_str()).collect::<Vec<_>>(), ["opus", "sonnet", "haiku"]);
        assert_eq!(agents[0].found, "runs claude");
        assert!(agents[1].models.is_empty() && agents[1].health == Health::Unknown, "a new live agent claims no health");
        let deciders = [row("rules", &["rules", "rules"], &[], Vec::new()), row("jev", &["jev", "off", "fixed picks"], &[], Vec::new())];
        assert_eq!(deciders_from_rows(&deciders), "rules, then jev · off");
    }

    #[test]
    fn a_widening_pack_is_turned_on_only_after_two_yeses() {
        let pack = |name: &str, on: bool, widens: bool, locked: bool| Pack { name: name.into(), on, widens, locked, ..Pack::default() };
        let mut m = PacksModel { packs: vec![pack("crew", false, true, false), pack("code", true, false, false), pack("base", true, true, true)], ..PacksModel::default() };
        assert!(m.press("base").is_none() && m.asking.is_none(), "a locked pack does nothing");
        assert_eq!(m.press("code").map(|p| p.name), Some("code".into()), "off is said at once");
        assert!(m.press("crew").is_none());
        assert_eq!(m.asking, Some(Asking { pack: "crew".into(), step: 1 }));
        assert!(m.answer(true).is_none(), "the first yes asks again");
        assert_eq!(m.asking.as_ref().map(|a| a.step), Some(2));
        assert_eq!(m.answer(true).map(|p| p.name), Some("crew".into()), "the second yes turns it on");
        assert!(m.asking.is_none());
        for no_at in [1, 2] {
            m.press("crew");
            if no_at == 2 {
                m.answer(true);
            }
            assert!(m.answer(false).is_none() && m.asking.is_none(), "a no at ask {no_at} leaves it off");
        }
        assert!(m.answer(true).is_none(), "no ask open: nothing");
    }

    /// The connect fixtures hold every state the screens draw, so `app-shot` reaches each one.
    #[test]
    fn the_connect_fixtures_cover_every_state() {
        let load = |name: &str| {
            crate::source::fixture::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures").join(name)).expect("the fixture reads")
        };
        let (list, open, done) = (load("connect.json"), load("connect-open.json"), load("connect-done.json"));
        let agents = &list.connect.agents;
        for health in [Health::Ready, Health::NeedsSignIn, Health::Missing, Health::Failing] {
            assert!(agents.iter().any(|a| a.health == health), "an agent {health:?}");
        }
        assert!(agents.iter().any(|a| !a.stop_point && !a.standing.is_empty()), "standing checked at the end");
        for signin in [SignIn::SignedIn, SignIn::SignedOut, SignIn::Waiting, SignIn::Failed] {
            assert!(agents.iter().flat_map(|a| &a.accounts).any(|a| a.signin == signin), "an account {signin:?}");
        }
        assert!(list.packs.packs.iter().any(|p| p.widens && !p.on) && list.packs.packs.iter().any(|p| p.locked));
        assert!(open.connect.open.is_some() && open.packs.open.is_some() && open.packs.asking.as_ref().is_some_and(|a| a.step == 1));
        assert!(done.packs.asking.as_ref().is_some_and(|a| a.step == 2));
        assert!(list.first_run.running && open.first_run.started && !done.first_run.running);
        assert!(list.first_run.sentences.iter().all(|s| sentence_runs(s).iter().any(|(_, value)| *value)), "every sentence names a value");
    }

    #[test]
    fn values_in_backticks() {
        let runs = sentence_runs("New chats start on `claude · sonnet`.");
        assert_eq!(runs, vec![("New chats start on ".into(), false), ("claude · sonnet".into(), true), (".".into(), false)]);
        assert_eq!(sentence_runs("`97%` of its window"), vec![("97%".into(), true), (" of its window".into(), false)]);
    }
}
