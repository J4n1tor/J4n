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
    /// Every login a program runs as (the view `logins`), the operator's own among them.
    pub logins: Vec<Login>,
    /// The login whose label is being written, by its id.
    #[serde(skip)]
    pub renaming: Option<String>,
}

/// One login, as the view `logins` sends it (its row's `data`): a program and an account of it, how it is paid, where it
/// stands, and only the facts its program gave. A fact the program did not give is empty, and nothing is drawn for it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Login {
    /// `<connector>` for the operator's own login, `<connector>/<account>` for an account's.
    pub id: String,
    pub connector: String,
    pub account: String,
    /// The operator's own login of the program (no account names it).
    pub own: bool,
    /// The program's title (`Claude Code`): the logins are grouped by it.
    pub program: String,
    /// `subscription`, `key` or `unknown`.
    pub paid: String,
    /// What the login is shown as: the operator's name for it, else its program and plan, else its account.
    pub label: String,
    /// The operator named it (`:login name`).
    pub named: bool,
    /// What it is shown by: its label, and where two logins share one, the org or a number (`Claude Max · 2`). Never its e-mail.
    pub name: String,
    /// The models its program has, as J4n keeps them (pi's list can be long: the menu finds in it).
    pub models: Vec<String>,
    /// How hard its models may think, in its program's own words.
    pub efforts: Vec<String>,
    pub email: String,
    pub plan: String,
    pub org: String,
    /// How it signs in, as the program says it.
    pub method: String,
    /// When the sign-in ends, as the program says it.
    pub expires: String,
    pub logged_in: Option<bool>,
    pub state: String,
    pub reason: String,
    /// When a run on it last worked, and when one was last refused (moments, ms; 0 never).
    pub worked_ms: u64,
    pub failed_ms: u64,
    /// The project runs on it.
    pub pinned: bool,
    /// The chats bound to it, by id.
    pub chats: Vec<String>,
    /// `good`, `bad` or `dim`.
    pub tone: String,
    /// The state as shown: `not checked` when nothing is known.
    pub shown_state: String,
    /// The command that signs it in again (`:signin <connector>`, `:account signin <account>`).
    pub signin: String,
    /// What the row may do, each the core's own command: `use unpin signin rename forget check`.
    pub acts: std::collections::BTreeMap<String, String>,
}

impl Login {
    /// The row's `data`: the login itself, or a map holding it under `login`. Times may come as floats.
    pub fn of(data: &serde_json::Value) -> Option<Login> {
        let d = if data.get("login").is_some_and(|l| l.is_object()) { &data["login"] } else { data };
        let mut l: Login = serde_json::from_value(strip_times(d.clone())).ok()?;
        let ms = |k: &str| d.get(k).and_then(|v| v.as_u64().or_else(|| v.as_f64().map(|f| f.max(0.0) as u64))).unwrap_or(0);
        (l.worked_ms, l.failed_ms) = (ms("worked_ms"), ms("failed_ms"));
        (!l.id.is_empty()).then_some(l)
    }

    /// The row's `tone`: good, bad, or dim for anything else.
    pub fn tone(&self) -> LoginTone {
        match self.tone.as_str() {
            "good" => LoginTone::Good,
            "bad" => LoginTone::Bad,
            _ => LoginTone::Dim,
        }
    }

    /// The core's command for act `act` (`use`, `signin` …), split as `run` takes it; none when the row has no such act.
    pub fn act(&self, act: &str) -> Option<(String, Vec<String>)> {
        self.acts.get(act).and_then(|line| command_of(line))
    }
}

/// The times out of a login's map before serde reads it: a float there would fail the whole row.
fn strip_times(mut v: serde_json::Value) -> serde_json::Value {
    if let Some(m) = v.as_object_mut() {
        m.remove("worked_ms");
        m.remove("failed_ms");
        m.remove("login");
    }
    v
}

/// A command line as the core words it (`:login use claude/work`) as `run`'s command and arguments.
pub fn command_of(line: &str) -> Option<(String, Vec<String>)> {
    let mut words = line.trim().trim_start_matches(':').split_whitespace().map(str::to_string);
    let command = words.next()?;
    Some((command, words.collect()))
}

/// A login's row as the Agents page draws it: only what the login has; a part with nothing to say is none, never a placeholder.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LoginRow {
    pub id: String,
    pub title: String,
    /// `your <program> login` for the operator's own.
    pub own: Option<String>,
    /// The facts its program gave, one line: `user@example.com · Example · max · expires …`.
    pub facts: Option<String>,
    /// `Runs this project`, `Used by c1, c2`.
    pub used: Option<String>,
    pub state: String,
    pub tone: LoginTone,
    pub reason: Option<String>,
    /// `last ran 2m ago` or `refused 1h ago`, whichever came last.
    pub ran: Option<String>,
    pub buttons: Vec<LoginButton>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LoginTone {
    Good,
    Bad,
    #[default]
    Dim,
}

/// A button of a login's row: the act it runs (the row's `acts` key) and its words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoginButton {
    pub act: &'static str,
    pub label: &'static str,
    /// Drawn in `accent`: the thing to do now (sign in again, on a login that does not work).
    pub strong: bool,
}

/// The row of login `l`. `nth`: its place among its program's logins, from 1; `chat`: a chat's title by its id; `now` in ms.
/// The buttons are the row's own acts, in a fixed order; `check` is the page's, not a row's, and use and unpin are one place:
/// a pinned login offers unpin, any other use.
pub fn login_row(l: &Login, nth: usize, p: crate::private::Private, now: u64, chat: &dyn Fn(&str) -> String) -> LoginRow {
    let (title, facts) = crate::private::login_words(l, nth, p);
    let tone = l.tone();
    let chats = l.chats.iter().map(|c| chat(c)).collect::<Vec<_>>().join(", ");
    let used = match (l.pinned, chats.is_empty()) {
        (true, false) => Some(format!("Runs this project · used by {chats}")),
        (true, true) => Some("Runs this project".to_string()),
        (false, false) => Some(format!("Used by {chats}")),
        (false, true) => None,
    };
    let ran = match (l.worked_ms, l.failed_ms) {
        (0, 0) => None,
        (w, f) if w >= f => Some(format!("last ran {} ago", crate::parts::age(now.saturating_sub(w)))),
        (_, f) => Some(format!("refused {} ago", crate::parts::age(now.saturating_sub(f)))),
    };
    let all = [
        ("use", "Use for this project", !l.pinned),
        // the own login is what the project runs on unpinned: nothing to unpin
        ("unpin", "Unpin", l.pinned && !l.own),
        ("signin", "Sign in again", true),
        ("rename", "Rename", true),
        ("forget", "Forget", true),
    ];
    let buttons = all
        .into_iter()
        .filter(|(act, _, shown)| *shown && l.acts.contains_key(*act))
        .map(|(act, label, _)| LoginButton { act, label, strong: act == "signin" && tone == LoginTone::Bad })
        .collect();
    LoginRow {
        id: l.id.clone(),
        title,
        own: l.own.then(|| format!("your {} login", l.program)),
        facts: (!facts.is_empty()).then(|| facts.join(" · ")),
        used,
        state: if l.shown_state.is_empty() { l.state.clone() } else { l.shown_state.clone() },
        tone,
        reason: (!l.reason.is_empty()).then(|| l.reason.clone()),
        ran,
        buttons,
    }
}

/// The logins grouped by program, in the order each program first comes; each login with its place in its group, from 1.
pub fn by_program(logins: &[Login]) -> Vec<(String, Vec<(usize, &Login)>)> {
    let mut groups: Vec<(String, Vec<(usize, &Login)>)> = Vec::new();
    for l in logins {
        let program = if l.program.is_empty() { l.connector.clone() } else { l.program.clone() };
        match groups.iter_mut().find(|(p, _)| *p == program) {
            Some((_, ls)) => ls.push((ls.len() + 1, l)),
            None => groups.push((program, vec![(1, l)])),
        }
    }
    groups
}

/// The logins as the view `logins` sends them, in its order.
pub fn logins_from_rows(rows: &[Row]) -> Vec<Login> {
    rows.iter().filter_map(|r| r.data.as_ref().and_then(Login::of)).collect()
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

    /// A row of the view `logins` as the core sends it: the login under `data`, its times as floats.
    fn login_json(extra: serde_json::Value) -> serde_json::Value {
        let mut v = serde_json::json!({
            "id": "agent/work", "connector": "agent", "account": "work", "own": false, "program": "Some CLI", "paid": "subscription",
            "label": "work", "named": true, "state": "no subscription", "reason": "payment is past due", "failed_ms": 9000.0,
            "pinned": false, "chats": [], "tone": "bad", "shown_state": "no subscription", "signin": ":account signin work",
            "acts": {"use": ":login use agent/work", "unpin": ":login unpin", "signin": ":account signin work", "rename": ":login name agent/work",
                     "forget": ":account remove work", "check": ":login check"}
        });
        if let (Some(m), Some(e)) = (v.as_object_mut(), extra.as_object()) {
            m.extend(e.clone());
        }
        v
    }

    /// The facts a program did not give are not drawn, and a login with no e-mail is shown by its label.
    #[test]
    fn a_login_row_shows_only_the_facts_it_has() {
        use crate::private::Private;
        let none = |_: &str| String::new();
        let rows = [Row { key: "agent/work".into(), data: Some(serde_json::json!({ "login": login_json(serde_json::json!({})) })), ..Row::default() }];
        let logins = logins_from_rows(&rows);
        assert_eq!(logins.len(), 1);
        assert_eq!(logins[0].failed_ms, 9000, "a float time reads");
        let row = login_row(&logins[0], 1, Private::Off, 69_000, &none);
        assert_eq!(row.title, "work", "no e-mail: the label");
        assert_eq!(row.facts, None, "no fact given, no facts line");
        assert_eq!(row.used, None, "no chat and no pin: nothing said");
        assert_eq!(row.ran.as_deref(), Some("refused 1m ago"));
        assert_eq!((row.state.as_str(), row.tone, row.reason.as_deref()), ("no subscription", LoginTone::Bad, Some("payment is past due")));
        assert_eq!(row.own, None);

        let own = Login::of(&login_json(serde_json::json!({
            "id": "agent", "account": "", "own": true, "label": "user@example.com", "named": false, "email": "user@example.com",
            "plan": "max", "expires": "2027-01-01", "tone": "good", "state": "works", "shown_state": "works", "pinned": true,
            "worked_ms": 60_000, "failed_ms": 0, "chats": ["c1"],
            "acts": {"use": ":login use agent", "unpin": ":login unpin", "signin": ":signin agent", "rename": ":login name agent", "check": ":login check"}
        })))
        .expect("a login");
        let titled = |c: &str| format!("chat {c}");
        let row = login_row(&own, 1, Private::Off, 120_000, &titled);
        assert_eq!(row.title, "user@example.com");
        assert_eq!(row.facts.as_deref(), Some("max · expires 2027-01-01"), "the e-mail is the title, not said twice; no org, no method");
        assert_eq!(row.own.as_deref(), Some("your Some CLI login"));
        assert_eq!(row.used.as_deref(), Some("Runs this project · used by chat c1"));
        assert_eq!(row.buttons.iter().map(|b| b.act).collect::<Vec<_>>(), ["signin", "rename"], "the own login in use: nothing to use or unpin");
        assert_eq!(row.ran.as_deref(), Some("last ran 1m ago"));
        let hidden = login_row(&own, 1, Private::On, 120_000, &titled);
        assert_eq!(hidden.title, "your login");
        assert!(hidden.facts.as_deref().is_none_or(|f| !f.contains('@') && !f.contains("max")), "{hidden:?}");
    }

    /// The buttons are the row's acts: a pinned login offers unpin, another use; no forget where the core gives none; check is
    /// the page's.
    #[test]
    fn a_login_rows_buttons_are_its_acts() {
        use crate::private::Private;
        let none = |_: &str| String::new();
        let acts = |l: &Login| login_row(l, 1, Private::Off, 0, &none).buttons.iter().map(|b| b.act).collect::<Vec<_>>();
        let work = Login::of(&login_json(serde_json::json!({}))).expect("a login");
        assert_eq!(acts(&work), ["use", "signin", "rename", "forget"]);
        assert!(login_row(&work, 1, Private::Off, 0, &none).buttons.iter().any(|b| b.act == "signin" && b.strong), "a login that does not work: sign in is the thing to do");
        let pinned = Login { pinned: true, ..work.clone() };
        assert_eq!(acts(&pinned), ["unpin", "signin", "rename", "forget"]);
        let mut own = work.clone();
        own.acts.remove("forget");
        assert_eq!(acts(&own), ["use", "signin", "rename"]);
        assert_eq!(work.act("forget"), Some(("account".into(), vec!["remove".into(), "work".into()])), "sent as the core wrote it");
        assert_eq!(command_of(":login use agent/work"), Some(("login".into(), vec!["use".into(), "agent/work".into()])));
        own.acts.clear();
        assert!(acts(&own).is_empty());
    }

    /// The logins fixture holds logins in three states, of two programs, one of them paid by a key with no e-mail: what the
    /// Agents page's shot shows.
    #[test]
    fn the_logins_fixture_covers_the_states() {
        let store = crate::source::fixture::load(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/logins.json")).expect("the fixture reads");
        let logins = &store.connect.logins;
        for tone in [LoginTone::Good, LoginTone::Bad, LoginTone::Dim] {
            assert!(logins.iter().any(|l| l.tone() == tone), "a login {tone:?}");
        }
        assert!(by_program(logins).len() >= 2, "two programs");
        assert!(logins.iter().any(|l| l.paid == "key" && l.email.is_empty()), "a key with no e-mail");
        assert!(store.ui.runs_open.is_some() && store.chats.list.iter().all(|c| c.runs().is_some()), "the header's picker opens on what runs the chat");
    }

    /// `chat:here` on a chat's feed says what runs that chat; it is what the header names before the list's.
    #[test]
    fn chat_here_names_what_runs_the_chat() {
        let mut store = crate::model::Store::default();
        let value = serde_json::json!({"id": "", "runs": {"program": "Some CLI", "model": "m-1", "paid": "per-token key", "login": "Some CLI key"}});
        store.apply_chat("c1", j4n_wire::Server::Value { topic: j4n_wire::Topic::Bind, seq: 1, value });
        let runs = store.chats.list.iter().find(|c| c.id == "c1").and_then(|c| c.runs().cloned()).expect("runs");
        assert_eq!(runs.rest(crate::private::Private::Off), "m-1 · per-token key · Some CLI key");
        assert_eq!(runs.rest(crate::private::Private::On), "m-1 · per-token key · login hidden");
        assert!(crate::model::Runs::of(&serde_json::Value::Null).is_none(), "null: nothing drawn");
    }

    /// The logins are grouped by program, two programs side by side, each login numbered in its own group.
    #[test]
    fn logins_group_by_program() {
        let l = |id: &str, program: &str| Login { id: id.into(), program: program.into(), ..Login::default() };
        let all = [l("a", "One"), l("b", "Two"), l("a/x", "One")];
        let groups = by_program(&all);
        assert_eq!(groups.iter().map(|(p, ls)| (p.as_str(), ls.len())).collect::<Vec<_>>(), [("One", 2), ("Two", 1)]);
        assert_eq!(groups[0].1[1].0, 2);
    }

    #[test]
    fn values_in_backticks() {
        let runs = sentence_runs("New chats start on `claude · sonnet`.");
        assert_eq!(runs, vec![("New chats start on ".into(), false), ("claude · sonnet".into(), true), (".".into(), false)]);
        assert_eq!(sentence_runs("`97%` of its window"), vec![("97%".into(), true), (" of its window".into(), false)]);
    }
}
