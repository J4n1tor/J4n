//! The window (Shell A2b): header 36 · rail 44 · main (tab strip 30 + surface) · side stack
//! 460 (Waiting on you, Terminal, Browser; each collapses to its header, the dividers drag) · status line 26. Under 900 wide one
//! surface with bars; from 1600 the main area splits into two chats.

pub mod keys;

use crate::model::{Group, RunState, SidePart, Store, Surface};
use crate::model::shell::ConnState;
use crate::parts::{Dot, UI_FONT, chip, place, r, sp, status_dot, ty, wordmark, with_key};
use crate::screens::{Pane, Registry, Slot};
use crate::theme::{Mode, Theme, ThemeExt, Tokens};
use gpui::{
    AnyElement, AnyView, App, AppContext, Context, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseMoveEvent, MouseUpEvent, ParentElement, Render, SharedString, StatefulInteractiveElement,
    Styled, Subscription, Window, deferred, div, prelude::FluentBuilder, px,
};
use keys::*;
use std::time::Duration;

/// Under this width the window is one surface with bars.
pub const NARROW: f32 = 900.0;
/// From this width the main area splits into two chats.
pub const WIDE: f32 = 1600.0;
const SIDE_W: f32 = 460.0;
const HEADER_H: f32 = 36.0;
const STATUS_H: f32 = 26.0;
const PART_HEAD_H: f32 = 30.0;
const BROWSER_LINE_H: f32 = 32.0;
const RAIL_W: f32 = 44.0;
const TAB_H: f32 = 30.0;
/// The rail's square per view group.
const RAIL_SQUARE: f32 = 20.0;
/// The narrow layout's bar of the first waiting card, under the header.
const CARD_BAR_H: f32 = 40.0;
/// The narrow layout's 3-cell bar: above the message box on a chat, above the status line elsewhere.
const NARROW_BAR_H: f32 = 28.0;
/// The Ctrl+K overlay: its width, its most height and its distance from the top.
const PALETTE_W: f32 = 640.0;
const PALETTE_MAX_H: f32 = 420.0;
const PALETTE_TOP: f32 = 80.0;

/// The three parts of the side stack.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Waiting,
    Terminal,
    Browser,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Divider {
    /// Between Waiting on you and the terminal.
    Waiting,
    /// Between the terminal and the browser.
    Browser,
}

struct Drag {
    which: Divider,
    start_y: f32,
    start_h: f32,
}

pub struct Shell {
    store: Entity<Store>,
    reg: Registry,
    focus: FocusHandle,
    drag: Option<Drag>,
    /// The surface in front, whether Ctrl+K was open and the narrow window's side part, as last seen: the keys move to a
    /// surface (or the terminal) when it comes forward.
    last: (Surface, bool, Option<SidePart>),
    _subs: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: Entity<Store>, reg: Registry, window: &mut Window, cx: &mut Context<Shell>) -> Shell {
        let focus = cx.focus_handle();
        let s = store.read(cx);
        let last = (s.ui.surface, s.ui.palette_open, s.ui.narrow_part);
        // The keys start where the window opens: Ctrl+K's field, or the surface in front.
        match last.1.then(|| reg.focus(Slot::Palette)).flatten() {
            Some(field) => window.focus(field),
            None => window.focus(front_focus(&reg, &focus, last.0, last.2)),
        }
        // A surface that comes forward (rail, tab, status line, a screen's own jump) or that Ctrl+K closes over takes the
        // keys, so its keys and the shell's work without a click first.
        let subs = vec![cx.observe_in(&store, window, |this: &mut Shell, store, window, cx| {
            let s = store.read(cx);
            let mut now = (s.ui.surface, s.ui.palette_open, s.ui.narrow_part);
            if now != this.last {
                // Another surface brought forward (Ctrl+K, a tab, a jump) takes the narrow window's place from the side part.
                if now.0 != this.last.0 && now.2.is_some() && now.2 == this.last.2 {
                    store.update(cx, |s, _| s.ui.narrow_part = None);
                    now.2 = None;
                }
                this.last = now;
                if !now.1 {
                    window.focus(front_focus(&this.reg, &this.focus, now.0, now.2));
                }
            }
            // The last card went (answered here or elsewhere) while it had the keys: Waiting is no longer drawn, and keys on a
            // view not drawn reach no element, Ctrl+K and Esc included. The surface in front takes them back.
            if store.read(cx).asks.cards.is_empty() && this.reg.focus(Slot::Waiting).is_some_and(|w| w.is_focused(window)) {
                store.update(cx, |s, _| s.ui.card = None);
                window.focus(front_focus(&this.reg, &this.focus, now.0, now.2));
            }
            cx.notify();
        })];
        // Live times tick: every second while anything shown is under a minute old, else once a minute.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |shell, cx| {
                    let now = crate::now_ms();
                    if (now / 1000).is_multiple_of(60) || shell.has_young(now, cx) {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        // A running dot pulses: the window is drawn again on a slow tick, and only while one was drawn (`parts::motion`).
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(crate::parts::PULSE_TICK).await;
                let Ok(()) = this.update(cx, |_, cx| {
                    if crate::parts::take_pulsing() {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        Shell { store, reg, focus, drag: None, last, _subs: subs }
    }

    /// The handle that takes the keys now: the narrow window's terminal when it is in front, else the surface's.
    fn front_focus(&self, cx: &App) -> &FocusHandle {
        let ui = &self.store.read(cx).ui;
        front_focus(&self.reg, &self.focus, ui.surface, ui.narrow_part)
    }

    fn has_young(&self, now: u64, cx: &App) -> bool {
        let s = self.store.read(cx);
        let young = |at: u64| at > 0 && now.saturating_sub(at) < 60_000;
        s.asks.cards.iter().any(|c| young(c.asked_ms))
            || s.shell.busy.taking.as_ref().is_some_and(|t| young(t.since_ms))
            || s.shell.busy.work.iter().any(|w| young(w.since_ms))
            || s.chats.list.iter().any(|c| c.live.as_ref().is_some_and(|l| young(l.since_ms)) || c.held.as_ref().is_some_and(|h| young(h.since_ms)))
    }

    fn ui<R>(&self, cx: &mut Context<Shell>, f: impl FnOnce(&mut Store) -> R) -> R {
        self.store.update(cx, |s, cx| {
            let r = f(s);
            cx.notify();
            r
        })
    }

    fn tab(&mut self, n: usize, cx: &mut Context<Shell>) {
        self.ui(cx, |s| {
            s.ui.narrow_part = None;
            let group = s.ui.surface.group();
            if group == Group::Chats {
                let count = s.chats.open(&s.ui.closed).count();
                if n < count {
                    s.ui.tab = n;
                }
            } else if let Some(surface) = group.surfaces().get(n) {
                s.ui.surface = *surface;
            }
        });
    }

    fn theme_change(&mut self, cx: &mut Context<Shell>, f: impl FnOnce(&mut Theme)) {
        f(cx.global_mut::<Theme>());
        cx.notify();
    }

    fn on_letter(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Shell>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        // Tab that no surface took (the message box types a letter, so this is its road to the cards): the first card
        // waiting takes the keys, and its digits and A–Z work from there.
        if k.key == "tab" && !m.shift {
            if let Some(letter) = self.store.read(cx).asks.cards.first().map(|c| c.letter) {
                self.ui(cx, |s| {
                    s.ui.card = Some(letter);
                    s.ui.card_open = false;
                    s.ui.side.waiting_open = true;
                });
                cx.stop_propagation();
            }
            return;
        }
        if k.key.chars().count() != 1 {
            return;
        }
        let Some(letter) = k.key.chars().next().filter(char::is_ascii_alphabetic) else { return };
        let letter = letter.to_ascii_uppercase();
        let known = self.store.read(cx).asks.cards.iter().any(|c| c.letter == letter);
        if known {
            self.ui(cx, |s| {
                s.ui.card = Some(letter);
                s.ui.card_open = false;
                s.ui.side.waiting_open = true;
            });
            cx.stop_propagation();
        }
    }

    fn drag_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Shell>) {
        let Some(drag) = &self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let dy = f32::from(ev.position.y) - drag.start_y;
        let (which, start) = (drag.which, drag.start_h);
        self.ui(cx, |s| match which {
            Divider::Waiting => s.ui.side.waiting_h = (start + dy).clamp(60.0, 900.0),
            Divider::Browser => s.ui.side.browser_h = (start - dy).clamp(60.0, 900.0),
        });
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let width = f32::from(window.viewport_size().width);
        let narrow = width < NARROW;
        let wide = width >= WIDE;
        let s = self.store.read(cx).clone_view();

        let body: AnyElement = if narrow {
            match s.narrow_part {
                Some(part) => self.narrow_side(part, &t, cx).into_any_element(),
                None => self.surface_area(&s, &t, false, true, cx),
            }
        } else {
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .child(self.rail(&s, &t, cx))
                .child(self.surface_area(&s, &t, wide, false, cx))
                .child(self.side(&s, &t, cx))
                .into_any_element()
        };

        let mut root = div()
            .key_context("Shell")
            .track_focus(&self.focus)
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .bg(t.ground)
            .text_color(t.text)
            .font_family(UI_FONT)
            .text_size(px(ty::BODY))
            .on_key_down(cx.listener(Self::on_letter))
            .on_mouse_move(cx.listener(Self::drag_move))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _: &MouseUpEvent, _, _| this.drag = None))
            .on_action(cx.listener(|this, _: &OpenPalette, window, cx| {
                let open = this.ui(cx, |s| {
                    s.ui.palette_open = !s.ui.palette_open;
                    s.ui.palette_open
                });
                let palette = if open { this.reg.focus(Slot::Palette) } else { None };
                window.focus(palette.unwrap_or_else(|| this.front_focus(cx)));
            }))
            .on_action(cx.listener(|this, _: &PickPlace, window, cx| {
                // The picker opens in the pane whose message box has the keys: a split's right pane, else the left.
                let right = this.reg.focus(Slot::Chat(Pane::Right)).is_some_and(|f| f.contains_focused(window, cx));
                this.ui(cx, |s| {
                    s.ui.place_open = !s.ui.place_open;
                    s.ui.place_right = right;
                })
            }))
            .on_action(cx.listener(|this, _: &Tab1, _, cx| this.tab(0, cx)))
            .on_action(cx.listener(|this, _: &Tab2, _, cx| this.tab(1, cx)))
            .on_action(cx.listener(|this, _: &Tab3, _, cx| this.tab(2, cx)))
            .on_action(cx.listener(|this, _: &Tab4, _, cx| this.tab(3, cx)))
            .on_action(cx.listener(|this, _: &Tab5, _, cx| this.tab(4, cx)))
            .on_action(cx.listener(|this, _: &Tab6, _, cx| this.tab(5, cx)))
            .on_action(cx.listener(|this, _: &Tab7, _, cx| this.tab(6, cx)))
            .on_action(cx.listener(|this, _: &Tab8, _, cx| this.tab(7, cx)))
            .on_action(cx.listener(|this, _: &Tab9, _, cx| this.tab(8, cx)))
            .on_action(cx.listener(|this, _: &CloseTab, _, cx| {
                this.ui(cx, |s| {
                    if s.ui.surface != Surface::Chat {
                        return;
                    }
                    let id = s.chats.open(&s.ui.closed).nth(s.ui.tab).map(|c| c.id.clone());
                    if let Some(id) = id {
                        s.ui.closed.push(id);
                    }
                    let count = s.chats.open(&s.ui.closed).count();
                    s.ui.tab = s.ui.tab.min(count.saturating_sub(1));
                })
            }))
            .on_action(cx.listener(|this, _: &SplitView, _, cx| this.ui(cx, |s| s.ui.split = !s.ui.split)))
            .on_action(cx.listener(move |this, _: &BrowserWindow, _, cx| {
                // The browser window is J4n's own (a window per account, run by the core); this J4n opens none yet, so Ctrl+B
                // brings the browser link forward: the narrow window's part, or the side stack's link opened.
                this.ui(cx, |s| {
                    if narrow {
                        s.ui.narrow_part = if s.ui.narrow_part == Some(SidePart::Browser) { None } else { Some(SidePart::Browser) };
                    } else {
                        s.ui.side.browser_open = true;
                    }
                    s.shell.note = Some(crate::model::Note { text: "J4n opens no browser window yet: the link shows what it does".into(), bad: false });
                })
            }))
            .on_action(cx.listener(move |this, _: &ToggleTerminal, window, cx| {
                // Narrow: the terminal in place of the surface; else its part of the side stack. Shown, it takes the keys.
                let shown = this.ui(cx, |s| {
                    if narrow {
                        s.ui.narrow_part = if s.ui.narrow_part == Some(SidePart::Terminal) { None } else { Some(SidePart::Terminal) };
                        s.ui.narrow_part.is_some()
                    } else {
                        s.ui.side.term_open = !s.ui.side.term_open;
                        s.ui.side.term_open
                    }
                });
                match this.reg.focus(Slot::Terminal).filter(|_| shown) {
                    Some(term) => window.focus(term),
                    None => window.focus(this.front_focus(cx)),
                }
            }))
            .on_action(cx.listener(|this, _: &BackToInput, window, cx| {
                this.ui(cx, |s| {
                    s.ui.palette_open = false;
                    s.ui.place_open = false;
                    s.ui.card_open = false;
                    s.ui.narrow_part = None;
                });
                window.focus(this.front_focus(cx));
            }))
            .on_action(cx.listener(|this, _: &NextPalette, _, cx| this.theme_change(cx, |th| th.set(th.palette.next(), th.mode))))
            .on_action(cx.listener(|this, _: &ToggleMode, _, cx| {
                this.theme_change(cx, |th| th.set(th.palette, if th.mode == Mode::Dark { Mode::Light } else { Mode::Dark }))
            }))
            .on_action(cx.listener(|this, _: &ToggleMotion, _, cx| this.theme_change(cx, |th| th.motion = !th.motion)))
            .on_action(|_: &Quit, _: &mut Window, cx: &mut App| cx.quit())
            .child(self.header(&s, &t, narrow, window.scale_factor()));
        if narrow && !s.cards.is_empty()
            && let Some(bar) = self.reg.view(Slot::WaitingBar)
        {
            root = root.child(
                div().flex().items_center().h(px(CARD_BAR_H)).px(px(sp::S12)).bg(t.raised).border_l_2().border_b_1().border_color(t.warn).child(div().flex_1().min_w(px(0.0)).child(bar)),
            );
        }
        root = root.child(body);
        // On a chat the bar sits above the message box (the chat draws it); elsewhere above the status line.
        if narrow && (s.surface != Surface::Chat || s.narrow_part.is_some()) {
            root = root.child(narrow_bar(&self.store, self.store.read(cx), &t));
        }
        root = root.child(self.status(&s, &t, cx));
        if s.palette_open
            && let Some(palette) = self.reg.view(Slot::Palette)
        {
            root = root.child(self.overlay(&t, palette, cx));
        }
        root
    }
}

/// The part of the store the shell draws, copied out so the render does not hold the store.
struct View {
    chats: Vec<TabView>,
    places: usize,
    surface: Surface,
    tab: usize,
    split_tab: usize,
    split: bool,
    palette_open: bool,
    side: crate::model::Side,
    cards: Vec<char>,
    /// Every open question, with those past Z.
    asks: usize,
    running: usize,
    waits: String,
    conn: ConnState,
    why: String,
    note: Option<crate::model::Note>,
    accounts: Vec<(String, f32)>,
    narrow_part: Option<SidePart>,
}

/// A chat's tab.
struct TabView {
    title: String,
    state: RunState,
    waiting: u32,
    place: crate::model::Place,
}

impl Store {
    fn clone_view(&self) -> View {
        let open: Vec<_> =
            self.chats.open(&self.ui.closed).map(|c| TabView { title: c.title.clone(), state: c.state, waiting: c.waiting, place: c.place.clone() }).collect();
        let mut places: Vec<&str> = self.chats.list.iter().map(|c| c.place.label.as_str()).filter(|l| !l.is_empty()).collect();
        places.sort_unstable();
        places.dedup();
        let first = self.asks.cards.first().map(|c| (c.letter, c.asked_ms));
        View {
            places: places.len(),
            chats: open,
            surface: self.ui.surface,
            tab: self.ui.tab,
            split_tab: self.ui.split_tab,
            split: self.ui.split,
            palette_open: self.ui.palette_open,
            side: self.ui.side.clone(),
            cards: self.asks.cards.iter().map(|c| c.letter).collect(),
            asks: self.asks.total(),
            running: self.running(),
            waits: self.shell.busy.words(crate::now_ms(), first),
            conn: self.shell.conn.state,
            why: self.shell.conn.why.clone(),
            note: self.shell.note.clone(),
            accounts: self.usage.accounts.iter().filter(|a| !a.no_reading).map(|a| (a.name.clone(), a.window_pct)).collect(),
            narrow_part: self.ui.narrow_part,
        }
    }

    /// How many tasks run (cooling ones too), or what `busy` says works when it says more.
    fn running(&self) -> usize {
        self.tasks.list.iter().filter(|t| t.state.runs()).count().max(self.shell.busy.work.len())
    }

    /// The narrow bar's terminal cell: its place and how its last command stands.
    fn term_line(&self) -> String {
        self.term
            .blocks
            .last()
            .map(|b| {
                let state = match (b.held, b.exit) {
                    (Some(letter), _) => format!("waits on you · {letter}"),
                    (None, Some(e)) => format!("exit {e}"),
                    (None, None) => "running".into(),
                };
                format!("{} · {state}", self.term.place.label)
            })
            .unwrap_or_default()
    }
}

impl Shell {
    fn header(&self, s: &View, t: &Tokens, narrow: bool, scale: f32) -> impl IntoElement {
        let bar = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S12))
            .h(px(HEADER_H))
            .px(px(sp::S12))
            .bg(t.sunken)
            .border_b_1()
            .border_color(t.border_subtle)
            .child(wordmark(t, ty::TITLE, scale));
        let muted = |text: String| div().text_size(px(ty::ROW)).text_color(t.text_muted).whitespace_nowrap().child(SharedString::from(text));
        if narrow {
            let mut bar = bar;
            if let Some(chat) = s.chats.get(s.tab) {
                bar = bar.child(div().whitespace_nowrap().child(SharedString::from(chat.title.clone())));
                if !chat.place.label.is_empty() {
                    bar = bar.child(place(t, &chat.place));
                }
            }
            return bar.child(div().flex_1()).child(with_key(t, muted("chats".into()), "Ctrl+K"));
        }
        let usage = s.accounts.iter().map(|(name, pct)| format!("{name} 5h {pct:.0}%")).collect::<Vec<_>>().join(" · ");
        bar.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(format!("{} · {}", count(s.chats.len(), "chat"), count(s.places, "place")))))
            .child(div().flex_1())
            .child(muted(usage))
            .child(with_key(t, muted("go".into()), "Ctrl+K"))
    }

    fn rail(&self, s: &View, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let current = s.surface.group();
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap(px(sp::S12))
            .pt(px(sp::S12))
            .w(px(RAIL_W))
            .bg(t.sunken)
            .border_r_1()
            .border_color(t.border_subtle)
            .children(Group::ALL.into_iter().map(|g| {
                let on = g == current;
                // A plain square: the group's name shows on hover, and its tabs name it once it is open.
                div()
                    .id(("rail", g as usize))
                    .size(px(RAIL_SQUARE))
                    .rounded(px(r::TAG))
                    .cursor_pointer()
                    .bg(if on { t.selection } else { t.raised })
                    .border_1()
                    .border_color(if on { t.accent } else { t.raised })
                    .hover(move |st| st.border_color(t.border_strong))
                    .tooltip(move |_, cx| cx.new(|_| Tip(g.title())).into())
                    .on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |s| s.ui.surface = g.surfaces()[0])))
            }))
    }

    /// `split`: the main area is drawn split now, so the second chat's tab is marked.
    fn tab_strip(&self, s: &View, t: &Tokens, split: bool, cx: &mut Context<Shell>) -> AnyElement {
        let strip = div().id("tabs").flex().flex_none().items_end().h(px(TAB_H)).border_b_1().border_color(t.border_subtle).overflow_x_scroll();
        let tab = |id: (&'static str, usize), on: bool, second: bool| {
            div()
                .id(id)
                .flex()
                .flex_none()
                .items_center()
                .gap(px(sp::S6))
                .h_full()
                .px(px(sp::S10))
                .cursor_pointer()
                .whitespace_nowrap()
                .text_color(if on || second { t.text } else { t.text_muted })
                .border_b_2()
                .border_color(if on { t.accent } else if second { t.border_strong } else { t.ground.opacity(0.0) })
        };
        if s.surface.group() != Group::Chats {
            let group = s.surface.group();
            return strip
                .children(group.surfaces().iter().enumerate().map(|(n, surface)| {
                    let surface = *surface;
                    tab(("tab", n), surface == s.surface, false)
                        .child(SharedString::from(surface.title()))
                        .on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |st| st.ui.surface = surface)))
                }))
                .into_any_element();
        }
        let theme = cx.theme().clone();
        strip
            .children(s.chats.iter().enumerate().map(|(n, chat)| {
                let dot = if chat.waiting > 0 { Dot::NeedsYou } else { Dot::of(chat.state) };
                let mut el = tab(("tab", n), n == s.tab, split && n == s.split_tab)
                    .child(status_dot(&theme, ("tab-dot", n), dot, 6.0))
                    .child(SharedString::from(chat.title.clone()));
                if !chat.place.label.is_empty() {
                    el = el.child(place(t, &chat.place));
                }
                el.on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |st| st.ui.tab = n)))
            }))
            .into_any_element()
    }

    /// The main area: the tab strip and the surface (two chats when split). A narrow window is one surface: no tab strip, as
    /// the header names the chat and Ctrl+K lists the others.
    fn surface_area(&self, s: &View, t: &Tokens, wide: bool, narrow: bool, cx: &mut Context<Shell>) -> AnyElement {
        let slot = slot_of(s.surface);
        let pane = |view: Option<AnyView>| div().flex().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0)).bg(t.ground).children(view);
        let split = wide && s.split && s.surface == Surface::Chat && s.chats.len() > 1 && s.split_tab != s.tab;
        let surface: AnyElement = if split {
            // Two chats side by side, split by a 1 px line.
            div()
                .flex()
                .flex_1()
                .min_h(px(0.0))
                .gap(px(1.0))
                .bg(t.border_subtle)
                .child(pane(self.reg.view(Slot::Chat(Pane::Left))))
                .child(pane(self.reg.view(Slot::Chat(Pane::Right))))
                .into_any_element()
        } else {
            pane(self.reg.view(slot)).into_any_element()
        };
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .when(!narrow, |d| d.child(self.tab_strip(s, t, split, cx)))
            .child(surface)
            .into_any_element()
    }

    /// A narrow window's terminal or browser link in place of the surface: its header (name, the part's own head, `back Esc`)
    /// over its body.
    fn narrow_side(&self, part: SidePart, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let (title, head, body) = match part {
            SidePart::Terminal => ("Terminal", Slot::TerminalHead, Slot::Terminal),
            SidePart::Browser => ("Browser", Slot::BrowserHead, Slot::Browser),
        };
        // A focused terminal keeps Esc for itself: its way back is the prefix, then Esc.
        let keys = if part == SidePart::Terminal { "Ctrl+Space Esc" } else { "Esc" };
        let back = div()
            .id("narrow-back")
            .flex_none()
            .cursor_pointer()
            .child(with_key(t, div().text_size(px(ty::ROW)).text_color(t.text_muted).child("back"), keys))
            .on_click(cx.listener(|this, _, _, cx| this.ui(cx, |s| s.ui.narrow_part = None)));
        div()
            .flex()
            .flex_col()
            .flex_1()
            .min_h(px(0.0))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(sp::S10))
                    .h(px(PART_HEAD_H))
                    .px(px(sp::S12))
                    .border_b_1()
                    .border_color(t.border_subtle)
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().flex_1().min_w(px(0.0)).overflow_hidden().children(self.reg.view(head)))
                    .child(back),
            )
            .child(
                div()
                    .id("narrow-part")
                    .flex_1()
                    .min_h(px(0.0))
                    .when(part == SidePart::Terminal, |d| d.overflow_hidden().bg(t.sunken))
                    .when(part == SidePart::Browser, |d| d.overflow_y_scroll())
                    .children(self.reg.view(body)),
            )
    }

    /// A side part's header (30 px; the collapsed browser's line 32): its name, the screen's head view, a click that folds it.
    fn part_head(&self, part: Part, side: &crate::model::Side, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let (id, title, slot, open) = match part {
            Part::Waiting => ("head-waiting", "Waiting on you", Slot::WaitingHead, side.waiting_open),
            Part::Terminal => ("head-term", "Terminal", Slot::TerminalHead, side.term_open),
            Part::Browser => ("head-browser", "Browser", Slot::BrowserHead, side.browser_open),
        };
        let h = if part == Part::Browser && !open { BROWSER_LINE_H } else { PART_HEAD_H };
        let head = self.reg.view(slot);
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S10))
            .h(px(h))
            .px(px(sp::S12))
            .cursor_pointer()
            .border_b_1()
            .border_color(if open { t.border_subtle } else { t.ground.opacity(0.0) })
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(title))
            .child(div().flex_1().min_w(px(0.0)).overflow_hidden().children(head))
            .child(div().flex_none().text_size(px(ty::CAPS)).text_color(t.text_faint).child(if open { "▾" } else { "▸" }))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.ui(cx, |s| {
                    let side = &mut s.ui.side;
                    match part {
                        Part::Waiting => side.waiting_open = !side.waiting_open,
                        Part::Terminal => side.term_open = !side.term_open,
                        Part::Browser => side.browser_open = !side.browser_open,
                    }
                })
            }))
    }

    fn divider(&self, which: Divider, start_h: f32, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let id = if which == Divider::Waiting { "div-waiting" } else { "div-browser" };
        div()
            .id(id)
            .flex_none()
            .h(px(5.0))
            .my(px(-2.0))
            .cursor_row_resize()
            .child(div().mt(px(2.0)).h(px(1.0)).bg(t.border_subtle))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, ev: &gpui::MouseDownEvent, _, cx| {
                    this.drag = Some(Drag { which, start_y: f32::from(ev.position.y), start_h });
                    cx.stop_propagation();
                }),
            )
    }

    fn side(&self, s: &View, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let side = &s.side;
        let mut stack = div().flex().flex_col().flex_none().w(px(SIDE_W)).bg(t.ground).border_l_1().border_color(t.border_subtle);

        stack = stack.child(self.part_head(Part::Waiting, side, t, cx));
        // The cards size the part, up to the dragged height (they scroll past it); with none it is its header alone.
        if side.waiting_open && s.asks > 0 {
            stack = stack
                .child(div().id("waiting-body").flex_none().children(self.reg.view(Slot::Waiting)))
                .child(self.divider(Divider::Waiting, side.waiting_h, t, cx));
        }

        stack = stack.child(self.part_head(Part::Terminal, side, t, cx));
        if side.term_open {
            stack = stack.child(div().id("term-body").flex_1().min_h(px(0.0)).overflow_hidden().bg(t.sunken).children(self.reg.view(Slot::Terminal)));
        } else {
            stack = stack.child(div().flex_1());
        }

        if side.browser_open {
            stack = stack.child(self.divider(Divider::Browser, side.browser_h, t, cx));
        }
        stack = stack.child(div().border_t_1().border_color(t.border_subtle).child(self.part_head(Part::Browser, side, t, cx)));
        if side.browser_open {
            stack = stack.child(div().id("browser-body").flex_none().h(px(side.browser_h)).overflow_y_scroll().children(self.reg.view(Slot::Browser)));
        }
        stack
    }

    fn status(&self, s: &View, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let link = |id: &'static str, text: &'static str, to: Surface| {
            div()
                .id(id)
                .cursor_pointer()
                .text_color(t.text_muted)
                .hover(move |st| st.text_color(t.text))
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |st| st.ui.surface = to)))
        };
        let right: (String, gpui::Hsla) = match s.conn {
            ConnState::NoServer | ConnState::Ended => (s.why.clone(), t.error),
            ConnState::Connecting => ("connecting…".into(), t.text_faint),
            _ => match &s.note {
                Some(n) if n.bad => (n.text.clone(), t.error),
                _ if !s.waits.is_empty() => (s.waits.clone(), t.text_muted),
                Some(n) => (n.text.clone(), t.text_muted),
                None => (String::new(), t.text_muted),
            },
        };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S12))
            .h(px(STATUS_H))
            .px(px(sp::S12))
            .bg(t.sunken)
            .border_t_1()
            .border_color(t.border_subtle)
            .text_size(px(ty::ROW))
            .whitespace_nowrap()
            .child(
                div()
                    .flex()
                    .gap(px(sp::S4))
                    .child(div().text_color(t.running).child(SharedString::from(format!("{} running", s.running))))
                    .child(div().text_color(t.text_faint).child("·"))
                    .child(div().text_color(if s.asks == 0 { t.text_muted } else { t.warn }).child(SharedString::from(format!("{} wait on you", s.asks)))),
            )
            .child(link("go-tasks", "Tasks ▸", Surface::Tasks))
            .child(link("go-log", "Log ▸", Surface::Log))
            .when(s.conn == ConnState::Fixture, |el| el.child(chip(t, "fixture", false)))
            .child(div().flex_1())
            .child(div().min_w(px(0.0)).overflow_hidden().text_color(right.1).child(SharedString::from(right.0)))
    }

    /// Ctrl+K: 640 wide, centred, 80 from the top, above everything; a click outside closes it.
    fn overlay(&self, t: &Tokens, palette: AnyView, cx: &mut Context<Shell>) -> impl IntoElement {
        deferred(
            div()
                .id("overlay")
                .absolute()
                .inset_0()
                .flex()
                .justify_center()
                // The box is as high as what it holds, up to its most.
                .items_start()
                .pt(px(PALETTE_TOP))
                .bg(t.sunken.opacity(0.5))
                .occlude()
                .on_click(cx.listener(|this, _, _, cx| this.ui(cx, |s| s.ui.palette_open = false)))
                .child(
                    div()
                        .id("palette")
                        .w(px(PALETTE_W))
                        .max_h(px(PALETTE_MAX_H))
                        .overflow_hidden()
                        .bg(t.overlay)
                        .border_1()
                        .border_color(t.border_strong)
                        .rounded(px(r::CARD))
                        .shadow_lg()
                        .on_click(|_, _, cx| cx.stop_propagation())
                        .child(palette),
                ),
        )
        .with_priority(1)
    }
}

/// The handle that takes the keys when `surface` is in front: the surface's own, the chat's message box on the chat, else
/// the shell's, so the shell's keys still work on a surface that takes none. A handle of a view not drawn would leave the
/// keys on no element, and every key would go dead. A narrow window's terminal, when in front, takes them instead.
fn front_focus<'a>(reg: &'a Registry, shell: &'a FocusHandle, surface: Surface, narrow_part: Option<SidePart>) -> &'a FocusHandle {
    let slot = if narrow_part == Some(SidePart::Terminal) { Slot::Terminal } else { slot_of(surface) };
    reg.focus(slot).unwrap_or(shell)
}

/// The narrow window's 3-cell bar (the side stack as a bar): Terminal and Browser bring their part forward in place
/// of the surface (again: back), Tasks goes to the tasks. Drawn above the message box on a chat, above the status line
/// elsewhere.
pub fn narrow_bar(store: &Entity<Store>, s: &Store, t: &Tokens) -> gpui::Div {
    let part = s.ui.narrow_part;
    let cell = |id: &'static str, name: &'static str, text: String, colour, on: bool| {
        div()
            .id(id)
            .flex()
            .flex_1()
            .min_w(px(0.0))
            .items_center()
            .gap(px(sp::S6))
            .px(px(sp::S10))
            .cursor_pointer()
            .text_size(px(ty::ROW))
            .whitespace_nowrap()
            .overflow_hidden()
            .when(on, |d| d.bg(t.selection))
            .hover(|d| d.bg(t.selection))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(crate::parts::one_line(text, NARROW_BAR_H).flex_1().text_color(colour))
    };
    let flip = |want: SidePart| {
        let store = store.clone();
        move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
            store.update(cx, |s, cx| {
                s.ui.narrow_part = if s.ui.narrow_part == Some(want) { None } else { Some(want) };
                cx.notify();
            })
        }
    };
    let tasks = store.clone();
    div()
        .flex()
        .flex_none()
        .h(px(NARROW_BAR_H))
        .bg(t.sunken)
        .border_t_1()
        .border_b_1()
        .border_color(t.border_subtle)
        .child(cell("bar-term", "Terminal", s.term_line(), t.text_muted, part == Some(SidePart::Terminal)).border_r_1().border_color(t.border_subtle).on_click(flip(SidePart::Terminal)))
        .child(cell("bar-browser", "Browser", s.browser.acting.clone(), t.running, part == Some(SidePart::Browser)).border_r_1().border_color(t.border_subtle).on_click(flip(SidePart::Browser)))
        .child(cell("bar-tasks", "Tasks", format!("{} running", s.running()), t.text_muted, part.is_none() && s.ui.surface.group() == Group::Tasks).on_click(
            move |_, _, cx| {
                tasks.update(cx, |s, cx| {
                    s.ui.narrow_part = None;
                    s.ui.surface = Surface::Tasks;
                    cx.notify();
                })
            },
        ))
}

/// The slot a surface is drawn in.
fn slot_of(surface: Surface) -> Slot {
    match surface {
        Surface::Chat => Slot::Chat(Pane::Left),
        Surface::Tasks => Slot::Tasks,
        Surface::Log => Slot::Log,
        Surface::Settings => Slot::Settings,
        Surface::Usage => Slot::Usage,
        Surface::Connect => Slot::Connect,
        Surface::Packs => Slot::Packs,
        Surface::FirstRun => Slot::FirstRun,
    }
}

/// A rail square's name on hover.
struct Tip(&'static str);

impl Render for Tip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Tip>) -> impl IntoElement {
        let t = cx.theme().t;
        div()
            .px(px(sp::S8))
            .py(px(sp::S4))
            .bg(t.overlay)
            .border_1()
            .border_color(t.border_strong)
            .rounded(px(r::BUTTON))
            .font_family(UI_FONT)
            .text_size(px(ty::ROW))
            .text_color(t.text)
            .child(self.0)
    }
}

/// `1 chat`, `5 chats`.
fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}
