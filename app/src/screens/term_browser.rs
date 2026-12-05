//! The terminal (TM1) and the browser link (BR1; the sign-in windows W1/W2).
//!
//! Terminal, live: the `term` topic's session drawn as its screen (rows of text, each one styled text in full colour), the
//! sessions as tabs in the header with `+` for a new terminal of the operator's own, every key to the program but the app's two
//! (Ctrl+Space, the prefix; Ctrl+` hides the panel), Ctrl+Shift+V pastes, the wheel and Shift+PgUp/PgDn scroll back. A shell that
//! speaks the prompt marks can be drawn as blocks (a card per command) or compact (a line per command, a click unfolds it), switched
//! in the header or with Ctrl+Space then L; a full-screen program shows as its screen while it runs. A question the app has no card
//! for opens as a `j4n form` tab. From a
//! fixture: command blocks (the prompt line, the output in the palette's ANSI 16, the foot `exit n · 80ms · by`), a held line
//! dashed with its card letter, and in the header who has the keys with `take over Ctrl+Space`.
//!
//! Browser: the 32 px line (account place, what J4n does now), and open, J4n's page actions as rows and the scraped rows as a
//! table. Its topic is not served yet (§Data "Browser link / strip"): it draws from the fixture, and live shows its empty state.
//! A browser ask (a card of kind `browser`) shows in the link of its account as well as in Waiting on you.

mod ansi;

use super::{Registry, Slot};
use crate::model::approval::CardKind;
use crate::model::term_browser::{BrowserModel, Look, ShellBlock, TermBlock, TermScreen};
use crate::model::{Note, Store};
use crate::parts::{Dot, Grp, GrpItem, GrpTone, MONO_FONT, Press, age, agent_dot, caps, empty_state, kc, model_label, place, r, sp, status_dot, ty, with_key};
use crate::shell::keys::{BackToInput, OpenPalette, PopOut};
use crate::source::{Outbox, say};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, AppContext, Context, Entity, FocusHandle, FontWeight, HighlightStyle, InteractiveElement, IntoElement, KeyBinding,
    KeyDownEvent, MouseButton, NoAction, ParentElement, Render, ScrollHandle, ScrollWheelEvent, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription,
    Window, actions, canvas, div, px, Bounds, Pixels,
};
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

actions!(
    term,
    [
        /// Ctrl+Space: the operator takes the terminal's keys from the agent.
        TakeOver
    ]
);

/// A line of the terminal grid: Fragment Mono 12 on an 18 px row.
const GRID_ROW: f32 = 18.0;
/// The held line and a block's foot.
const HELD_H: f32 = 30.0;
const FOOT_H: f32 = 22.0;
/// The browser's page-action columns: the verb and the age.
const VERB_W: f32 = 44.0;
const AGE_W: f32 = 40.0;
/// The tag of who has the keys: as high as the place tag beside it.
const TAG_H: f32 = 18.0;
/// The widest a session's tab gets before its title is cut.
const TAB_W: f32 = 160.0;
/// An account's colour dot in the windows list.
const DOT: f32 = 6.0;
/// A row of the scraped table.
const TABLE_ROW_H: f32 = 24.0;
/// The text cursor at the prompt.
const CURSOR_W: f32 = 7.0;
const CURSOR_H: f32 = 14.0;

/// The window's chords a focused terminal keeps for itself (`terminal.md` §4.3b): a shell or a TUI in it needs Ctrl+K, Ctrl+W,
/// Esc and the rest. Only Ctrl+Space is the app's there, the prefix: Ctrl+Space then Esc goes back to the message box, then K
/// opens Ctrl+K; Ctrl+Space twice sends it on.
/// Ctrl+` is not kept: it is the Terminal panel's own key, and pressed in a focused terminal it hides the panel. The panels'
/// other chords are kept (Ctrl+J is a line feed in a shell); Ctrl+Space then O takes the panel out to its window or back.
const TERMINAL_KEEPS: [&str; 30] = [
    "ctrl-k", "ctrl-p", "ctrl-1", "ctrl-2", "ctrl-3", "ctrl-4", "ctrl-5", "ctrl-6", "ctrl-7", "ctrl-8", "ctrl-9", "ctrl-w", "ctrl-\\",
    "alt-1", "alt-2", "alt-3", "alt-4", "ctrl-b", "ctrl-j", "ctrl-shift-a", "ctrl-shift-o", "ctrl-alt-left", "ctrl-alt-right", "ctrl-alt-up", "ctrl-alt-down", "escape",
    "ctrl-alt-p", "ctrl-alt-l", "ctrl-alt-m", "ctrl-q",
];

pub fn register(reg: &mut Registry, store: &Entity<Store>, _window: &mut Window, cx: &mut App) {
    // Ctrl+Space works wherever focus is: taking the keys back must never depend on where the operator clicked last.
    cx.bind_keys([KeyBinding::new("ctrl-space", TakeOver, None)]);
    // A binding of no action in the terminal's context hides the shell's binding of the same chord there, so the key reaches
    // the terminal's own handler.
    cx.bind_keys(TERMINAL_KEEPS.map(|keys| KeyBinding::new(keys, NoAction, Some("Terminal"))));
    let s = store.clone();
    cx.on_action(move |_: &TakeOver, cx| take_over(&s, cx));
    panel_views(reg, store, cx);
}

pub fn panel_views(reg: &mut Registry, store: &Entity<Store>, cx: &mut App) {
    let term = cx.new(|cx| TermView::new(store.clone(), cx));
    reg.put_focus(Slot::Terminal, term.read(cx).focus.clone());
    reg.put(Slot::Terminal, term);
    reg.put(Slot::TerminalHead, Part::view(store, term_head, cx));
    reg.put(Slot::Browser, Part::view(store, browser_body, cx));
    reg.put(Slot::BrowserHead, Part::view(store, browser_head, cx));
}

/// A view drawn from the store by a plain function that may add clicks (it gets the store's handle to update it).
struct Part {
    draw: fn(&Entity<Store>, &Store, &Theme) -> AnyElement,
    store: Entity<Store>,
    _watch: Subscription,
}

impl Part {
    fn view(store: &Entity<Store>, draw: fn(&Entity<Store>, &Store, &Theme) -> AnyElement, cx: &mut App) -> Entity<Part> {
        cx.new(|cx: &mut Context<Part>| Part { draw, store: store.clone(), _watch: cx.observe(store, |_, _, cx| cx.notify()) })
    }
}

impl Render for Part {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Part>) -> impl IntoElement {
        let theme = cx.theme().clone();
        (self.draw)(&self.store, self.store.read(cx), &theme)
    }
}

/// The operator takes the keys. In a fixture the agent lets go at once; live this is the action `term.take` (§Data
/// "Terminal"), which the core does not take yet.
fn take_over(store: &Entity<Store>, cx: &mut App) {
    if cx.global::<Outbox>().is_live() {
        return;
    }
    store.update(cx, |s, cx| {
        if s.term.keys.take().is_some() {
            cx.notify();
        }
    });
}

/// The terminal: the blocks, newest at the foot, kept scrolled to the foot as blocks come.
struct TermView {
    store: Entity<Store>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    blocks: usize,
    /// What the operator types at the prompt.
    line: String,
    /// Ctrl+Space was pressed: the next key is the app's.
    armed: bool,
    /// The grid's bounds as last laid out, for the size the pane holds.
    seen: Rc<Cell<Option<Bounds<Pixels>>>>,
    /// The session and the size last sent as `term.resize`, so a size is sent once, when it changes.
    sized: Option<(String, String, u16, u16)>,
    /// Wheel movement not yet a whole line, in pixels.
    wheel: f32,
    /// The compact lines unfolded, by session and block number.
    unfolded: std::collections::HashSet<(String, usize)>,
    /// What the blocks list showed last (the session, its blocks, the live rows): it is kept at its foot when that changes.
    tail: (String, usize, usize),
    _watch: Subscription,
}

impl TermView {
    fn new(store: Entity<Store>, cx: &mut Context<TermView>) -> TermView {
        let scroll = ScrollHandle::new();
        scroll.scroll_to_bottom();
        let watch = cx.observe(&store, |this: &mut TermView, store, cx| {
            // the questions that wait for a form tab: opened here, where the outbox is
            if !store.read(cx).term.to_open.is_empty() && cx.global::<Outbox>().is_live() {
                for argv in store.update(cx, |s, _| std::mem::take(&mut s.term.to_open)) {
                    cx.global::<Outbox>().send(j4n_wire::Client::TermOpen { id: crate::source::next_id(), argv, cwd: String::new() });
                }
            }
            let n = store.read(cx).term.blocks.len();
            if n != this.blocks {
                this.blocks = n;
                this.scroll.scroll_to_bottom();
            }
            cx.notify();
        });
        // A running command's time ticks every second; nothing is drawn again while nothing runs.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |view, cx| {
                    if view.store.read(cx).term.blocks.iter().any(|b| b.exit.is_none() && b.held.is_none()) {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        let blocks = store.read(cx).term.blocks.len();
        TermView {
            store,
            focus: cx.focus_handle(),
            scroll,
            blocks,
            line: String::new(),
            armed: false,
            seen: Rc::default(),
            sized: None,
            wheel: 0.0,
            unfolded: Default::default(),
            tail: Default::default(),
            _watch: watch,
        }
    }

    /// Ctrl+Space in the terminal: the agent's keys come to the operator; when they are the operator's already, it arms the
    /// prefix, and a second press sends it on.
    fn prefix(&mut self, cx: &mut Context<TermView>) {
        if self.store.read(cx).term.keys.is_some() {
            take_over(&self.store, cx);
        } else {
            self.armed = !self.armed;
        }
        cx.notify();
    }

    /// Every key of a focused terminal is the terminal's: typed at the prompt while the operator has the keys, else dropped (an
    /// agent types there). After the prefix, Esc goes back to the message box, K opens Ctrl+K and O takes the panel out to its
    /// own window (or docks it back from there).
    fn key(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<TermView>) {
        cx.stop_propagation();
        let k = &ev.keystroke;
        if self.armed {
            self.armed = false;
            match k.key.as_str() {
                "escape" => window.dispatch_action(Box::new(BackToInput), cx),
                "k" => window.dispatch_action(Box::new(OpenPalette), cx),
                "o" => window.dispatch_action(Box::new(PopOut), cx),
                "l" => {
                    if let Some(sc) = self.store.read(cx).term.screen.clone() {
                        let at = Look::ALL.iter().position(|(l, _)| *l == sc.picked()).unwrap_or(0);
                        set_look(&sc, Look::ALL[(at + 1) % Look::ALL.len()].0, cx);
                    }
                }
                _ => {}
            }
            cx.notify();
            return;
        }
        // a session J4n holds: every key goes to its program, and the operator takes the keys from code at the first one
        if let Some(sc) = &self.store.read(cx).term.screen {
            let (task, session) = (sc.task.clone(), sc.session.clone());
            let m = &k.modifiers;
            // Ctrl+Shift+V pastes (Ctrl+V is the program's), bracketed when the program asked for it
            if m.control && m.shift && k.key.eq_ignore_ascii_case("v") {
                let paste = sc.paste;
                if let Some(text) = cx.read_from_clipboard().and_then(|c| c.text()).filter(|t| !t.is_empty() && !sc.exited) {
                    cx.global::<Outbox>().send(j4n_wire::Client::TermInput { id: crate::source::next_id(), task, session, keys: Vec::new(), text: pasted(&text, paste) });
                }
                return;
            }
            // Shift+PgUp/PgDn scroll one of the operator's own terminals back by a screen
            if m.shift && !m.control && matches!(k.key.as_str(), "pageup" | "pagedown") && sc.yours() && !sc.alt {
                let page = i32::from(sc.size.1.max(2)) - 1;
                let lines = if k.key == "pageup" { page } else { -page };
                cx.global::<Outbox>().send(j4n_wire::Client::TermScroll { id: crate::source::next_id(), task, session, lines });
                return;
            }
            if let Some((keys, text)) = term_key(k)
                && !sc.exited
            {
                cx.global::<Outbox>().send(j4n_wire::Client::TermInput { id: crate::source::next_id(), task, session, keys, text });
            }
            return;
        }
        // live with no session: Enter opens a terminal of the operator's own
        if cx.global::<Outbox>().is_live() {
            if k.key == "enter" {
                open_terminal(&self.store, cx);
            }
            return;
        }
        if self.store.read(cx).term.keys.is_some() {
            return;
        }
        let plain = !(k.modifiers.control || k.modifiers.alt || k.modifiers.platform);
        match k.key.as_str() {
            "enter" => self.run_line(cx),
            "backspace" => {
                self.line.pop();
            }
            _ => match &k.key_char {
                Some(ch) if plain && !ch.chars().any(char::is_control) => self.line.push_str(ch),
                // A chord the shell in it would take (Ctrl+C, Alt+.): it goes to the shell once `term.input` is served.
                _ => return,
            },
        }
        cx.notify();
    }

    /// The PTY follows the pane: from the grid's bounds of the last frame, the columns and rows of Fragment Mono 12 that fit, sent as
    /// `term.resize` when they differ from what was sent for this session. A program then redraws for the new size (SIGWINCH); a
    /// resize moves nothing and leaves the driver as it is.
    fn follow_pane(&mut self, window: &mut Window, cx: &mut Context<TermView>) {
        let Some(b) = self.seen.get() else { return };
        let Some(sc) = &self.store.read(cx).term.screen else { return };
        if sc.exited {
            return;
        }
        let ts = window.text_system();
        let font = ts.resolve_font(&gpui::font(MONO_FONT));
        let Ok(cell) = ts.em_advance(font, px(ty::ROW)) else { return };
        let Some((cols, rows)) = grid_fits(f32::from(b.size.width), f32::from(b.size.height), f32::from(cell)) else { return };
        let want = (sc.task.clone(), sc.session.clone(), cols, rows);
        if self.sized.as_ref() == Some(&want) {
            return;
        }
        let (task, session, held) = (want.0.clone(), want.1.clone(), sc.size == (cols, rows));
        self.sized = Some(want);
        if held {
            return; // the program has this size already
        }
        cx.global::<Outbox>().send(j4n_wire::Client::TermResize { id: crate::source::next_id(), task, session, cols, rows });
    }

    /// Enter at a fixture's prompt: the line is shown as the operator's block, run nowhere (live, the keys go to a session).
    fn run_line(&mut self, cx: &mut Context<TermView>) {
        let cmd = std::mem::take(&mut self.line);
        if cmd.trim().is_empty() {
            return;
        }
        self.store.update(cx, |s, cx| {
            s.term.blocks.push(TermBlock { cmd, output: vec!["(a fixture: nothing ran)".into()], by: "you".into(), exit: Some(0), ..TermBlock::default() });
            cx.notify();
        });
    }

    /// The wheel over a session: one of the operator's own scrolls back (a line a row of wheel), a program on the alternate screen
    /// gets arrow keys, as terminals give a pager or an editor the wheel.
    fn wheel(&mut self, ev: &ScrollWheelEvent, cx: &mut Context<TermView>) {
        let Some(sc) = &self.store.read(cx).term.screen else { return };
        self.wheel += f32::from(ev.delta.pixel_delta(px(GRID_ROW)).y);
        let lines = (self.wheel / GRID_ROW).trunc();
        if lines == 0.0 || sc.exited {
            return;
        }
        self.wheel -= lines * GRID_ROW;
        let (task, session, n) = (sc.task.clone(), sc.session.clone(), lines as i32);
        let out = cx.global::<Outbox>();
        if sc.alt {
            let key = if n > 0 { "Up" } else { "Down" };
            out.send(j4n_wire::Client::TermInput { id: crate::source::next_id(), task, session, keys: vec![key.to_string(); n.unsigned_abs().min(10) as usize], text: String::new() });
        } else if sc.yours() {
            out.send(j4n_wire::Client::TermScroll { id: crate::source::next_id(), task, session, lines: n * 3 });
        }
        cx.stop_propagation();
    }
}

/// Text to paste as the program reads it: inside the bracketed-paste marks when it asked for them (a mark inside the text is
/// dropped, so a paste cannot end itself early), else as it is.
fn pasted(text: &str, bracketed: bool) -> String {
    if bracketed { format!("\x1b[200~{}\x1b[201~", text.replace("\x1b[201~", "")) } else { text.to_string() }
}

/// A new terminal of the operator's own (`term.open`): the login shell in the project's folder. The ack picks it.
fn open_terminal(store: &Entity<Store>, cx: &mut App) {
    cx.global::<Outbox>().send(j4n_wire::Client::TermOpen { id: crate::source::next_id(), argv: Vec::new(), cwd: String::new() });
    store.update(cx, |s, cx| {
        s.term.pick = None;
        cx.notify();
    });
}

impl Render for TermView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<TermView>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let focused = self.focus.is_focused(window);
        let term = &self.store.read(cx).term;
        let body = div()
            .id("term-blocks")
            .key_context("Terminal")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, _: &TakeOver, _, cx| this.prefix(cx)))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, _| window.focus(&this.focus)))
            .flex()
            .flex_col()
            .gap(px(sp::S8))
            .size_full()
            .p(px(sp::S10))
            .text_size(px(ty::ROW));
        if term.screen.is_some() {
            self.follow_pane(window, cx);
        }
        let term = &self.store.read(cx).term;
        if let Some(sc) = term.screen.clone().filter(|sc| sc.drawn() != Look::Raw) {
            let seen = self.seen.clone();
            let sizer = canvas(move |bounds, _, _| seen.set(Some(bounds)), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
            return self.shell_blocks(&theme, &sc, focused, body.relative().child(sizer), cx);
        }
        if let Some(sc) = &term.screen {
            let seen = self.seen.clone();
            let sizer = canvas(move |bounds, _, _| seen.set(Some(bounds)), |_, _, _, _| {}).absolute().top_0().left_0().size_full();
            // the screen fills the pane it was sized for: it never scrolls as a list (the wheel scrolls the program's own lines)
            return body
                .relative()
                .overflow_hidden()
                .on_scroll_wheel(cx.listener(|this, ev: &ScrollWheelEvent, _, cx| this.wheel(ev, cx)))
                .child(sizer)
                .gap(px(0.0))
                .font_family(MONO_FONT)
                .line_height(px(GRID_ROW))
                .children((0..sc.rows.len()).map(|n| screen_line(&t, sc, n, focused)));
        }
        if cx.global::<Outbox>().is_live() {
            let store = self.store.clone();
            let hover = t.text;
            let new = div()
                .id("term-new")
                .text_color(t.text_muted)
                .press_with(&t, move |st| st.text_color(hover))
                .child(with_key(&t, "new terminal", "Enter"))
                .on_click(move |_, _, cx| {
                    cx.stop_propagation();
                    open_terminal(&store, cx);
                });
            return body.p_0().child(empty_state(&t, "No terminal open.", None).child(div().flex().child(new)));
        }
        if term.blocks.is_empty() && term.place.label.is_empty() {
            return body.p_0().child(empty_state(&t, "No terminal open.", Some("J4n opens one when a task runs a program.")));
        }
        let now = crate::now_ms();
        body.track_scroll(&self.scroll).overflow_y_scroll().children(term.blocks.iter().enumerate().map(|(n, b)| match b.held {
            Some(letter) => held_line(&t, b, letter),
            None => block(&theme, n, b, now, true),
        }))
        .child(prompt(&t, &self.line, term.keys.is_none(), focused))
        .when(self.armed, |d| {
            d.child(div().flex().gap(px(sp::S12)).text_color(t.text_faint).child(with_key(&t, "back", "Esc")).child(with_key(&t, "go", "K")).child(with_key(&t, "window", "O")))
        })
    }
}

impl TermView {
    /// A shell drawn from its marks: the commands that ended (a card each, or a line each in compact, a click unfolding it), then the
    /// live part of the screen: the command that runs in a card of its own, or the prompt with its cursor. Kept at the foot as it grows.
    fn shell_blocks(&mut self, theme: &Theme, sc: &TermScreen, focused: bool, body: gpui::Stateful<gpui::Div>, cx: &mut Context<TermView>) -> gpui::Stateful<gpui::Div> {
        let t = theme.t;
        let now = crate::now_ms();
        let first = sc.count.saturating_sub(sc.blocks.len());
        let live = sc.live.clone().unwrap_or_default();
        // the live rows: from where the prompt or the output starts to the cursor or the last row with text, whichever is lower
        let last = sc.rows.iter().rposition(|r| !r.is_empty()).unwrap_or(0).max(sc.cursor.0).min(sc.rows.len().saturating_sub(1));
        let rows: Vec<AnyElement> = (live.from.min(last)..=last).filter(|n| *n < sc.rows.len()).map(|n| screen_line(&t, sc, n, focused)).collect();
        let tail = (sc.id(), sc.count, rows.len() + usize::from(live.cmd.is_some()));
        if tail != self.tail {
            self.tail = tail;
            self.scroll.scroll_to_bottom();
        }
        let compact = sc.drawn() == Look::Compact;
        // the list scrolls inside the pane, apart from the sizer, which measures the pane itself
        let mut list = div().id("term-list").flex().flex_col().size_full().gap(px(if compact { sp::S2 } else { sp::S8 })).track_scroll(&self.scroll).overflow_y_scroll().font_family(MONO_FONT).line_height(px(GRID_ROW));
        for (i, b) in sc.blocks.iter().enumerate() {
            let key = (sc.id(), first + i);
            list = list.child(if compact {
                let open = self.unfolded.contains(&key);
                let line = compact_line(&t, b, open, first + i).on_click(cx.listener(move |this, _, _, cx| {
                    if !this.unfolded.remove(&key) {
                        this.unfolded.insert(key.clone());
                    }
                    cx.notify();
                }));
                div().flex().flex_col().flex_none().child(line).when(open, |d| d.child(unfolded(&t, b))).into_any_element()
            } else {
                block(theme, first + i, &as_block(b), now, false)
            });
        }
        list = list.child(match live.cmd {
            Some(cmd) => {
                let running = TermBlock { cmd, started_ms: live.at_ms, ..TermBlock::default() };
                live_block(theme, &running, rows, now)
            }
            // the prompt lines up with the cards' text, or with the compact lines'
            None => div().flex().flex_col().flex_none().px(px(if compact { sp::S6 } else { sp::S2 })).children(rows).into_any_element(),
        });
        body.overflow_hidden().child(list)
    }
}

/// A block as the card draws it: the lines past those sent said as one line.
fn as_block(b: &ShellBlock) -> TermBlock {
    let mut output = b.out.clone();
    if b.more > 0 {
        output.push(format!("… {} more lines", b.more));
    }
    TermBlock { cmd: b.cmd.clone(), output, exit: b.exit, ms: b.ms, started_ms: b.at_ms, ..TermBlock::default() }
}

/// A command in one line: `$ command`, its exit status (a failed one in `error`) and its time.
fn compact_line(t: &Tokens, b: &ShellBlock, open: bool, n: usize) -> gpui::Stateful<gpui::Div> {
    let hover = t.text;
    let code = b.exit.unwrap_or(0);
    div()
        .id(("term-line", n))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .h(px(GRID_ROW + 4.0))
        .px(px(sp::S6))
        .rounded(px(r::BUTTON))
        .whitespace_nowrap()
        .text_color(t.text_muted)
        .when(open, |d| d.bg(t.raised))
        .press_with(t, move |st| st.text_color(hover))
        .child(div().flex_none().text_color(t.text_faint).child(if open { "▾" } else { "▸" }))
        .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_color(t.text).child(SharedString::from(b.cmd.clone())))
        .child(div().flex_none().text_size(px(ty::CAPS)).text_color(if code == 0 { t.ok } else { t.error }).child(SharedString::from(format!("exit {code}"))))
        .child(div().flex_none().text_size(px(ty::CAPS)).text_color(t.text_faint).child(SharedString::from(span(b.ms))))
}

/// A compact line's output, unfolded under it.
fn unfolded(t: &Tokens, b: &ShellBlock) -> AnyElement {
    let lines = as_block(b).output;
    div()
        .flex()
        .flex_col()
        .ml(px(sp::S10))
        .pl(px(sp::S8))
        .py(px(sp::S2))
        .border_l_1()
        .border_color(t.border_subtle)
        .text_color(t.text)
        .when(lines.is_empty(), |d| d.text_color(t.text_faint).child("no output"))
        .children(lines.iter().map(|l| grid_line(t, l)))
        .into_any_element()
}

/// The command that runs: its line, the live rows of the screen as its output, and the foot `running · 3s`.
fn live_block(theme: &Theme, b: &TermBlock, rows: Vec<AnyElement>, now: u64) -> AnyElement {
    let t = &theme.t;
    let head = div()
        .flex()
        .gap(px(sp::S6))
        .px(px(sp::S8))
        .pt(px(sp::S6))
        .child(div().flex_none().text_color(t.text_faint).child("$"))
        .child(div().min_w(px(0.0)).text_color(t.text).child(SharedString::from(b.cmd.clone())));
    let foot = div()
        .flex()
        .items_center()
        .gap(px(sp::S6))
        .h(px(FOOT_H))
        .px(px(sp::S8))
        .border_t_1()
        .border_color(t.border_subtle)
        .text_size(px(ty::CAPS))
        .whitespace_nowrap()
        .child(status_dot(theme, ("term-live", 0usize), Dot::Runs, DOT))
        .child(div().text_color(t.running).child("running"))
        .child(div().text_color(t.text_faint).child("·"))
        .child(div().text_color(t.text_muted).child(SharedString::from(age(now.saturating_sub(b.started_ms)))));
    div()
        .flex()
        .flex_col()
        .flex_none()
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::BUTTON))
        .child(head)
        .child(div().flex().flex_col().px(px(sp::S8)).pb(px(sp::S6)).children(rows))
        .child(foot)
        .into_any_element()
}

/// Ask J4n to draw the shown session as `look` (`term.look`; the session keeps it).
fn set_look(sc: &TermScreen, look: Look, cx: &mut App) {
    cx.global::<Outbox>().send(j4n_wire::Client::TermLook { id: crate::source::next_id(), task: sc.task.clone(), session: sc.session.clone(), look: look.word().into() });
}

/// One command: the prompt line, its output, and the foot `exit n · 80ms · by` (a failed exit in `error`); `who` names who ran it.
fn block(theme: &Theme, n: usize, b: &TermBlock, now: u64, who: bool) -> AnyElement {
    let t = &theme.t;
    let line = div()
        .flex()
        .gap(px(sp::S6))
        .px(px(sp::S8))
        .pt(px(sp::S6))
        .font_family(MONO_FONT)
        .line_height(px(GRID_ROW))
        .child(div().flex_none().text_color(t.text_faint).child("$"))
        .child(div().min_w(px(0.0)).text_color(t.text).child(SharedString::from(b.cmd.clone())));
    let output = div()
        .flex()
        .flex_col()
        .px(px(sp::S8))
        .pb(px(sp::S6))
        .font_family(MONO_FONT)
        .line_height(px(GRID_ROW))
        .text_color(t.text)
        .children(b.output.iter().map(|l| grid_line(t, l)));

    let dot = || div().text_color(t.text_faint).child("·");
    let mut foot = div()
        .flex()
        .items_center()
        .gap(px(sp::S6))
        .h(px(FOOT_H))
        .px(px(sp::S8))
        .border_t_1()
        .border_color(t.border_subtle)
        .text_size(px(ty::CAPS))
        .whitespace_nowrap();
    foot = match b.exit {
        Some(code) => foot
            .child(div().text_color(if code == 0 { t.ok } else { t.error }).child(SharedString::from(format!("exit {code}"))))
            .child(dot())
            .child(div().text_color(t.text_muted).child(SharedString::from(span(b.ms)))),
        None => foot
            .child(status_dot(theme, ("term-run", n), Dot::Runs, DOT))
            .child(div().text_color(t.running).child("running"))
            .child(dot())
            .child(div().text_color(t.text_muted).child(SharedString::from(age(now.saturating_sub(b.started_ms))))),
    };
    if who {
        foot = foot.child(dot()).child(by(t, b));
    }

    div()
        .flex()
        .flex_col()
        .flex_none()
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::BUTTON))
        .child(line)
        .when(!b.output.is_empty(), |d| d.child(output))
        .child(foot)
        .into_any_element()
}

/// A line the Gate holds: dashed, who would run it, and the letter of the card that waits on the operator.
fn held_line(t: &Tokens, b: &TermBlock, letter: char) -> AnyElement {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S8))
        .h(px(HELD_H))
        .px(px(sp::S8))
        .border_1()
        .border_dashed()
        .border_color(t.border_strong)
        .rounded(px(r::BUTTON))
        .whitespace_nowrap()
        .child(by(t, b))
        .child(div().flex_1().min_w(px(0.0)).overflow_hidden().font_family(MONO_FONT).text_color(t.text_muted).child(SharedString::from(b.cmd.clone())))
        .child(div().flex_none().text_color(t.warn).child("waits on you"))
        .child(kc(t, letter.to_string()))
        .into_any_element()
}

/// Who ran a command: `you`, or the agent in its colour.
fn by(t: &Tokens, b: &TermBlock) -> AnyElement {
    if b.slot == 0 {
        return div().flex_none().text_color(t.text_muted).child(SharedString::from(if b.by.is_empty() { "you".to_string() } else { b.by.clone() })).into_any_element();
    }
    div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.agent(b.slot)).child(SharedString::from(b.by.clone())).into_any_element()
}

/// One line of output in the grid font, its SGR colours as runs from the palette's ANSI 16.
fn grid_line(t: &Tokens, raw: &str) -> AnyElement {
    let line = ansi::parse(raw);
    if line.text.is_empty() {
        return div().h(px(GRID_ROW)).into_any_element();
    }
    let runs = line.runs.into_iter().map(|(range, st)| {
        (
            range,
            HighlightStyle {
                color: st.fg.map(|n| t.ansi(n)),
                background_color: st.bg.map(|n| t.ansi(n)),
                fade_out: st.dim.then_some(0.4),
                ..HighlightStyle::default()
            },
        )
    });
    div().child(StyledText::new(line.text).with_highlights(runs)).into_any_element()
}

/// The columns and rows a grid of `cell` px wide cells on [`GRID_ROW`] px rows fills in a pane of `w` × `h` px, less the pane's
/// padding; none while the pane is not laid out. Kept between 20 × 5 and 300 × 120, so a pane caught mid-layout never shrinks a
/// program to nothing.
fn grid_fits(w: f32, h: f32, cell: f32) -> Option<(u16, u16)> {
    if w <= 0.0 || h <= 0.0 || cell <= 0.0 {
        return None;
    }
    let cols = ((w - 2.0 * sp::S10) / cell).floor().clamp(20.0, 300.0) as u16;
    let rows = ((h - 2.0 * sp::S10) / GRID_ROW).floor().clamp(5.0, 120.0) as u16;
    Some((cols, rows))
}

/// A key of the terminal as `term.input` takes it: key names (`term_send`'s) where the program's cursor mode changes the bytes
/// (the arrows, Home, End), else the bytes a terminal sends, as text: a chord with Ctrl or Alt, the function keys, Shift+Tab.
fn term_key(k: &gpui::Keystroke) -> Option<(Vec<String>, String)> {
    let m = &k.modifiers;
    let name = |n: &str| Some((vec![n.to_string()], String::new()));
    let text = |t: String| Some((Vec::new(), t));
    // xterm's modifier number: 1 + shift + 2·alt + 4·ctrl
    let mods = 1 + u8::from(m.shift) + 2 * u8::from(m.alt) + 4 * u8::from(m.control);
    let arrow = |c: char| if mods > 1 { text(format!("\x1b[1;{mods}{c}")) } else { None };
    let tilde = |n: u8| text(if mods > 1 { format!("\x1b[{n};{mods}~") } else { format!("\x1b[{n}~") });
    let alt = |t: &str| if m.alt { format!("\x1b{t}") } else { t.to_string() };
    match k.key.as_str() {
        "up" => return arrow('A').or_else(|| name("Up")),
        "down" => return arrow('B').or_else(|| name("Down")),
        "right" => return arrow('C').or_else(|| name("Right")),
        "left" => return arrow('D').or_else(|| name("Left")),
        "home" => return arrow('H').or_else(|| name("Home")),
        "end" => return arrow('F').or_else(|| name("End")),
        "pageup" => return tilde(5),
        "pagedown" => return tilde(6),
        "insert" => return tilde(2),
        "delete" => return tilde(3),
        "enter" => return text(alt("\r")),
        "escape" => return text("\x1b".into()),
        "tab" if m.shift => return text("\x1b[Z".into()),
        "tab" => return text("\t".into()),
        "backspace" if m.control => return text(alt("\x08")),
        "backspace" => return text(alt("\x7f")),
        "space" if m.control => return text("\0".into()),
        "space" => return text(alt(" ")),
        f if f.len() >= 2 && f.starts_with('f') && f[1..].chars().all(|c| c.is_ascii_digit()) => {
            return match f[1..].parse::<u8>().ok()? {
                n @ 1..=4 if mods == 1 => text(format!("\x1bO{}", (b'P' + n - 1) as char)),
                n @ 1..=4 => text(format!("\x1b[1;{mods}{}", (b'P' + n - 1) as char)),
                5 => tilde(15),
                n @ 6..=10 => tilde(n + 11),
                n @ 11..=12 => tilde(n + 12),
                _ => None,
            };
        }
        _ => {}
    }
    if m.platform {
        return None;
    }
    let mut chars = k.key.chars();
    let one = chars.next().filter(|_| chars.next().is_none());
    if m.control {
        // Ctrl and a letter, or one of the six other control chords a terminal sends
        let byte = match one? {
            c if c.is_ascii_alphabetic() => (c.to_ascii_lowercase() as u8) & 0x1f,
            '[' => 0x1b,
            '\\' => 0x1c,
            ']' => 0x1d,
            '^' | '6' => 0x1e,
            '/' | '_' | '-' => 0x1f,
            '@' | '2' => 0,
            _ => return None,
        };
        return text(alt(&(byte as char).to_string()));
    }
    match (&k.key_char, m.alt) {
        (Some(ch), false) if !ch.chars().any(char::is_control) => text(ch.clone()),
        // Alt and a key: Esc before the character, as xterm's meta sends it
        (_, true) => {
            let c = one?;
            text(alt(&if m.shift { c.to_uppercase().to_string() } else { c.to_string() }))
        }
        _ => None,
    }
}

/// Byte offset of character `n` of `s` (its length past the end).
fn byte_at(s: &str, n: usize) -> usize {
    s.char_indices().nth(n).map_or(s.len(), |(b, _)| b)
}

/// Row `n` of a session's screen in the grid font: its runs from the palette's ANSI 16 (inverse swaps the two), and the cursor's
/// cell while the program runs.
fn screen_line(t: &Tokens, sc: &TermScreen, n: usize, focused: bool) -> AnyElement {
    let mut text = sc.rows[n].clone();
    let cursor_here = !sc.exited && sc.cursor_on && sc.cursor.0 == n;
    if cursor_here {
        // the cursor may sit past the row's text: pad to it, so it has a cell to mark
        let len = text.chars().count();
        if len <= sc.cursor.1 {
            text.push_str(&" ".repeat(sc.cursor.1 + 1 - len));
        }
    }
    // a background that runs past the text (a status bar, a meter) has cells to colour
    let reach = sc.runs.get(n).into_iter().flatten().filter(|r| r.bg.is_some() || r.inv).map(|r| r.to).max().unwrap_or(0);
    let len = text.chars().count();
    if reach > len {
        text.push_str(&" ".repeat(reach - len));
    }
    if text.is_empty() {
        return div().h(px(GRID_ROW)).into_any_element();
    }
    let mut runs: Vec<(std::ops::Range<usize>, HighlightStyle)> = sc.runs.get(n).into_iter().flatten().filter(|r| r.to > r.from).map(|r| {
        let (mut fg, mut bg) = (r.text_colour().map(|c| t.term(&c)), r.bg.as_ref().map(|c| t.term(c)));
        if r.inv {
            (fg, bg) = (Some(bg.unwrap_or(t.ground)), Some(fg.unwrap_or(t.text)));
        }
        let style = HighlightStyle {
            color: fg,
            background_color: bg,
            fade_out: r.dim.then_some(0.4),
            font_weight: r.bold.then_some(FontWeight::BOLD),
            font_style: r.it.then_some(gpui::FontStyle::Italic),
            underline: r.ul.then(|| gpui::UnderlineStyle { thickness: px(1.0), color: fg, wavy: false }),
            ..HighlightStyle::default()
        };
        (byte_at(&text, r.from)..byte_at(&text, r.to), style)
    }).collect();
    if cursor_here {
        let at = byte_at(&text, sc.cursor.1)..byte_at(&text, sc.cursor.1 + 1);
        runs.retain(|(r, _)| r.end <= at.start || r.start >= at.end);
        let colour = if focused { t.accent } else { t.text_faint };
        runs.push((at, HighlightStyle { background_color: Some(colour), color: Some(t.ground), ..HighlightStyle::default() }));
        runs.sort_by_key(|(r, _)| r.start);
    }
    div().h(px(GRID_ROW)).whitespace_nowrap().child(StyledText::new(text).with_highlights(runs)).into_any_element()
}

/// The move strip (the tab beside it names the session): who drives a session, its last move (`→ Right · jev 0.90 · 640ms`) and the moves so far by who chose them.
fn move_strip(t: &Tokens, sc: &TermScreen) -> AnyElement {
    let mut row = div().flex().flex_none().items_center().gap(px(sp::S6)).text_color(t.text_muted);
    let driver = match sc.driver.as_str() {
        _ if sc.exited => "ended".to_string(),
        "" => "no move yet".to_string(),
        "you" => "you have the keys".to_string(),
        by => format!("{by} moves"),
    };
    row = row.child(div().child(SharedString::from(driver)));
    if let Some(m) = &sc.last_move {
        // the last move, when it was one that was chosen (the operator's typing is counted, not shown as a move)
        let mut last = if m.key.is_empty() { String::new() } else { format!("· → {} · {}", m.key, m.by) };
        if let Some(p) = m.p.filter(|_| !last.is_empty()) {
            last.push_str(&format!(" {p:.2}"));
        }
        if m.ms > 0 && !last.is_empty() {
            last.push_str(&format!(" · {}", span(m.ms)));
        }
        let counts = m.counts.iter().map(|(by, n)| format!("{by} {n}")).collect::<Vec<_>>().join(" · ");
        row = row.when(!last.is_empty(), |r| r.child(div().font_family(MONO_FONT).child(SharedString::from(last)))).child(div().text_color(t.text_faint).child(SharedString::from(counts)));
    }
    row.into_any_element()
}

/// The sessions as tabs: each one's program (an ended one faint, a task's with its task), the one shown underlined with `×` to close
/// it, and `+` for a new terminal of the operator's own.
fn session_tabs(store: &Entity<Store>, t: &Tokens, sc: &TermScreen) -> AnyElement {
    let shown = sc.id();
    let mut tabs = div().flex().flex_none().items_center().gap(px(sp::S4));
    for (n, s) in sc.sessions.iter().enumerate() {
        let on = s.id == shown;
        let label = match s.kind.as_str() {
            "you" => s.title.clone(),
            "view" => format!("view · {}", s.title),
            _ => format!("{} · {}", s.task, s.title),
        };
        let colour = if on { t.text } else if s.alive { t.text_muted } else { t.text_faint };
        let (hover, store, id) = (t.text, store.clone(), s.id.clone());
        let tab = div()
            .id(("term-tab", n))
            .flex()
            .items_center()
            .h(px(TAG_H))
            .px(px(sp::S6))
            .max_w(px(TAB_W))
            .overflow_hidden()
            .text_color(colour)
            .when(on, |d| d.border_b_1().border_color(t.accent))
            .press_with(t, move |st| st.text_color(hover))
            .child(SharedString::from(label))
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let id = id.clone();
                store.update(cx, |s, cx| {
                    s.term.pick = Some(id);
                    cx.notify();
                });
            });
        tabs = tabs.child(tab);
        if on {
            let (task, session, hover) = (s.task.clone(), s.session.clone(), t.text);
            tabs = tabs.child(div().id("term-close").px(px(sp::S2)).text_color(t.text_faint).press_with(t, move |st| st.text_color(hover)).child("×").on_click(move |_, _, cx| {
                cx.stop_propagation();
                cx.global::<Outbox>().send(j4n_wire::Client::TermClose { id: crate::source::next_id(), task: task.clone(), session: session.clone() });
            }));
        }
    }
    let (store, hover) = (store.clone(), t.text);
    let add = div().id("term-add").px(px(sp::S6)).text_color(t.text_muted).press_with(t, move |st| st.text_color(hover)).child("+").on_click(move |_, _, cx| {
        cx.stop_propagation();
        open_terminal(&store, cx);
    });
    tabs.child(add).into_any_element()
}

/// How the shown session is drawn: raw, blocks or compact, the picked one filled. Blocks need the shell's marks; without them, or while
/// a full-screen program runs, the screen shows as it is, and the switch says why.
fn look_switch(t: &Tokens, sc: &TermScreen) -> AnyElement {
    let picked = sc.picked();
    let why = match () {
        _ if picked == Look::Raw => None,
        _ if !sc.marks => Some("no prompt marks"),
        _ if sc.alt => Some("full screen"),
        _ => None,
    };
    let items = Look::ALL.iter().map(|(l, w)| GrpItem::new(*w, None, if *l == picked { GrpTone::On } else { GrpTone::Plain })).collect();
    let sc2 = sc.clone();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S8))
        .when_some(why, |d, w| d.child(div().text_color(t.text_faint).child(w)))
        .child(Grp::new("term-look", t, items).on_pick(move |n, _, cx| set_look(&sc2, Look::ALL[n].0, cx)))
        .into_any_element()
}

/// The prompt where the next line goes; its cursor is `accent` while the operator has the keys, and hollow while the terminal
/// is not focused.
fn prompt(t: &Tokens, line: &str, yours: bool, focused: bool) -> AnyElement {
    let colour = if yours { t.accent } else { t.text_faint };
    let cursor = div().w(px(CURSOR_W)).h(px(CURSOR_H));
    let cursor = if focused { cursor.bg(colour) } else { cursor.border_1().border_color(colour) };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .px(px(sp::S2))
        .font_family(MONO_FONT)
        .line_height(px(GRID_ROW))
        .child(div().text_color(t.text_faint).child("$"))
        .when(!line.is_empty(), |d| d.child(div().text_color(t.text).child(SharedString::from(line.to_string()))))
        .child(cursor)
        .into_any_element()
}

/// A command's time: `80ms` under a second, else the one unit, as every time is shown.
fn span(ms: u64) -> String {
    if ms < 1000 { format!("{ms}ms") } else { age(ms) }
}

/// The terminal header's right side: the place, who has the keys, and `take over Ctrl+Space` while an agent has them.
fn term_head(store: &Entity<Store>, s: &Store, theme: &Theme) -> AnyElement {
    let t = &theme.t;
    let term = &s.term;
    let row = div().flex().items_center().gap(px(sp::S6)).w_full().min_w(px(0.0)).text_size(px(ty::ROW)).whitespace_nowrap();
    if let Some(sc) = &term.screen {
        let row = row.child(session_tabs(store, t, sc));
        // a task's session says who drives it; the operator's own says how far it is scrolled back, and how it is drawn
        return match sc.yours() {
            true => row
                .child(div().flex_1())
                .when(sc.offset > 0 && sc.drawn() == Look::Raw, |r| r.child(div().flex_none().text_color(t.text_faint).child(SharedString::from(format!("{} lines back", sc.offset)))))
                // a shell that speaks the marks can be drawn as blocks; another program shows as its screen
                .when(sc.marks || sc.picked() != Look::Raw, |r| r.child(look_switch(t, sc))),
            false => row.child(div().flex_1().min_w(px(0.0)).overflow_hidden().child(move_strip(t, sc))),
        }
        .into_any_element();
    }
    if term.blocks.is_empty() && term.place.label.is_empty() {
        return row.into_any_element();
    }
    let row = row.child(place(t, &term.place));
    let Some(m) = &term.keys else {
        return row.child(div().text_color(t.text_muted).child("you have the keys")).into_any_element();
    };
    let holder = div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(TAG_H))
        .px(px(sp::S6))
        .rounded(px(r::TAG))
        .bg(t.agent(m.slot).opacity(0.16))
        .child(model_label(t, m));
    let store = store.clone();
    let hover = t.text;
    let take = div()
        .id("take-over")
        .text_color(t.text_muted)
        .press_with(t, move |st| st.text_color(hover))
        .child(with_key(t, "take over", "Ctrl+Space"))
        .on_click(move |_, _, cx| {
            cx.stop_propagation();
            take_over(&store, cx);
        });
    row.child(holder).child(div().flex_1()).child(take).into_any_element()
}

/// Whether there is a browser to show at all.
fn no_browser(b: &BrowserModel) -> bool {
    b.account.is_empty() && b.url.is_empty() && b.actions.is_empty()
}

/// The Browser panel's header: the account place, the page, and `paused` while the operator holds it.
fn browser_head(_store: &Entity<Store>, s: &Store, theme: &Theme) -> AnyElement {
    let t = &theme.t;
    let b = &s.browser;
    let row = div().flex().items_center().gap(px(sp::S8)).w_full().min_w(px(0.0)).text_size(px(ty::ROW)).whitespace_nowrap();
    if no_browser(b) {
        return row.into_any_element();
    }
    let row = row.child(place(t, &b.place));
    let text = |colour| div().min_w(px(0.0)).overflow_hidden().text_color(colour);
    row.child(text(t.text_muted).flex_1().font_family(MONO_FONT).child(SharedString::from(short_url(&b.url))))
        .when(b.paused, |d| d.child(div().flex_none().text_color(t.warn).child("paused")))
        .into_any_element()
}

/// `https://example.com/pricing` as `example.com/pricing`.
fn short_url(url: &str) -> String {
    url.split_once("://").map(|(_, rest)| rest).unwrap_or(url).trim_end_matches('/').to_string()
}

/// What a click in the browser's button group does.
#[derive(Clone, Copy)]
enum Act {
    Stop,
    Resume,
    SaveCsv,
    SendToChat,
}

/// The browser, open: J4n's page actions as rows (the one under way in `running`), a browser ask that waits on the operator,
/// the scraped rows as a table, Stop and what to do with the rows, and the open windows by account.
fn browser_body(store: &Entity<Store>, s: &Store, theme: &Theme) -> AnyElement {
    let t = &theme.t;
    let b = &s.browser;
    let body = div().flex().flex_col().gap(px(sp::S10)).p(px(sp::S10)).text_size(px(ty::ROW));
    if no_browser(b) {
        return empty_state(t, "No browser window open.", Some("J4n opens one when a task needs a page.")).into_any_element();
    }
    let now = crate::now_ms();
    // The action not done yet: under way while J4n acts, stopped where it was when the operator paused it.
    let open = if b.acting.is_empty() && !b.paused { None } else { b.actions.iter().rposition(|a| !a.done) };

    let mut rows = div().flex().flex_col().gap(px(sp::S6));
    for (n, a) in b.actions.iter().enumerate() {
        let current = open == Some(n);
        let (verb_c, target_c, when_c, when) = match (current, b.paused) {
            (true, false) => (t.running, t.running, t.running, "now".to_string()),
            (true, true) => (t.text_faint, t.text_muted, t.warn, "paused".to_string()),
            _ if a.at_ms == 0 => (t.text_faint, t.text, t.text_faint, String::new()),
            _ => (t.text_faint, t.text, t.text_faint, age(now.saturating_sub(a.at_ms))),
        };
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .whitespace_nowrap()
                .child(div().flex_none().w(px(VERB_W)).text_color(verb_c).child(SharedString::from(a.verb.clone())))
                .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_color(target_c).child(SharedString::from(a.target.clone())))
                .child(
                    div().flex().flex_none().justify_end().min_w(px(AGE_W)).text_color(when_c).child(SharedString::from(when)),
                ),
        );
    }
    // A browser ask is answered in Waiting on you (or on the window's strip); here it is the row that explains the pause.
    for c in s.asks.cards.iter().filter(|c| c.kind == CardKind::Browser && c.place.account == Some(b.slot)) {
        rows = rows.child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .whitespace_nowrap()
                .child(div().flex_none().w(px(VERB_W)).text_color(t.warn).child("asks"))
                .child(div().flex_1().min_w(px(0.0)).overflow_hidden().text_color(t.text).child(SharedString::from(format!("{} {}", c.verb, c.target))))
                .child(div().flex_none().text_color(t.warn).child("waits on you"))
                .child(kc(t, c.letter.to_string())),
        );
    }
    let mut body = body.child(caps(t, "J4n in the page")).child(rows);

    if !b.scraped.is_empty() {
        let total = b.scraped_total.max(b.scraped.len());
        let head = if total > b.scraped.len() { format!("Scraped · {} of {total}", b.scraped.len()) } else { format!("Scraped · {total}") };
        body = body.child(caps(t, &head)).child(table(t, &b.scraped_head, &b.scraped));
    }

    let mut acts: Vec<(GrpItem, Act)> = Vec::new();
    if b.paused {
        acts.push((GrpItem::new("Resume", None, GrpTone::On), Act::Resume));
    } else if !b.acting.is_empty() {
        acts.push((GrpItem::new("Stop", None, GrpTone::On), Act::Stop));
    }
    if !b.scraped.is_empty() {
        acts.push((GrpItem::new("Save as CSV", None, GrpTone::Plain), Act::SaveCsv));
        acts.push((GrpItem::new("Send to chat", None, GrpTone::Plain), Act::SendToChat));
    }
    if !acts.is_empty() {
        let store = store.clone();
        let (items, what): (Vec<GrpItem>, Vec<Act>) = acts.into_iter().unzip();
        body = body.child(div().flex().child(Grp::new("browser-acts", t, items).on_pick(move |n, _, cx| {
            if let Some(act) = what.get(n) {
                act_on(&store, *act, cx);
            }
        })));
    }

    if !b.windows.is_empty() {
        let mut list = div().flex().flex_col().gap(px(sp::S6));
        for w in &b.windows {
            let colour = match w.state.as_str() {
                "signed in" => t.ok,
                "waiting" => t.warn,
                "failed" => t.error,
                _ => t.text_muted,
            };
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(sp::S8))
                    .whitespace_nowrap()
                    .child(agent_dot(t, w.slot, DOT))
                    .child(div().text_color(t.text).child(SharedString::from(w.account.clone())))
                    .when(w.signin, |d| d.child(div().text_color(t.text_faint).child("sign-in")))
                    .child(div().flex_1())
                    .child(div().text_color(colour).child(SharedString::from(w.state.clone()))),
            );
        }
        body = body.child(caps(t, "Windows")).child(list);
    }
    body.into_any_element()
}

/// The scraped rows: a `sunken` header row, rows split by 1 px `border_subtle`, the columns sharing the width.
fn table(t: &Tokens, head: &[String], rows: &[Vec<String>]) -> AnyElement {
    let row = |cells: &[String], colour| {
        div().flex().items_center().gap(px(sp::S8)).h(px(TABLE_ROW_H)).px(px(sp::S8)).text_color(colour).children(cells.iter().map(|c| {
            div().flex_1().flex_basis(px(0.0)).min_w(px(0.0)).overflow_hidden().whitespace_nowrap().child(SharedString::from(c.clone()))
        }))
    };
    div()
        .flex()
        .flex_col()
        .flex_none()
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::BUTTON))
        .overflow_hidden()
        .when(!head.is_empty(), |d| d.child(row(head, t.text_muted).bg(t.sunken)))
        .children(rows.iter().map(|cells| row(cells, t.text).border_t_1().border_color(t.border_subtle)))
        .into_any_element()
}

fn act_on(store: &Entity<Store>, act: Act, cx: &mut App) {
    let live = cx.global::<Outbox>().is_live();
    match act {
        // Live these are the actions `browser.stop` / `browser.resume` (§Data "Browser link / strip"), not served yet.
        Act::Stop | Act::Resume if live => {}
        Act::Stop => store.update(cx, |s, cx| {
            s.browser.acting.clear();
            s.browser.paused = true;
            cx.notify();
        }),
        Act::Resume => store.update(cx, |s, cx| {
            s.browser.paused = false;
            cx.notify();
        }),
        Act::SaveCsv => save_csv(store, cx),
        Act::SendToChat => {
            let s = store.read(cx);
            let chat = s.chats.open(&s.ui.closed).nth(s.ui.tab).map(|c| c.id.clone()).unwrap_or_else(|| s.shell.thread.clone());
            let text = format!("Rows read from {}:\n{}", short_url(&s.browser.url), csv(&s.browser));
            say(store, &chat, text, cx);
        }
    }
}

/// Asks where to save the scraped rows (the desktop's file dialog) and writes them there.
fn save_csv(store: &Entity<Store>, cx: &mut App) {
    let text = csv(&store.read(cx).browser);
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).unwrap_or_default();
    let picked = cx.prompt_for_new_path(&home, Some("scraped.csv"));
    let store = store.clone();
    cx.spawn(async move |cx| {
        let note = match picked.await {
            Ok(Ok(Some(path))) => match std::fs::write(&path, text) {
                Ok(()) => Note { text: format!("saved {}", path.display()), bad: false },
                Err(e) => Note { text: format!("not saved: {e}"), bad: true },
            },
            Ok(Ok(None)) | Err(_) => return,
            Ok(Err(e)) => Note { text: format!("no file dialog: {e}"), bad: true },
        };
        let _ = store.update(cx, |s, cx| {
            s.shell.note = Some(note);
            cx.notify();
        });
    })
    .detach();
}

/// The scraped rows as CSV, the header first.
fn csv(b: &BrowserModel) -> String {
    let field = |f: &String| if f.contains([',', '"', '\n']) { format!("\"{}\"", f.replace('"', "\"\"")) } else { f.clone() };
    std::iter::once(&b.scraped_head)
        .filter(|h| !h.is_empty())
        .chain(&b.scraped)
        .map(|row| row.iter().map(field).collect::<Vec<_>>().join(","))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_grid_fits_the_pane_less_its_padding_and_stays_in_bounds() {
        assert_eq!(super::grid_fits(0.0, 300.0, 7.2), None);
        // 740 px less 20 of padding at 7.2 px a cell is 100 columns; 400 less 20 on 18 px rows is 21 rows
        assert_eq!(super::grid_fits(740.0, 400.0, 7.2), Some((100, 21)));
        assert_eq!(super::grid_fits(30.0, 30.0, 7.2), Some((20, 5)));
    }

    #[test]
    fn keys_reach_the_program_as_a_terminal_sends_them() {
        let k = |s: &str| term_key(&gpui::Keystroke::parse(s).unwrap());
        let text = |t: &str| Some((Vec::<String>::new(), t.to_string()));
        assert_eq!(k("ctrl-c"), text("\x03"));
        assert_eq!(k("ctrl-["), text("\x1b"));
        assert_eq!(k("alt-b"), text("\x1bb"));
        assert_eq!(k("up"), Some((vec!["Up".to_string()], String::new())), "the cursor mode is the core's to apply");
        assert_eq!(k("ctrl-right"), text("\x1b[1;5C"));
        assert_eq!(k("pageup"), text("\x1b[5~"));
        assert_eq!(k("f5"), text("\x1b[15~"));
        assert_eq!(k("f12"), text("\x1b[24~"));
        assert_eq!(k("shift-tab"), text("\x1b[Z"));
        assert_eq!(k("escape"), text("\x1b"));
    }

    #[test]
    fn a_paste_is_bracketed_when_the_program_asked_and_cannot_end_itself() {
        assert_eq!(pasted("ls\n", false), "ls\n");
        assert_eq!(pasted("a\x1b[201~b", true), "\x1b[200~ab\x1b[201~");
    }

    #[test]
    fn short_times_keep_milliseconds() {
        assert_eq!(span(80), "80ms");
        assert_eq!(span(2400), "2s");
    }

    #[test]
    fn csv_quotes_what_needs_it() {
        let b = BrowserModel {
            scraped_head: vec!["plan".into(), "note".into()],
            scraped: vec![vec!["Team".into(), "a, b".into()], vec!["Pro".into(), "say \"hi\"".into()]],
            ..BrowserModel::default()
        };
        assert_eq!(csv(&b), "plan,note\nTeam,\"a, b\"\nPro,\"say \"\"hi\"\"\"");
    }

    #[test]
    fn urls_lose_their_scheme() {
        assert_eq!(short_url("https://example.com/pricing/"), "example.com/pricing");
    }
}
