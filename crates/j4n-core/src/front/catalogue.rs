//! What Main is told of J4n: the features it may use for a line, the doers it may give work to, and the skills that fit the project. Built by
//! code from the packs and the roster each time it is asked for, never written by hand, so a pack the operator adds later is in it the next time.
//!
//! A model that chooses only reads what a pack is *for*, so a pack's `use_when` line (what a line looks like that the pack serves) leads, and its
//! summary, written for a developer, is cut short after it. The whole is kept under a token cap (`orchestrate.catalogue`) so the text a cache holds
//! stays small: when it is over, the commands go first, then the summaries, then the skills, then the packs that are off.

use super::Front;
use crate::pack::Info;
use j4n_proto::{Act, Cell, Intent, Row, Tone};

/// Packs no line is about: the core words, the offline test tool, the cases of J4n's own behaviour, the reports to J4n's authors and the seats, which
/// Main is shown on their own when it briefs chats.
pub const LEFT_OUT: [&str; 5] = ["base", "test", "bench", "contribute", "crew"];

/// The most skills named.
const SKILLS: usize = 12;

/// The catalogue as a model is shown it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    pub text: String,
    /// An estimate of the tokens in `text` (about four characters each).
    pub tokens: usize,
    /// The packs it names, in its order.
    pub packs: Vec<String>,
}

/// One doer the roster offers and the models it serves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Roster {
    pub doer: String,
    pub models: Vec<String>,
}

/// How much of each line is kept: the levels the cap takes away one after another.
#[derive(Clone, Copy)]
struct Detail {
    commands: bool,
    summary: usize,
    skills: bool,
}

const LEVELS: [Detail; 4] = [Detail { commands: true, summary: 90, skills: true }, Detail { commands: false, summary: 90, skills: true }, Detail { commands: false, summary: 0, skills: true }, Detail { commands: false, summary: 0, skills: false }];

fn tier(model: &str) -> &'static str {
    match model {
        m if m.contains("haiku") => " (cheap)",
        m if m.contains("sonnet") => " (mid)",
        m if m.contains("opus") => " (strong, dear)",
        _ => "",
    }
}

fn render(packs: &[&Info], roster: &[Roster], skills: &[String], d: Detail) -> String {
    let mut out = String::from("Features of J4n, each with when to use it (`off` ones are switched on by a proposal the operator accepts):\n");
    for p in packs {
        let what = if d.summary > 0 { format!("{}; ", crate::text::line(&p.summary, d.summary)) } else { String::new() };
        let when = if p.use_when.is_empty() { String::new() } else { format!("use when {}", p.use_when) };
        let words = if d.commands && !p.words.is_empty() { format!(" ({})", p.words.join(" ")) } else { String::new() };
        let off = if p.on { "" } else { " [off]" };
        out.push_str(&format!("- {}{off}: {what}{when}{words}\n", p.id));
    }
    out.push_str("Doers a chat can be given:");
    for r in roster {
        let models: Vec<String> = r.models.iter().map(|m| format!("{m}{}", tier(m))).collect();
        out.push_str(&format!(" {}{};", r.doer, if models.is_empty() { String::new() } else { format!(" [{}]", models.join(", ")) }));
    }
    out.push('\n');
    if d.skills && !skills.is_empty() {
        out.push_str(&format!("Skills that fit this project: {}.\n", skills.join(", ")));
    }
    out
}

/// The packs the catalogue may name: those a line can be about, and that loaded.
fn listed(packs: &[Info]) -> Vec<&Info> {
    packs.iter().filter(|p| !LEFT_OUT.contains(&p.id.as_str()) && p.note.is_empty()).collect()
}

/// The catalogue of `packs`, `roster` and `skills`, within `cap` tokens as far as shortening can bring it (the roster and one line of each pack stay).
pub fn build(packs: &[Info], roster: &[Roster], skills: &[String], cap: usize) -> Catalogue {
    let listed = listed(packs);
    let skills: Vec<String> = skills.iter().take(SKILLS).cloned().collect();
    let mut text = String::new();
    for d in LEVELS {
        text = render(&listed, roster, &skills, d);
        if crate::brief::tokens(&text) <= cap {
            break;
        }
    }
    // still over: the packs that are off go, the one thing left to take
    let mut on: Vec<&Info> = listed.clone();
    while crate::brief::tokens(&text) > cap && on.iter().any(|p| !p.on) {
        if let Some(at) = on.iter().rposition(|p| !p.on) {
            on.remove(at);
        }
        text = render(&on, roster, &[], LEVELS[3]);
    }
    Catalogue { tokens: crate::brief::tokens(&text), text, packs: on.iter().map(|p| p.id.clone()).collect() }
}

impl Front {
    /// The catalogue as the roster and the packs stand now.
    pub fn catalogue(&self) -> Catalogue {
        self.catalogue_of(&self.roster())
    }

    /// The catalogue of `roster` and the packs as they stand now.
    fn catalogue_of(&self, roster: &[Roster]) -> Catalogue {
        let skills: Vec<String> = self.0.cfg().skills.as_ref().map(|l| l.all().iter().filter(|s| l.is_on(&s.id)).map(|s| s.id.clone()).collect()).unwrap_or_default();
        build(&self.screen().packs, roster, &skills, self.0.cfg().orchestrate.catalogue)
    }
}

/// The rows of the page: see [`Front::catalogue_rows`]. `told` is what the catalogue named, so a feature it left out says so.
pub fn rows(packs: &[Info], roster: &[Roster], told: &Catalogue, look: bool) -> Vec<Row> {
    let set = |value: bool| Act { key: "enter".into(), label: if value { "turn the quick look on" } else { "turn the quick look off" }.into(), intent: Intent::Set { kind: "setting".into(), id: "orchestrate.look".into(), field: "value".into(), value: value.into() }, risk: 0 };
    let undo = Act { key: "u".into(), label: "undo".into(), intent: Intent::Run { command: "undo".into(), args: Vec::new() }, risk: 0 };
    let state = |on: bool| Cell::new(if on { "on" } else { "off" }, if on { Tone::Good } else { Tone::Dim });
    let mut rows = vec![Row {
        key: "look".into(),
        cells: vec![Cell::new("quick look", Tone::Plain), state(look), Cell::new(if look { "a line under orchestrate is read against this list first" } else { "off · ⏎ turns it on: a line goes to Main as typed" }, Tone::Dim)],
        actions: vec![set(!look), undo],
        ..Row::default()
    }];
    for p in listed(packs) {
        let line = if told.packs.contains(&p.id) { Cell::new(p.use_when.clone(), Tone::Plain) } else { Cell::new("not told to Main: the list is over its cap", Tone::Warn) };
        rows.push(Row { key: format!("pack:{}", p.id), cells: vec![Cell::new(p.id.clone(), Tone::Plain), state(p.on), line], detail: vec![Cell::new(p.summary.clone(), Tone::Dim)], ..Row::default() });
    }
    for r in roster {
        rows.push(Row { key: format!("doer:{}", r.doer), cells: vec![Cell::new(r.doer.clone(), Tone::Plain), Cell::new("doer", Tone::Dim), Cell::new(r.models.join(", "), Tone::Dim)], ..Row::default() });
    }
    rows
}

impl Front {
    /// The roster as the doers stand now.
    fn roster(&self) -> Vec<Roster> {
        self.roster_of(self.0.who.ready("scout", &[]))
    }

    /// The roster of `ready`, with the models each serves.
    fn roster_of(&self, ready: Vec<crate::ask::Opt>) -> Vec<Roster> {
        ready.into_iter().map(|o| Roster { models: self.0.cfg().models.models(&o.id).unwrap_or_default(), doer: o.id }).collect()
    }

    /// `catalogue:main`, read only: the first row says whether the quick look reads it (`⏎` turns that on or off, `u` takes it back), then one row for each feature the
    /// catalogue may name, with when to use it and whether Main is told of it (a cap leaves some out), then the doers a chat can be given. It is made from the data the
    /// catalogue's text is made from, so the page and what Main reads differ only in the doers' probes.
    /// The page waits for no probe: its roster is what the probes found, and it is drawn again as they land. What Main is told waits for them, so while a
    /// doer is not probed yet, or one not found ready is probed again, the page may name fewer doers than Main is told of.
    pub fn catalogue_rows(&self) -> Vec<Row> {
        let roster = self.roster_of(self.0.who.ready_now("scout", &[]).0);
        rows(&self.screen().packs, &roster, &self.catalogue_of(&roster), self.0.cfg().orchestrate.look)
    }
}

/// What the help card says before the words: where the doer runs, and that the words are for a question about J4n itself.
pub const HELP_HEAD: &str = "You run inside J4n, which runs coding agents for the operator in chats. These are J4n's own commands, typed in J4n's chat; name one only when the operator asks how to do something in J4n itself (`:help <words>` there says what it does):";

/// The most tokens the help card takes; the list is cut at a word past it.
pub const HELP_CAP: usize = 200;

/// One command as `:help` lists it: its first word, what it does, and the text a search of it reads (its words, id and doc, lowercase).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    pub word: String,
    pub doc: String,
    seen: String,
    /// On the help card (a command's `card`).
    card: bool,
}

impl Front {
    /// Every command of the packs that are on that says what it does: the core's phrases, then the packs' commands, each first word once.
    pub fn help_rows(&self) -> Vec<Help> {
        let screen = self.screen();
        let phrases = self.0.phrases.docs().iter().map(|(w, d)| Help { word: w.clone(), doc: d.clone(), seen: format!("{w} {d}").to_lowercase(), card: true });
        let commands = screen.commands.all().iter().filter(|c| !c.doc.trim().is_empty() && !c.words.is_empty()).map(|c| Help { word: c.words[0].clone(), doc: c.doc.clone(), seen: format!("{} {} {}", c.id, c.words.join(" "), c.doc).to_lowercase(), card: c.card });
        let mut out: Vec<Help> = Vec::new();
        for h in phrases.chain(commands) {
            if !out.iter().any(|o| o.word == h.word) {
                out.push(h);
            }
        }
        out
    }

    /// `:help <words>`: the rows that hold every word, those whose own word is one of them first; all of them for no words.
    pub fn help_find(&self, words: &str) -> Vec<Help> {
        let said = crate::brief::said(words);
        let mut found: Vec<Help> = self.help_rows().into_iter().filter(|h| said.iter().all(|w| h.seen.contains(w.as_str()))).collect();
        found.sort_by_key(|h| !said.iter().any(|w| h.word.trim_start_matches([':', '/']).eq_ignore_ascii_case(w)));
        found
    }

    /// The help card a doer is given on the first line of a session: [`HELP_HEAD`], then the first word of each command of the packs that are
    /// on, words only (no doc and no setting's value), within [`HELP_CAP`] tokens.
    pub fn help_card(&self) -> String {
        let mut card = HELP_HEAD.to_string();
        for h in self.help_rows().into_iter().filter(|h| h.card) {
            if crate::brief::tokens(&format!("{card} {}", h.word)) > HELP_CAP {
                break;
            }
            card.push(' ');
            card.push_str(&h.word);
        }
        card
    }
}
