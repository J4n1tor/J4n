//! Chat: the turns in a bottom-aligned virtual list, the live and held strips under the last turn, and the
//! message box with its place picker (Ctrl+P) and the dashed done-when chip (`:done <text>`).
//!
//! Both sources draw through one path: `chat.turns` as `model::chat` folds them from the wire's `chat` rows, or as a fixture
//! names them. The strips under the last turn come from `chat.live` / `chat.held` when given (fixture only, §Data "Held
//! strip"), else from the last turn's own state and what `busy` says its task waits on.

mod composer;
mod plan;
mod runs;
mod turn;

use super::{Pane, Registry, Slot};
use crate::model::chat::{Chat, Live};
use crate::model::shell::Work;
use crate::model::approval::Card;
use crate::model::{Note, Place, RunState, Store};
use crate::parts::{PageKey, Submit, TextField, page_list, place, sp, ty};
use crate::shell::layout::COLUMN_MAX;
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
    /// The chat, the turn count and the first turn's key the list was last told about.
    shown: (String, usize, String),
    /// Home asked J4n for the turns before the first one held, in this chat: when they come, the list goes to the first.
    home_asked: Option<String>,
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
            shown: (String::new(), 0, String::new()),
            home_asked: None,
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

    /// `see the run ↵`: the Tasks panel, on the task of the chat's last turn.
    fn see_run(&mut self, cx: &mut Context<ChatView>) {
        let id = self.chat_id(cx);
        self.store.update(cx, |s, cx| {
            let task = s.chats.list.iter().find(|c| c.id == id).and_then(|c| c.turns.last()).map(|t| t.task.clone()).filter(|t| !t.is_empty());
            if task.is_some() {
                s.tasks.view.selected = task;
            }
            s.show_panel(crate::model::panels::Panel::Tasks);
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

    /// The plan card's `change`: starts the line that changes the plan in the box, for the operator to finish; the read takes it.
    fn start_change(&mut self, window: &mut Window, cx: &mut Context<ChatView>) {
        self.field.update(cx, |f, cx| f.set_text("change the plan: ", cx));
        window.focus(&self.field.focus_handle(cx));
    }

    /// The done-when chip: starts `:done ` in the box, to be typed on.
    fn start_done(&mut self, window: &mut Window, cx: &mut Context<ChatView>) {
        self.field.update(cx, |f, cx| f.set_text(":done ", cx));
        window.focus(&self.field.focus_handle(cx));
    }

    /// Keeps the list's item count in step with the chat: a new chat or fewer turns starts it again; older turns J4n sent
    /// in front are added there, so what is in view stays; new turns are added at the end, and the old last turn is
    /// measured again (its strips moved to the new last). `keys`: the chat's turns' keys, in order.
    fn sync_list(&mut self, id: &str, keys: &[&str], open: &[String]) {
        let count = keys.len();
        let first = keys.first().copied().unwrap_or_default();
        let (old_id, old, old_first) = (self.shown.0.as_str(), self.shown.1, self.shown.2.as_str());
        let before = (old_id == id && first != old_first).then(|| keys.iter().position(|k| *k == old_first)).flatten();
        if old_id != id || count < old || (first != old_first && before.is_none() && old > 0) {
            self.list.reset(count);
            self.open = open.iter().cloned().collect();
        } else {
            let before = before.unwrap_or(0);
            if before > 0 {
                self.list.splice(0..0, before);
            }
            let (old, now) = (old + before, count);
            if now > old {
                let from = old.saturating_sub(1).max(before);
                self.list.splice(from..old, now - from);
            }
            // The older turns Home asked for came: the list goes to the first of them.
            if before > 0 && self.home_asked.as_deref() == Some(id) {
                self.home_asked = None;
                page_list(&self.list, PageKey::Home);
            }
        }
        self.shown = (id.to_string(), count, first.to_string());
    }

    /// PageUp, PageDown, Home and End move the conversation from the message box too; Home and End only when the box is
    /// empty (else they move its caret) or with Ctrl. Home at the first turn held asks J4n for the ones before it.
    fn page_key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<ChatView>) {
        let Some(key) = PageKey::of(&ev.keystroke) else { return };
        let in_box = self.field.focus_handle(cx).is_focused(window);
        if key.is_ends() && in_box && !ev.keystroke.modifiers.control && !self.field.read(cx).text().is_empty() {
            return;
        }
        let id = self.chat_id(cx);
        let older = self.store.read(cx).chats.list.iter().find(|c| c.id == id).map_or(0, |c| c.older);
        page_list(&self.list, key);
        if key == PageKey::Home && older > 0 && cx.global::<source::Outbox>().older(&id) {
            self.home_asked = Some(id);
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The width this pane gets, from the shell's layout, at most the chat's column. Read only to fold the box's key hint
    /// away on a narrow pane.
    fn pane_width(&self, cx: &App) -> f32 {
        self.store.read(cx).layout().pane_w.min(COLUMN_MAX)
    }
}

/// The strip under the last turn: the fixture's, or one made from the turn's state, `busy` and the cards (live). Its words are
/// what the turn's task is doing (or the only work there is) since that began; a turn that waits names the card it waits on.
fn live_strip(chat: &Chat, work: &[Work], cards: &[Card]) -> Option<Live> {
    if chat.live.is_some() {
        return chat.live.clone();
    }
    // A split turn's items already say what runs.
    let last = chat.turns.last().filter(|t| t.split.is_none())?;
    let doing = work.iter().find(|w| !last.task.is_empty() && w.task == last.task).or(match work {
        [only] => Some(only),
        _ => None,
    });
    let mut since_ms = last.at_ms;
    let mut waits_on = None;
    let text = match last.state {
        RunState::Running => match doing {
            Some(w) => {
                since_ms = w.since_ms.max(since_ms);
                w.label.clone()
            }
            None => "working".into(),
        },
        // What it waits on, by the card's own words; the strip adds `waits on you → A` after them.
        RunState::Waiting => match cards.iter().find(|c| !last.task.is_empty() && c.task == last.task) {
            Some(c) => {
                waits_on = Some(c.letter);
                crate::model::flat(&[c.verb.as_str(), c.target.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" "))
            }
            None => "waits on you".into(),
        },
        RunState::Stopped => "stopped".into(),
        RunState::Failed => "failed".into(),
        _ => return None,
    };
    Some(Live { text, waits_on, since_ms, state: last.state })
}

impl Render for ChatView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<ChatView>) -> impl IntoElement {
        let t = cx.theme().t;
        let id = self.chat_id(cx);
        // Read in place, not copied: a running dot redraws the window every frame.
        let s = self.store.read(cx);
        let none = Chat::default();
        let chat = s.chats.list.iter().find(|c| c.id == id).unwrap_or(&none);
        let (count, next_done) = (chat.turns.len(), chat.next_done.clone());
        let keys: Vec<&str> = chat.turns.iter().map(|t| t.key.as_str()).collect();
        // The box and the empty chat's line name the same place: where this chat's next line runs.
        let (next, places, place_open) = (s.chats.next_place(&id, &s.shell.next_place), s.shell.places.clone(), s.ui.place_open);
        let empty = (count == 0).then(|| (chat.hint.clone(), next.clone()));
        let open = chat.open.clone();
        self.sync_list(&id, &keys, &open);
        let picker = place_open && self.shows_picker(cx);
        let compact = self.pane_width(cx) < 620.0;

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

        let runs_header = runs::header(self, &self.chat_id(cx), cx);
        let message_box = composer::message_box(self, &next_done, &next, &places, picker, compact, cx);
        // Prose and the box sit in one centred column, so a wide pane does not stretch the lines.
        div()
            .flex()
            .flex_col()
            .items_center()
            .size_full()
            .min_w(px(0.0))
            .capture_key_down(cx.listener(Self::page_key))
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
                    .w_full()
                    .max_w(px(COLUMN_MAX))
                    .min_h(px(0.0))
                    .children(runs_header)
                    .child(body),
            )
            .child(div().flex_none().w_full().max_w(px(COLUMN_MAX)).child(message_box))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::chat::Turn;

    #[test]
    fn a_waiting_turn_names_its_card_once() {
        let turn = Turn { task: "t1".into(), state: RunState::Waiting, ..Turn::default() };
        let chat = Chat { turns: vec![turn], ..Chat::default() };
        let card = Card { letter: 'A', verb: "write".into(), target: "notes.txt".into(), task: "t1".into(), ..Card::default() };
        let live = live_strip(&chat, &[], &[card]).expect("a strip");
        assert_eq!((live.text.as_str(), live.waits_on), ("write notes.txt", Some('A')));
        // No card of its task: the words say it waits, and nothing follows them.
        let live = live_strip(&chat, &[], &[]).expect("a strip");
        assert_eq!((live.text.as_str(), live.waits_on), ("waits on you", None));
    }
}
