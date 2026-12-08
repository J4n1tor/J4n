//! Ctrl+K, drawn by the shell in an overlay 640 wide, centred, 80 from the top. K1 goes and does: the chats, the
//! surfaces, the commands and the settings, found by the words typed. K2 asks J4n in a sentence, or sends it to the chat in
//! focus as a line. Tab switches; ↑↓ move, Enter runs, Esc closes (the shell's).

use super::list::ROW_LINE;
use super::{Next, Open, OpenAside, Prev, SwitchMode, show_chat};
use crate::model::panels::Panel;
use crate::model::{Note, Place, Store, Surface};
use crate::parts::{MONO_FONT, Press, TextField, caps, kc, one_line, place, sp, ty, with_key};
use crate::source::{self, Outbox};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, ParentElement, Render,
    ScrollHandle, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, prelude::FluentBuilder, px, relative,
};
use j4n_wire::Client;

/// The list's most height inside the overlay's 420, under the field (41) and over the key line (27).
const LIST_MAX: f32 = 340.0;
/// How many K1 rows K2 shows under "Also matches".
const ALSO: usize = 3;
/// The shortest word of a K2 sentence that names a K1 row.
const MIN_WORD: usize = 4;

/// What a row does.
#[derive(Clone, Debug, PartialEq)]
enum Act {
    Chat(String),
    Surface(Surface),
    /// The Tasks or the Log panel, shown.
    Panel(Panel),
    /// A command by name (`run`), with the words after it.
    Run(String, Vec<String>),
    /// A setting: the app's own (`app.palette`, `app.mode`, `app.motion`, `chat.steps`) changes at once; any other opens Settings.
    Setting(String),
    /// K2: the sentence to J4n.
    Ask,
    /// K2: the sentence as a line in the chat in focus.
    AskAside,
    /// K2: a sentence asked before, back in the field.
    Fill(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Head {
    Go,
    Do,
    Settings,
    Ask,
    Asked,
    Also,
}

impl Head {
    /// The caps over the group; K2's own rows have none (the prompt and the mode label say it).
    fn title(self) -> Option<&'static str> {
        match self {
            Head::Go => Some("Go to"),
            Head::Do => Some("Do"),
            Head::Settings => Some("Settings"),
            Head::Ask => None,
            Head::Asked => Some("Asked before"),
            Head::Also => Some("Also matches"),
        }
    }
}

#[derive(Clone, Debug)]
struct Item {
    head: Head,
    label: String,
    place: Option<Place>,
    /// A command's words in mono (`:undo`).
    mono: String,
    keys: String,
    act: Act,
    /// Drawn muted (K2's second road).
    quiet: bool,
}

impl Item {
    fn new(head: Head, label: impl Into<String>, act: Act) -> Item {
        Item { head, label: label.into(), place: None, mono: String::new(), keys: String::new(), act, quiet: false }
    }

    fn hay(&self) -> String {
        format!("{} {} {}", self.label, self.place.as_ref().map(|p| p.label.as_str()).unwrap_or(""), self.mono).to_lowercase()
    }

    /// K1: every word typed is in the row.
    fn matches(&self, words: &[String]) -> bool {
        let hay = self.hay();
        words.iter().all(|w| hay.contains(w.as_str()))
    }

    /// K2: a sentence names a row by any of its longer words (`the`, `to` would match everything).
    fn named_by(&self, sentence: &str) -> bool {
        let hay = self.hay();
        sentence.to_lowercase().split_whitespace().filter(|w| w.chars().count() >= MIN_WORD).any(|w| hay.contains(w))
    }
}

const SURFACES: [Surface; 4] = [Surface::Settings, Surface::Usage, Surface::Connect, Surface::Packs];
const PANELS: [Panel; 2] = [Panel::Tasks, Panel::Log];

/// K1: every row the words find, in the groups Go to, Do and Settings.
fn k1(s: &Store, query: &str) -> Vec<Item> {
    let words: Vec<String> = query.to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut out = Vec::new();
    // `:name args` runs a command by its name, as the message box does.
    if let Some(line) = query.trim().strip_prefix(':') {
        let mut parts = line.split_whitespace().map(str::to_string);
        if let Some(name) = parts.next() {
            let mut run = Item::new(Head::Do, "Run", Act::Run(name, parts.collect()));
            run.mono = query.trim().to_string();
            out.push(run);
        }
    }
    for c in &s.chats.list {
        let mut item = Item::new(Head::Go, format!("Chat · {}", c.title), Act::Chat(c.id.clone()));
        item.place = Some(c.place.clone()).filter(|p| !p.label.is_empty());
        out.push(item);
    }
    for panel in PANELS {
        out.push(Item::new(Head::Go, panel.title(), Act::Panel(panel)));
    }
    for surface in SURFACES {
        out.push(Item::new(Head::Go, surface.title(), Act::Surface(surface)));
    }
    let has_undo = s.palette.commands.iter().any(|c| c.run == "undo");
    for c in &s.palette.commands {
        let (head, act) = match c.group.as_str() {
            "go" | "chat" => match SURFACES.iter().map(|x| x.title()).chain(PANELS.iter().map(|p| p.title())).find(|x| x.eq_ignore_ascii_case(&c.run)) {
                Some(_) => continue,
                None if s.chats.list.iter().any(|ch| ch.id == c.run) => continue,
                None => (Head::Go, Act::Chat(c.run.clone())),
            },
            "setting" => (Head::Settings, Act::Setting(c.run.clone())),
            _ => (Head::Do, Act::Run(c.run.clone(), Vec::new())),
        };
        let mut item = Item::new(head, capital(&c.name), act);
        item.keys = c.keys.clone();
        if head == Head::Do {
            item.mono = format!(":{}", c.run);
        }
        out.push(item);
    }
    if !has_undo {
        let mut undo = Item::new(Head::Do, "Undo the last change", Act::Run("undo".into(), Vec::new()));
        undo.mono = ":undo".into();
        out.push(undo);
    }
    // The settings' own rows are found by words only: with nothing typed they would bury the rest.
    if !words.is_empty() {
        for row in &s.settings.rows {
            out.push(Item::new(Head::Settings, format!("Settings · {}", row.name), Act::Setting(row.key.clone())));
        }
    }
    let order = |h: Head| [Head::Go, Head::Do, Head::Settings].iter().position(|x| *x == h).unwrap_or(9);
    out.retain(|i| i.matches(&words));
    out.sort_by_key(|i| order(i.head));
    out
}

/// K2: the sentence to J4n, the same to the chat in focus, the sentences asked before (when the field is empty) and the K1 rows
/// the words also find.
fn k2(s: &Store, sentence: &str, chat: &str) -> Vec<Item> {
    let sentence = sentence.trim();
    let mut out = Vec::new();
    // The field already shows the sentence and the head says K2, so the row names only where it goes.
    let mut ask = Item::new(Head::Ask, if sentence.is_empty() { "Type what J4n should do" } else { "Send to J4n" }, Act::Ask);
    ask.quiet = sentence.is_empty();
    out.push(ask);
    if !chat.is_empty() {
        let mut aside = Item::new(Head::Ask, format!("or send it to {chat} as a line"), Act::AskAside);
        aside.quiet = true;
        aside.keys = "Shift+↵".into();
        out.push(aside);
    }
    if sentence.is_empty() {
        out.extend(s.palette.asked.iter().rev().map(|a| Item::new(Head::Asked, a.clone(), Act::Fill(a.clone()))));
    } else {
        out.extend(k1(s, "").into_iter().filter(|i| i.named_by(sentence)).take(ALSO).map(|mut i| {
            i.head = Head::Also;
            i
        }));
    }
    out
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

pub struct PaletteView {
    store: Entity<Store>,
    field: Entity<TextField>,
    chat_field: Option<FocusHandle>,
    selected: usize,
    scroll: ScrollHandle,
    was_open: bool,
    /// The field takes the keys on the first draw while open (the window may open on Ctrl+K).
    want_focus: bool,
    /// The row last scrolled into view: a wheel scroll is not undone on the next draw.
    revealed: Option<usize>,
    _subs: Vec<Subscription>,
}

impl PaletteView {
    pub fn new(store: Entity<Store>, chat_field: Option<FocusHandle>, cx: &mut Context<PaletteView>) -> PaletteView {
        let (query, was_open) = {
            let s = store.read(cx);
            (s.palette.view.query.clone(), s.ui.palette_open)
        };
        let field = cx.new(|cx| {
            let mut f = TextField::new("", cx);
            f.set_text(query, cx);
            f
        });
        let subs = vec![
            cx.observe(&store, |this: &mut PaletteView, store, cx| {
                let open = store.read(cx).ui.palette_open;
                if open && !this.was_open {
                    // Each Ctrl+K starts in K1 with an empty field, or with the words it was opened for (`:chats`).
                    let query = store.update(cx, |s, _| {
                        s.palette.view.ask = false;
                        std::mem::take(&mut s.palette.view.query)
                    });
                    this.field.update(cx, |f, cx| f.set_text(query, cx));
                    this.selected = 0;
                    this.revealed = None;
                }
                this.was_open = open;
                cx.notify();
            }),
            cx.observe(&field, |this: &mut PaletteView, _, cx| {
                this.selected = 0;
                this.revealed = None;
                cx.notify();
            }),
        ];
        PaletteView { store, field, chat_field, selected: 0, scroll: ScrollHandle::new(), was_open, want_focus: was_open, revealed: None, _subs: subs }
    }

    pub fn field_focus(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }

    /// The chat in focus: its id and title.
    fn chat(&self, cx: &App) -> (String, String) {
        let s = self.store.read(cx);
        match s.chats.open(&s.ui.closed).nth(s.ui.tab) {
            Some(c) => (c.id.clone(), c.title.clone()),
            None => (s.shell.thread.clone(), String::new()),
        }
    }

    fn items(&self, cx: &App) -> Vec<Item> {
        let s = self.store.read(cx);
        let text = self.field.read(cx).text();
        if s.palette.view.ask { k2(s, text, &self.chat(cx).1) } else { k1(s, text) }
    }

    fn step(&mut self, by: isize, cx: &mut Context<PaletteView>) {
        let n = self.items(cx).len();
        if n > 0 {
            self.selected = (self.selected as isize + by).rem_euclid(n as isize) as usize;
            cx.notify();
        }
    }

    fn switch(&mut self, cx: &mut Context<PaletteView>) {
        self.store.update(cx, |s, cx| {
            s.palette.view.ask = !s.palette.view.ask;
            cx.notify();
        });
        self.selected = 0;
    }

    /// Closes Ctrl+K; the chat's field takes the keys when a chat is in front (the Tasks and the Log take them themselves).
    fn close(&mut self, window: &mut Window, cx: &mut Context<PaletteView>) {
        let chat = self.store.update(cx, |s, cx| {
            s.ui.palette_open = false;
            cx.notify();
            s.ui.surface == Surface::Chat
        });
        if chat && let Some(f) = &self.chat_field {
            window.focus(f);
        }
    }

    fn note(&self, text: String, cx: &mut Context<PaletteView>) {
        self.store.update(cx, |s, cx| {
            s.shell.note = Some(Note { text, bad: false });
            cx.notify();
        });
    }

    fn run(&mut self, act: Act, window: &mut Window, cx: &mut Context<PaletteView>) {
        let live = cx.global::<Outbox>().is_live();
        let sentence = self.field.read(cx).text().trim().to_string();
        match act {
            Act::Chat(id) => self.store.update(cx, |s, cx| {
                show_chat(s, &id);
                cx.notify();
            }),
            Act::Surface(to) => self.store.update(cx, |s, cx| {
                s.ui.surface = to;
                cx.notify();
            }),
            Act::Panel(p) => self.store.update(cx, |s, cx| {
                s.show_panel(p);
                cx.notify();
            }),
            Act::Run(command, args) => {
                if live {
                    cx.global::<Outbox>().send(Client::Run { id: source::next_id(), command, args, thread: String::new() });
                } else {
                    self.note(format!(":{command} (a fixture: nothing was sent)"), cx);
                }
            }
            Act::Setting(key) if crate::screens::settings::own(&key) => {
                let theme = cx.global_mut::<Theme>();
                match key.as_str() {
                    "app.palette" => theme.set(theme.palette.next(), theme.mode),
                    "app.mode" => theme.flip_mode(),
                    "app.motion" => theme.motion = !theme.motion,
                    "app.private" => {
                        theme.private = theme.private.next();
                        crate::private::set_shown(theme.private);
                    }
                    crate::screens::settings::STEPS => theme.steps = theme.steps.next(),
                    _ => {}
                }
                cx.refresh_windows();
            }
            Act::Setting(_) => self.store.update(cx, |s, cx| {
                s.ui.surface = Surface::Settings;
                cx.notify();
            }),
            Act::Ask => {
                if sentence.is_empty() {
                    return;
                }
                if live {
                    // No thread: the connection's chat in hand, which for the app's sending connection is the server's home
                    // thread (it never enters a chat).
                    cx.global::<Outbox>().send(Client::Say { id: source::next_id(), text: sentence.clone(), with: Vec::new(), thread: String::new() });
                } else {
                    self.note("asked J4n (a fixture: nothing was sent)".into(), cx);
                }
                self.store.update(cx, |s, _| s.palette.asked.push(sentence));
            }
            Act::AskAside => {
                if sentence.is_empty() {
                    return;
                }
                let (chat, _) = self.chat(cx);
                source::say(&self.store, &chat, sentence, cx);
            }
            Act::Fill(text) => {
                self.field.update(cx, |f, cx| f.set_text(text, cx));
                return;
            }
        }
        self.close(window, cx);
    }

    fn open(&mut self, aside: bool, window: &mut Window, cx: &mut Context<PaletteView>) {
        let ask = self.store.read(cx).palette.view.ask;
        let act = if aside && ask { Some(Act::AskAside) } else { self.items(cx).get(self.selected).map(|i| i.act.clone()) };
        if let Some(act) = act {
            self.run(act, window, cx);
        }
    }

    fn row(&self, t: &Tokens, item: &Item, n: usize, on: bool, cx: &mut Context<PaletteView>) -> impl IntoElement {
        let act = item.act.clone();
        div()
            .id(("palette-item", n))
            .flex()
            .items_center()
            .gap(px(sp::S10))
            .px(px(sp::S12))
            .py(px(sp::S6))
            .text_size(px(ty::BODY))
            .when(on, |d| d.bg(t.selection))
            .press_on(t, on)
            .on_click(cx.listener(move |this, _, window, cx| this.run(act.clone(), window, cx)))
            // the label takes the room left and is cut with `…`; what names the row (place, command) stays whole
            .child(one_line(item.label.clone(), (ty::BODY * ROW_LINE).round()).flex_1().text_color(if item.quiet { t.text_muted } else { t.text }))
            .when_some(item.place.as_ref(), |d, p| d.child(place(t, p)))
            .when(!item.mono.is_empty(), |d| d.child(div().flex_none().font_family(MONO_FONT).text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(item.mono.clone()))))
            .when(!item.keys.is_empty(), |d| d.child(kc(t, item.keys.clone())))
            .when(on && item.keys.is_empty(), |d| d.child(kc(t, "↵")))
    }
}

impl Render for PaletteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<PaletteView>) -> impl IntoElement {
        if std::mem::take(&mut self.want_focus) {
            window.focus(&self.field.focus_handle(cx));
        }
        let t = cx.theme().t;
        let ask = self.store.read(cx).palette.view.ask;
        let items = self.items(cx);
        self.selected = self.selected.min(items.len().saturating_sub(1));

        let prompt = if ask {
            div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.accent).child("J4n ›")
        } else {
            div().flex_none().text_color(t.text_faint).child("›")
        };
        let top = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S8))
            .px(px(sp::S12))
            .py(px(sp::S10))
            .border_b_1()
            .border_color(t.border_subtle)
            .child(prompt)
            .child(self.field.clone())
            .child(caps(&t, if ask { "ask J4n" } else { "go and do" }));

        let mut list = div().id("palette-list").track_scroll(&self.scroll).flex().flex_col().max_h(px(LIST_MAX)).overflow_y_scroll().py(px(sp::S4));
        let mut head = None;
        let mut child = 0usize;
        let mut reveal = 0usize;
        for (n, item) in items.iter().enumerate() {
            if head != Some(item.head)
                && let Some(title) = item.head.title()
            {
                list = list.child(div().px(px(sp::S12)).pt(px(sp::S8)).pb(px(sp::S2)).child(caps(&t, title)));
                child += 1;
            }
            head = Some(item.head);
            if n == self.selected {
                reveal = child;
            }
            list = list.child(self.row(&t, item, n, n == self.selected, cx));
            child += 1;
        }
        if items.is_empty() {
            list = list.child(div().p(px(sp::S12)).text_size(px(ty::ROW)).text_color(t.text_muted).child("Nothing here goes by those words."));
        }
        if self.revealed != Some(self.selected) {
            self.scroll.scroll_to_item(reveal);
            self.revealed = Some(self.selected);
        }

        let keys: &[(&str, &str)] = if ask { &[("ask", "↵"), ("to the chat", "Shift+↵"), ("go", "Tab")] } else { &[("move", "↑↓"), ("open", "↵"), ("ask J4n", "Tab")] };
        let foot = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(sp::S12))
            .px(px(sp::S12))
            .py(px(sp::S6))
            .border_t_1()
            .border_color(t.border_subtle)
            .text_size(px(ty::CAPS))
            .text_color(t.text_faint)
            .children(keys.iter().map(|(label, key)| with_key(&t, *label, *key)));

        div()
            .key_context("Palette")
            .on_action(cx.listener(|this, _: &Prev, _, cx| this.step(-1, cx)))
            .on_action(cx.listener(|this, _: &Next, _, cx| this.step(1, cx)))
            .on_action(cx.listener(|this, _: &Open, window, cx| this.open(false, window, cx)))
            .on_action(cx.listener(|this, _: &OpenAside, window, cx| this.open(true, window, cx)))
            .on_action(cx.listener(|this, _: &SwitchMode, _, cx| this.switch(cx)))
            .flex()
            .flex_col()
            .w_full()
            .line_height(relative(ROW_LINE))
            .child(top)
            .child(list)
            .child(foot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::chat::Chat;
    use crate::model::tasks::Command;

    fn store() -> Store {
        let mut s = Store::default();
        s.chats.list.push(Chat { id: "c1".into(), title: "Lisbon flights".into(), ..Chat::default() });
        s.palette.commands.push(Command { group: "do".into(), name: "undo the last change".into(), run: "undo".into(), keys: String::new() });
        s.palette.commands.push(Command { group: "go".into(), name: "Lisbon flights".into(), run: "c1".into(), keys: "Ctrl+1".into() });
        s
    }

    #[test]
    fn k1_finds_by_every_word_and_runs_named_commands() {
        let s = store();
        let all = k1(&s, "");
        assert_eq!(all.iter().filter(|i| i.act == Act::Chat("c1".into())).count(), 1, "a chat listed once: {all:?}");
        assert_eq!(all.iter().filter(|i| i.act == Act::Run("undo".into(), Vec::new())).count(), 1, "no second undo");
        let found = k1(&s, "lis fli");
        assert_eq!(found.first().map(|i| i.act.clone()), Some(Act::Chat("c1".into())));
        let run = k1(&s, ":steer go left");
        assert_eq!(run.first().map(|i| i.act.clone()), Some(Act::Run("steer".into(), vec!["go".into(), "left".into()])));
    }

    /// J4n's answer to `:chats` opens Ctrl+K on the chats, first.
    #[test]
    fn the_chats_answer_opens_ctrl_k_on_the_chats() {
        let mut s = store();
        crate::model::shell::acked(&mut s, &j4n_wire::Said::Open { node: "chats".into() });
        assert!(s.ui.palette_open);
        let found = k1(&s, &s.palette.view.query);
        assert_eq!(found.first().map(|i| i.act.clone()), Some(Act::Chat("c1".into())), "{found:?}");
    }

    #[test]
    fn k2_asks_then_offers_the_chat_and_matches() {
        let mut s = store();
        s.palette.asked.push("what broke?".into());
        let empty = k2(&s, "", "Lisbon flights");
        assert_eq!(empty.iter().map(|i| i.head).collect::<Vec<_>>(), [Head::Ask, Head::Ask, Head::Asked]);
        let typed = k2(&s, "find cheaper Lisbon flights for Sunday", "Lisbon flights");
        assert_eq!(typed[0].act, Act::Ask);
        assert!(typed.iter().any(|i| i.head == Head::Also && i.act == Act::Chat("c1".into())), "a sentence names the chat: {typed:?}");
        assert!(!k2(&s, "do it to the end", "").iter().any(|i| i.head == Head::Also), "short words name nothing");
    }
}
