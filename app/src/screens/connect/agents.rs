//! Connect (C1): the logins first, a card per program with a row per login (where it stands and why, the facts its program
//! gave, what uses it, and the row's own acts); then a card per agent (its dot, name, version, health, model chips with their efforts), its quarantined
//! accounts under it (plan and window %, *sign in ↗*), its verified standing (rows `model · effort`, columns write ·
//! review · read · quick, cells proved / finished over 30 days; a row opens the items' *why this model* lines), and the
//! deciders as one line with *+ add* `a`.

use crate::private::{self, Private};
use crate::model::{RunState, Store, Surface};
use crate::model::chat::Item;
use crate::model::connect::{AccountRow, Agent, Health, KINDS, Login, LoginRow, LoginTone, SignIn, Standing, by_program, login_row};
use super::PAGE_W;
use crate::parts::{Dot, Press, Submit, TextField, age, agent_dot, caps, chip, kc, plain_dot, r, sp, status_dot, tag, ty};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, AppContext, Context, Div, Entity, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};

/// The grid's first column, `model · effort`.
const LABEL_W: f32 = 130.0;

pub struct ConnectView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    /// The label of the login being renamed.
    name: Entity<TextField>,
    /// The page was in front when last seen: each time it comes to the front, each program is asked who it is signed in as.
    shown: bool,
    _subs: Vec<Subscription>,
}

impl ConnectView {
    pub fn new(store: Entity<Store>, cx: &mut Context<ConnectView>) -> ConnectView {
        let name = cx.new(|cx| TextField::new("a name for this login", cx));
        let subs = vec![
            cx.observe(&store, |this: &mut ConnectView, store, cx| {
                let shown = store.read(cx).ui.surface == Surface::Connect;
                if shown && !this.shown {
                    this.check(cx);
                }
                this.shown = shown;
                cx.notify();
            }),
            cx.subscribe(&name, |this: &mut ConnectView, _, Submit(text): &Submit, cx| this.named(text.clone(), cx)),
        ];
        ConnectView { store, focus: cx.focus_handle(), name, shown: false, _subs: subs }
    }

    /// `:login check`: each program is asked again who it is signed in as. Only a running J4n is asked.
    fn check(&mut self, cx: &mut Context<ConnectView>) {
        if cx.global::<crate::source::Outbox>().is_live() {
            super::run(&self.store, "login", vec!["check".into()], cx, |_| {});
        }
    }

    /// A login row's act (`use`, `unpin`, `signin`, `forget`), sent as the core wrote it on the row. In a fixture the status line
    /// names it, and use and unpin move the pin.
    fn act(&mut self, login: &Login, act: &'static str, cx: &mut Context<ConnectView>) {
        if act == "rename" {
            let label = if login.named { login.label.clone() } else { String::new() };
            self.name.update(cx, |f, cx| f.set_text(label, cx));
            self.store.update(cx, |s, cx| {
                s.connect.renaming = Some(login.id.clone());
                cx.notify();
            });
            return;
        }
        let Some((command, args)) = login.act(act) else { return };
        let (id, program) = (login.id.clone(), login.program.clone());
        let line = format!(":{command} {}", args.join(" "));
        super::run(&self.store, &command, args, cx, move |s| {
            for l in s.connect.logins.iter_mut().filter(|l| l.program == program) {
                match act {
                    "use" => l.pinned = l.id == id,
                    "unpin" => l.pinned = l.own,
                    _ => {}
                }
            }
            s.shell.note = Some(crate::model::Note { text: format!("{line} (a fixture: nothing was sent)"), bad: false });
        });
    }

    /// The renamed login's label is sent (`:login name <id> <label>`); empty shows it by its e-mail again.
    fn named(&mut self, label: String, cx: &mut Context<ConnectView>) {
        let Some(id) = self.store.update(cx, |s, cx| {
            cx.notify();
            s.connect.renaming.take()
        }) else {
            return;
        };
        let Some(login) = self.store.read(cx).connect.logins.iter().find(|l| l.id == id).cloned() else { return };
        let Some((command, mut args)) = login.act("rename") else { return };
        args.extend(label.split_whitespace().map(str::to_string));
        let words = label.trim().to_string();
        super::run(&self.store, &command, args, cx, move |s| {
            if let Some(l) = s.connect.logins.iter_mut().find(|l| l.id == id) {
                l.named = !words.is_empty();
                l.label = if words.is_empty() { l.email.clone() } else { words };
            }
        });
    }

    fn cancel_rename(&mut self, cx: &mut Context<ConnectView>) {
        self.store.update(cx, |s, cx| {
            s.connect.renaming = None;
            cx.notify();
        });
    }

    /// The logins, a card per program; none while J4n has sent none.
    fn logins(&self, logins: &[Login], renaming: Option<&str>, theme: &Theme, chat: &dyn Fn(&str) -> String, cx: &mut Context<ConnectView>) -> Option<Div> {
        if logins.is_empty() {
            return None;
        }
        let t = &theme.t;
        let now = crate::now_ms();
        let mut section = div().flex().flex_col().gap(px(sp::S8)).child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .px(px(sp::S2))
                .child(caps(t, "Logins"))
                .child(div().flex_1())
                .child(
                    div()
                        .id("logins-check")
                        .text_size(px(ty::ROW))
                        .text_color(t.text_muted)
                        .press_with(t, |d| d.text_color(t.text))
                        .child("check again")
                        .on_click(cx.listener(|this, _, _, cx| this.check(cx))),
                ),
        );
        for (program, ls) in by_program(logins) {
            let count = if ls.len() == 1 { "1 login".to_string() } else { format!("{} logins", ls.len()) };
            let mut card = div()
                .flex()
                .flex_col()
                .p(px(sp::S10))
                .bg(t.raised)
                .border_1()
                .border_color(t.border_subtle)
                .rounded(px(r::CARD))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(sp::S6))
                        .pb(px(sp::S6))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(program)))
                        .child(div().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(format!("· {count}")))),
                );
            for (nth, l) in ls {
                let row = login_row(l, nth, theme.private, now, chat);
                card = card.child(self.login_line(l, &row, renaming == Some(l.id.as_str()), t, cx));
            }
            section = section.child(card);
        }
        Some(section)
    }

    /// One login: its dot, title and whose it is; the facts its program gave; what uses it; why it stands where it does. On the
    /// right where it stands and when it last ran; under it the row's acts.
    fn login_line(&self, l: &Login, row: &LoginRow, renaming: bool, t: &Tokens, cx: &mut Context<ConnectView>) -> Div {
        let (dot, colour) = match row.tone {
            LoginTone::Good => (t.ok, t.ok),
            LoginTone::Bad => (t.error, t.error),
            LoginTone::Dim => (t.text_faint, t.text_muted),
        };
        let line = |text: &str, colour| div().text_size(px(ty::ROW)).text_color(colour).child(SharedString::from(text.to_string()));
        let mut left = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(sp::S2))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(sp::S6))
                    .child(plain_dot(dot, 6.0))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(row.title.clone())))
                    .children(row.own.as_deref().map(|own| line(&format!("· {own}"), t.text_muted))),
            )
            .children(row.facts.as_deref().map(|f| line(f, t.text_muted)))
            .children(row.used.as_deref().map(|u| line(u, t.text_faint)))
            .children(row.reason.as_deref().map(|why| line(&format!("“{why}”"), t.text_muted)));
        if renaming {
            left = left.child(
                div()
                    .id(SharedString::from(format!("rename-{}", l.id)))
                    .flex()
                    .items_center()
                    .gap(px(sp::S8))
                    .mt(px(sp::S4))
                    .child(div().flex_1().px(px(sp::S6)).py(px(sp::S2)).border_1().border_color(t.focus).rounded(px(r::BUTTON)).child(self.name.clone()))
                    .child(line("↵ names it · empty: its e-mail", t.text_faint))
                    .child(
                        div()
                            .id("rename-cancel")
                            .text_size(px(ty::ROW))
                            .text_color(t.text_muted)
                            .press_with(t, |d| d.underline())
                            .child("cancel")
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_rename(cx))),
                    ),
            );
        }
        let buttons = row.buttons.iter().map(|b| {
            let (login, act) = (l.clone(), b.act);
            div()
                .id(SharedString::from(format!("login-{}-{}", act, l.id)))
                .text_size(px(ty::ROW))
                .when(b.strong, |d| d.text_color(t.accent).font_weight(FontWeight::SEMIBOLD))
                .when(!b.strong, |d| d.text_color(t.text_muted))
                .press_with(t, |d| d.underline())
                .child(b.label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.act(&login, act, cx);
                    if act == "rename" {
                        window.focus(&this.name.focus_handle(cx));
                    }
                }))
        });
        let right = div()
            .flex()
            .flex_col()
            .flex_none()
            .items_end()
            .gap(px(sp::S2))
            .child(line(&row.state, colour))
            .children(row.ran.as_deref().map(|r| line(r, t.text_faint)))
            .child(div().flex().gap(px(sp::S10)).pt(px(sp::S2)).children(buttons));
        div().flex().gap(px(sp::S12)).py(px(sp::S8)).border_t_1().border_color(t.border_subtle).child(left).child(right)
    }

    fn add(&mut self, cx: &mut Context<ConnectView>) {
        super::note(&self.store, "adding an agent, account or decider needs J4n's form, which the app does not have yet", cx);
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<ConnectView>) {
        let k = &ev.keystroke;
        // a label being written takes its own keys; Esc lets it go
        if self.store.read(cx).connect.renaming.is_some() {
            if k.key == "escape" {
                self.cancel_rename(cx);
                cx.stop_propagation();
            }
            return;
        }
        if k.key == "a" && !k.modifiers.modified() {
            self.add(cx);
            cx.stop_propagation();
        }
    }

    fn open(&mut self, key: String, cx: &mut Context<ConnectView>) {
        self.store.update(cx, |s, cx| {
            s.connect.open = if s.connect.open.as_deref() == Some(&key) { None } else { Some(key) };
            cx.notify();
        });
    }

    fn sign_in(&mut self, account: String, cx: &mut Context<ConnectView>) {
        let name = account.clone();
        super::run(&self.store, "account", vec!["signin".into(), account], cx, move |s| {
            for a in s.connect.agents.iter_mut().flat_map(|a| a.accounts.iter_mut()).filter(|a| a.name == name) {
                a.signin = SignIn::Open;
            }
        });
    }

    fn card(&self, open: Option<&str>, items: &[Item], a: &Agent, served: usize, theme: &Theme, cx: &mut Context<ConnectView>) -> Div {
        let t = &theme.t;
        let mut card = div()
            .flex()
            .flex_col()
            .gap(px(sp::S8))
            .p(px(sp::S10))
            .bg(t.raised)
            .border_1()
            .border_color(t.border_subtle)
            .rounded(px(r::CARD))
            .child(head(theme, a, served));
        if a.health == Health::Missing {
            return card.opacity(0.7);
        }
        if !a.models.is_empty() {
            card = card.child(div().flex().flex_wrap().gap(px(sp::S6)).children(a.models.iter().map(|m| {
                let words = if m.efforts.is_empty() { m.model.clone() } else { format!("{} · {}", m.model, m.efforts.join(" ")) };
                chip(t, words, false)
            })));
        }
        if !a.standing.is_empty() {
            card = card.child(self.grid(open, items, a, t, cx));
        }
        if !a.accounts.is_empty() {
            card = card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(sp::S4))
                    .pt(px(sp::S8))
                    .border_t_1()
                    .border_color(t.border_subtle)
                    .children(a.accounts.iter().map(|acc| self.account(acc, &a.name, theme.private, t, cx))),
            );
        }
        card
    }

    fn grid(&self, opened: Option<&str>, items: &[Item], a: &Agent, t: &Tokens, cx: &mut Context<ConnectView>) -> Div {
        let head = div()
            .flex()
            .items_center()
            .child(div().w(px(LABEL_W)).flex_none())
            .children(KINDS.iter().map(|k| div().flex_1().min_w(px(0.0)).child(caps(t, k))));
        let mut grid = div().flex().flex_col().gap(px(sp::S2)).text_size(px(ty::ROW)).child(head);
        for row in &a.standing {
            let key = row.key(&a.name);
            let open = opened == Some(key.as_str());
            grid = grid.child(standing_row(t, row, &key, open).on_click(cx.listener({
                let key = key.clone();
                move |this, _, _, cx| this.open(key.clone(), cx)
            })));
            if open {
                grid = grid.child(why_lines(items, a, row, t));
            }
        }
        grid.child(div().pt(px(sp::S4)).text_size(px(ty::CAPS)).text_color(t.text_faint).child("proved / finished · 30 days"))
    }

    /// `agent`: the card's, which names the account while the screen is shared (`app.private`).
    fn account(&self, acc: &AccountRow, agent: &str, p: Private, t: &Tokens, cx: &mut Context<ConnectView>) -> Div {
        let (label, signed_in) = private::connect_state(acc, agent, p);
        let (state, state_colour) = match acc.signin {
            SignIn::SignedIn => (signed_in, if private::connect_warns(acc, p) { t.warn } else { t.text_muted }),
            SignIn::Open => ("sign-in window open".to_string(), t.running),
            SignIn::Waiting => ("waiting for the sign-in".to_string(), t.warn),
            SignIn::Failed => ("the sign-in failed".to_string(), t.error),
            SignIn::SignedOut => ("signed out".to_string(), t.warn),
        };
        let (act, strong) = match acc.signin {
            SignIn::SignedIn => ("sign in again", false),
            SignIn::Open => ("", false),
            SignIn::Waiting => ("open again ↗", true),
            SignIn::Failed | SignIn::SignedOut => ("sign in ↗", true),
        };
        let name = acc.name.clone();
        div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .text_size(px(ty::ROW))
            .child(agent_dot(t, acc.slot, 6.0))
            .child(div().flex_none().child(SharedString::from(label)))
            .when(acc.quarantined, |d| d.child(tag(t, "quarantined", None)))
            .child(div().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_color(state_colour).child(SharedString::from(state)))
            .child(div().flex_1())
            .when(!act.is_empty(), |d| {
                d.child(
                    div()
                        .id(SharedString::from(format!("signin-{name}")))
                        .flex_none()
                        .when(strong, |d| d.text_color(t.accent).font_weight(FontWeight::SEMIBOLD))
                        .when(!strong, |d| d.text_color(t.text_muted))
                        .press_with(t, |d| d.underline())
                        .child(act)
                        .on_click(cx.listener(move |this, _, _, cx| this.sign_in(name.clone(), cx))),
                )
            })
    }
}

/// The card's first line: the agent's dot and name, version and where it was found, and on the right its health.
fn head(theme: &Theme, a: &Agent, served: usize) -> Div {
    let t = &theme.t;
    let found = [a.version.as_str(), a.found.as_str()].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
    div()
        .flex()
        .items_center()
        .gap(px(sp::S8))
        .child(if a.health == Health::Missing { plain_dot(t.text_faint, 8.0) } else { agent_dot(t, a.slot, 8.0) })
        .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(a.name.clone())))
        .child(div().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(found)))
        .child(div().flex_1())
        .when(!a.stop_point && a.health != Health::Missing, |d| {
            d.child(div().flex_none().text_size(px(ty::ROW)).text_color(t.warn).child("no stop point · checked at the end"))
        })
        .child(health(theme, a, served))
}

/// The health's words. Connect's own test of a program is one proof that it works; a task it finished in this run is another,
/// so a doer Connect has not tested that served tasks reads `works · served n tasks`, not `not tested`.
fn health_words(a: &Agent, served: usize, now: u64) -> String {
    match a.health {
        Health::Ready if a.at_ms > 0 => format!("works · tested {}", age(now.saturating_sub(a.at_ms))),
        Health::Ready => "works".to_string(),
        Health::NeedsSignIn => "needs a sign-in".to_string(),
        Health::Missing => "not found".to_string(),
        Health::Failing if a.why.is_empty() => "fails".to_string(),
        Health::Failing => format!("fails · {}", a.why),
        Health::Unknown if served > 0 => format!("works · served {served} task{}", if served == 1 { "" } else { "s" }),
        Health::Unknown => "not tested".to_string(),
    }
}

fn health(theme: &Theme, a: &Agent, served: usize) -> AnyElement {
    let t = &theme.t;
    let words = health_words(a, served, crate::now_ms());
    let (dot, colour) = match a.health {
        Health::Ready => (Dot::Works, t.ok),
        Health::NeedsSignIn => (Dot::NeedsYou, t.warn),
        Health::Missing => (Dot::Off, t.text_faint),
        Health::Failing => (Dot::Failed, t.error),
        Health::Unknown if served > 0 => (Dot::Works, t.ok),
        Health::Unknown => (Dot::Off, t.text_faint),
    };
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .text_size(px(ty::ROW))
        .child(status_dot(theme, SharedString::from(format!("health-{}", a.name)), dot, 6.0))
        .child(div().text_color(colour).child(SharedString::from(words)))
        .into_any_element()
}

/// A grid row: `model · effort`, then `proved/finished` per kind; a kind with nothing finished is `—`.
fn standing_row(t: &Tokens, row: &Standing, key: &str, open: bool) -> gpui::Stateful<Div> {
    let label = format!("{} · {}", row.model, row.effort);
    div()
        .id(SharedString::from(format!("standing-{key}")))
        .flex()
        .items_center()
        .py(px(sp::S4))
        .rounded(px(r::TAG))
        .when(open, |d| d.bg(t.selection))
        .press_on(t, open)
        .child(div().w(px(LABEL_W)).flex_none().px(px(sp::S4)).text_color(t.text_muted).child(SharedString::from(label)))
        .children(KINDS.iter().map(|kind| {
            let cell = div().flex_1().min_w(px(0.0));
            match row.cell(kind).filter(|c| c.finished > 0) {
                Some(c) => cell.text_color(if c.proved < c.finished { t.text_muted } else { t.text }).child(SharedString::from(format!("{}/{}", c.proved, c.finished))),
                None => cell.text_color(t.text_faint).child("—"),
            }
        }))
}

/// The opened row: each item in the open chats this `agent · model · effort` was picked for, with its *why this model* line.
fn why_lines(items: &[Item], a: &Agent, row: &Standing, t: &Tokens) -> Div {
    let items: Vec<&Item> = items.iter().filter(|i| i.by.agent == a.name && i.by.model == row.model && i.by.effort == row.effort).collect();
    let lines = div().flex().flex_col().gap(px(sp::S4)).py(px(sp::S6)).pl(px(LABEL_W)).text_size(px(ty::ROW)).line_height(gpui::relative(1.6));
    if items.is_empty() {
        return lines.child(div().text_color(t.text_faint).child("no item in the open chats was given this model"));
    }
    lines.children(items.into_iter().map(|i| {
        div()
            .flex()
            .flex_wrap()
            .gap(px(sp::S4))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(i.goal.clone())))
            .child(div().text_color(t.text_faint).child("→"))
            .child(div().text_color(t.text_muted).child(SharedString::from(i.why.clone())))
    }))
}

impl Render for ConnectView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<ConnectView>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let t = theme.t;
        let store = self.store.clone();
        let s = store.read(cx);
        let connect = s.connect.clone();
        // New, §Data "OPERATOR items": `why` per item (OP6), read from the chats' split turns.
        let items: Vec<Item> = s
            .chats
            .list
            .iter()
            .flat_map(|c| &c.turns)
            .filter_map(|turn| turn.split.as_ref())
            .flat_map(|split| split.items.iter().filter(|i| !i.why.is_empty()).cloned())
            .collect();
        // what each doer finished in this run: one that served a task is not shown as untested
        let served: Vec<usize> = connect.agents.iter().map(|a| s.tasks.list.iter().filter(|t| t.by.agent == a.name && t.state == RunState::Done).count()).collect();
        let titles: Vec<(String, String)> = s.chats.list.iter().map(|c| (c.id.clone(), c.title.clone())).collect();
        let chat = move |id: &str| titles.iter().find(|(c, _)| c == id).map_or_else(|| id.to_string(), |(_, title)| title.clone());
        let logins = self.logins(&connect.logins, connect.renaming.as_deref(), &theme, &chat, cx);
        let cards: Vec<Div> = connect.agents.iter().zip(served).map(|(a, n)| self.card(connect.open.as_deref(), &items, a, n, &theme, cx)).collect();
        let deciders = connect.deciders;
        let foot = div()
            .flex()
            .items_center()
            .gap(px(sp::S8))
            .px(px(sp::S2))
            .py(px(sp::S4))
            .text_size(px(ty::ROW))
            .text_color(t.text_muted)
            .child(caps(&t, "Deciders"))
            .child(div().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().child(SharedString::from(if deciders.is_empty() { "none".to_string() } else { deciders })))
            .child(div().flex_1())
            .child(
                div()
                    .id("connect-add")
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(sp::S6))
                    .press_with(&t, |d| d.text_color(t.text))
                    .child("+ add")
                    .child(kc(&t, "a"))
                    .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
            );
        div()
            .id("connect")
            .key_context("Connect")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, _| window.focus(&this.focus)))
            .size_full()
            .overflow_y_scroll()
            .child(div().flex().flex_col().gap(px(sp::S10)).p(px(sp::S12)).max_w(px(PAGE_W)).children(logins).children(cards).child(foot))
    }
}

#[cfg(test)]
mod tests {
    use super::health_words;
    use crate::model::connect::{Agent, Health};

    /// A doer Connect has not tested reads as working once it served a task of this run; untested and idle, it says so.
    #[test]
    fn a_doer_that_served_a_task_reads_as_working() {
        let a = Agent { name: "claude".into(), health: Health::Unknown, ..Agent::default() };
        assert_eq!(health_words(&a, 5, 0), "works · served 5 tasks");
        assert_eq!(health_words(&a, 1, 0), "works · served 1 task");
        assert_eq!(health_words(&a, 0, 0), "not tested");
        let tested = Agent { health: Health::Ready, at_ms: 1_000, ..a };
        assert_eq!(health_words(&tested, 5, 61_000), "works · tested 1m", "Connect's own test is said first");
    }
}
