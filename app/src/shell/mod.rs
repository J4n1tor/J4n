//! The window: header 36 · the rail (64 with names from 1024 wide, 44 of icons from 604) · the chat area (tab strip 30 +
//! surface, two chats when split) · the panels · under 604 a bar of the same items, 44 high · status line 26. Waiting on you,
//! Tasks, the Log, Terminal and Browser are panels, hidden until their button in the status line or their key shows them; where a shown panel goes is [`layout::place`]'s call. With none shown the chat has the
//! whole width.

pub mod keys;
mod menu;
pub mod layout;
pub mod window;

use crate::model::panels::{ATTENTION_MS, BOTTOM_H, Dock, Notice, Panel, RIGHT_W, Step, step};
use crate::model::shell::ConnState;
use crate::model::{Group, Note, RunState, Store, Surface};
use crate::icons::Icon;
use crate::parts::{
    BLINK_MS, Count, DockMotion, Dot, OPEN_MS, Press, STATUS_ICON, UI_FONT, appear, attention, badge, chip, empty_state, icon, kc, nav_item, one_line, place, r, sp,
    status_dot, ty, wordmark, with_key,
};
use crate::remember::{self, Look, Remembered};
use crate::screens::{Pane, Registry, Slot};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::{
    Animation, AnimationExt, AnyElement, AnyView, App, AppContext, Context, Div, ElementId, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement, Render, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Subscription, Window, deferred, div, prelude::FluentBuilder, px,
};
use keys::*;
use layout::{BAR_H, HEADER_H, Layout, Nav, PANEL_HEAD_H, STATUS_H, Stacked};
use std::path::PathBuf;
use std::time::Duration;

const TAB_H: f32 = 30.0;
/// How many panels there are: each has its handle, its side, whether it is out and whether it has the keys.
const PANELS: usize = Panel::ALL.len();
/// The Ctrl+K overlay: its width, its most height and its distance from the top.
const PALETTE_W: f32 = 640.0;
const PALETTE_MAX_H: f32 = 420.0;
const PALETTE_TOP: f32 = 80.0;
/// A status-line button: 20 high in the 26 px line.
const BUTTON_H: f32 = 20.0;
/// The hit strip on a dock's inner edge and between stacked panels.
const EDGE: f32 = 5.0;
/// What Ctrl+Alt+arrows add to or take from the focused panel's dock.
const GROW: f32 = 40.0;
/// The notice's most width, its height (a row of text and key hints with room above and below) and its gap above the status
/// line.
const NOTICE_W: f32 = 420.0;
const NOTICE_H: f32 = 28.0;
const NOTICE_GAP: f32 = 6.0;
/// The message box's band at the foot of a chat: the box (its 24 line and 8 above and below) and the 16 under it.
const BOX_BAND: f32 = crate::parts::INPUT_H + 2.0 * sp::S8 + sp::S16;
/// A status-line note goes after this long, an error after twice as long.
const NOTE_MS: u64 = 6_000;
/// A chat tab's room: its padding, dot and gaps; a title's character, about; a place chip's frame and character; the most
/// and the least it takes.
const TAB_PAD: f32 = 40.0;
const TAB_CHAR_W: f32 = 7.2;
const TAB_PLACE_PAD: f32 = 30.0;
const TAB_PLACE_CHAR_W: f32 = 6.6;
const TAB_MAX: f32 = 300.0;
const TAB_MIN: f32 = 72.0;
const TAB_LINE_H: f32 = 18.0;
/// A cut title keeps at least this much: a letter or two and the `…`.
const TAB_TITLE_MIN: f32 = 24.0;
const NOTE_BAD_MS: u64 = 12_000;
/// The layout is written this long after its last change.
const REMEMBER_AFTER_MS: u64 = 500;

/// What a drag on a dock's edge or between two stacked panels resizes.
#[derive(Clone, Copy)]
enum Edge {
    Right,
    Bottom,
    /// Between two panels of the right dock: the upper one's body and the lower one's, as drawn when the drag began.
    Between(Panel, Panel, f32, f32),
}

struct Drag {
    edge: Edge,
    /// The pointer's x (right dock) or y (the others) when the drag began.
    from: f32,
    /// The dock's size when the drag began.
    size: f32,
}

/// Where the layout is remembered, and what was written last. None on a fixture.
pub struct Keep {
    path: PathBuf,
    /// The look the file held. A look given by a flag wins for the run and is written only once it is changed here.
    file_look: Option<Look>,
    start_look: Look,
    written: Option<Remembered>,
    /// What waits to be written: only a change to it starts the wait again, so a stream of updates does not hold it back.
    pending: Option<Remembered>,
    /// Counts the changes: a write waits a moment and goes only if no change came after it.
    changes: u64,
}

impl Keep {
    pub fn new(path: PathBuf, file_look: Option<Look>, start_look: Look) -> Keep {
        Keep { path, file_look, start_look, written: None, pending: None, changes: 0 }
    }

    fn now(&self, s: &Store, theme: &Theme) -> Remembered {
        let look = Look::kept(Look::of(theme), &self.start_look, self.file_look.as_ref());
        Remembered::of(&s.ui.panels, s.ui.split, look, remember::TaskChips { done: s.tasks.view.done, helpers: s.tasks.view.helpers })
    }
}

pub struct Shell {
    store: Entity<Store>,
    reg: Registry,
    focus: FocusHandle,
    /// Each panel's own handle, on the panel's frame: it holds the keys when nothing in the panel takes them (a topic not
    /// served), and it tells whether the keys are in the panel at all.
    panel_focus: [FocusHandle; PANELS],
    drag: Option<Drag>,
    /// The surface in front and whether Ctrl+K was open, as last seen: the keys move to a surface when it comes forward.
    last: (Surface, bool),
    keep: Option<Keep>,
    /// The docks and the drawer as they open and shut.
    right_motion: DockMotion,
    bottom_motion: DockMotion,
    drawer_motion: DockMotion,
    /// The status-line note shown and since when, so it goes on time.
    note_seen: Option<(Note, u64)>,
    /// How many cards there were at the store's last change.
    cards_seen: usize,
    /// The model menu's find field.
    menu_find: Entity<crate::parts::TextField>,
    _subs: Vec<Subscription>,
}

impl Shell {
    pub fn new(store: Entity<Store>, reg: Registry, mut keep: Option<Keep>, window: &mut Window, cx: &mut Context<Shell>) -> Shell {
        let focus = cx.focus_handle();
        let panel_focus = std::array::from_fn(|_| cx.focus_handle());
        let s = store.read(cx);
        let last = (s.ui.surface, s.ui.palette_open);
        // The keys start where the window opens: Ctrl+K's field, a card focused at start (`--screen approval:A`, as a card
        // focused later takes them), or the surface in front. Other panels shown at start do not take them.
        let card = (s.ui.card.is_some() && s.ui.panels.get(Panel::Waiting).shown).then(|| reg.focus(Slot::Waiting)).flatten();
        match last.1.then(|| reg.focus(Slot::Palette)).flatten().or(card) {
            Some(field) => window.focus(field),
            None => window.focus(front_focus(&reg, &focus, last.0)),
        }
        // A surface that comes forward (rail, tab, status line, a screen's own jump) or that Ctrl+K closes over takes the
        // keys, so its keys and the shell's work without a click first.
        let mut subs = vec![cx.observe_in(&store, window, |this: &mut Shell, store, window, cx| {
            let s = store.read(cx);
            let now = (s.ui.surface, s.ui.palette_open);
            // A note goes at the next surface change, unless it came with that change.
            let note = s.shell.note.clone();
            let fresh = note.as_ref() != this.note_seen.as_ref().map(|(n, _)| n);
            if fresh {
                this.note_seen = note.clone().map(|n| (n, crate::now_ms()));
            } else if note.is_some() && now.0 != this.last.0 {
                store.update(cx, |s, _| s.shell.note = None);
                this.note_seen = None;
            }
            if now != this.last {
                this.last = now;
                if !now.1 {
                    window.focus(front_focus(&this.reg, &this.focus, now.0));
                }
            }
            // The last card went (answered here or elsewhere) while it had the keys: the panel stays with its empty line, and
            // the message box takes the keys back. Only that change moves them: an empty Waiting shown by its key keeps them.
            let cards = store.read(cx).asks.cards.len();
            let last_went = this.cards_seen > 0 && cards == 0;
            this.cards_seen = cards;
            if last_went && this.reg.focus(Slot::Waiting).is_some_and(|w| w.is_focused(window)) {
                store.update(cx, |s, _| s.ui.card = None);
                window.focus(front_focus(&this.reg, &this.focus, now.0));
            }
            this.remember_later(cx);
            cx.notify();
        })];
        subs.push(cx.observe_global::<Theme>(|this: &mut Shell, cx| this.remember_later(cx)));
        subs.push(cx.on_app_quit(|this: &mut Shell, cx| {
            this.remember_now(cx);
            async {}
        }));
        // The compositor's close removes the window, and the shell with it, before the app quits: the layout is written first.
        let me = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            me.update(cx, |shell, cx| shell.remember_now(cx)).ok();
            true
        });
        if let Some(keep) = &mut keep {
            keep.written = Some(keep.now(store.read(cx), cx.global::<Theme>()));
        }
        // Live times tick: every second while anything shown is under a minute old, else once a minute.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |shell, cx| {
                    let now = crate::now_ms();
                    shell.expire_note(now, cx);
                    if (now / 1000).is_multiple_of(60) || shell.has_young(now, cx) {
                        cx.notify();
                        window::redraw_out(cx);
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        // A running dot or a new card's count pulses: the windows are drawn again on a slow tick, and only while one was
        // drawn (`parts::motion`). The panels' own windows draw on these ticks too, so the flag one of them set is not lost.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(crate::parts::PULSE_TICK).await;
                let Ok(()) = this.update(cx, |_, cx| {
                    if crate::parts::take_pulsing() {
                        cx.notify();
                        window::redraw_out(cx);
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        // A focused field's caret blinks: the window is drawn again at each half period, and only while a caret was drawn.
        cx.spawn(async move |this, cx| {
            loop {
                let wait = BLINK_MS - crate::now_ms() % BLINK_MS + 5;
                cx.background_executor().timer(Duration::from_millis(wait)).await;
                let Ok(()) = this.update(cx, |_, cx| {
                    if crate::parts::take_blinking() {
                        cx.notify();
                        window::redraw_out(cx);
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        let menu_find = cx.new(|cx| crate::parts::TextField::new("find a model or a login", cx));
        subs.push(cx.observe(&menu_find, |_, _, cx| cx.notify()));
        Shell {
            store,
            reg,
            focus,
            panel_focus,
            drag: None,
            last,
            keep,
            right_motion: DockMotion::default(),
            bottom_motion: DockMotion::default(),
            drawer_motion: DockMotion::default(),
            note_seen: None,
            cards_seen: 0,
            menu_find,
            _subs: subs,
        }
    }

    /// The store the window draws, for the windows a panel opens in.
    pub fn store(&self) -> Entity<Store> {
        self.store.clone()
    }

    /// A change to what is remembered: written a moment after the last one.
    fn remember_later(&mut self, cx: &mut Context<Shell>) {
        let Some(keep) = &mut self.keep else { return };
        let now = keep.now(self.store.read(cx), cx.global::<Theme>());
        if keep.written.as_ref() == Some(&now) {
            keep.pending = None;
            return;
        }
        if keep.pending.as_ref() == Some(&now) {
            return;
        }
        keep.pending = Some(now);
        keep.changes += 1;
        let at = keep.changes;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(REMEMBER_AFTER_MS)).await;
            this.update(cx, |shell, cx| {
                if shell.keep.as_ref().is_some_and(|k| k.changes == at) {
                    shell.remember_now(cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn remember_now(&mut self, cx: &mut Context<Shell>) {
        let Some(keep) = &mut self.keep else { return };
        let now = keep.now(self.store.read(cx), cx.global::<Theme>());
        if keep.written.as_ref() == Some(&now) {
            return;
        }
        match remember::write(&keep.path, &now) {
            Ok(()) => {
                keep.written = Some(now);
                keep.pending = None;
            }
            // What failed stays pending: the note shown is a change of its own, and must not start the wait again.
            Err(e) => {
                keep.pending = Some(now);
                let text = format!("the layout was not saved: {e}");
                self.store.update(cx, |s, cx| {
                    s.shell.note = Some(Note { text, bad: true });
                    cx.notify();
                });
            }
        }
    }

    /// A status-line note goes after 6 s, an error after 12 s.
    fn expire_note(&mut self, now: u64, cx: &mut Context<Shell>) {
        let note = self.store.read(cx).shell.note.clone();
        match (&note, &self.note_seen) {
            (None, _) => self.note_seen = None,
            (Some(n), Some((seen, at))) if n == seen => {
                if now.saturating_sub(*at) >= if n.bad { NOTE_BAD_MS } else { NOTE_MS } {
                    self.note_seen = None;
                    self.store.update(cx, |s, cx| {
                        s.shell.note = None;
                        cx.notify();
                    });
                }
            }
            (Some(n), _) => self.note_seen = Some((n.clone(), now)),
        }
    }

    /// The handle that takes the keys now: the surface's.
    fn front_focus(&self, cx: &App) -> &FocusHandle {
        front_focus(&self.reg, &self.focus, self.store.read(cx).ui.surface)
    }

    fn has_young(&self, now: u64, cx: &App) -> bool {
        let s = self.store.read(cx);
        let young = |at: u64| at > 0 && now.saturating_sub(at) < 60_000;
        // A notice is drawn again once after it runs out, so it goes on time.
        let notice = s.run.notice.as_ref().is_some_and(|n| now.saturating_sub(n.at_ms) < crate::model::panels::NOTICE_MS + 1_500);
        let log_shown = s.in_sight(Panel::Log);
        notice
            || s.asks.cards.iter().any(|c| young(c.asked_ms))
            || s.tasks.list.iter().any(|t| t.state.runs() && young(t.started_ms))
            || (log_shown && s.log.events.iter().rev().take(200).any(|e| young(e.at_ms)))
            || s.chats.list.iter().any(|c| c.turns.last().is_some_and(|t| matches!(t.state, RunState::Running | RunState::Waiting) && young(t.at_ms)))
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
            let group = s.ui.surface.group();
            if group == Group::Chats {
                let count = s.chats.open(&s.ui.closed).count();
                if n < count {
                    s.ui.front(n);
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

    /// The handle a shown panel gives the keys to: its view's own, else the panel frame's (which drops what is typed).
    fn panel_inner(&self, p: Panel, cx: &App) -> &FocusHandle {
        let s = self.store.read(cx);
        let slot = match p {
            Panel::Waiting => Some(Slot::Waiting),
            Panel::Tasks => Some(Slot::Tasks),
            Panel::Log => Some(Slot::Log),
            Panel::Terminal if s.serves("term") => Some(Slot::Terminal),
            _ => None,
        };
        slot.and_then(|slot| self.reg.focus(slot)).unwrap_or(&self.panel_focus[p as usize])
    }

    fn panel_focused(&self, p: Panel, window: &Window, cx: &App) -> bool {
        self.panel_focus[p as usize].contains_focused(window, cx)
    }

    /// A panel's key (`by_key`) or its button. Keys follow one rule: hidden → shown with the keys; shown without them → the
    /// keys; shown with them → hidden, and the message box takes them. A button shows or hides.
    fn toggle(&mut self, p: Panel, by_key: bool, window: &mut Window, cx: &mut Context<Shell>) {
        // A panel out in its own window: its key or its button brings it back docked, with the keys.
        if self.store.read(cx).ui.panels.get(p).out {
            self.ui(cx, |s| s.dock_back(p));
            window.focus(self.panel_inner(p, cx));
            return;
        }
        let drawn = self.store.read(cx).layout().drawn(p);
        let focused = self.panel_focused(p, window, cx);
        let act = if by_key { step(drawn, focused) } else if drawn { Step::Hide } else { Step::Show };
        match act {
            Step::Show => {
                self.ui(cx, |s| s.show_panel(p));
                window.focus(self.panel_inner(p, cx));
            }
            Step::Focus => window.focus(self.panel_inner(p, cx)),
            Step::Hide => {
                // The keys leave first: a handle whose view is no longer drawn would leave every key dead.
                if focused {
                    window.focus(self.front_focus(cx));
                }
                self.ui(cx, |s| s.hide_panel(p));
            }
        }
    }

    /// Ctrl+Shift+O: the panel with the keys (else the drawer's) goes out to its own window; the keys go back to the message
    /// box first, as its view leaves this window.
    fn pop_out_focused(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        let p = Panel::ALL.into_iter().find(|p| self.panel_focused(*p, window, cx)).or(self.store.read(cx).ui.drawer);
        let Some(p) = p else { return };
        window.focus(self.front_focus(cx));
        window::pop_out(&self.store, p, cx);
    }

    /// The drawer closes (Esc, a click outside it): the panel stays shown, and the keys go back to the message box.
    fn close_drawer(&mut self, window: &mut Window, cx: &mut Context<Shell>) {
        let Some(p) = self.store.read(cx).ui.drawer else { return };
        if self.panel_focused(p, window, cx) {
            window.focus(self.front_focus(cx));
        }
        self.ui(cx, |s| s.ui.drawer = None);
    }

    /// Ctrl+Alt+arrows: the dock of the panel with the keys grows or shrinks by 40.
    fn grow(&mut self, dx: f32, dy: f32, window: &mut Window, cx: &mut Context<Shell>) {
        let Some(p) = Panel::ALL.into_iter().find(|p| self.panel_focused(*p, window, cx)) else { return };
        let lay = self.store.read(cx).layout();
        let (w, h) = self.store.read(cx).run.win;
        if lay.right.iter().any(|st| st.panel == p) && dx != 0.0 {
            self.ui(cx, |s| s.ui.panels.right_w = (lay.right_w + dx).clamp(layout::RIGHT_MIN, layout::right_max(w)));
        } else if lay.bottom.contains(&p) && dy != 0.0 {
            self.ui(cx, |s| s.ui.panels.bottom_h = (lay.bottom_h + dy).clamp(layout::BOTTOM_MIN, layout::bottom_max(w, h)));
        }
    }

    fn on_letter(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<Shell>) {
        let k = &ev.keystroke;
        let m = k.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        // Tab that no surface took (the message box types a letter, so this is its road to the cards), or a card's letter:
        // that card takes the keys, Waiting on you shown first if it was hidden. Tab goes to the card in focus, else the first.
        let letter = if k.key == "tab" && !m.shift {
            self.store.read(cx).tab_card()
        } else if k.key.chars().count() == 1 {
            k.key.chars().next().filter(char::is_ascii_alphabetic).map(|c| c.to_ascii_uppercase()).filter(|l| self.store.read(cx).asks.cards.iter().any(|c| c.letter == *l))
        } else {
            None
        };
        if let Some(letter) = letter {
            self.ui(cx, |s| s.focus_card(letter));
            cx.stop_propagation();
        }
    }

    fn drag_move(&mut self, ev: &MouseMoveEvent, _window: &mut Window, cx: &mut Context<Shell>) {
        let Some(drag) = &self.drag else { return };
        if ev.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        let (edge, from, size) = (drag.edge, drag.from, drag.size);
        let (x, y) = (f32::from(ev.position.x), f32::from(ev.position.y));
        self.ui(cx, |s| {
            let (w, h) = s.run.win;
            let panels = &mut s.ui.panels;
            match edge {
                Edge::Right => panels.right_w = (size + from - x).clamp(layout::RIGHT_MIN, layout::right_max(w)),
                Edge::Bottom => panels.bottom_h = (size + from - y).clamp(layout::BOTTOM_MIN, layout::bottom_max(w, h)),
                Edge::Between(up, down, up_h, down_h) => {
                    let both = up_h + down_h;
                    let up_now = (up_h + y - from).clamp(layout::PANEL_BODY_MIN.min(both / 2.0), (both - layout::PANEL_BODY_MIN).max(both / 2.0));
                    let shares = panels.get(up).share + panels.get(down).share;
                    panels.get_mut(up).share = shares * up_now / both.max(1.0);
                    panels.get_mut(down).share = shares * (both - up_now) / both.max(1.0);
                }
            }
        });
    }

    fn start_drag(&mut self, edge: Edge, ev: &MouseDownEvent, cx: &mut Context<Shell>) {
        cx.stop_propagation();
        // A double click puts the dock back to its first size.
        if ev.click_count >= 2 {
            self.drag = None;
            self.ui(cx, |s| match edge {
                Edge::Right => s.ui.panels.right_w = RIGHT_W,
                Edge::Bottom => s.ui.panels.bottom_h = BOTTOM_H,
                Edge::Between(up, down, _, _) => {
                    s.ui.panels.get_mut(up).share = 1.0;
                    s.ui.panels.get_mut(down).share = 1.0;
                }
            });
            return;
        }
        let lay = self.store.read(cx).layout();
        let (from, size) = match edge {
            Edge::Right => (f32::from(ev.position.x), lay.right_w),
            Edge::Bottom => (f32::from(ev.position.y), lay.bottom_h),
            Edge::Between(..) => (f32::from(ev.position.y), 0.0),
        };
        self.drag = Some(Drag { edge, from, size });
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Shell>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let (w, h) = (f32::from(window.viewport_size().width), f32::from(window.viewport_size().height));
        // The model asks the layout where a panel would go: it learns the window's size here, without a redraw of its own.
        if self.store.read(cx).run.win != (w, h) || self.store.read(cx).ui.drawer.is_some() {
            self.store.update(cx, |s, _| s.fit_window(w, h));
        }
        let lay = self.store.read(cx).layout();
        let now = crate::now_ms();
        let motion = theme.motion;
        self.right_motion.step(!lay.right.is_empty(), lay.right_w, now);
        self.bottom_motion.step(!lay.bottom.is_empty(), lay.bottom_h, now);
        self.drawer_motion.step(lay.drawer.is_some(), lay.drawer_w, now);
        // A dock that just shut is drawn sliding for a moment; one frame after, it is dropped.
        if [&self.right_motion, &self.bottom_motion, &self.drawer_motion].iter().any(|m| m.closing(now).is_some_and(|(_, at)| at == now)) {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_millis(OPEN_MS + 10)).await;
                this.update(cx, |_, cx| cx.notify()).ok();
            })
            .detach();
        }
        // A panel that is no longer drawn here (the window narrowed, it went out to its own window) cannot keep the keys: the
        // message box takes them. Its handles are asked directly too: a handle no longer drawn is in no frame to contain it.
        let (win, app): (&Window, &App) = (window, cx);
        let log_find = |p: Panel| p == Panel::Log && self.reg.focus(Slot::LogFind).is_some_and(|f| f.is_focused(win));
        let undrawn_focused =
            |p: Panel| self.panel_focused(p, win, app) || self.panel_focus[p as usize].is_focused(win) || self.panel_inner(p, app).is_focused(win) || log_find(p);
        if Panel::ALL.into_iter().any(|p| !lay.drawn(p) && undrawn_focused(p)) {
            cx.defer_in(window, |this, window, cx| window.focus(this.front_focus(cx)));
        }
        let mut s = self.store.read(cx).clone_view();
        s.keys = Panel::ALL.map(|p| self.panel_focused(p, window, cx));

        let chat_area = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .min_h(px(0.0))
            .child(self.surface_area(&s, &t, &lay, cx))
            .when(!lay.bottom.is_empty(), |d| {
                let id = ("dock-bottom", self.bottom_motion.opened as usize);
                d.child(slide(motion, id, self.bottom_dock(&s, &t, &lay, cx), Slide::Height(lay.bottom_h), true))
            })
            .when_some(self.bottom_motion.closing(now).filter(|_| motion && lay.bottom.is_empty()), |d, (h, _)| {
                let id = ("dock-bottom-shut", self.bottom_motion.opened as usize);
                d.child(slide(true, id, div().flex_none().w_full().bg(t.ground).border_t_1().border_color(t.border_subtle), Slide::Height(h), false))
            });
        let body = div()
            .relative()
            .flex()
            .flex_1()
            .min_h(px(0.0))
            .when(lay.nav != Nav::Bar, |d| d.child(self.nav(&s, &theme, lay.nav, cx)))
            .child(chat_area)
            .when(!lay.right.is_empty(), |d| {
                let id = ("dock-right", self.right_motion.opened as usize);
                d.child(slide(motion, id, self.right_dock(&s, &t, &lay, cx), Slide::Width(lay.right_w), true))
            })
            .when_some(self.right_motion.closing(now).filter(|_| motion && lay.right.is_empty()), |d, (w, _)| {
                let id = ("dock-right-shut", self.right_motion.opened as usize);
                d.child(slide(true, id, div().flex_none().bg(t.ground).border_l_1().border_color(t.border_subtle), Slide::Width(w), false))
            })
            .when_some(lay.drawer, |d, p| d.child(self.drawer(p, lay.drawer_w, motion, &s, &t, cx)))
            .when_some(self.drawer_motion.closing(now).filter(|_| motion && lay.drawer.is_none()), |d, (w, _)| {
                let id = ("drawer-shut", self.drawer_motion.opened as usize);
                let ghost = div().absolute().top_0().bottom_0().right_0().w(px(w)).bg(t.ground).border_l_1().border_color(t.border_strong).shadow_lg();
                d.child(deferred(slide(true, id, ghost, Slide::FromRight(w), false)).with_priority(1))
            });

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
            .on_action(cx.listener(|this, _: &GoChats, _, cx| this.ui(cx, |s| s.go(Group::Chats))))
            .on_action(cx.listener(|this, _: &GoSettings, _, cx| this.ui(cx, |s| s.go(Group::Settings))))
            .on_action(cx.listener(|this, _: &GoConnect, _, cx| this.ui(cx, |s| s.go(Group::Connect))))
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
            .on_action(cx.listener(|this, _: &SplitView, _, cx| {
                this.ui(cx, |s| {
                    s.ui.split = !s.ui.split;
                    let count = s.chats.open(&s.ui.closed).count();
                    s.ui.other_tab(count);
                })
            }))
            .on_action(cx.listener(|this, _: &ToggleWaiting, window, cx| this.toggle(Panel::Waiting, true, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTasks, window, cx| this.toggle(Panel::Tasks, true, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleLog, window, cx| this.toggle(Panel::Log, true, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleTerminal, window, cx| this.toggle(Panel::Terminal, true, window, cx)))
            .on_action(cx.listener(|this, _: &ToggleBrowser, window, cx| this.toggle(Panel::Browser, true, window, cx)))
            .on_action(cx.listener(|this, _: &PopOut, window, cx| this.pop_out_focused(window, cx)))
            .on_action(cx.listener(|this, _: &GrowLeft, window, cx| this.grow(GROW, 0.0, window, cx)))
            .on_action(cx.listener(|this, _: &GrowRight, window, cx| this.grow(-GROW, 0.0, window, cx)))
            .on_action(cx.listener(|this, _: &GrowUp, window, cx| this.grow(0.0, GROW, window, cx)))
            .on_action(cx.listener(|this, _: &GrowDown, window, cx| this.grow(0.0, -GROW, window, cx)))
            .on_action(cx.listener(|this, _: &BackToInput, window, cx| {
                this.close_drawer(window, cx);
                this.ui(cx, |s| {
                    s.ui.palette_open = false;
                    s.ui.place_open = false;
                    s.ui.card_open = false;
                });
                window.focus(this.front_focus(cx));
            }))
            .on_action(cx.listener(|this, _: &NextPalette, _, cx| this.theme_change(cx, |th| th.set(th.palette.next(), th.mode))))
            .on_action(cx.listener(|this, _: &ToggleMode, _, cx| {
                this.theme_change(cx, Theme::flip_mode)
            }))
            .on_action(cx.listener(|this, _: &ToggleMotion, _, cx| this.theme_change(cx, |th| th.motion = !th.motion)))
            .on_action(|_: &Quit, _: &mut Window, cx: &mut App| cx.quit())
            .child(self.header(&t, lay.nav == Nav::Bar, &s, cx))
            .child(body)
            .when(lay.nav == Nav::Bar, |d| d.child(self.nav(&s, &theme, Nav::Bar, cx)))
            .child(self.status(&s, &theme, &lay, cx));
        if let Some(n) = s.notice.as_ref().filter(|n| n.live(now) && !lay.drawn(Panel::Waiting) && !s.outs[Panel::Waiting as usize]) {
            // On the bar's top when it shows, and over the message box's band when nothing docks at the bottom: on a narrow
            // window the box reaches the right edge.
            let lift = lay.nav.bar_h() + if lay.bottom_h > 0.0 { 0.0 } else { BOX_BAND };
            root = root.child(notice(&theme, n, lift));
        }
        if s.palette_open
            && let Some(palette) = self.reg.view(Slot::Palette)
        {
            root = root.child(self.overlay(&theme, palette, cx));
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
    palette_open: bool,
    /// Every open question, with those past Z.
    asks: usize,
    running: usize,
    /// Every chat whose state runs, its tab closed or not: Ctrl+W closes a tab and leaves its chat running.
    chats_running: usize,
    waits: String,
    conn: ConnState,
    why: String,
    /// The served projects to pick from while the window is on none.
    served: Vec<String>,
    /// The served J4n is another build than the app.
    build: Option<String>,
    /// The folder of the project the window is on.
    attached: Option<String>,
    note: Option<Note>,
    term_served: bool,
    browser_served: bool,
    notice: Option<Notice>,
    attention_ms: u64,
    /// The side each panel docks to.
    sides: [Dock; PANELS],
    /// Which panels are out in their own windows.
    outs: [bool; PANELS],
    /// Which panel has the keys: its header says so, so a panel key that only moves the keys there is seen to act.
    keys: [bool; PANELS],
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
        let first = self.asks.cards.first().map(|c| (c.letter, c.asked_ms, c.kind.word()));
        View {
            places: places.len(),
            chats: open,
            surface: self.ui.surface,
            tab: self.ui.tab,
            split_tab: self.ui.split_tab,
            palette_open: self.ui.palette_open,
            asks: self.asks.total(),
            running: self.running(),
            chats_running: self.chats.list.iter().filter(|c| c.state.runs()).count(),
            waits: self.shell.busy.words(crate::now_ms(), first),
            conn: self.shell.conn.state,
            why: self.shell.conn.why.clone(),
            served: self.shell.conn.served.clone(),
            build: self.shell.conn.build.clone(),
            attached: (self.shell.conn.state == ConnState::Live).then(crate::source::live::attached).flatten(),
            note: self.shell.note.clone(),
            term_served: self.serves("term"),
            browser_served: self.serves("browser"),
            notice: self.run.notice.clone(),
            attention_ms: self.run.attention_ms,
            sides: Panel::ALL.map(|p| self.ui.panels.get(p).side),
            outs: Panel::ALL.map(|p| self.ui.panels.get(p).out && self.ui.panels.get(p).shown),
            keys: [false; PANELS],
        }
    }

    /// How many tasks run (cooling ones too), or what `busy` says works when it says more.
    fn running(&self) -> usize {
        self.tasks.list.iter().filter(|t| t.state.runs()).count().max(self.shell.busy.work.len())
    }
}

impl View {
    fn served(&self, p: Panel) -> bool {
        match p {
            Panel::Terminal => self.term_served,
            Panel::Browser => self.browser_served,
            _ => true,
        }
    }

    /// The cards are J4n's as last heard: while it is not there they may be stale.
    fn stale(&self) -> bool {
        !matches!(self.conn, ConnState::Live | ConnState::Fixture)
    }
}

/// Where a panel's body is drawn, which sets how it takes the height.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Body {
    /// Folded to its header (a right dock too short for every body).
    Folded,
    Fixed(f32),
    /// The rest of the height: the last open panel of the right dock, a bottom panel, the drawer.
    Fill,
}

impl Shell {
    /// `narrow` (the bar's form): the wordmark and `chats Ctrl+K`; the tab strip names the chat.
    fn header(&self, t: &Tokens, narrow: bool, s: &View, cx: &mut Context<Shell>) -> impl IntoElement {
        let fixture = s.conn == ConnState::Fixture;
        let theme = cx.theme().clone();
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
            .child(wordmark(t, ty::TITLE));
        let muted = |text: String| div().text_size(px(ty::ROW)).text_color(t.text_muted).whitespace_nowrap().child(SharedString::from(text));
        if narrow {
            return bar
                .child(div().flex_1())
                .child(menu::top(&self.store, &self.menu_find, &theme, cx))
                .when(fixture, |d| d.child(chip(t, "fixture", false)))
                .child(with_key(t, muted("chats".into()), "Ctrl+K"));
        }
        // Parts with nothing to say are left out, not drawn empty.
        let mut counts = count(s.chats.len(), "chat");
        if s.places > 0 {
            counts = format!("{counts} · {}", count(s.places, "place"));
        }
        // the folder the window is on, so a window opened in one folder never shows another's chats unsaid
        let on = s.attached.as_deref().map(|f| crate::source::live::short(f).to_string());
        // on none yet: each served project, a click attaches to it
        let picks: Vec<_> = s
            .served
            .iter()
            .enumerate()
            .map(|(n, folder)| {
                let f = folder.clone();
                chip(t, crate::source::live::short(folder).to_string(), false)
                    .id(("served", n))
                    .press(t)
                    .tooltip({
                        let tip = format!("Attach this window to the J4n of {folder}");
                        move |_, cx| cx.new(|_| Tip(tip.clone().into())).into()
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        crate::source::live::choose(&f);
                        this.ui(cx, |s| {
                            s.shell.conn.state = ConnState::Connecting;
                            s.shell.conn.served.clear();
                        });
                    }))
            })
            .collect();
        let build = s.build.clone();
        bar.child(div().flex_none().text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(counts)))
            .when_some(on, |d, on| d.child(muted(format!("on {on}")).flex_none()))
            .when(!picks.is_empty(), |d| d.child(muted("pick a project:".into()).flex_none()).children(picks))
            .when_some(build, |d, b| d.child(div().text_size(px(ty::ROW)).text_color(t.warn).min_w(px(0.0)).truncate().child(SharedString::from(b))))
            .child(div().flex_1())
            .child(menu::top(&self.store, &self.menu_find, &theme, cx))
            .when(fixture, |d| d.child(chip(t, "fixture", false)))
            .child(with_key(t, muted("go".into()), "Ctrl+K"))
    }

    /// The groups, never hidden: a rail of icons over their names (from 1024 wide) or of icons alone (from 604), else a
    /// bar above the status line. Chats carries the count of chats running. A click and Alt+1, Alt+3, Alt+4 run
    /// [`Store::go`]; Tasks is a panel, in the status line.
    fn nav(&self, s: &View, theme: &Theme, form: Nav, cx: &mut Context<Shell>) -> Div {
        let t = &theme.t;
        let current = s.surface.group();
        let running = s.chats_running;
        let tone = if s.stale() { Count::Stale } else { Count::Running };
        let items: Vec<_> = Group::ALL
            .into_iter()
            .enumerate()
            .map(|(n, g)| {
                let (glyph, tip) = match g {
                    Group::Chats if running > 0 => (Icon::Chats, format!("Chats · {running} running · Alt+1")),
                    Group::Chats => (Icon::Chats, "Chats · Alt+1".to_string()),
                    Group::Settings => (Icon::Settings, "Settings · Alt+3".to_string()),
                    Group::Connect => (Icon::Connect, "Connect · Alt+4".to_string()),
                };
                let count = if g == Group::Chats { counted(theme, "badge-chats", running, tone, None) } else { None };
                nav_item(("nav", n), t, glyph, g.title(), form, g == current, count)
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                    .on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |s| s.go(g))))
            })
            .collect();
        let edge = div().flex().flex_none().bg(t.sunken).border_color(t.border_subtle);
        match form {
            Nav::Bar => edge.h(px(BAR_H)).border_t_1().children(items),
            Nav::Labels | Nav::Icons => edge.flex_col().items_center().gap(px(sp::S4)).pt(px(sp::S8)).w(px(form.rail_w())).border_r_1().children(items),
        }
    }

    /// `split`: the main area is drawn split now, so the second chat's tab is marked.
    fn tab_strip(&self, s: &View, t: &Tokens, split: bool, room: f32, cx: &mut Context<Shell>) -> AnyElement {
        let strip = div().id("tabs").flex().flex_none().items_end().h(px(TAB_H)).border_b_1().border_color(t.border_subtle).overflow_x_scroll();
        let tab = |id: (&'static str, usize), on: bool, second: bool| {
            div()
                .id(id)
                .flex()
                .items_center()
                .gap(px(sp::S6))
                .h_full()
                .px(px(sp::S10))
                .press(t)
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
                        .flex_none()
                        .child(SharedString::from(surface.title()))
                        .on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |st| st.ui.surface = surface)))
                }))
                .into_any_element();
        }
        let theme = cx.theme().clone();
        // A chat's tab asks for its title's room, at most TAB_MAX; with more tabs than room they share it, each title cut with
        // `…`, down to TAB_MIN. When the tabs with their place chips do not fit, the chips go first (the message box names
        // the chat's place).
        let title_w = |title: &str| TAB_PAD + title.chars().count() as f32 * TAB_CHAR_W;
        let place_w = |label: &str| if label.is_empty() { 0.0 } else { TAB_PLACE_PAD + label.chars().count() as f32 * TAB_PLACE_CHAR_W };
        let with_places: f32 = s.chats.iter().map(|c| (title_w(&c.title) + place_w(&c.place.label)).min(TAB_MAX)).sum();
        let places = with_places <= room;
        strip
            .children(s.chats.iter().enumerate().map(|(n, chat)| {
                let dot = if chat.waiting > 0 { Dot::NeedsYou } else { Dot::of(chat.state) };
                let places = places && !chat.place.label.is_empty();
                let want = title_w(&chat.title) + if places { place_w(&chat.place.label) } else { 0.0 };
                let mut el = tab(("tab", n), n == s.tab, split && n == s.split_tab)
                    .flex_basis(px(want.min(TAB_MAX)))
                    .flex_shrink()
                    .min_w(px(TAB_MIN))
                    .overflow_hidden()
                    .child(status_dot(&theme, ("tab-dot", n), dot, 6.0))
                    .child(one_line(chat.title.clone(), TAB_LINE_H).flex_basis(px(chat.title.chars().count() as f32 * TAB_CHAR_W)).flex_shrink().min_w(px(TAB_TITLE_MIN)));
                if places {
                    el = el.child(div().flex_none().child(place(t, &chat.place)));
                }
                el.on_click(cx.listener(move |this, _, _, cx| this.ui(cx, |st| st.ui.front(n))))
            }))
            .into_any_element()
    }

    /// The tab strip and the surface (two chats when split). The strip shows at every width: it is the pointer's way to a
    /// group's other surfaces and to the other chats.
    fn surface_area(&self, s: &View, t: &Tokens, lay: &Layout, cx: &mut Context<Shell>) -> AnyElement {
        let slot = slot_of(s.surface);
        let pane = |view: Option<AnyView>| div().flex().flex_col().flex_1().min_w(px(0.0)).min_h(px(0.0)).bg(t.ground).children(view);
        let split = lay.panes == 2;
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
            .child(self.tab_strip(s, t, split, lay.chat_w, cx))
            .child(surface)
            .into_any_element()
    }

    /// A panel: its 30 px header (title, the screen's head view, the side switch) over its body. The frame holds the
    /// panel's own focus handle; in a terminal or browser panel nothing typed leaves it, so a key never reaches the chat
    /// behind.
    fn frame_of(&self, p: Panel, body: Body, at: At, s: &View, t: &Tokens) -> Stateful<Div> {
        frame(p, body, at, s.served(p), s.sides[p as usize], s.keys[p as usize], t, &self.reg, &self.panel_focus[p as usize], &self.store)
    }

    /// A 5 px hit strip on a dock's inner edge or between two stacked panels, with the resize cursor; a double click puts
    /// the size back.
    fn edge(&self, id: (&'static str, usize), edge: Edge, cx: &mut Context<Shell>) -> Stateful<Div> {
        let strip = div().id(id).absolute();
        let strip = match edge {
            Edge::Right => strip.top_0().bottom_0().left_0().w(px(EDGE)).cursor_col_resize(),
            _ => strip.left_0().right_0().top_0().h(px(EDGE)).cursor_row_resize(),
        };
        strip.on_mouse_down(MouseButton::Left, cx.listener(move |this, ev: &MouseDownEvent, _, cx| this.start_drag(edge, ev, cx)))
    }

    /// The right dock: one column the body's full height, its panels stacked Waiting, Tasks, Log, Browser, Terminal.
    fn right_dock(&self, s: &View, t: &Tokens, lay: &Layout, cx: &mut Context<Shell>) -> Div {
        let last_open = lay.right.iter().rposition(|st| st.body > 0.0);
        let mut col = div().relative().flex().flex_col().flex_none().w(px(lay.right_w)).overflow_hidden().bg(t.ground).border_l_1().border_color(t.border_subtle);
        let mut above: Option<Stacked> = None;
        for (n, st) in lay.right.iter().enumerate() {
            let body = match (st.body > 0.0, Some(n) == last_open) {
                (false, _) => Body::Folded,
                (true, true) => Body::Fill,
                (true, false) => Body::Fixed(st.body),
            };
            let mut el = div().relative().flex().flex_col().when(body == Body::Fill, |d| d.flex_1().min_h(px(0.0))).when(n > 0, |d| d.border_t_1().border_color(t.border_subtle));
            el = el.child(self.frame_of(st.panel, body, At::Docked, s, t));
            if let Some(up) = above.filter(|up| up.body > 0.0 && st.body > 0.0) {
                el = el.child(self.edge(("edge-between", n), Edge::Between(up.panel, st.panel, up.body, st.body), cx));
            }
            col = col.child(el);
            above = Some(*st);
        }
        col.child(self.edge(("edge-right", 0), Edge::Right, cx))
    }

    /// The bottom dock: under the chat area only, its panels side by side.
    fn bottom_dock(&self, s: &View, t: &Tokens, lay: &Layout, cx: &mut Context<Shell>) -> Div {
        div()
            .relative()
            .overflow_hidden()
            .flex()
            .flex_none()
            .h(px(lay.bottom_h))
            .border_t_1()
            .border_color(t.border_subtle)
            .children(lay.bottom.iter().enumerate().map(|(n, p)| self.frame_of(*p, Body::Fill, At::Docked, s, t).flex_1().when(n > 0, |d| d.border_l_1().border_color(t.border_subtle))))
            .child(self.edge(("edge-bottom", 0), Edge::Bottom, cx))
    }

    /// The drawer: one panel the window has no room to dock, over the chat from the right edge, from the header to the
    /// bar or the status line. Esc or a click on the chat closes it; a click in the bar or the status line is theirs (the bar
    /// goes and closes it, a status button swaps it).
    fn drawer(&self, p: Panel, w: f32, motion: bool, s: &View, t: &Tokens, cx: &mut Context<Shell>) -> impl IntoElement {
        let id = ("drawer", self.drawer_motion.opened as usize);
        deferred(slide(
            motion,
            id,
            div()
                .id("drawer")
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(w))
                .flex()
                .flex_col()
                .bg(t.ground)
                .border_l_1()
                .border_color(t.border_strong)
                .shadow_lg()
                .occlude()
                .on_mouse_down_out(cx.listener(|this, ev: &MouseDownEvent, window, cx| {
                    let size = window.viewport_size();
                    let status_top = f32::from(size.height) - STATUS_H - Nav::of(f32::from(size.width)).bar_h();
                    if f32::from(ev.position.y) < status_top {
                        this.close_drawer(window, cx);
                    }
                }))
                .child(self.frame_of(p, Body::Fill, At::Drawer, s, t)),
            Slide::FromRight(w),
            true,
        ))
        .with_priority(1)
    }

    fn status(&self, s: &View, theme: &Theme, lay: &Layout, cx: &mut Context<Shell>) -> impl IntoElement {
        let t = theme.t;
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
        let stale = s.stale();
        let tone = |live: Count| if stale { Count::Stale } else { live };
        // Under 604 the buttons are icons and badges; the tooltip names them.
        let named = lay.nav != Nav::Bar;
        let tasks_tip = if s.running > 0 { format!("Tasks · {} running · Ctrl+J or Alt+2", s.running) } else { "Tasks · Ctrl+J or Alt+2".to_string() };
        let waiting_tip = match (stale, s.asks) {
            (true, _) => "J4n is not there: these cards may be stale · Ctrl+Shift+A".to_string(),
            (false, 0) => "Waiting on you · Ctrl+Shift+A".to_string(),
            (false, n) => format!("Waiting on you · {} · Ctrl+Shift+A", count(n, "card")),
        };
        let served_tip = |served: bool, yes: &str, no: &str| if served { yes.to_string() } else { no.to_string() };
        let buttons = [
            (Panel::Tasks, Icon::Tasks, "Tasks", counted(theme, "badge-tasks", s.running, tone(Count::Running), None), tasks_tip),
            // A new card pulses the badge twice.
            (Panel::Waiting, Icon::Waiting, "Waiting", counted(theme, "badge-waiting", s.asks, tone(Count::Waiting), (!stale).then_some(s.attention_ms)), waiting_tip),
            (Panel::Log, Icon::Log, "Log", None, "Log · Ctrl+Shift+L".to_string()),
            (Panel::Terminal, Icon::Terminal, "Terminal", None, served_tip(s.term_served, "Terminal · Ctrl+`", "J4n serves no terminal yet · Ctrl+`")),
            (Panel::Browser, Icon::Browser, "Browser", None, served_tip(s.browser_served, "Browser · Ctrl+B", "J4n serves no browser yet · Ctrl+B")),
        ];
        let pad = if named { sp::S8 } else { sp::S6 };
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S4))
            .h(px(STATUS_H))
            .px(px(sp::S8))
            .bg(t.sunken)
            .border_t_1()
            .border_color(t.border_subtle)
            .text_size(px(ty::ROW))
            .whitespace_nowrap()
            .children(buttons.into_iter().map(|(p, glyph, name, count, tip)| {
                // On: the icon in `accent` and a 2 px stub along the bottom, which holds where the fill alone does not (light).
                // Out in its own window: `↗` after, and a press docks it back.
                let out = s.outs[p as usize];
                let on = lay.drawn(p) || out;
                let (icon_c, words_c) = if !s.served(p) { (t.text_faint, t.text_faint) } else if on { (t.accent, t.text) } else { (t.text_muted, t.text_muted) };
                div()
                    .id(("panel-button", p as usize))
                    .relative()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(sp::S4))
                    .h(px(BUTTON_H))
                    .px(px(pad))
                    .rounded(px(r::TAG))
                    .text_color(words_c)
                    .when(on, |d| d.bg(t.selection))
                    .press_on(&t, on)
                    .tooltip(move |_, cx| cx.new(|_| Tip(tip.clone().into())).into())
                    .child(icon(glyph, STATUS_ICON, icon_c))
                    .when(named, |d| d.child(name))
                    .children(count)
                    .when(out, |d| d.child("↗"))
                    .when(on, |d| d.child(div().absolute().left_0().right_0().bottom_0().h(px(sp::S2)).bg(t.accent)))
                    .on_click(cx.listener(move |this, _, window, cx| this.toggle(p, false, window, cx)))
            }))
            .child(div().flex_1())
            .child(div().min_w(px(0.0)).overflow_hidden().pr(px(sp::S4)).text_color(right.1).child(SharedString::from(right.0)))
    }

    /// Ctrl+K: 640 wide, centred, 80 from the top, above everything; a click outside closes it.
    fn overlay(&self, theme: &Theme, palette: AnyView, cx: &mut Context<Shell>) -> impl IntoElement {
        let t = &theme.t;
        let boxed = div()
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
            .child(palette);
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
                .child(appear(theme, "palette-appear", boxed)),
        )
        .with_priority(2)
    }
}

/// A new card while Waiting on you is not drawn: one line just above the status line, at the right, for 8 s. It never
/// takes the keys; Tab goes to the card.
fn notice(theme: &Theme, n: &Notice, lift: f32) -> impl IntoElement {
    let t = &theme.t;
    let lead = if n.new > 1 { format!("{} new · ", n.new) } else { String::new() };
    deferred(appear(
        theme,
        ("notice", n.at_ms as usize),
        div()
            .absolute()
            .right(px(sp::S12))
            .bottom(px(STATUS_H + lift + NOTICE_GAP))
            .max_w(px(NOTICE_W))
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .h(px(NOTICE_H))
            .px(px(sp::S10))
            .bg(t.overlay)
            .border_l_2()
            .border_color(t.warn)
            .rounded(px(r::BUTTON))
            .shadow_lg()
            .text_size(px(ty::ROW))
            .whitespace_nowrap()
            .when(!lead.is_empty(), |d| d.child(div().flex_none().text_color(t.text_muted).child(SharedString::from(lead))))
            .child(kc(t, n.letter.to_string()))
            .child(div().min_w(px(0.0)).truncate().child(SharedString::from(n.words.clone())))
            .when(!n.risk.is_empty(), |d| d.child(div().flex_none().text_color(t.warn).child(n.risk)))
            .child(kc(t, "Tab")),
    ))
    .with_priority(1)
}

/// A panel's frame: its header (title, its part, the buttons for where it is) and its body. The same frame is drawn docked,
/// as the drawer, and in the panel's own window; its clicks change the store, so it needs no view of its own.
#[allow(clippy::too_many_arguments)]
pub(crate) fn frame(p: Panel, body: Body, at: At, served: bool, side: Dock, keys: bool, t: &Tokens, reg: &Registry, focus: &FocusHandle, store: &Entity<Store>) -> Stateful<Div> {
    let head_slot = match p {
        Panel::Waiting => Some(Slot::WaitingHead),
        Panel::Terminal if served => Some(Slot::TerminalHead),
        Panel::Browser if served => Some(Slot::BrowserHead),
        _ => None,
    };
    let head_view = head_slot.and_then(|slot| reg.view(slot));
    let (to, glyph) = if side == Dock::Right { (Dock::Bottom, "⤓ bottom") } else { (Dock::Right, "⇥ right") };
    let switch = div()
        .id(("panel-side", p as usize))
        .flex_none()
        .h(px(BUTTON_H))
        .px(px(sp::S6))
        .flex()
        .items_center()
        .rounded(px(r::TAG))
        .text_size(px(ty::ROW))
        .text_color(t.text_muted)
        .press_with(t, |d| d.text_color(t.text))
        .child(glyph)
        .on_click(on_store(store, move |s| s.ui.panels.get_mut(p).side = to));
    // Out to a window of its own, or back from it.
    let (out_glyph, out_tip) = if at == At::Window { ("⤓ dock", "dock back Ctrl+Shift+O") } else { ("↗", "pop out Ctrl+Shift+O") };
    let st = store.clone();
    let out = div()
        .id(("panel-out", p as usize))
        .flex_none()
        .h(px(BUTTON_H))
        .px(px(sp::S6))
        .flex()
        .items_center()
        .rounded(px(r::TAG))
        .text_size(px(ty::ROW))
        .text_color(t.text_muted)
        .press_with(t, |d| d.text_color(t.text))
        .tooltip(move |_, cx| cx.new(|_| Tip(out_tip.into())).into())
        .child(out_glyph)
        .on_click(move |_, _, cx| match at {
            At::Window => st.update(cx, |s, cx| {
                s.dock_back(p);
                cx.notify();
            }),
            _ => window::pop_out(&st, p, cx),
        });
    // Hidden from where it is: out in its window, the window closes and the panel docks back hidden.
    let st = store.clone();
    let close = div()
        .id(("panel-close", p as usize))
        .flex_none()
        .h(px(BUTTON_H))
        .px(px(sp::S6))
        .flex()
        .items_center()
        .rounded(px(r::TAG))
        .text_size(px(ty::ROW))
        .text_color(t.text_muted)
        .press_with(t, |d| d.text_color(t.text))
        .tooltip(move |_, cx| cx.new(|_| Tip("hide".into())).into())
        .child("×")
        .on_click(move |_, _, cx| {
            st.update(cx, |s, cx| {
                if at == At::Window { s.out_closed(p) } else { s.hide_panel(p) }
                cx.notify();
            })
        });
    let folded = body == Body::Folded;
    let head = div()
        .id(("panel-head", p as usize))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S10))
        .h(px(PANEL_HEAD_H))
        .px(px(sp::S12))
        // The panel with the keys: its title and the header's rule in the focus colour, the same 1 px, so nothing moves.
        .border_b_1()
        .border_color(if keys { t.focus } else if folded { t.ground.opacity(0.0) } else { t.border_subtle })
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(if keys { t.focus } else if served { t.text } else { t.text_muted }).child(p.title()))
        .child(div().flex_1().min_w(px(0.0)).overflow_hidden().children(head_view))
        .when(!folded && at == At::Docked, |d| d.child(switch))
        .when(!folded, |d| d.child(out).child(close))
        .when(folded, |d| {
            // A folded panel opens on a click, and folds another.
            d.press(t)
                .child(div().flex_none().text_size(px(ty::CAPS)).text_color(t.text_faint).child("▸"))
                .on_click(on_store(store, move |s| s.ui.panels.unfold = Some(p)))
        });
    let inner: AnyElement = match (p, served) {
        (Panel::Terminal, false) => empty_state(t, "J4n serves no terminal yet.", Some("Nothing typed here is sent.")).into_any_element(),
        (Panel::Browser, false) => empty_state(t, "J4n serves no browser yet.", None).into_any_element(),
        _ => {
            let slot = match p {
                Panel::Waiting => Slot::Waiting,
                Panel::Tasks => Slot::Tasks,
                Panel::Log => Slot::Log,
                Panel::Terminal => Slot::Terminal,
                Panel::Browser => Slot::Browser,
            };
            div().size_full().children(reg.view(slot)).into_any_element()
        }
    };
    let body_el = div()
        .id(("panel-body", p as usize))
        .min_h(px(0.0))
        .when(p == Panel::Terminal && served, |d| d.overflow_hidden().bg(t.sunken))
        .when(p == Panel::Browser, |d| d.overflow_y_scroll())
        .when(p != Panel::Terminal && p != Panel::Browser, |d| d.overflow_hidden())
        .child(inner);
    let typing_stays = matches!(p, Panel::Terminal | Panel::Browser);
    div()
        .id(("panel", p as usize))
        .track_focus(focus)
        .flex()
        .flex_col()
        .min_w(px(0.0))
        .when(typing_stays, |d| {
            d.on_key_down(|ev: &KeyDownEvent, _, cx| {
                let m = ev.keystroke.modifiers;
                if !(m.control || m.alt || m.platform) {
                    cx.stop_propagation();
                }
            })
        })
        .map(|d| match body {
            Body::Folded => d.flex_none(),
            Body::Fixed(h) => d.flex_none().h(px(PANEL_HEAD_H + h)),
            Body::Fill => d.flex_1().min_h(px(0.0)),
        })
        .child(head)
        .when(!folded, |d| d.child(body_el.flex_1()))
}

/// A click that changes the store and draws again.
fn on_store(store: &Entity<Store>, f: impl Fn(&mut Store) + 'static) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    let store = store.clone();
    move |_, _, cx| {
        store.update(cx, |s, cx| {
            f(s);
            cx.notify();
        })
    }
}

/// Where a panel's frame is drawn.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum At {
    Docked,
    Drawer,
    Window,
}

/// How a dock moves as it opens or shuts.
#[derive(Clone, Copy)]
enum Slide {
    Width(f32),
    Height(f32),
    /// The drawer: in from the right edge.
    FromRight(f32),
}

/// A dock or the drawer eased open (or shut) over 150 ms, ease-out; with motion off it is drawn as it is.
fn slide<E: IntoElement + Styled + 'static>(motion: bool, id: impl Into<ElementId>, el: E, how: Slide, opening: bool) -> AnyElement {
    if !motion {
        return el.into_any_element();
    }
    let animation = Animation::new(Duration::from_millis(OPEN_MS)).with_easing(gpui::ease_out_quint());
    el.with_animation(id, animation, move |el, d| {
        let k = if opening { d } else { 1.0 - d };
        match how {
            Slide::Width(w) => el.w(px(w * k)),
            Slide::Height(h) => el.h(px(h * k)),
            Slide::FromRight(w) => el.right(px(-w * (1.0 - k))),
        }
    })
    .into_any_element()
}

/// The handle that takes the keys when `surface` is in front: the surface's own, the chat's message box on the chat, else
/// the shell's, so the shell's keys still work on a surface that takes none. A handle of a view not drawn would leave the
/// keys on no element, and every key would go dead.
fn front_focus<'a>(reg: &'a Registry, shell: &'a FocusHandle, surface: Surface) -> &'a FocusHandle {
    reg.focus(slot_of(surface)).unwrap_or(shell)
}

/// The slot a surface is drawn in.
fn slot_of(surface: Surface) -> Slot {
    match surface {
        Surface::Chat => Slot::Chat(Pane::Left),
        Surface::Settings => Slot::Settings,
        Surface::Usage => Slot::Usage,
        Surface::Connect => Slot::Connect,
        Surface::Packs => Slot::Packs,
        Surface::FirstRun => Slot::FirstRun,
    }
}

/// A name on hover with its key: a rail or bar item's, a status-line button's.
pub(crate) struct Tip(pub SharedString);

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
            .child(self.0.clone())
    }
}

/// A badge for `n` (none at 0) that fades in as it comes from 0; `since`: when a new card came, and the badge pulses twice
/// after it.
fn counted(theme: &Theme, id: &'static str, n: usize, tone: Count, since: Option<u64>) -> Option<AnyElement> {
    let b = badge(&theme.t, n, tone)?;
    let b = match since {
        Some(at) => attention(theme, at, ATTENTION_MS, b),
        None => b.into_any_element(),
    };
    Some(appear(theme, id, div().flex_none().child(b)))
}

/// `1 chat`, `5 chats`.
fn count(n: usize, noun: &str) -> String {
    if n == 1 { format!("1 {noun}") } else { format!("{n} {noun}s") }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::chat::Chat;

    /// The rail's Chats badge counts a running chat whose tab Ctrl+W closed: the chat runs on, out of sight.
    #[test]
    fn a_closed_tab_still_counts_as_running() {
        let mut store = Store::default();
        for (id, state) in [("a", RunState::Running), ("b", RunState::Cooling), ("c", RunState::Done)] {
            store.chats.list.push(Chat { id: id.into(), state, ..Chat::default() });
        }
        store.ui.closed.push("a".into());
        let view = store.clone_view();
        assert_eq!(view.chats.len(), 2);
        assert_eq!(view.chats_running, 2);
    }
}
