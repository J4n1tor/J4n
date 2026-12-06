//! Waiting on you (and the tamper card): one card per question, all one width.
//!
//! - Closed: letter, verb and target, risk word, age; 38 high.
//! - Focused (A–Z, a click): the 2 px `focus` ring while the panel has the keys, the place line and the choices (`Once 1 · Task 2 · No 0`) with `more Tab`.
//! - Open (Tab): 360 high, a 40 header, a scroll body (the line, what the grant passes, the pins, why, earlier lines) and a
//!   44 footer. Its choices are the scope switch: a key picks, ↵ or the same key again answers.
//!
//! A choice that widens what is allowed is never sent on one press: the first opens the card on it, which shows its rule; the
//! second press or ↵ sends it with `confirm`. 0 answers no at once. Answers go out as the `answer` action; a fixture
//! takes the card away instead.

use super::{Line, Registry, Slot};
use crate::model::approval::{Card, CardKind, Choice, Grant, Risk, Tamper};
use crate::model::panels::Panel;
use crate::model::{Mark, MarkKind, ModelLabel, Note, Store, Surface};
use crate::parts::{Grp, GrpItem, GrpTone, MONO_FONT, Press, age, appear, caps, kc, mark, model_label, one_line, place, r, scrollbar, sp, tag, ty, with_key};
use crate::shell::keys::BackToInput;
use crate::source::{Outbox, next_id};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Div, Entity, FocusHandle, HighlightStyle, InteractiveElement, IntoElement, KeyBinding,
    KeyDownEvent, ParentElement, Render, ScrollHandle, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Window, actions, div, point, px, ElementId,
};
use j4n_wire::Client;

actions!(waiting, [
    /// Esc on a card: an open card closes; a focused one lets go and the message box takes the keys.
    CloseCard
]);

const CARD_H: f32 = 38.0;
/// A card's line and its place line.
const LINE_H: f32 = 18.0;
const OPEN_H: f32 = 360.0;
const OPEN_HEAD_H: f32 = 40.0;
const OPEN_FOOT_H: f32 = 44.0;
/// The Waiting body's padding and the gap between cards.
const PAD: f32 = sp::S12;
const GAP: f32 = sp::S8;
/// The focus ring: 2 px, 1 px clear of the card's border.
const RING: f32 = 3.0;
/// ↑↓ in an open card's body.
const SCROLL_STEP: f32 = 48.0;

pub fn register(reg: &mut Registry, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    cx.bind_keys([KeyBinding::new("escape", CloseCard, Some("Waiting"))]);
    panel_views(reg, store, false, window, cx);
}

/// The Waiting panel's cards and its header's count, bound to `window`: the main one, or the panel's own (`own_window`).
pub fn panel_views(reg: &mut Registry, store: &Entity<Store>, own_window: bool, window: &mut Window, cx: &mut App) {
    let focus = cx.focus_handle();
    let cards = cx.new(|cx| Cards::new(store.clone(), focus.clone(), own_window, window, cx));
    reg.put_focus(Slot::Waiting, focus);
    reg.put(Slot::Waiting, cards);
    reg.put(
        Slot::WaitingHead,
        // No count when nothing waits: the body says so.
        Line::view(
            store,
            |s, th| div().text_size(px(ty::ROW)).text_color(th.t.text_muted).when(s.asks.total() > 0, |d| d.child(SharedString::from(s.asks.total().to_string()))),
            cx,
        ),
    );
}

/// `--screen approval[-open|-closed][:X[n]]`: the card focused by letter (the first without one), open or not, and the choice
/// with key `n` picked in it.
pub fn open_on(store: &mut Store, screen: &str) -> Result<(), String> {
    let (name, at) = screen.split_once(':').unwrap_or((screen, ""));
    let mut at = at.chars();
    let letter = at.next().map(|c| c.to_ascii_uppercase()).or_else(|| store.asks.cards.first().map(|c| c.letter));
    let sel = at.next().and_then(|c| c.to_digit(10)).map(|d| d as u8);
    if let Some(l) = letter.filter(|l| store.asks.by_letter(*l).is_none()) {
        return Err(format!("--screen {screen}: no waiting card {l}"));
    }
    store.show_panel(Panel::Waiting);
    let ui = &mut store.ui;
    ui.surface = Surface::Chat;
    match name {
        "approval-closed" => ui.card = None,
        "approval" | "approval-open" => {
            ui.card = letter;
            ui.card_open = name == "approval-open";
        }
        _ => return Err(format!("--screen {screen}: no such screen")),
    }
    let open = store.ui.card_open;
    store.asks.sel = sel.or_else(|| letter.filter(|_| open).and_then(|l| store.asks.by_letter(l)).and_then(Card::primary).map(|c| c.key));
    Ok(())
}

// --- What a key or a click does --------------------------------------------------------------------------------------------

/// The card the keys act on: the focused one.
fn target(s: &Store) -> Option<Card> {
    s.ui.card.and_then(|l| s.asks.by_letter(l)).cloned()
}

fn focus_card(store: &Entity<Store>, letter: char, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.focus_card(letter);
        cx.notify();
    });
}

/// Opens card `letter` on choice `sel`, or closes the open card.
fn set_open(store: &Entity<Store>, letter: Option<char>, sel: Option<u8>, cx: &mut App) {
    store.update(cx, |s, cx| {
        s.ui.card_open = letter.is_some();
        s.asks.sel = sel;
        if let Some(l) = letter {
            s.ui.card = Some(l);
        }
        cx.notify();
    });
}

/// What a key does on a card.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    /// The answer goes out; `confirm` for a choice that widens (its second press).
    Send { confirm: bool },
    /// The choice becomes the pick on screen: the open card's scope switch.
    Pick,
    /// The card opens on the choice: the first press of a choice that widens, which shows what it passes.
    Open,
    /// `See diff`: the tamper card opens or closes.
    Diff,
}

/// The confirm rule. `shown` is the pick on screen now (an open card's), never a pick left from a card that has since closed:
/// a choice that widens goes out only when its preview is in front of the operator.
fn act(choice: &Choice, open: bool, shown: Option<u8>) -> Act {
    let again = shown == Some(choice.key);
    if choice.id == "diff" {
        Act::Diff
    } else if choice.no || again || (!open && !choice.widens) {
        Act::Send { confirm: choice.widens }
    } else if open {
        Act::Pick
    } else {
        Act::Open
    }
}

/// The pick on screen for card `letter`: an open card's.
fn shown(s: &Store, letter: char) -> Option<u8> {
    s.asks.sel.filter(|_| s.ui.card == Some(letter) && s.ui.card_open)
}

/// Key `key` on card `card` (a number key, or a click on that choice). A sent card still answers: J4n may have refused it.
fn press(store: &Entity<Store>, card: &Card, key: u8, cx: &mut App) {
    let Some(choice) = card.choice(key).cloned() else { return };
    let s = store.read(cx);
    let open = s.ui.card_open && s.ui.card == Some(card.letter);
    match act(&choice, open, shown(s, card.letter)) {
        Act::Diff => set_open(store, (!open).then_some(card.letter), card.primary().map(|c| c.key), cx),
        Act::Send { confirm } => send(store, card, &choice, confirm, cx),
        Act::Pick => store.update(cx, |s, cx| {
            s.ui.card = Some(card.letter);
            s.asks.sel = Some(key);
            cx.notify();
        }),
        Act::Open => set_open(store, Some(card.letter), Some(key), cx),
    }
}

/// ↵: the pick on screen, or else the card's primary choice as if its key were pressed.
fn enter(store: &Entity<Store>, card: &Card, cx: &mut App) {
    let pick = shown(store.read(cx), card.letter).or_else(|| card.primary().map(|p| p.key));
    if let Some(key) = pick {
        press(store, card, key, cx);
    }
}

/// The answer: to J4n as `answer` when live (the card dims until J4n's next list drops it), else the fixture's card goes. The
/// next card waiting takes the focus.
fn send(store: &Entity<Store>, card: &Card, choice: &Choice, confirm: bool, cx: &mut App) {
    let outbox = cx.global::<Outbox>();
    let live = outbox.is_live();
    let gone = live && !outbox.send(Client::Answer { id: next_id(), ask: card.ask.clone(), reply: choice.reply(), confirm });
    store.update(cx, |s, cx| {
        let Some(at) = s.asks.cards.iter().position(|c| c.ask == card.ask) else { return };
        if gone {
            s.shell.note = Some(Note { text: format!("{}: not sent, the connection to J4n is gone", card.letter), bad: true });
            cx.notify();
            return;
        }
        if live {
            s.asks.sent.push(card.ask.clone());
        } else {
            s.asks.cards.remove(at);
            s.shell.note = Some(Note { text: format!("{}: {} (a fixture: nothing was sent)", card.letter, choice.label), bad: false });
        }
        let waiting = |c: &&Card| !s.asks.sent.contains(&c.ask);
        let next = s.asks.cards.iter().skip(at).find(waiting).or_else(|| s.asks.cards.iter().take(at).find(waiting)).map(|c| c.letter);
        s.ui.card = next;
        s.ui.card_open = false;
        s.asks.sel = None;
        cx.notify();
    });
}

/// Esc: an open card or a pending confirm closes; else the card lets go and the message box takes the keys.
fn close(store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    let s = store.read(cx);
    if s.ui.card_open || s.asks.sel.is_some() {
        set_open(store, None, None, cx);
        return;
    }
    store.update(cx, |s, cx| {
        s.ui.card = None;
        cx.notify();
    });
    window.dispatch_action(Box::new(BackToInput), cx);
}

/// The keys of a focused card: 1–9 and 0, ↵, Tab, ↑↓ and A–Z. True when the key was the card's.
fn on_key(store: &Entity<Store>, ev: &KeyDownEvent, scroll: &ScrollHandle, window: &mut Window, cx: &mut App) -> bool {
    let k = &ev.keystroke;
    if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
        return false;
    }
    let s = store.read(cx);
    let card = target(s);
    let open = s.ui.card_open && card.is_some();
    let first = s.asks.cards.first().map(|c| c.letter);
    let key = k.key.as_str();
    let one = (key.len() == 1).then(|| key.as_bytes()[0]);
    match (key, card) {
        ("tab", Some(c)) => {
            let to = (!open).then_some(c.letter);
            set_open(store, to, c.primary().map(|p| p.key), cx);
        }
        ("tab", None) => match first {
            Some(l) => focus_card(store, l, cx),
            None => return false,
        },
        ("up" | "down", Some(_)) if open => {
            let step = if key == "up" { SCROLL_STEP } else { -SCROLL_STEP };
            let max = f32::from(scroll.max_offset().height);
            let y = (f32::from(scroll.offset().y) + step).clamp(-max, 0.0);
            scroll.set_offset(point(px(0.0), px(y)));
            window.refresh();
        }
        ("enter", Some(c)) => enter(store, &c, cx),
        (_, Some(c)) if one.is_some_and(|b| b.is_ascii_digit()) => press(store, &c, one.unwrap_or(b'0') - b'0', cx),
        _ if one.is_some_and(|b| b.is_ascii_alphabetic()) => {
            let letter = (one.unwrap_or(b'a') as char).to_ascii_uppercase();
            if s.asks.by_letter(letter).is_none() {
                return false;
            }
            focus_card(store, letter, cx);
        }
        _ => return false,
    }
    true
}

// --- The cards ------------------------------------------------------------------------------------------------

struct Cards {
    store: Entity<Store>,
    focus: FocusHandle,
    /// The open card's body.
    scroll: ScrollHandle,
    /// The cards: the one that takes the focus or opens is scrolled into view, its footer and choices with it.
    list: ScrollHandle,
    /// The card focused and whether it was open, when last seen: a new card takes the keys and starts its body at the top.
    seen: (Option<char>, bool),
    /// The shell's count of asks for a card to take the keys, when last seen.
    asked: u32,
    /// The scrollbar is drawn from the last frame's measure: an open card asks for one more frame.
    measured: bool,
    /// Drawn in the panel's own window, not the main one. Only the window that draws the cards gives them the keys: a handle
    /// focused in a window that does not draw it leaves that window's keys with nothing.
    own_window: bool,
    _watch: Subscription,
}

impl Cards {
    fn new(store: Entity<Store>, focus: FocusHandle, own_window: bool, window: &mut Window, cx: &mut Context<Cards>) -> Cards {
        let s = store.read(cx);
        let seen = (s.ui.card, s.ui.card_open);
        let asked = s.ui.card_asked;
        let at = seen.0.and_then(|l| s.asks.cards.iter().position(|c| c.letter == l));
        // The shell also moves the focus (A–Z there) and closes a card (Esc in the message box), without knowing the pick: a
        // pick left from a card that closed is dropped here.
        let watch = cx.observe_in(&store, window, |this: &mut Cards, store, window, cx| {
            let s = store.read(cx);
            let now = (s.ui.card, s.ui.card_open);
            if s.asks.sel.is_some() && !s.ui.card_open {
                store.update(cx, |s, _| s.asks.sel = None);
            }
            if now != this.seen {
                this.measured = false;
                if let Some(ix) = now.0.and_then(|l| store.read(cx).asks.cards.iter().position(|c| c.letter == l)) {
                    this.list.scroll_to_item(ix);
                }
            }
            let asked = store.read(cx).ui.card_asked;
            if now.0 != this.seen.0 {
                this.scroll.set_offset(point(px(0.0), px(0.0)));
            }
            // A new card takes the keys, and so does the one in focus when Tab or its letter asks again (the keys went to
            // the terminal or the box in between).
            if (now.0 != this.seen.0 || asked != this.asked) && now.0.is_some() && waiting_out(&store, cx) == this.own_window {
                window.focus(&this.focus);
            }
            this.seen = now;
            this.asked = asked;
            cx.notify();
        });
        let list = ScrollHandle::new();
        if let Some(ix) = at {
            list.scroll_to_item(ix);
        }
        Cards { store, focus, scroll: ScrollHandle::new(), list, seen, asked, measured: false, own_window, _watch: watch }
    }
}

/// Whether Waiting on you is out in its own window.
fn waiting_out(store: &Entity<Store>, cx: &App) -> bool {
    let st = store.read(cx).ui.panels.get(Panel::Waiting);
    st.shown && st.out
}

impl Render for Cards {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Cards>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let now = crate::now_ms();
        // The ring says where the keys are: on the focused card only while this panel has them.
        let keys = self.focus.contains_focused(window, cx);
        let s = self.store.read(cx);
        let (focused, open, sel, more) = (s.ui.card, s.ui.card_open, s.asks.sel, s.asks.more);
        let cards: Vec<(Card, Look)> = s.asks.cards.iter().map(|c| (c.clone(), Look::of(s, c, &theme, now, keys))).collect();
        if open && !self.measured {
            self.measured = true;
            window.request_animation_frame();
        }
        // The panel's body: past its height the cards scroll.
        let root = div()
            .id("waiting-cards")
            .key_context("Waiting")
            .track_focus(&self.focus)
            .track_scroll(&self.list)
            .overflow_y_scroll()
            .size_full()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if on_key(&this.store, ev, &this.scroll, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &CloseCard, window, cx| close(&this.store, window, cx)))
            .flex()
            .flex_col()
            .gap(px(GAP))
            .p(px(PAD));
        if cards.is_empty() && more == 0 {
            return root.child(small(&theme.t, "Nothing waits on you."));
        }
        let store = &self.store;
        // A card fades in once, when it comes; it keeps its place as it is focused or opened.
        root.children(cards.into_iter().enumerate().map(|(n, (c, look))| {
            let card = match focused == Some(c.letter) {
                true if open => open_card(&look, &c, sel, &self.scroll, store),
                true => focused_card(&look, &c, store),
                false => closed_card(&look, &c, n, store),
            };
            appear(&theme, ElementId::Name(SharedString::from(format!("card-{}", c.ask))), div().flex_none().child(card))
        }))
        .when(more > 0, |d| d.child(small(&theme.t, format!("+{more} more, lettered as these are answered"))))
    }
}

/// What a card draws with besides its own data.
struct Look {
    theme: Theme,
    t: Tokens,
    now: u64,
    /// Answered and sent; J4n has not dropped it yet.
    sent: bool,
    /// Who asked: the card's own label, else its task's.
    by: ModelLabel,
    /// The task's goal.
    goal: String,
    /// The panel has the keys: the focused card draws its ring.
    keys: bool,
}

impl Look {
    fn of(s: &Store, c: &Card, theme: &Theme, now: u64, keys: bool) -> Look {
        let task = s.tasks.list.iter().find(|t| t.id == c.task);
        let by = if c.by.agent.is_empty() { task.map(|t| t.by.clone()).unwrap_or_default() } else { c.by.clone() };
        Look {
            theme: theme.clone(),
            t: theme.t,
            now,
            sent: s.asks.sent.contains(&c.ask),
            by,
            goal: task.map(|t| t.line().to_string()).unwrap_or_default(),
            keys,
        }
    }
}

/// A muted 12 px line.
fn small(t: &Tokens, text: impl Into<SharedString>) -> Div {
    div().text_size(px(ty::ROW)).text_color(t.text_muted).child(text.into())
}

/// The mono family at 12 px, nothing in it yet.
fn mono_box(t: &Tokens) -> Div {
    div().font_family(MONO_FONT).text_size(px(ty::ROW)).text_color(t.text)
}

fn mono(t: &Tokens, text: impl Into<SharedString>) -> Div {
    mono_box(t).child(text.into())
}

fn risk_colour(t: &Tokens, risk: Risk) -> gpui::Hsla {
    match risk {
        Risk::Low => t.risk_low,
        Risk::Mid => t.risk_mid,
        Risk::High => t.risk_high,
    }
}

/// Letter, verb, target (mono, muted), risk word, age: the closed card's line and the open card's header.
/// `whole`: a question is drawn whole, wrapping (the focused card); a closed card keeps it to its one line.
fn head(l: &Look, c: &Card, whole: bool) -> Div {
    let t = &l.t;
    let words = div()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .gap(px(sp::S6))
        .overflow_hidden()
        // a question of J4n's is read whole, wrapping, or cut with `…` on a closed card's one line; an approval's verb is one word or two
        .child(match (c.kind == CardKind::Question, whole) {
            (true, true) => div().flex_1().min_w(px(0.0)).child(SharedString::from(c.verb.clone())),
            (true, false) => one_line(c.verb.clone(), LINE_H).flex_1(),
            (false, _) => div().flex_none().whitespace_nowrap().child(SharedString::from(c.verb.clone())),
        })
        .when(!c.target.is_empty(), |d| d.child(one_line(c.target.clone(), LINE_H).flex_1().font_family(MONO_FONT).text_size(px(ty::ROW)).text_color(t.text_muted)));
    // J4n's own questions (which chat takes a line, a missing need) carry no time: no age is shown for them.
    let when = if l.sent { "sent".to_string() } else if c.asked_ms == 0 { String::new() } else { age(l.now.saturating_sub(c.asked_ms)) };
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .child(kc(t, c.letter.to_string()))
        .child(words)
        .when(c.kind != CardKind::Question, |d| d.child(div().flex_none().text_size(px(ty::CAPS)).text_color(risk_colour(t, c.risk)).child(c.risk.word())))
        .child(div().flex_none().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(when)))
}

/// The card's frame: `raised`, 1 px border (`border_strong` when focused), radius 8.
fn frame(t: &Tokens, focused: bool) -> Div {
    div().bg(t.raised).border_1().border_color(if focused { t.border_strong } else { t.border_subtle }).rounded(px(r::CARD)).text_size(px(ty::BODY))
}

/// The 2 px `focus` ring, 1 px clear of the card.
fn ring(t: &Tokens) -> Div {
    div().absolute().top(px(-RING)).left(px(-RING)).right(px(-RING)).bottom(px(-RING)).border_2().border_color(t.focus).rounded(px(r::CARD + RING))
}

fn closed_card(l: &Look, c: &Card, n: usize, store: &Entity<Store>) -> AnyElement {
    let (store, letter, hover) = (store.clone(), c.letter, l.t.border_strong);
    frame(&l.t, false)
        .id(("card", n))
        .flex()
        .flex_col()
        .justify_center()
        .h(px(CARD_H))
        .px(px(sp::S10))
        .when(l.sent, |d| d.opacity(0.45))
        .press_with(&l.t, move |st| st.border_color(hover))
        .child(head(l, c, false))
        .on_click(move |_, _, cx| focus_card(&store, letter, cx))
        .into_any_element()
}

/// The answers as a button group, 26 high. `sel` is the open card's pick (filled, its key `↵`);
/// without one the primary is filled. A tamper card that is not open adds `See diff Tab`.
fn choices(l: &Look, c: &Card, sel: Option<u8>, store: &Entity<Store>) -> Grp {
    let open = sel.is_some();
    let mut items: Vec<GrpItem> = c
        .answers()
        .map(|ch| {
            let on = if open { sel == Some(ch.key) } else { ch.primary };
            let tone = if on {
                GrpTone::On
            } else if ch.no {
                GrpTone::No
            } else if ch.widens {
                GrpTone::Wide
            } else {
                GrpTone::Plain
            };
            let key = if on && open { "↵".to_string() } else { ch.key.to_string() };
            GrpItem::new(ch.label.clone(), Some(&key), tone).detail(&ch.detail)
        })
        .collect();
    let keys: Vec<u8> = c.answers().map(|ch| ch.key).collect();
    if c.kind == CardKind::Tamper && !open {
        items.push(GrpItem::new("See diff", Some("Tab"), GrpTone::Plain));
    }
    let (store, card) = (store.clone(), c.clone());
    let grp = Grp::new(("choices", c.letter as usize), &l.t, items).on_pick(move |n, _, cx| {
        cx.stop_propagation();
        match keys.get(n) {
            Some(k) => press(&store, &card, *k, cx),
            None => set_open(&store, Some(card.letter), card.primary().map(|p| p.key), cx),
        }
    });
    grp.tall().fit()
}

/// Under the focused card's line: the place it widens, its chat and why it asks; a tamper's task, doer and what it removed.
fn place_line(l: &Look, c: &Card) -> Div {
    let t = &l.t;
    let row = div().flex().items_center().gap(px(sp::S6)).min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_size(px(ty::ROW));
    if let Some(tm) = &c.tamper {
        return row
            .when(!l.goal.is_empty(), |d| d.child(small(t, l.goal.clone())))
            .when(!l.by.agent.is_empty(), |d| d.child(model_label(t, &l.by)))
            .child(one_line(tamper_words(tm), LINE_H).flex_1().text_color(t.text_muted));
    }
    let words: Vec<&str> = [c.chat.as_str(), c.why.as_str()].into_iter().filter(|w| !w.is_empty()).collect();
    row.child(place(t, &c.place)).child(one_line(words.join(" · "), LINE_H).flex_1().text_color(t.text_muted))
}

fn tamper_words(tm: &Tamper) -> String {
    let mut w = Vec::new();
    if tm.asserts_removed > 0 {
        w.push(format!("{} asserts removed", tm.asserts_removed));
    }
    if tm.check_changed {
        w.push("the check changed".to_string());
    }
    w.join(" · ")
}

fn focused_card(l: &Look, c: &Card, store: &Entity<Store>) -> AnyElement {
    let t = &l.t;
    let (more_store, card) = (store.clone(), c.clone());
    let foot: AnyElement = if c.choices.is_empty() { small(t, "answered in the chat").into_any_element() } else { choices(l, c, None, store).into_any_element() };
    frame(t, true)
        .relative()
        .flex()
        .flex_col()
        .gap(px(sp::S8))
        .p(px(sp::S10))
        .when(l.sent, |d| d.opacity(0.45))
        .child(head(l, c, true))
        .child(div().flex().items_center().gap(px(sp::S8)).min_w(px(0.0)).child(place_line(l, c).flex_1()).when(c.kind != CardKind::Tamper, |d| {
            d.child(
                div()
                    .id(("more", c.letter as usize))
                    .flex_none()
                    .press(t)
                    .child(with_key(t, small(t, "more"), "Tab"))
                    .on_click(move |_, _, cx| set_open(&more_store, Some(card.letter), card.primary().map(|p| p.key), cx)),
            )
        }))
        .child(div().flex().flex_col().min_w(px(0.0)).child(foot))
        .when(l.keys, |d| d.child(ring(t)))
        .into_any_element()
}

fn open_card(l: &Look, c: &Card, sel: Option<u8>, scroll: &ScrollHandle, store: &Entity<Store>) -> AnyElement {
    let t = &l.t;
    let close_store = store.clone();
    let body = match &c.tamper {
        Some(tm) => tamper_body(l, c, tm),
        None => ask_body(l, c, c.grant.as_ref(), sel),
    };
    let pick = sel.or_else(|| c.primary().map(|p| p.key));
    let foot: AnyElement = if c.choices.is_empty() { small(t, "answered in the chat").into_any_element() } else { choices(l, c, pick, store).into_any_element() };
    frame(t, true)
        .relative()
        .flex()
        .flex_col()
        .h(px(OPEN_H))
        .when(l.sent, |d| d.opacity(0.45))
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .h(px(OPEN_HEAD_H))
                .px(px(sp::S10))
                .border_b_1()
                .border_color(t.border_subtle)
                .child(head(l, c, false).flex_1().min_w(px(0.0)))
                .child(
                    div()
                        .id(("close", c.letter as usize))
                        .flex_none()
                        .press(t)
                        .child(with_key(t, small(t, "close"), "Esc"))
                        .on_click(move |_, window, cx| close(&close_store, window, cx)),
                ),
        )
        .child(
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .child(
                    div()
                        .id(("ask-body", c.letter as usize))
                        .flex_1()
                        .min_w(px(0.0))
                        .overflow_y_scroll()
                        .track_scroll(scroll)
                        .child(div().flex().flex_col().gap(px(sp::S12)).p(px(sp::S10)).children(body)),
                )
                .child(scrollbar(t, scroll)),
        )
        .child(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .min_h(px(OPEN_FOOT_H))
                .py(px(sp::S6))
                .px(px(sp::S10))
                .border_t_1()
                .border_color(t.border_subtle)
                .overflow_hidden()
                .child(div().flex().flex_col().flex_1().min_w(px(0.0)).child(foot)),
        )
        .when(l.keys, |d| d.child(ring(t)))
        .into_any_element()
}

/// A section of an open card's body: its caps header and its rows, 4 apart.
fn section(t: &Tokens, title: &str, rows: impl IntoIterator<Item = AnyElement>) -> AnyElement {
    div().flex().flex_col().gap(px(sp::S4)).child(caps(t, title)).children(rows).into_any_element()
}

/// The line as it runs: mono on `ground`, its program in `accent`.
fn the_line(t: &Tokens, line: &str) -> AnyElement {
    let prog = line.find(char::is_whitespace).unwrap_or(line.len());
    let text = StyledText::new(line.to_string()).with_highlights([(0..prog, HighlightStyle { color: Some(t.accent), ..HighlightStyle::default() })]);
    mono_box(t).bg(t.ground).rounded(px(r::BUTTON)).px(px(sp::S8)).py(px(sp::S6)).child(text).into_any_element()
}

/// Who asked, from which chat, in which place.
fn meta(l: &Look, c: &Card) -> AnyElement {
    let t = &l.t;
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(sp::S6))
        .when(!l.by.agent.is_empty(), |d| d.child(model_label(t, &l.by)))
        .when(!c.chat.is_empty(), |d| d.child(small(t, c.chat.clone())))
        .child(place(t, &c.place))
        .into_any_element()
}

/// The approval's body: the line, who asked, what the grant passes, why it asked, the session's earlier lines.
fn ask_body(l: &Look, c: &Card, grant: Option<&Grant>, sel: Option<u8>) -> Vec<AnyElement> {
    let t = &l.t;
    let mut out = Vec::new();
    if !c.line.is_empty() {
        out.push(the_line(t, &c.line));
    }
    out.push(meta(l, c));
    if let Some(g) = grant {
        let widens = sel.and_then(|k| c.choice(k)).filter(|ch| ch.widens);
        let title = match widens {
            Some(ch) => format!("{} passes", ch.label),
            None => "A wider grant passes".to_string(),
        };
        let mut rows = vec![mono(t, g.rule.clone()).into_any_element()];
        if !g.axes.is_empty() {
            rows.push(div().flex().flex_wrap().gap(px(sp::S4)).pt(px(sp::S2)).children(g.axes.iter().map(|a| axis(t, &a.name, &a.value, a.level))).into_any_element());
        }
        let head = caps(t, &title).when(widens.is_some(), |d| d.text_color(t.warn));
        out.push(div().flex().flex_col().gap(px(sp::S4)).child(head).children(rows).into_any_element());
        if !g.passes.is_empty() || !g.asks.is_empty() {
            let ex = g.passes.iter().map(|e| (true, e)).chain(g.asks.iter().map(|e| (false, e)));
            out.push(section(t, "Examples", ex.map(|(pass, e)| example(t, pass, &e.line, &e.why))));
        }
        if !g.pins.is_empty() {
            out.push(section(
                t,
                "Pinned · a change asks again",
                g.pins.iter().map(|p| {
                    let hash: String = p.hash.chars().take(4).collect();
                    div()
                        .flex()
                        .items_center()
                        .gap(px(sp::S8))
                        .child(mono(t, p.file.clone()))
                        .child(mono(t, format!("{hash}…")).text_color(t.text_faint))
                        .when(!p.changed_by.is_empty(), |d| d.child(small(t, format!("changed by {}, {} ago", p.changed_by, p.changed_ago)).text_color(t.warn)))
                        .into_any_element()
                }),
            ));
        }
    }
    if !c.why.is_empty() {
        out.push(section(t, "Why it asked", [small(t, c.why.clone()).into_any_element()]));
    }
    if let Some(g) = grant.filter(|g| !g.earlier.is_empty()) {
        out.push(section(t, "Earlier lines that match", g.earlier.iter().map(|e| mono(t, e.clone()).text_color(t.text_muted).into_any_element())));
    }
    out
}

/// An axis tag, `place ≤ project`, in the shared word tag's measure; the axis's high steps in their risk colour.
fn axis(t: &Tokens, name: &str, value: &str, level: u8) -> Div {
    let colour = match level {
        0 | 1 => t.text_muted,
        2 => t.risk_mid,
        _ => t.risk_high,
    };
    tag(t, format!("{name} ≤ {value}"), None).text_color(colour)
}

/// `pass  compose up -d db` / `asks  compose up --build  runs code`.
fn example(t: &Tokens, pass: bool, line: &str, why: &str) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .text_size(px(ty::ROW))
        .child(div().flex_none().w(px(36.0)).text_color(if pass { t.ok } else { t.warn }).child(if pass { "pass" } else { "asks" }))
        .child(mono(t, line.to_string()).min_w(px(0.0)).truncate())
        .when(!why.is_empty(), |d| d.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(why.to_string()))))
        .into_any_element()
}

/// The tamper card's body: the task, who did it and where; the files; the diff; why it asked, with the mark.
fn tamper_body(l: &Look, c: &Card, tm: &Tamper) -> Vec<AnyElement> {
    let t = &l.t;
    let mut out = vec![
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(sp::S6))
            .when(!l.goal.is_empty(), |d| d.child(small(t, l.goal.clone()).text_color(t.text)))
            .when(!l.by.agent.is_empty(), |d| d.child(model_label(t, &l.by)))
            .child(place(t, &c.place))
            .into_any_element(),
        section(t, "Changed", tm.files.iter().map(|f| mono(t, f.clone()).into_any_element())),
    ];
    if !tm.diff.is_empty() {
        out.push(
            mono_box(t)
                .flex()
                .flex_col()
                .py(px(sp::S4))
                .bg(t.ground)
                .rounded(px(r::BUTTON))
                .children(tm.diff.iter().map(|line| {
                    let (fg, bg) = match line.as_bytes().first() {
                        Some(b'+') => (t.diff_add_fg, Some(t.diff_add_bg)),
                        Some(b'-') => (t.diff_del_fg, Some(t.diff_del_bg)),
                        _ => (t.text_muted, None),
                    };
                    div().px(px(sp::S8)).text_color(fg).when_some(bg, |d, bg| d.bg(bg)).child(SharedString::from(line.clone()))
                }))
                .into_any_element(),
        );
    }
    let tampered = Mark { kind: MarkKind::Tampered, detail: String::new() };
    out.push(section(t, "Why it asked", [div().flex().items_center().gap(px(sp::S6)).child(mark(&l.theme, &tampered)).child(small(t, c.why.clone())).into_any_element()]));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice(key: u8, widens: bool) -> Choice {
        Choice { id: format!("c{key}"), key, widens, no: key == 0, ..Choice::default() }
    }

    /// A choice that widens goes out only as the second press, with its preview on screen.
    #[test]
    fn a_widening_choice_needs_its_preview_on_screen() {
        let session = choice(3, true);
        assert_eq!(act(&session, false, None), Act::Open, "closed: the first press opens the preview");
        assert_eq!(act(&session, true, Some(1)), Act::Pick, "open on another pick: it becomes the pick");
        assert_eq!(act(&session, true, Some(3)), Act::Send { confirm: true }, "open on it: the second press sends");
        assert_eq!(act(&session, false, None), Act::Open, "a pick left from a closed card is not shown, so it opens again");
    }

    #[test]
    fn once_and_no_go_at_once() {
        assert_eq!(act(&choice(1, false), false, None), Act::Send { confirm: false });
        assert_eq!(act(&choice(0, false), true, Some(3)), Act::Send { confirm: false });
        assert_eq!(act(&choice(1, false), true, Some(3)), Act::Pick, "in an open card a key picks the scope");
    }

    #[test]
    fn a_pick_is_shown_only_in_an_open_card() {
        let mut s = Store::default();
        s.ui.card = Some('A');
        s.asks.sel = Some(3);
        assert_eq!(shown(&s, 'A'), None);
        s.ui.card_open = true;
        assert_eq!(shown(&s, 'A'), Some(3));
        assert_eq!(shown(&s, 'B'), None);
    }
}

