//! Usage (U1): a card per account with its 5h and week bars and the stop line, the 14-day spend by agent, today by
//! task with the model label. A card opens to its window over time (U2), with the pace and the stop line.

use super::chart::{Plot, window_chart};
use super::{COLUMN, agent_slots, gutter, one_line, slot_of};
use crate::model::Store;
use crate::model::settings::{Account, TaskSpend};
use crate::private::{self, Private};
use crate::parts::{Press, age, agent_dot, caps, model_label, r, sp, ty, usd};
use crate::theme::{ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    Bounds, Context, Div, Entity, FontWeight, Hsla, InteractiveElement, IntoElement, MouseMoveEvent, ParentElement, Pixels, Render,
    SharedString, StatefulInteractiveElement, Styled, Subscription, Window, div, px, relative,
};
use std::cell::Cell;
use std::rc::Rc;

/// The spend chart's height and its widest column (thin marks).
const SPEND_H: f32 = 110.0;
const BAR_MAX: f32 = 24.0;
/// A window's bar turns `warn` from here, `error` from the stop line.
const WARN_PCT: f32 = 80.0;

pub struct UsagePage {
    store: Entity<Store>,
    /// The day column under the mouse.
    day: Option<usize>,
    /// The window chart's x under the mouse, 0–1.
    hover: Option<f32>,
    /// The window chart's bounds as last painted.
    seen: Rc<Cell<Option<Bounds<Pixels>>>>,
    _watch: Subscription,
}

impl UsagePage {
    pub fn new(store: Entity<Store>, cx: &mut Context<UsagePage>) -> UsagePage {
        let watch = cx.observe(&store, |_, _, cx| cx.notify());
        UsagePage { store, day: None, hover: None, seen: Rc::new(Cell::new(None)), _watch: watch }
    }

    /// Opens card `n` to its window; none: back to the cards.
    fn open(&mut self, card: Option<usize>, cx: &mut Context<UsagePage>) {
        self.hover = None;
        self.store.update(cx, |s, cx| {
            s.usage.open = card.map(|n| private::opening(&s.usage.accounts, n)).unwrap_or_default();
            cx.notify();
        });
    }
}

/// Every account's days summed by position (the last is today): each agent's micros.
fn days(accounts: &[Account]) -> Vec<Vec<(String, u64)>> {
    let n = accounts.iter().map(|a| a.days.len()).max().unwrap_or(0);
    let mut out: Vec<Vec<(String, u64)>> = vec![Vec::new(); n];
    for a in accounts {
        let skip = n - a.days.len();
        for (i, d) in a.days.iter().enumerate() {
            for (agent, micros) in &d.by_agent {
                match out[skip + i].iter_mut().find(|(n, _)| n == agent) {
                    Some(at) => at.1 += micros,
                    None => out[skip + i].push((agent.clone(), *micros)),
                }
            }
        }
    }
    out
}

impl Render for UsagePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<UsagePage>) -> impl IntoElement {
        let (t, p) = (cx.theme().t, cx.theme().private);
        let gutter = gutter(window);
        let s = self.store.read(cx);
        let slots = agent_slots(s);
        // What may be drawn while the screen is shared; a hidden card does not open.
        let accounts = private::usage(&s.usage.accounts, p);
        let opened = private::opened(&s.usage.accounts, &s.usage.open, p);
        let now = crate::now_ms();
        let inner = match opened {
            Some(a) => self.window_view(&a, &slots, &t, now, p, cx),
            None => self.cards_view(&accounts, &slots, &t, now, p, cx),
        };
        div()
            .id("usage-body")
            .size_full()
            .overflow_y_scroll()
            .child(div().w_full().flex().flex_col().items_center().px(px(gutter)).child(inner.w_full().max_w(px(COLUMN)).min_w(px(0.0)).pt(px(sp::S16)).pb(px(sp::S24))))
    }
}

impl UsagePage {
    /// U1: the cards two to a row, the spend, today by task.
    fn cards_view(&mut self, accounts: &[Account], slots: &[(String, u8)], t: &Tokens, now: u64, p: Private, cx: &mut Context<UsagePage>) -> Div {
        let mut col = div().flex().flex_col().gap(px(sp::S12)).child(title("Usage"));
        if accounts.is_empty() {
            return col.child(muted(t, "No usage yet: it comes when J4n is reached."));
        }
        for (row, pair) in accounts.chunks(2).enumerate() {
            let mut line = div().flex().gap(px(sp::S8));
            for (i, a) in pair.iter().enumerate() {
                line = line.child(self.card(a, row * 2 + i, slots, t, now, cx));
            }
            if pair.len() < 2 {
                line = line.child(div().flex_1());
            }
            col = col.child(line);
        }
        // The money of whole days is left out while the screen is shared.
        if !p.shows_spend() {
            return col;
        }
        let days = days(accounts);
        if days.iter().any(|d| !d.is_empty()) {
            col = col.child(self.spend(&days, slots, t, cx));
        }
        let today: Vec<&TaskSpend> = accounts.iter().flat_map(|a| &a.today).collect();
        col.child(today_by_task(&today, t))
    }

    /// An account card: dot, name, plan; the 5h and week bars; J4n's lines. A click opens its window.
    fn card(&self, a: &Account, n: usize, slots: &[(String, u8)], t: &Tokens, now: u64, cx: &mut Context<UsagePage>) -> impl IntoElement {
        let mut card = div()
            .id(("usage-card", n))
            .flex()
            .flex_col()
            .flex_1()
            .min_w(px(0.0))
            .gap(px(sp::S8))
            .p(px(sp::S10))
            .bg(t.raised)
            .border_1()
            .border_color(t.border_subtle)
            .rounded(px(r::CARD))
            .press_with(t, |s| s.border_color(t.border_strong))
            .on_click(cx.listener(move |this, _, _, cx| this.open(Some(n), cx)))
            .child(account_head(a, slot_of(slots, &a.agent), t));
        if a.no_reading {
            card = card.child(notes(&a.notes, t));
            return card;
        }
        card.child(meter("5h", a.window_pct, &a.resets_words(now), a.stop_pct, t))
            .child(meter("week", a.week_pct, &a.week_resets_words(now), a.stop_pct, t))
            .when(!a.notes.is_empty(), |c| c.child(notes(&a.notes, t)))
    }

    /// 14 days of spend, a column a day stacked by agent in its `chart_n`; the legend names the agents; the column under the
    /// mouse is worded in the header.
    fn spend(&self, days: &[Vec<(String, u64)>], slots: &[(String, u8)], t: &Tokens, cx: &mut Context<UsagePage>) -> Div {
        let mut agents: Vec<(&str, u8)> = Vec::new();
        for (name, _) in days.iter().flatten() {
            if !agents.iter().any(|(n, _)| n == name) {
                agents.push((name.as_str(), slot_of(slots, name)));
            }
        }
        agents.sort_by_key(|(_, s)| *s);
        let total: u64 = days.iter().flatten().map(|(_, m)| m).sum();
        let top = days.iter().map(|d| d.iter().map(|(_, m)| m).sum::<u64>()).max().unwrap_or(0).max(1);
        let n = days.len();
        let when = |i: usize| if i + 1 == n { "today".to_string() } else { format!("{}d ago", n - 1 - i) };
        let said = match self.day.filter(|d| *d < n) {
            Some(i) => {
                let parts: Vec<String> = days[i].iter().map(|(a, m)| format!("{a} {}", usd(*m))).collect();
                let sum: u64 = days[i].iter().map(|(_, m)| m).sum();
                format!("{} · {} · {}", when(i), parts.join(" · "), usd(sum))
            }
            None => usd(total),
        };
        let mut legend = div().flex().items_center().gap(px(sp::S10));
        for (name, slot) in &agents {
            legend = legend.child(
                div().flex().items_center().gap(px(sp::S4)).child(div().size(px(8.0)).rounded(px(r::KEY)).bg(t.chart(*slot))).child(SharedString::from(name.to_string())),
            );
        }
        let head = div()
            .flex()
            .items_center()
            .gap(px(sp::S12))
            .text_size(px(ty::ROW))
            .text_color(t.text_muted)
            .child(caps(t, "Spend · 14 days"))
            .child(one_line(said, ty::ROW).flex_1())
            .child(legend);
        let mut chart = div().flex().items_end().h(px(SPEND_H)).border_b_1().border_color(t.border_subtle);
        for (i, day) in days.iter().enumerate() {
            // Bottom to top in the agents' order; 2 px of surface between parts; the top part's end rounded.
            let mut parts: Vec<(Hsla, f32)> = agents
                .iter()
                .filter_map(|(name, slot)| day.iter().find(|(n, _)| n == name).map(|(_, m)| (t.chart(*slot), *m as f32 / top as f32 * (SPEND_H - 6.0))))
                .filter(|(_, h)| *h >= 1.0)
                .collect();
            parts.reverse();
            let mut bar = div().flex().flex_col().gap(px(2.0)).w_full().max_w(px(BAR_MAX));
            for (k, (colour, h)) in parts.into_iter().enumerate() {
                bar = bar.child(div().h(px(h)).bg(colour).when(k == 0, |d| d.rounded_t(px(4.0))));
            }
            chart = chart.child(
                div()
                    .id(("spend-day", i))
                    .flex()
                    .flex_1()
                    .h_full()
                    .items_end()
                    .justify_center()
                    .px(px(1.0))
                    .when(self.day == Some(i), |d| d.bg(t.selection))
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        this.day = if *on { Some(i) } else { this.day.filter(|d| *d != i) };
                        cx.notify();
                    }))
                    .child(bar),
            );
        }
        let axis = div().flex().text_size(px(ty::CAPS)).text_color(t.text_faint).child(SharedString::from(when(0))).child(div().flex_1()).child("today");
        div().flex().flex_col().gap(px(sp::S6)).pt(px(sp::S8)).child(head).child(chart).child(axis)
    }

    /// U2: one account's window over time, its pace, its week, its tasks today.
    fn window_view(&mut self, a: &Account, slots: &[(String, u8)], t: &Tokens, now: u64, p: Private, cx: &mut Context<UsagePage>) -> Div {
        let slot = slot_of(slots, &a.agent);
        let back = div()
            .id("usage-back")
            .flex()
            .items_center()
            .gap(px(sp::S4))
            .text_size(px(ty::ROW))
            .text_color(t.text_muted)
            .press_with(t, |s| s.text_color(t.text))
            .on_click(cx.listener(|this, _, _, cx| this.open(None, cx)))
            .child("‹ Usage");
        let (pace, pace_bad) = pace_words(a, now);
        let head = account_head(a, slot, t)
            .child(div().text_color(t.text_muted).child("5h window"))
            .child(div().flex_1())
            .child(div().text_size(px(ty::ROW)).text_color(if pace_bad { t.warn } else { t.text_muted }).child(SharedString::from(pace)));
        let mut col = div().flex().flex_col().gap(px(sp::S12)).child(back).child(head);
        match Plot::of(a, now) {
            Some(plot) => {
                let (start, now_x) = (plot.span.0, plot.now_x);
                let seen = self.seen.clone();
                let chart = div()
                    .id("usage-window")
                    .on_mouse_move(cx.listener(|this, ev: &MouseMoveEvent, _, cx| {
                        let Some(b) = this.seen.get() else { return };
                        let x = (f32::from(ev.position.x - b.origin.x) / f32::from(b.size.width)).clamp(0.0, 1.0);
                        this.hover = Some(x);
                        cx.notify();
                    }))
                    .on_hover(cx.listener(|this, on: &bool, _, cx| {
                        if !*on {
                            this.hover = None;
                            cx.notify();
                        }
                    }))
                    .child(window_chart(t, t.chart(slot), plot, self.hover, seen, now));
                let axis = div()
                    .relative()
                    .h(px(14.0))
                    .text_size(px(ty::CAPS))
                    .text_color(t.text_faint)
                    .child(div().absolute().left_0().child(SharedString::from(format!("{} ago", age(now.saturating_sub(start))))))
                    .when(now_x > 0.15 && now_x < 0.85, |d| d.child(div().absolute().left(relative(now_x)).child("now")))
                    .when(!a.resets_words(now).is_empty(), |d| d.child(div().absolute().right_0().child(SharedString::from(format!("resets {}", a.resets_words(now))))));
                col = col.child(div().flex().flex_col().gap(px(sp::S4)).child(chart).child(axis));
            }
            None => col = col.child(muted(t, "No reading over time yet.")),
        }
        if !a.no_reading {
            col = col.child(meter("week", a.week_pct, &a.week_resets_words(now), a.stop_pct, t));
        }
        if !a.notes.is_empty() {
            col = col.child(notes(&a.notes, t));
        }
        let today: Vec<&TaskSpend> = a.today.iter().collect();
        col.when(p.shows_spend(), |c| c.child(today_by_task(&today, t)))
    }
}

fn title(text: &'static str) -> Div {
    div().text_size(px(ty::TITLE)).font_weight(FontWeight::SEMIBOLD).child(text)
}

fn muted(t: &Tokens, text: &'static str) -> Div {
    div().text_color(t.text_muted).child(text)
}

/// Dot, name, plan.
fn account_head(a: &Account, slot: u8, t: &Tokens) -> Div {
    let mut head = div()
        .flex()
        .items_center()
        .gap(px(sp::S6))
        .child(agent_dot(t, slot, 6.0))
        .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(a.name.clone())));
    if !a.plan.is_empty() {
        head = head.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child(SharedString::from(format!("{} plan", a.plan))));
    }
    head
}

/// J4n's lines about an account, `text_faint`.
fn notes(lines: &[String], t: &Tokens) -> Div {
    div().flex().flex_col().gap(px(sp::S2)).text_size(px(ty::ROW)).text_color(t.text_faint).children(lines.iter().map(|l| div().child(SharedString::from(l.clone()))))
}

/// A window's bar: `5h · 42% · resets 2h` over a 6 px track on `sunken`, the stop line a tick across it.
fn meter(label: &'static str, pct: f32, resets: &str, stop: f32, t: &Tokens) -> Div {
    let colour = if pct >= stop { t.error } else if pct >= WARN_PCT { t.warn } else { t.accent };
    let words = if pct >= WARN_PCT { colour } else { t.text };
    let mut line = div().flex().items_center().text_size(px(ty::ROW)).child(label).child(div().flex_1()).child(div().text_color(words).child(SharedString::from(format!("{pct:.0}%"))));
    if !resets.is_empty() {
        line = line.child(div().ml(px(sp::S6)).text_color(t.text_faint).child(SharedString::from(format!("resets {resets}"))));
    }
    let frac = (pct / 100.0).clamp(0.0, 1.0);
    let track = div()
        .relative()
        .h(px(6.0))
        .rounded_full()
        .bg(t.sunken)
        .child(div().h_full().w(relative(frac)).rounded_full().bg(colour))
        .child(div().absolute().top(px(-2.0)).left(relative((stop / 100.0).clamp(0.0, 1.0))).w(px(1.0)).h(px(10.0)).bg(t.text_muted));
    div().flex().flex_col().gap(px(sp::S4)).child(line).child(track)
}

/// `81% · at this pace 97% in 25m` (`warn`: the stop comes before the reset), or where the pace ends at the reset.
fn pace_words(a: &Account, now: u64) -> (String, bool) {
    let pct = format!("{:.0}%", a.window_pct);
    if let Some(ms) = a.stop_in_ms(now) {
        return (format!("{pct} · at this pace {:.0}% in {}", a.stop_pct, age(ms)), true);
    }
    match (a.pace_per_h().filter(|p| *p > 0.0), a.resets_at(now)) {
        (Some(pace), Some(at)) => {
            let end = (a.window_pct + pace * at.saturating_sub(now) as f32 / 3_600_000.0).min(100.0);
            (format!("{pct} · at this pace {end:.0}% at the reset"), false)
        }
        _ => (pct, false),
    }
}

/// Today by task: goal, `agent · model · effort`, cost.
fn today_by_task(tasks: &[&TaskSpend], t: &Tokens) -> Div {
    let total: u64 = tasks.iter().map(|s| s.usd_micros).sum();
    let mut col = div()
        .flex()
        .flex_col()
        .gap(px(sp::S6))
        .pt(px(sp::S8))
        .child(div().flex().items_center().child(caps(t, "Today by task")).child(div().flex_1()).when(total > 0, |d| d.child(div().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(usd(total))))));
    if tasks.is_empty() {
        return col.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child("Nothing ran today."));
    }
    for task in tasks {
        col = col.child(
            div()
                .flex()
                .items_center()
                .gap(px(sp::S10))
                .text_size(px(ty::ROW))
                .child(one_line(task.goal.clone(), ty::ROW).flex_1())
                .child(model_label(t, &task.by))
                .child(div().w(px(56.0)).flex().justify_end().text_color(t.text_muted).child(SharedString::from(usd(task.usd_micros)))),
        );
    }
    col
}
