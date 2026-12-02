//! Chat: the turns in a bottom-aligned virtual list, the live and held strips under the last turn, and the
//! message box with its place picker (Ctrl+P) and the dashed done-when chip (`:done <text>`).
//!
//! Both sources draw through one path: `chat.turns` as `model::chat` folds them from the wire's `chat` rows, or as a fixture
//! names them. The strips under the last turn come from `chat.live` / `chat.held` when given (fixture only, §Data "Held
//! strip"), else from the last turn's own state and what `busy` says its task waits on.

mod composer;
mod turn;

use super::{Pane, Registry, Slot};
use crate::model::chat::{Chat, Live};
use crate::model::shell::Work;
use crate::model::{Note, Place, RunState, Store, Surface};
use crate::parts::{Submit, TextField, place, sp, ty};
use crate::source;
use crate::theme::ThemeExt;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement, KeyDownEvent, ListAlignment, ListState,
    MouseButton, ParentElement, Render, SharedString, Styled, Subscription, Window, div, list, px,
};
use std::collections::HashSet;
use std::rc::Rc;

/// How far past the visible rows the list measures, so a scroll does not pop rows in.
const OVERDRAW: f32 = 400.0;

pub fn register(reg: &mut Registry, store: &Entity<Store>, window: &mut Window, cx: &mut App) {
    for pane in [Pane::Left, Pane::Right] {
        let view = cx.new(|cx| ChatView::new(store.clone(), pane, window, cx));
        let focus = view.read(cx).field.focus_handle(cx);
        reg.put_focus(Slot::Chat(pane), focus);
        reg.put(Slot::Chat(pane), view);
    }
}

pub struct ChatView {
    store: Entity<Store>,
    pane: Pane,
    field: Entity<TextField>,
    /// The conversation takes focus on a click, so `r` and Enter reach the held strip without typing into the box.
    body_focus: FocusHandle,
    /// The place picker's focus while it is open.
    picker_focus: FocusHandle,
    list: ListState,
    /// The chat and the turn count the list was last told about.
    shown: (String, usize),
    /// What is folded open: `why:<turn>:<n>` (an item's why-this-model line), `steps:<turn>` (the folded steps).
    open: HashSet<String>,
    /// The place under the picker's cursor.
    pick: usize,
    _subs: Vec<Subscription>,
}

/// What the list's item closure needs besides the store: which chat, the time of this frame, what is folded open.
struct Snap {
    id: String,
    now: u64,
    open: HashSet<String>,
}

impl ChatView {
    fn new(store: Entity<Store>, pane: Pane, window: &mut Window, cx: &mut Context<ChatView>) -> ChatView {
        let field = cx.new(|cx| TextField::new("Say something…", cx));
        let subs = vec![
            cx.observe_in(&store, window, |this: &mut ChatView, store, window, cx| {
                // Ctrl+P opened the picker: the pane that holds the focus (the left one when none does) takes its keys.
                if store.read(cx).ui.place_open && this.shows_picker(cx) && !this.picker_focus.is_focused(window) {
                    this.pick = this.current_place(cx);
                    window.focus(&this.picker_focus);
                }
                cx.notify();
            }),
            cx.subscribe(&field, |this: &mut ChatView, _, Submit(text): &Submit, cx| this.submit(text.clone(), cx)),
        ];
        ChatView {
            store,
            pane,
            field,
            body_focus: cx.focus_handle(),
            picker_focus: cx.focus_handle(),
            list: ListState::new(0, ListAlignment::Bottom, px(OVERDRAW)),
            shown: (String::new(), 0),
            open: HashSet::new(),
            pick: 0,
            _subs: subs,
        }
    }

    /// The id of the chat this pane shows.
    fn chat_id(&self, cx: &App) -> String {
        let s = self.store.read(cx);
        let at = match self.pane {
            Pane::Left => s.ui.tab,
            Pane::Right => s.ui.split_tab,
        };
        s.chats.open(&s.ui.closed).nth(at).map(|c| c.id.clone()).unwrap_or_else(|| s.shell.thread.clone())
    }

    /// Whether this pane draws the place picker: the one whose message box had the keys on Ctrl+P (the left one when neither).
    fn shows_picker(&self, cx: &App) -> bool {
        let right = self.store.read(cx).ui.place_right;
        self.pane == if right { Pane::Right } else { Pane::Left }
    }

    /// Where this pane's chat runs its next line.
    fn next_place(&self, cx: &App) -> Place {
        let id = self.chat_id(cx);
        let s = self.store.read(cx);
        s.chats.next_place(&id, &s.shell.next_place)
    }

    fn current_place(&self, cx: &App) -> usize {
        let next = self.next_place(cx);
        self.store.read(cx).shell.places.iter().position(|p| *p == next).unwrap_or(0)
    }

    /// A line from the box: `:done <text>` sets the next line's done-when and is never sent; anything else is said.
    fn submit(&mut self, text: String, cx: &mut Context<ChatView>) {
        let id = self.chat_id(cx);
        if let Some(rest) = text.trim().strip_prefix(":done") {
            let done = rest.trim().to_string();
            self.store.update(cx, |s, cx| {
                s.shell.note = Some(Note {
                    text: if done.is_empty() { "done when: the project check (default)".into() } else { format!("done when: {done}") },
                    bad: false,
                });
                s.chats.by_id_mut(&id).next_done = done;
                cx.notify();
            });
            return;
        }
        source::say(&self.store, &id, text, cx);
    }

    /// Opens or folds one thing in a turn, and has the list measure that turn again.
    fn toggle(&mut self, key: String, ix: usize, cx: &mut Context<ChatView>) {
        if !self.open.remove(&key) {
            self.open.insert(key);
        }
        if ix < self.list.item_count() {
            self.list.splice(ix..ix + 1, 1);
        }
        cx.notify();
    }

    /// `release r`: the hold is let go. Fixture only: the core sends no hold yet (§Data "Held strip", OP2), so live there is
    /// nothing to release.
    fn release(&mut self, cx: &mut Context<ChatView>) {
        let id = self.chat_id(cx);
        self.store.update(cx, |s, cx| {
            if s.chats.by_id_mut(&id).held.take().is_some() {
                s.shell.note = Some(Note { text: "released: it goes on unproven".into(), bad: false });
            }
            cx.notify();
        });
    }

    /// `see the run ↵`: the task's row in Tasks.
    fn see_run(&mut self, cx: &mut Context<ChatView>) {
        self.store.update(cx, |s, cx| {
            s.ui.surface = Surface::Tasks;
            cx.notify();
        });
    }

    fn body_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<ChatView>) {
        let k = &ev.keystroke;
        if k.modifiers.control || k.modifiers.alt || k.modifiers.platform {
            return;
        }
        let id = self.chat_id(cx);
        if !self.store.read(cx).chats.list.iter().any(|c| c.id == id && c.held.is_some()) {
            return;
        }
        match k.key.as_str() {
            "r" => self.release(cx),
            "enter" => self.see_run(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// The picker's keys: ↑↓ move, Enter or 1–9 pick. Esc is the shell's (back to the box, the picker closed).
    fn picker_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<ChatView>) {
        let count = self.store.read(cx).shell.places.len();
        if count == 0 {
            return;
        }
        let key = ev.keystroke.key.as_str();
        match key {
            "up" => self.pick = (self.pick + count - 1) % count,
            "down" => self.pick = (self.pick + 1) % count,
            "enter" => self.choose(self.pick, window, cx),
            _ => match key.parse::<usize>() {
                Ok(n) if (1..=count.min(9)).contains(&n) => self.choose(n - 1, window, cx),
                _ => return,
            },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// This chat's next line runs in place `n`. New, §Data "Message box": `say {place}`; the core has no such field yet, so the
    /// pick stays in the app, with the chat.
    fn choose(&mut self, n: usize, window: &mut Window, cx: &mut Context<ChatView>) {
        let id = self.chat_id(cx);
        self.store.update(cx, |s, cx| {
            if let Some(p) = s.shell.places.get(n).cloned() {
                s.chats.by_id_mut(&id).next_place = p;
            }
            s.ui.place_open = false;
            cx.notify();
        });
        window.focus(&self.field.focus_handle(cx));
    }

    /// Opens or closes the picker from a click on the `in:` chip.
    fn flip_picker(&mut self, window: &mut Window, cx: &mut Context<ChatView>) {
        let right = self.pane == Pane::Right;
        let open = self.store.update(cx, |s, cx| {
            s.ui.place_open = !s.ui.place_open || s.ui.place_right != right;
            s.ui.place_right = right;
            cx.notify();
            s.ui.place_open
        });
        if open {
            self.pick = self.current_place(cx);
            window.focus(&self.picker_focus);
        } else {
            window.focus(&self.field.focus_handle(cx));
        }
    }

    /// The done-when chip: starts `:done ` in the box, to be typed on.
    fn start_done(&mut self, window: &mut Window, cx: &mut Context<ChatView>) {
        self.field.update(cx, |f, cx| f.set_text(":done ", cx));
        window.focus(&self.field.focus_handle(cx));
    }

    /// Keeps the list's item count in step with the chat: a new chat or fewer turns starts it again; new turns are added, and
    /// the old last turn is measured again (its strips moved to the new last).
    fn sync_list(&mut self, id: &str, count: usize, open: &[String]) {
        let (old_id, old) = (&self.shown.0, self.shown.1);
        if old_id != id || count < old {
            self.list.reset(count);
            self.open = open.iter().cloned().collect();
        } else if count > old {
            let from = old.saturating_sub(1);
            self.list.splice(from..old, count - from);
        }
        self.shown = (id.to_string(), count);
    }

    /// The width this pane gets, from the shell's layout (one surface under 900; else less the rail and the side stack, halved
    /// when split from 1600). Read only to fold the box's key hint away on a narrow pane.
    fn pane_width(&self, window: &Window, cx: &App) -> f32 {
        const NARROW: f32 = 900.0;
        const WIDE: f32 = 1600.0;
        const RAIL_AND_SIDE: f32 = 44.0 + 460.0;
        let w = f32::from(window.viewport_size().width);
        if w < NARROW {
            return w;
        }
        let s = self.store.read(cx);
        let split = w >= WIDE && s.ui.split && s.chats.open(&s.ui.closed).count() > 1;
        (w - RAIL_AND_SIDE) / if split { 2.0 } else { 1.0 }
    }
}

/// The strip under the last turn: the fixture's, or one made from the turn's state and `busy` (live).
fn live_strip(chat: &Chat, work: &[Work]) -> Option<Live> {
    if chat.live.is_some() {
        return chat.live.clone();
    }
    // A split turn's items already say what runs.
    let last = chat.turns.last().filter(|t| t.split.is_none())?;
    let text = match last.state {
        RunState::Running => work
            .iter()
            .find(|w| !last.task.is_empty() && w.task == last.task)
            .map(|w| w.label.clone())
            .unwrap_or_else(|| "working".into()),
        RunState::Waiting => "waits on you".into(),
        RunState::Stopped => "stopped".into(),
        RunState::Failed => "failed".into(),
        _ => return None,
    };
    Some(Live { text, waits_on: None, since_ms: last.at_ms, state: last.state })
}

impl Render for ChatView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<ChatView>) -> impl IntoElement {
        let t = cx.theme().t;
        let id = self.chat_id(cx);
        // Read in place, not copied: a running dot redraws the window every frame.
        let s = self.store.read(cx);
        let none = Chat::default();
        let chat = s.chats.list.iter().find(|c| c.id == id).unwrap_or(&none);
        let (count, next_done) = (chat.turns.len(), chat.next_done.clone());
        // The box and the empty chat's line name the same place: where this chat's next line runs.
        let (next, places, place_open) = (s.chats.next_place(&id, &s.shell.next_place), s.shell.places.clone(), s.ui.place_open);
        let empty = (count == 0).then(|| (chat.hint.clone(), next.clone()));
        let open = chat.open.clone();
        self.sync_list(&id, count, &open);
        let picker = place_open && self.shows_picker(cx);
        let compact = self.pane_width(window, cx) < 620.0;

        let body = if let Some((hint, at)) = empty {
            // The empty chat: one line, what to try and where it will run.
            let hint = if hint.is_empty() { "Say what to do.".to_string() } else { hint };
            div()
                .flex()
                .flex_1()
                .flex_wrap()
                .items_end()
                .content_end()
                .gap(px(sp::S8))
                .px(px(sp::S24))
                .pb(px(sp::S16))
                .text_size(px(ty::PROSE))
                .text_color(t.text_muted)
                .child(SharedString::from(hint))
                .when(!at.label.is_empty(), |d| d.child(div().flex().items_center().gap(px(sp::S6)).child("runs in").child(place(&t, &at))))
                .into_any_element()
        } else {
            let snap = Rc::new(Snap { id, now: crate::now_ms(), open: self.open.clone() });
            let view = cx.entity().downgrade();
            let store = self.store.clone();
            list(self.list.clone(), move |ix, _window, cx| turn::item(&snap, ix, &view, &store, cx))
                .flex_1()
                .min_h(px(0.0))
                .pt(px(sp::S16))
                .into_any_element()
        };

        let message_box = composer::message_box(self, &next_done, &next, &places, picker, compact, cx);
        // A narrow window's side stack is a bar, and on a chat it sits above the message box.
        let narrow = f32::from(window.viewport_size().width) < crate::shell::NARROW;
        let bar = narrow.then(|| crate::shell::narrow_bar(&self.store, self.store.read(cx), &t).mb(px(sp::S8)));
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w(px(0.0))
            .child(
                div()
                    .id(("chat-body", self.pane as usize))
                    .key_context("ChatBody")
                    .track_focus(&self.body_focus)
                    .on_key_down(cx.listener(Self::body_key))
                    .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, _| window.focus(&this.body_focus)))
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h(px(0.0))
                    .child(body),
            )
            .children(bar)
            .child(message_box)
    }
}
