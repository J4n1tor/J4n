//! Connect (C1): a card per agent (its dot, name, version, health, model chips with their efforts), its quarantined
//! accounts under it (plan and window %, *sign in ↗*), its verified standing (rows `model · effort`, columns write ·
//! review · read · quick, cells proved / finished over 30 days; a row opens the items' *why this model* lines), and the
//! deciders as one line with *+ add* `a`.

use crate::private::{self, Private};
use crate::model::{RunState, Store};
use crate::model::chat::Item;
use crate::model::connect::{AccountRow, Agent, Health, KINDS, SignIn, Standing};
use super::PAGE_W;
use crate::parts::{Dot, Press, age, agent_dot, caps, chip, kc, plain_dot, r, sp, status_dot, tag, ty};
use crate::theme::{Theme, ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, Context, Div, Entity, FocusHandle, FontWeight, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px,
};

/// The grid's first column, `model · effort`.
const LABEL_W: f32 = 130.0;

pub struct ConnectView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    _watch: Subscription,
}

impl ConnectView {
    pub fn new(store: Entity<Store>, cx: &mut Context<ConnectView>) -> ConnectView {
        let watch = cx.observe(&store, |_, _, cx| cx.notify());
        ConnectView { store, focus: cx.focus_handle(), _watch: watch }
    }

    fn add(&mut self, cx: &mut Context<ConnectView>) {
        super::note(&self.store, "adding an agent, account or decider needs J4n's form, which the app does not have yet", cx);
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<ConnectView>) {
        let k = &ev.keystroke;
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
            .child(div().flex().flex_col().gap(px(sp::S10)).p(px(sp::S12)).max_w(px(PAGE_W)).children(cards).child(foot))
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
