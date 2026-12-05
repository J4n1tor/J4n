//! The panels: Waiting on you, Tasks, the Log, Terminal and Browser. Each is hidden until its button or key shows it; where a shown
//! panel goes (docked right, docked at the bottom, an overlay drawer, or not drawn) is the shell's layout function's call,
//! from the window's size. With none shown the chat has the whole width.

use super::Store;
use super::approval::{Card, CardKind};
use super::shell::ConnState;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// A panel, in the order a right dock stacks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Panel {
    Waiting,
    Tasks,
    Log,
    Browser,
    Terminal,
}

impl Panel {
    /// The right dock's order, top to bottom.
    pub const ALL: [Panel; 5] = [Panel::Waiting, Panel::Tasks, Panel::Log, Panel::Browser, Panel::Terminal];

    pub fn title(self) -> &'static str {
        match self {
            Panel::Waiting => "Waiting on you",
            Panel::Tasks => "Tasks",
            Panel::Log => "Log",
            Panel::Terminal => "Terminal",
            Panel::Browser => "Browser",
        }
    }

    pub fn by_name(name: &str) -> Option<Panel> {
        match name {
            "waiting" => Some(Panel::Waiting),
            "tasks" => Some(Panel::Tasks),
            "log" => Some(Panel::Log),
            "terminal" => Some(Panel::Terminal),
            "browser" => Some(Panel::Browser),
            _ => None,
        }
    }
}

/// The edge a panel docks to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dock {
    #[default]
    Right,
    Bottom,
}

/// One panel's remembered state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelState {
    /// Shown by its button or key. A shown panel the window has no room for stays shown here and is not drawn.
    pub shown: bool,
    pub side: Dock,
    /// Its part of a right dock's height, against the other shown panels'.
    pub share: f32,
    /// In its own window.
    pub out: bool,
    /// That window's size, kept for the next time.
    pub out_size: Option<(f32, f32)>,
}

impl Default for PanelState {
    fn default() -> PanelState {
        PanelState { shown: false, side: Dock::Right, share: 1.0, out: false, out_size: None }
    }
}

/// Every panel's state and the docks' sizes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Panels {
    pub waiting: PanelState,
    pub tasks: PanelState,
    pub log: PanelState,
    pub terminal: PanelState,
    pub browser: PanelState,
    /// The right dock's width and the bottom dock's height, as last dragged.
    pub right_w: f32,
    pub bottom_h: f32,
    /// The right dock's panel unfolded by a click when the dock is too short for every body.
    #[serde(skip)]
    pub unfold: Option<Panel>,
}

pub const RIGHT_W: f32 = 400.0;
pub const BOTTOM_H: f32 = 280.0;

impl Default for Panels {
    fn default() -> Panels {
        Panels {
            waiting: PanelState::default(),
            tasks: PanelState::default(),
            log: PanelState { side: Dock::Bottom, ..PanelState::default() },
            terminal: PanelState { side: Dock::Bottom, ..PanelState::default() },
            browser: PanelState::default(),
            right_w: RIGHT_W,
            bottom_h: BOTTOM_H,
            unfold: None,
        }
    }
}

impl Panels {
    pub fn get(&self, p: Panel) -> &PanelState {
        match p {
            Panel::Waiting => &self.waiting,
            Panel::Tasks => &self.tasks,
            Panel::Log => &self.log,
            Panel::Terminal => &self.terminal,
            Panel::Browser => &self.browser,
        }
    }

    pub fn get_mut(&mut self, p: Panel) -> &mut PanelState {
        match p {
            Panel::Waiting => &mut self.waiting,
            Panel::Tasks => &mut self.tasks,
            Panel::Log => &mut self.log,
            Panel::Terminal => &mut self.terminal,
            Panel::Browser => &mut self.browser,
        }
    }
}

/// What a panel's key does: the one rule for every panel key and button.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Not drawn: show it (docked, or as the drawer when it cannot dock) and give it the keys.
    Show,
    /// Drawn without the keys: give it the keys.
    Focus,
    /// Drawn with the keys: hide it, and the message box takes them.
    Hide,
}

pub fn step(drawn: bool, focused: bool) -> Step {
    match (drawn, focused) {
        (false, _) => Step::Show,
        (true, false) => Step::Focus,
        (true, true) => Step::Hide,
    }
}

/// The one-line notice a new card raises while Waiting on you is not drawn. It never takes the keys.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Notice {
    /// The newest card's ask, letter and words.
    pub ask: String,
    pub letter: char,
    pub words: String,
    pub risk: &'static str,
    /// How many new cards it stands for.
    pub new: usize,
    pub at_ms: u64,
}

/// How long the notice stays.
pub const NOTICE_MS: u64 = 8_000;
/// The Waiting button's count pulses this long after a new card.
pub const ATTENTION_MS: u64 = 1_200;

impl Notice {
    pub fn live(&self, now: u64) -> bool {
        now.saturating_sub(self.at_ms) < NOTICE_MS
    }
}

/// The notice for cards new to this run (`fresh`): none while J4n is not connected (the cards may be stale) or while
/// Waiting on you is drawn; several new cards show as `n new` with the newest.
pub fn notice_for(fresh: &[Card], connected: bool, waiting_drawn: bool, prev: Option<&Notice>, now: u64) -> Option<Notice> {
    let newest = fresh.last()?;
    if !connected || waiting_drawn {
        return None;
    }
    let before = prev.filter(|n| n.live(now)).map(|n| n.new).unwrap_or(0);
    let words = super::flat(&[newest.verb.as_str(), newest.target.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "));
    let risk = if newest.kind == CardKind::Question { "" } else { newest.risk.word() };
    Some(Notice { ask: newest.ask.clone(), letter: newest.letter, words, risk, new: before + fresh.len(), at_ms: now })
}

/// The panels' state that lives only for this run.
#[derive(Clone, Debug, Default)]
pub struct PanelsRun {
    /// The window's size as last drawn, so the model can ask the layout where a panel would go.
    pub win: (f32, f32),
    pub notice: Option<Notice>,
    /// Every ask seen in this run: a card is new once.
    pub seen: HashSet<String>,
    /// When the last new card came, for the Waiting count's pulse.
    pub attention_ms: u64,
}

impl Store {
    /// Whether J4n serves `topic` (a fixture serves every topic it does not name as unserved).
    pub fn serves(&self, topic: &str) -> bool {
        match self.shell.conn.state {
            ConnState::Fixture => !self.shell.unserved.iter().any(|t| t == topic),
            _ => self.shell.topics.iter().any(|t| t == topic),
        }
    }

    /// `p` is drawn: in the main window, or out in its own.
    pub fn in_sight(&self, p: Panel) -> bool {
        let st = self.ui.panels.get(p);
        (st.shown && st.out) || self.layout().drawn(p)
    }

    /// Whether J4n serves what panel `p` shows (the Terminal and Browser panels need their topics).
    pub fn served_panel(&self, p: Panel) -> bool {
        match p {
            Panel::Terminal => self.serves("term"),
            Panel::Browser => self.serves("browser"),
            _ => true,
        }
    }

    /// How wide panel `p` is drawn now, so a panel lays out its columns for its room: its window's, the right dock's, the
    /// drawer's, or its share of the bottom dock (the chat area's width, side by side). Not drawn: the right dock's.
    pub fn panel_w(&self, p: Panel) -> f32 {
        let st = self.ui.panels.get(p);
        if st.shown && st.out {
            return st.out_size.map_or(self.ui.panels.right_w, |(w, _)| w);
        }
        let l = self.layout();
        if l.bottom.contains(&p) {
            l.chat_w / l.bottom.len() as f32
        } else if l.drawer == Some(p) {
            l.drawer_w
        } else if l.right_w > 0.0 {
            l.right_w
        } else {
            self.ui.panels.right_w
        }
    }

    /// The layout of the window as last drawn.
    pub fn layout(&self) -> crate::shell::layout::Layout {
        let (w, h) = self.run.win;
        crate::shell::layout::of(self, w, h)
    }

    /// Where the chat and each panel are now, as J4n is told it (`layout`): a panel docked at the bottom or on the right, a drawer, out
    /// in its own window, or hidden.
    pub fn layout_said(&self) -> j4n_wire::Client {
        let l = self.layout();
        let panels = Panel::ALL
            .iter()
            .map(|&p| {
                let st = self.ui.panels.get(p);
                let place = if st.shown && st.out {
                    "window"
                } else if l.bottom.contains(&p) {
                    "bottom"
                } else if l.right.iter().any(|s| s.panel == p) {
                    "right"
                } else if l.drawer == Some(p) {
                    "drawer"
                } else {
                    "hidden"
                };
                let id = serde_json::to_value(p).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                j4n_wire::PanelAt { id, place: place.into(), open: place != "hidden" }
            })
            .collect();
        let chat = match (l.right_w > 0.0, l.bottom_h > 0.0) {
            (true, _) => "left",
            (false, true) => "top",
            (false, false) => "the whole window",
        };
        j4n_wire::Client::Layout { chat: if l.panes > 1 { format!("{chat}, split in two") } else { chat.into() }, panels }
    }

    /// The window as drawn now is `w` × `h`: kept for the layout the model asks, and a drawer whose panel docks now is closed,
    /// so a window that narrows again does not turn that dock into a drawer.
    pub fn fit_window(&mut self, w: f32, h: f32) {
        self.run.win = (w, h);
        if let Some(p) = self.ui.drawer
            && self.layout().docked(p)
        {
            self.ui.drawer = None;
        }
    }

    /// The rail, the bar or Alt+1, Alt+3, Alt+4: the group's first surface comes forward, and an open drawer closes.
    pub fn go(&mut self, group: super::Group) {
        self.ui.surface = group.surfaces()[0];
        self.ui.drawer = None;
    }

    /// Shows `p`: docked when the window has room, else as the drawer (one at a time; it swaps another).
    pub fn show_panel(&mut self, p: Panel) {
        self.ui.panels.get_mut(p).shown = true;
        self.ui.panels.get_mut(p).out = false;
        self.ui.drawer = None;
        if !self.layout().docked(p) {
            self.ui.drawer = Some(p);
        }
        if p == Panel::Waiting {
            self.run.notice = None;
        }
    }

    /// `p` is in its own window: shown, out of the docks and the drawer.
    pub fn popped_out(&mut self, p: Panel) {
        let st = self.ui.panels.get_mut(p);
        st.shown = true;
        st.out = true;
        if self.ui.drawer == Some(p) {
            self.ui.drawer = None;
        }
    }

    /// `p` comes back from its window into the main one, shown where it docks (or as the drawer).
    pub fn dock_back(&mut self, p: Panel) {
        self.ui.panels.get_mut(p).out = false;
        self.show_panel(p);
    }

    /// `p`'s window did not open: it stays shown, docked (a panel out with no window would be drawn nowhere).
    pub fn out_failed(&mut self, p: Panel) {
        self.ui.panels.get_mut(p).out = false;
    }

    /// `p`'s window was closed: the panel docks back hidden, so the next press shows it docked.
    pub fn out_closed(&mut self, p: Panel) {
        self.ui.panels.get_mut(p).out = false;
        self.hide_panel(p);
    }

    pub fn hide_panel(&mut self, p: Panel) {
        self.ui.panels.get_mut(p).shown = false;
        if self.ui.drawer == Some(p) {
            self.ui.drawer = None;
        }
        if p == Panel::Waiting {
            self.ui.card = None;
            self.ui.card_open = false;
            self.asks.sel = None;
        }
    }

    /// The card that Tab from the box or the terminal gives the keys to: the one in focus while it waits, else the first.
    pub fn tab_card(&self) -> Option<char> {
        let waits = |l: &char| self.asks.cards.iter().any(|c| c.letter == *l);
        self.ui.card.filter(waits).or_else(|| self.asks.cards.first().map(|c| c.letter))
    }

    /// Card `letter` takes the focus: Waiting on you shows first when it is not drawn, so the card's keys reach it.
    pub fn focus_card(&mut self, letter: char) {
        if !self.in_sight(Panel::Waiting) {
            self.show_panel(Panel::Waiting);
        }
        self.run.notice = None;
        self.ui.card = Some(letter);
        self.ui.card_open = false;
        self.ui.card_asked = self.ui.card_asked.wrapping_add(1);
        self.asks.sel = None;
    }

    /// New cards in an `asks` list: remembered, and announced by the notice when Waiting is not drawn. The notice goes
    /// when its card does.
    pub fn announce(&mut self, now: u64) {
        let fresh: Vec<Card> = self.asks.cards.iter().filter(|c| !self.run.seen.contains(&c.ask)).cloned().collect();
        self.run.seen.extend(fresh.iter().map(|c| c.ask.clone()));
        if let Some(n) = &self.run.notice
            && !self.asks.cards.iter().any(|c| c.ask == n.ask && !self.asks.sent.contains(&c.ask))
        {
            self.run.notice = None;
        }
        let connected = self.shell.conn.state == ConnState::Live;
        let drawn = self.in_sight(Panel::Waiting);
        if let Some(n) = notice_for(&fresh, connected, drawn, self.run.notice.as_ref(), now) {
            self.run.notice = Some(n);
            self.run.attention_ms = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(ask: &str, letter: char) -> Card {
        Card { ask: ask.into(), letter, verb: "Run".into(), target: "make test".into(), ..Card::default() }
    }

    /// The notice is one line: a shell line with a message of two paragraphs keeps its breaks as `⏎`, so the notice keeps
    /// its height and its width, and does not run over the chat's rows.
    #[test]
    fn the_notice_is_one_line() {
        let mut c = card("t8", 'A');
        c.target = "git commit -m \"Add a flag\n\nPrints it.\"".into();
        let n = notice_for(&[c], true, false, None, 1).expect("a notice");
        assert_eq!(n.words, "Run git commit -m \"Add a flag ⏎ Prints it.\"");
    }

    #[test]
    fn one_rule_for_every_panel_key() {
        assert_eq!(step(false, false), Step::Show);
        assert_eq!(step(false, true), Step::Show, "a handle left focused on a panel not drawn still shows it");
        assert_eq!(step(true, false), Step::Focus);
        assert_eq!(step(true, true), Step::Hide);
    }

    /// Tab on the card already in focus is still an ask: the card takes the keys back from the box or the terminal.
    #[test]
    fn asking_for_the_card_in_focus_again_counts() {
        let mut store = crate::model::Store::default();
        store.asks.cards = vec![card("a1", 'A')];
        store.focus_card('A');
        let first = store.ui.card_asked;
        store.focus_card('A');
        assert_eq!(store.ui.card, Some('A'));
        assert_ne!(store.ui.card_asked, first, "the same letter asked again");
    }

    /// Tab from the box gives the keys back to the card in focus, not to the first; to the first once that card is gone.
    #[test]
    fn tab_goes_back_to_the_card_in_focus() {
        let mut store = crate::model::Store::default();
        store.asks.cards = vec![card("a1", 'A'), card("a2", 'B')];
        assert_eq!(store.tab_card(), Some('A'), "none in focus: the first");
        store.focus_card('B');
        assert_eq!(store.tab_card(), Some('B'));
        store.asks.cards.remove(1);
        assert_eq!(store.tab_card(), Some('A'), "the card in focus went");
        store.asks.cards.clear();
        assert_eq!(store.tab_card(), None);
    }

    #[test]
    fn a_new_card_gives_a_notice_only_when_waiting_is_hidden_and_j4n_is_there() {
        let fresh = [card("a1", 'A')];
        let n = notice_for(&fresh, true, false, None, 1000).expect("hidden Waiting: a notice");
        assert_eq!((n.letter, n.words.as_str(), n.new), ('A', "Run make test", 1));
        assert_eq!(notice_for(&fresh, true, true, None, 1000), None, "Waiting drawn: no notice");
        assert_eq!(notice_for(&fresh, false, false, None, 1000), None, "not connected: no notice");
        assert_eq!(notice_for(&[], true, false, None, 1000), None, "nothing new: no notice");
    }

    #[test]
    fn several_new_cards_count_up_while_the_notice_lasts() {
        let first = notice_for(&[card("a1", 'A')], true, false, None, 1000);
        let second = notice_for(&[card("b1", 'B')], true, false, first.as_ref(), 2000).expect("a notice");
        assert_eq!((second.letter, second.new), ('B', 2));
        let late = notice_for(&[card("c1", 'C')], true, false, Some(&second), 2000 + NOTICE_MS).expect("a notice");
        assert_eq!(late.new, 1, "a notice that ran out is not counted on");
    }

    #[test]
    fn announce_remembers_each_card_once_and_drops_the_notice_with_its_card() {
        let mut s = Store::default();
        s.shell.conn.state = ConnState::Live;
        s.run.win = (1280.0, 800.0);
        s.asks.cards = vec![card("a1", 'A')];
        s.announce(1000);
        assert_eq!(s.run.notice.as_ref().map(|n| n.letter), Some('A'));
        s.run.notice = None;
        s.announce(1500);
        assert!(s.run.notice.is_none(), "a card is new once");
        s.asks.cards = vec![card("a1", 'A'), card("b1", 'B')];
        s.announce(2000);
        assert_eq!(s.run.notice.as_ref().map(|n| n.letter), Some('B'));
        s.asks.cards = vec![card("a1", 'A')];
        s.announce(2500);
        assert!(s.run.notice.is_none(), "B answered: its notice goes");
    }

    #[test]
    fn every_fixture_loads_and_the_panel_ones_show_their_panels() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures");
        for entry in std::fs::read_dir(&dir).expect("the fixtures folder") {
            let path = entry.expect("an entry").path();
            crate::source::fixture::load(&path).unwrap_or_else(|e| panic!("{e}"));
        }
        let agent = crate::source::fixture::load(&dir.join("termbrowser-agent.json")).expect("loads");
        assert!(agent.ui.panels.waiting.shown && agent.ui.panels.terminal.shown && agent.ui.panels.terminal.side == Dock::Bottom);
        let unserved = crate::source::fixture::load(&dir.join("panels-unserved.json")).expect("loads");
        assert!(!unserved.serves("term") && !unserved.serves("browser") && unserved.serves("tasks"));
    }

    #[test]
    fn a_drawer_that_docks_as_the_window_widens_does_not_come_back_as_it_narrows() {
        let mut s = Store::default();
        s.fit_window(800.0, 700.0);
        s.show_panel(Panel::Tasks);
        assert_eq!(s.ui.drawer, Some(Panel::Tasks));
        s.fit_window(1280.0, 800.0);
        assert!(s.ui.drawer.is_none() && s.layout().docked(Panel::Tasks));
        s.fit_window(800.0, 700.0);
        assert!(!s.layout().drawn(Panel::Tasks), "narrow again: not drawn, its button opens it");
    }

    #[test]
    fn a_panel_whose_window_does_not_open_is_drawn_docked() {
        let mut s = Store::default();
        s.fit_window(1280.0, 800.0);
        s.popped_out(Panel::Waiting);
        assert!(s.in_sight(Panel::Waiting) && !s.layout().drawn(Panel::Waiting), "out: in its window, not in the main one");
        s.out_failed(Panel::Waiting);
        assert!(s.ui.panels.waiting.shown && s.layout().drawn(Panel::Waiting), "no window: shown docked");
    }

    #[test]
    fn the_status_line_names_the_card_by_its_kind() {
        let busy = crate::model::shell::Busy { asks: 1, ..Default::default() };
        assert_eq!(busy.words(5_000, Some(('B', 0, CardKind::Question.word()))), "J4n waits on: question B");
        assert_eq!(busy.words(5_000, Some(('A', 0, CardKind::Approval.word()))), "J4n waits on: approval A");
    }

    #[test]
    fn go_brings_the_groups_first_surface_and_closes_the_drawer() {
        let mut s = Store::default();
        s.fit_window(860.0, 700.0);
        s.ui.surface = crate::model::Surface::Usage;
        s.show_panel(Panel::Tasks);
        assert_eq!(s.ui.drawer, Some(Panel::Tasks));
        s.go(crate::model::Group::Settings);
        assert_eq!((s.ui.surface, s.ui.drawer), (crate::model::Surface::Settings, None));
        assert!(s.ui.panels.tasks.shown, "the panel stays shown; its button opens it again");
        s.go(crate::model::Group::Connect);
        assert_eq!(s.ui.surface, crate::model::Surface::Connect);
    }

    #[test]
    fn a_card_shows_waiting_as_a_drawer_when_it_cannot_dock() {
        let mut s = Store::default();
        s.asks.cards = vec![card("a1", 'A')];
        s.run.win = (1280.0, 800.0);
        s.focus_card('A');
        assert!(s.ui.panels.waiting.shown && s.ui.drawer.is_none(), "wide: docked");
        let mut s = Store::default();
        s.asks.cards = vec![card("a1", 'A')];
        s.run.win = (800.0, 700.0);
        s.focus_card('A');
        assert_eq!(s.ui.drawer, Some(Panel::Waiting), "narrow: the drawer");
        s.hide_panel(Panel::Waiting);
        assert!(!s.ui.panels.waiting.shown && s.ui.drawer.is_none() && s.ui.card.is_none());
    }

    /// A panel out in its own window takes no room in the main one; docked back it is shown where it docks; its window
    /// closed, it is hidden and docks next time.
    #[test]
    fn a_panel_out_leaves_the_docks_and_comes_back() {
        let mut s = Store::default();
        s.run.win = (1280.0, 800.0);
        s.show_panel(Panel::Tasks);
        assert!(s.layout().docked(Panel::Tasks));
        s.popped_out(Panel::Tasks);
        assert!(!s.layout().drawn(Panel::Tasks) && s.layout().right.is_empty(), "out: the chat has the room");
        s.dock_back(Panel::Tasks);
        assert!(s.layout().docked(Panel::Tasks) && !s.ui.panels.tasks.out);
        s.popped_out(Panel::Tasks);
        assert!(s.in_sight(Panel::Tasks), "out: in sight, in its own window");
        // a card focused (a letter, Tab) while Waiting is out stays out: it does not dock back
        s.asks.cards = vec![card("a1", 'A')];
        s.popped_out(Panel::Waiting);
        s.focus_card('A');
        assert!(s.ui.panels.waiting.out && s.ui.card == Some('A'));
        s.out_closed(Panel::Tasks);
        assert!(!s.ui.panels.tasks.shown && !s.ui.panels.tasks.out);
        // narrow: popped out from the drawer, the drawer goes
        s.run.win = (800.0, 700.0);
        s.show_panel(Panel::Tasks);
        assert_eq!(s.ui.drawer, Some(Panel::Tasks));
        s.popped_out(Panel::Tasks);
        assert_eq!(s.ui.drawer, None);
    }

    /// J4n is told where each panel is: the Terminal docked at the bottom, Tasks on the right, the others hidden, the chat on the left.
    #[test]
    fn the_layout_said_names_each_panel_s_place() {
        let mut s = Store::default();
        s.run.win = (1280.0, 800.0);
        s.show_panel(Panel::Terminal);
        s.show_panel(Panel::Tasks);
        let j4n_wire::Client::Layout { chat, panels } = s.layout_said() else { panic!("a layout") };
        let places: Vec<(String, String, bool)> = panels.into_iter().map(|p| (p.id, p.place, p.open)).collect();
        assert_eq!(chat, "left");
        assert_eq!(
            places,
            [("waiting", "hidden", false), ("tasks", "right", true), ("log", "hidden", false), ("browser", "hidden", false), ("terminal", "bottom", true)].map(|(a, b, c)| (a.to_string(), b.to_string(), c))
        );
    }
}
