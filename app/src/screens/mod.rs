//! The screens, one file per group, each owning its views. The shell asks the [`Registry`] for the view of a slot and draws
//! it where the slot sits; a screen fills its slots in its `register`. A screen step edits its own file (and its model file
//! in `src/model/`), never this one or the shell.
//!
//! | file | slots |
//! |---|---|
//! | `chat.rs` | `Chat(Left)`, `Chat(Right)` (the message box is the chat's) |
//! | `approval.rs` | `Waiting`, `WaitingHead` |
//! | `tasks.rs` | `Tasks`, `Log`, `LogFind`, `Palette` (Ctrl+K) |
//! | `settings.rs` | `Settings`, `Usage` |
//! | `connect.rs` | `Connect`, `Packs`, `FirstRun` |
//! | `term_browser.rs` | `Terminal`, `TerminalHead`, `Browser`, `BrowserHead` |

pub mod approval;
pub mod chat;
pub mod connect;
pub mod settings;
pub mod tasks;
pub mod term_browser;

use crate::model::Store;
use crate::model::panels::Panel;
use crate::parts::{caps, sp, ty};
use crate::theme::{Theme, ThemeExt};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyView, App, AppContext, Context, Div, Entity, FocusHandle, IntoElement, ParentElement, Render, SharedString, Styled, Subscription,
    Window, div, px,
};
use std::collections::HashMap;

/// Which half of a split main area.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pane {
    Left,
    Right,
}

/// A place in the window a screen fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Slot {
    /// A chat surface; the left pane is the only one when the main area is not split.
    Chat(Pane),
    /// Waiting on you: the cards, in their panel.
    Waiting,
    /// The right side of the Waiting header (its count).
    WaitingHead,
    Terminal,
    /// The right side of the Terminal header: the place, who has the keys, `take over Ctrl+Space`.
    TerminalHead,
    /// The browser link.
    Browser,
    /// The right side of the Browser header: the account place and the page.
    BrowserHead,
    /// The Tasks panel: what runs, what waits on you, what is done, and the plan's rows.
    Tasks,
    /// The Log panel: one line per event.
    Log,
    /// The Log's find field: its focus only, so the keys leave it when the Log is no longer drawn.
    LogFind,
    /// Ctrl+K: drawn in an overlay 640 wide, centred, 80 from the top.
    Palette,
    Settings,
    Usage,
    Connect,
    Packs,
    FirstRun,
}

/// The views of the slots, and the focus handle a slot wants on Esc or when it opens.
#[derive(Default)]
pub struct Registry {
    views: HashMap<Slot, AnyView>,
    focus: HashMap<Slot, FocusHandle>,
}

impl Registry {
    pub fn put(&mut self, slot: Slot, view: impl Into<AnyView>) {
        self.views.insert(slot, view.into());
    }

    /// The handle focused when the slot is brought forward (the chat's message box on Esc, Ctrl+K's field).
    pub fn put_focus(&mut self, slot: Slot, focus: FocusHandle) {
        self.focus.insert(slot, focus);
    }

    pub fn view(&self, slot: Slot) -> Option<AnyView> {
        self.views.get(&slot).cloned()
    }

    pub fn focus(&self, slot: Slot) -> Option<&FocusHandle> {
        self.focus.get(&slot)
    }
}

/// Every screen fills its slots.
pub fn register_all(store: &Entity<Store>, window: &mut Window, cx: &mut App) -> Registry {
    let mut reg = Registry::default();
    chat::register(&mut reg, store, window, cx);
    approval::register(&mut reg, store, window, cx);
    tasks::register(&mut reg, store, window, cx);
    settings::register(&mut reg, store, window, cx);
    connect::register(&mut reg, store, window, cx);
    term_browser::register(&mut reg, store, window, cx);
    reg
}

/// The views of one panel for a window of its own: its body and its header's part over the same store, bound to that window,
/// so no view is drawn in two windows.
pub fn panel_views(p: Panel, store: &Entity<Store>, window: &mut Window, cx: &mut App) -> Registry {
    let mut reg = Registry::default();
    match p {
        Panel::Waiting => approval::panel_views(&mut reg, store, true, window, cx),
        Panel::Tasks | Panel::Log => tasks::panel_views(&mut reg, store, None, cx),
        Panel::Terminal | Panel::Browser => term_browser::panel_views(&mut reg, store, cx),
    }
    reg
}

/// A placeholder for a screen not built yet: its name and a few lines read from its model. A screen step replaces it.
pub struct Stub {
    title: SharedString,
    lines: fn(&Store) -> Vec<String>,
    store: Entity<Store>,
    _watch: Subscription,
}

impl Stub {
    pub fn view(store: &Entity<Store>, title: &str, lines: fn(&Store) -> Vec<String>, cx: &mut App) -> Entity<Stub> {
        cx.new(|cx: &mut Context<Stub>| Stub {
            title: SharedString::from(title.to_string()),
            lines,
            store: store.clone(),
            _watch: cx.observe(store, |_, _, cx| cx.notify()),
        })
    }
}

impl Render for Stub {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Stub>) -> impl IntoElement {
        let t = cx.theme().t;
        let lines = (self.lines)(self.store.read(cx));
        div()
            .flex()
            .flex_col()
            .gap(px(sp::S6))
            .p(px(sp::S12))
            .size_full()
            .overflow_hidden()
            .when(!self.title.is_empty(), |d| d.child(caps(&t, &self.title)))
            .children(lines.into_iter().map(|l| {
                div().text_size(px(ty::ROW)).text_color(t.text_muted).whitespace_nowrap().overflow_hidden().child(SharedString::from(l))
            }))
    }
}

/// A one-line view drawn from the store by a plain function: a header's right side, a bar.
pub struct Line {
    draw: fn(&Store, &Theme) -> Div,
    store: Entity<Store>,
    _watch: Subscription,
}

impl Line {
    pub fn view(store: &Entity<Store>, draw: fn(&Store, &Theme) -> Div, cx: &mut App) -> Entity<Line> {
        cx.new(|cx: &mut Context<Line>| Line { draw, store: store.clone(), _watch: cx.observe(store, |_, _, cx| cx.notify()) })
    }
}

impl Render for Line {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Line>) -> impl IntoElement {
        let theme = cx.theme().clone();
        (self.draw)(self.store.read(cx), &theme)
    }
}
