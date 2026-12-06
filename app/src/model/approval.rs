//! Waiting on you: the approval cards, the grant preview and the tamper card.

use super::{ModelLabel, Place, Store};
use j4n_proto::Shape;
use j4n_wire::Asked;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AsksModel {
    pub cards: Vec<Card>,
    /// The choice picked in the focused card, by its key: the scope switch of an open card, or a choice that widens and waits
    /// for its second press (the narrow bar's confirm). A fixture may set it to open on that state.
    pub sel: Option<u8>,
    /// The asks answered and sent, until J4n's next `asks` list drops them; their cards are dimmed meanwhile.
    pub sent: Vec<String>,
    /// The open questions past the 26th: they get no card, so every card keeps a letter of its own that A–Z reaches. Each
    /// takes a card as the ones before it are answered.
    pub more: usize,
}

/// A card per letter, A to Z.
pub const LETTERS: usize = 26;

impl AsksModel {
    pub fn by_letter(&self, letter: char) -> Option<&Card> {
        self.cards.iter().find(|c| c.letter == letter)
    }

    /// Every open question, with those past the letters.
    pub fn total(&self) -> usize {
        self.cards.len() + self.more
    }
}

/// One question that waits on the operator.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Card {
    /// The ask's id, sent back with the answer.
    pub ask: String,
    /// A–Z, the key that focuses it.
    pub letter: char,
    pub kind: CardKind,
    /// `Open a new site`, `Read`, `Run`.
    pub verb: String,
    /// `[fare site C]`, `~/Documents/tax`.
    pub target: String,
    pub risk: Risk,
    /// The core's 0–100.
    pub risk_n: u8,
    pub asked_ms: u64,
    pub task: String,
    /// The chat it came from, by title.
    pub chat: String,
    /// New, §Data "Approval card": `place` on `asks` items. The place it widens.
    pub place: Place,
    /// Why it asks, in one line under the verb.
    pub why: String,
    /// The line itself, shown in mono when the card is open.
    pub line: String,
    /// New (not a §Data row yet): who asked, `agent · model · effort`. Read from the task's row when it is empty.
    pub by: ModelLabel,
    pub choices: Vec<Choice>,
    /// New, §Data "Approval card": `grant {rule, axes, pins, passes[], asks[], earlier[]}`.
    pub grant: Option<Grant>,
    /// New, §Data "Marks": a tamper by a task not about tests.
    pub tamper: Option<Tamper>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CardKind {
    #[default]
    Approval,
    /// `Keep · Undo · See diff`, Undo first, risk high.
    Tamper,
    /// A question of J4n's own (which chat takes the line, a pick).
    Question,
    /// New, §Data "Browser link": the browser's ask kinds (`browser.nav`, `browser.submit` …).
    Browser,
}

impl CardKind {
    /// What the status line calls a card of this kind.
    pub fn word(self) -> &'static str {
        match self {
            CardKind::Approval => "approval",
            CardKind::Tamper => "tamper check",
            CardKind::Question => "question",
            CardKind::Browser => "browser ask",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Risk {
    #[default]
    Low,
    Mid,
    High,
}

impl Card {
    pub fn choice(&self, key: u8) -> Option<&Choice> {
        self.choices.iter().find(|c| c.key == key)
    }

    /// The choice an open card starts on: the primary one, else the first.
    pub fn primary(&self) -> Option<&Choice> {
        self.choices.iter().find(|c| c.primary).or_else(|| self.choices.first())
    }

    /// The choices sent as answers; a tamper card's `diff` only opens the card (`See diff Tab`).
    pub fn answers(&self) -> impl Iterator<Item = &Choice> {
        self.choices.iter().filter(|c| c.id != "diff")
    }
}

impl Choice {
    /// The answer as the `answer` action carries it (STAGE4B): `yes`, `no`, a grant's scope, or a pick by id.
    pub fn reply(&self) -> j4n_proto::Reply {
        use j4n_proto::Reply;
        match self.id.as_str() {
            "yes" => Reply::Yes,
            "no" => Reply::No,
            "session" | "here" => Reply::Grant { scope: self.id.clone() },
            other => Reply::Pick { id: other.to_string() },
        }
    }
}

impl Risk {
    /// The core's 0–100 as a word.
    pub fn of(n: u8) -> Risk {
        match n {
            0..=33 => Risk::Low,
            34..=66 => Risk::Mid,
            _ => Risk::High,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Risk::Low => "low",
            Risk::Mid => "mid",
            Risk::High => "high",
        }
    }
}

/// One numbered choice: `Once 1 · Task 2 · No 0`.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    /// What is sent back: `yes`, `no`, `session`, `here`, `stop`, or a pick id.
    pub id: String,
    pub label: String,
    /// The key: 1–9, 0 for no.
    pub key: u8,
    /// Widens what is allowed: asks to confirm.
    pub widens: bool,
    pub primary: bool,
    pub no: bool,
    /// A line under the label when the choices are stacked: what picking it does. The wire's `note` on a choice.
    pub detail: String,
}

/// What a wider grant lets through (the same shape, under the ceiling, the pinned files unchanged).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Grant {
    /// `docker compose up [-d] <service from compose.yaml>`
    pub rule: String,
    pub axes: Vec<Axis>,
    pub pins: Vec<Pin>,
    pub passes: Vec<Example>,
    pub asks: Vec<Example>,
    /// The session's earlier lines that match.
    pub earlier: Vec<String>,
}

/// A line the grant passes or still asks for, and why (`runs code`, `host root`, `other program`). A fixture writes a plain
/// string when there is no why.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(from = "ExampleText")]
pub struct Example {
    pub line: String,
    pub why: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ExampleText {
    Line(String),
    Full {
        line: String,
        #[serde(default)]
        why: String,
    },
}

impl From<ExampleText> for Example {
    fn from(e: ExampleText) -> Example {
        match e {
            ExampleText::Line(line) => Example { line, why: String::new() },
            ExampleText::Full { line, why } => Example { line, why },
        }
    }
}

/// One of the five axes: effect, place, reach, data, undo.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Axis {
    pub name: String,
    pub value: String,
    /// 0 the lowest step of the axis, 3 the highest.
    pub level: u8,
}

/// A file the line runs, pinned by hash.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Pin {
    pub file: String,
    pub hash: String,
    /// Set when the file changed since the grant: who changed it, how long ago (`claude`, `2m`).
    pub changed_by: String,
    pub changed_ago: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Tamper {
    pub files: Vec<String>,
    pub asserts_removed: u32,
    pub check_changed: bool,
    /// The diff, a line each.
    pub diff: Vec<String>,
}

/// The `asks` topic, always whole: each item's card as the TUI words it, and when it was asked (4b-5). The focused card stays
/// focused by its ask, though its letter may change; an answered ask leaves `sent` once J4n drops it.
pub fn from_asks(store: &mut Store, open: &[Asked]) {
    let focused = store.ui.card.and_then(|l| store.asks.cards.iter().position(|c| c.letter == l)).map(|i| (store.asks.cards[i].ask.clone(), i));
    store.asks.cards = open.iter().take(LETTERS).enumerate().map(|(n, asked)| card_of(n, asked)).collect();
    store.asks.more = open.len().saturating_sub(LETTERS);
    store.asks.sent.retain(|id| store.asks.cards.iter().any(|c| c.ask == *id));
    if let Some((ask, at)) = focused {
        let same = store.asks.cards.iter().find(|c| c.ask == ask).map(|c| c.letter);
        let near = store.asks.cards.get(at.min(store.asks.cards.len().saturating_sub(1))).map(|c| c.letter);
        if same.is_none() {
            store.ui.card_open = false;
            store.asks.sel = None;
        }
        store.ui.card = same.or(near);
    }
}

fn card_of(n: usize, asked: &Asked) -> Card {
    let v = &asked.view;
    let (verb, target) = v.effect.split_once(": ").unwrap_or((v.question.as_str(), ""));
    let mut card = Card {
        ask: v.ask.clone(),
        letter: (b'A' + n as u8) as char,
        verb: verb.to_string(),
        target: target.to_string(),
        risk: Risk::of(v.risk),
        risk_n: v.risk,
        asked_ms: asked.asked_ms,
        task: asked.task.clone(),
        chat: asked.thread.clone(),
        why: v.why.clone(),
        line: v.effect.clone(),
        ..Card::default()
    };
    match v.shape {
        Shape::Approval => {
            card.choices.push(Choice { id: "yes".into(), label: "Once".into(), key: 1, primary: true, ..Choice::default() });
            for (i, grant) in v.grants.iter().enumerate() {
                let over = v.options.iter().find(|o| o.id == *grant);
                card.choices.push(Choice {
                    id: grant.clone(),
                    label: over.map(|o| o.label.clone()).filter(|l| !l.is_empty()).unwrap_or_else(|| title(grant)),
                    key: 2 + i as u8,
                    widens: over.map(|o| o.widens).unwrap_or(true),
                    ..Choice::default()
                });
            }
            card.choices.push(no());
        }
        Shape::Choice => {
            card.kind = CardKind::Question;
            card.verb = v.question.clone();
            card.target = String::new();
            card.choices = v
                .options
                .iter()
                .take(9)
                .enumerate()
                .map(|(i, o)| Choice {
                    id: o.id.clone(),
                    label: if o.label.is_empty() { o.id.clone() } else { o.label.clone() },
                    key: 1 + i as u8,
                    widens: o.widens,
                    primary: o.recommended,
                    detail: o.note.clone(),
                    ..Choice::default()
                })
                .collect();
        }
        Shape::YesNo => {
            card.kind = CardKind::Question;
            card.verb = v.question.clone();
            card.target = String::new();
            card.choices = vec![Choice { id: "yes".into(), label: "Yes".into(), key: 1, primary: true, ..Choice::default() }, no()];
        }
        // A question answered in words: the chat's message box answers it, the card only shows it.
        Shape::Text => {
            card.kind = CardKind::Question;
            card.verb = v.question.clone();
            card.target = String::new();
        }
    }
    card
}

fn no() -> Choice {
    Choice { id: "no".into(), label: "No".into(), key: 0, no: true, ..Choice::default() }
}

fn title(word: &str) -> String {
    match word {
        "session" => "Session".into(),
        "here" => "Always here".into(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use j4n_proto::{AskView, Reply};

    fn asked(ask: &str, shape: Shape) -> Asked {
        let view = AskView { ask: ask.into(), shape, effect: "shell: make build".into(), grants: vec!["session".into()], ..AskView::default() };
        Asked { view, ..Asked::default() }
    }

    /// Past 26 open questions no letter is used twice: the first 26 are cards A–Z, the rest wait as a count.
    #[test]
    fn letters_stay_unique_past_z() {
        let mut store = Store::default();
        let open: Vec<Asked> = (0..30).map(|n| asked(&format!("a{n}"), Shape::Approval)).collect();
        from_asks(&mut store, &open);
        let letters: std::collections::HashSet<char> = store.asks.cards.iter().map(|c| c.letter).collect();
        assert_eq!((store.asks.cards.len(), letters.len(), store.asks.more, store.asks.total()), (26, 26, 4, 30));
        assert_eq!(store.asks.cards.last().map(|c| c.letter), Some('Z'));
    }

    #[test]
    fn a_choice_answers_as_the_answer_action_reads_it() {
        let reply = |id: &str| Choice { id: id.into(), ..Choice::default() }.reply();
        assert_eq!(reply("yes"), Reply::Yes);
        assert_eq!(reply("no"), Reply::No);
        assert_eq!(reply("here"), Reply::Grant { scope: "here".into() });
        assert_eq!(reply("c2"), Reply::Pick { id: "c2".into() });
    }

    #[test]
    fn an_approval_offers_once_its_grants_and_no() {
        let mut s = Store::default();
        from_asks(&mut s, &[asked("a", Shape::Approval)]);
        let c = &s.asks.cards[0];
        assert_eq!((c.verb.as_str(), c.target.as_str()), ("shell", "make build"));
        let keys: Vec<(u8, &str, bool)> = c.choices.iter().map(|x| (x.key, x.id.as_str(), x.widens)).collect();
        assert_eq!(keys, [(1, "yes", false), (2, "session", true), (0, "no", false)]);
    }

    /// The focused card keeps the focus by its ask when J4n's list changes; an answered one leaves `sent` once dropped.
    #[test]
    fn the_focus_follows_the_ask_not_the_letter() {
        let mut s = Store::default();
        from_asks(&mut s, &[asked("a", Shape::Approval), asked("b", Shape::YesNo)]);
        s.ui.card = Some('B');
        s.asks.sent = vec!["a".into()];
        from_asks(&mut s, &[asked("b", Shape::YesNo)]);
        assert_eq!(s.ui.card, Some('A'));
        assert_eq!(s.asks.cards[0].kind, CardKind::Question);
        assert!(s.asks.sent.is_empty());
    }

    #[test]
    fn an_example_reads_from_a_line_or_a_line_and_why() {
        let g: Grant = serde_json::from_str(r#"{"passes":["ls"],"asks":[{"line":"rm -r x","why":"a folder"}]}"#).expect("a grant");
        assert_eq!((g.passes[0].line.as_str(), g.passes[0].why.as_str()), ("ls", ""));
        assert_eq!(g.asks[0].why, "a folder");
    }

    /// `fixtures/approval.json` holds each kind of card the screen draws.
    #[test]
    fn the_approval_fixture_has_every_kind_of_card() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/approval.json");
        let s = crate::source::fixture::load(&path).expect("approval.json reads");
        for kind in [CardKind::Approval, CardKind::Browser, CardKind::Tamper, CardKind::Question] {
            assert!(s.asks.cards.iter().any(|c| c.kind == kind), "a {kind:?} card");
        }
        assert!(s.asks.cards.iter().any(|c| c.choices.iter().filter(|x| x.widens).count() >= 2), "a card with several grants");
        assert!(s.asks.cards.iter().any(|c| c.grant.as_ref().is_some_and(|g| g.asks.iter().any(|e| !e.why.is_empty()))), "examples with a why");
    }
}
