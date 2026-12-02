//! The first run: F2's checklist fills itself while the checks run (agents, default chat model, places, test run,
//! browser accounts, skips); *Start now* lets the rest finish behind. F1's sentences are the result, each value one the
//! operator can change later in Settings. No project is named: a place is a folder, not a project.

use crate::model::connect::{Check, FirstRunModel, sentence_runs};
use crate::model::{RunState, Store, Surface};
use crate::parts::{Dot, Grp, GrpItem, GrpTone, age, sp, status_dot, ty, wordmark};
use crate::theme::{ThemeExt, Tokens};
use gpui::prelude::FluentBuilder;
use gpui::{
    Context, Div, Entity, FocusHandle, FontWeight, HighlightStyle, InteractiveElement, IntoElement, KeyDownEvent, ParentElement,
    Render, SharedString, StatefulInteractiveElement, Styled, StyledText, Subscription, UnderlineStyle, Window, div, px, relative,
};
use std::time::Duration;

const PAGE_W: f32 = 680.0;

pub struct FirstRunView {
    store: Entity<Store>,
    pub focus: FocusHandle,
    _watch: Subscription,
}

impl FirstRunView {
    pub fn new(store: Entity<Store>, cx: &mut Context<FirstRunView>) -> FirstRunView {
        let watch = cx.observe(&store, |_, _, cx| cx.notify());
        // A running check's time ticks each second while the page shows.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let Ok(()) = this.update(cx, |view, cx| {
                    let s = view.store.read(cx);
                    if s.ui.surface == Surface::FirstRun && s.first_run.checks.iter().any(|c| c.state == RunState::Running) {
                        cx.notify();
                    }
                }) else {
                    break;
                };
            }
        })
        .detach();
        FirstRunView { store, focus: cx.focus_handle(), _watch: watch }
    }

    fn update(&self, cx: &mut Context<FirstRunView>, f: impl FnOnce(&mut Store)) {
        self.store.update(cx, |s, cx| {
            f(s);
            cx.notify();
        });
    }

    /// F2's *Start now* shows F1 while the checks finish; F1's *Start* goes to the chats.
    fn start(&mut self, cx: &mut Context<FirstRunView>) {
        self.update(cx, |s| {
            if s.first_run.running && !s.first_run.started {
                s.first_run.started = true;
            } else {
                s.ui.surface = Surface::Chat;
            }
        });
    }

    fn on_key(&mut self, ev: &KeyDownEvent, _window: &mut Window, cx: &mut Context<FirstRunView>) {
        if ev.keystroke.key == "enter" && !ev.keystroke.modifiers.modified() {
            self.start(cx);
            cx.stop_propagation();
        }
    }

    fn checklist(&self, m: &FirstRunModel, t: &Tokens, cx: &mut Context<FirstRunView>) -> Div {
        div()
            .flex()
            .flex_col()
            .gap(px(sp::S16))
            .child(div().text_size(px(ty::TITLE)).font_weight(FontWeight::SEMIBOLD).child("Getting J4n ready"))
            .child(div().flex().flex_col().border_b_1().border_color(t.border_subtle).children(m.checks.iter().enumerate().map(|(n, c)| self.check(n, c, t, cx))))
    }

    fn check(&self, n: usize, c: &Check, t: &Tokens, cx: &mut Context<FirstRunView>) -> Div {
        let (glyph, colour) = match c.state {
            RunState::Done => ("✓", t.ok),
            RunState::Running | RunState::Cooling => ("", t.running),
            RunState::Waiting => ("!", t.warn),
            RunState::Failed => ("✗", t.error),
            RunState::Idle | RunState::Stopped => ("○", t.text_faint),
        };
        let off = matches!(c.state, RunState::Idle | RunState::Stopped);
        let right = if !c.act.is_empty() {
            // The fix for a check lives on Connect (a sign-in, an account): the act goes there.
            div()
                .id(("first-run-act", n))
                .flex_none()
                .cursor_pointer()
                .text_color(t.accent)
                .font_weight(FontWeight::SEMIBOLD)
                .hover(|d| d.underline())
                .child(SharedString::from(c.act.clone()))
                .on_click(cx.listener(|this, _, _, cx| this.update(cx, |s| s.ui.surface = Surface::Connect)))
                .into_any_element()
        } else {
            let mut words = c.detail.clone();
            if c.state == RunState::Running && c.since_ms > 0 {
                let took = age(crate::now_ms().saturating_sub(c.since_ms));
                words = if words.is_empty() { took } else { format!("{words} · {took}") };
            }
            let colour = match c.state {
                RunState::Running => t.running,
                _ if off => t.text_faint,
                _ => t.text_muted,
            };
            div().min_w(px(0.0)).overflow_hidden().whitespace_nowrap().text_color(colour).child(SharedString::from(words)).into_any_element()
        };
        div()
            .flex()
            .items_center()
            .gap(px(sp::S10))
            .py(px(sp::S10))
            .border_t_1()
            .border_color(t.border_subtle)
            // A running check shows the running dot, which pulses: a ring glyph reads like the skipped one's in the UI font.
            .child(div().flex_none().flex().items_center().w(px(sp::S16)).text_color(colour).map(|d| {
                if c.state.runs() { d.child(status_dot(cx.theme(), ("check-dot", n), Dot::Runs, 8.0)) } else { d.child(glyph) }
            }))
            .child(div().flex_1().min_w(px(0.0)).when(off, |d| d.text_color(t.text_faint)).child(SharedString::from(cap(&c.name))))
            .child(right)
    }

    fn sentences(&self, m: &FirstRunModel, t: &Tokens, scale: f32) -> Div {
        let value = HighlightStyle {
            color: Some(t.accent),
            font_weight: Some(FontWeight::SEMIBOLD),
            underline: Some(UnderlineStyle { thickness: px(1.0), color: Some(t.accent), wavy: false }),
            ..HighlightStyle::default()
        };
        div()
            .flex()
            .flex_col()
            .gap(px(sp::S24))
            .child(wordmark(t, ty::WORD, scale))
            .child(div().flex().flex_col().text_size(px(ty::SENTENCE)).line_height(relative(2.1)).text_color(t.text_muted).children(m.sentences.iter().map(|s| {
                let mut text = String::new();
                let mut marks = Vec::new();
                for (run, is_value) in sentence_runs(s) {
                    let at = text.len();
                    text.push_str(&run);
                    if is_value {
                        marks.push((at..text.len(), value));
                    }
                }
                div().child(StyledText::new(text).with_highlights(marks))
            })))
    }
}

/// `default chat model` → `Default chat model`.
fn cap(name: &str) -> String {
    let mut c = name.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

impl Render for FirstRunView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<FirstRunView>) -> impl IntoElement {
        let t = cx.theme().t;
        let m = self.store.read(cx).first_run.clone();
        let checking = m.running && !m.started;
        let left = m.checks.iter().filter(|c| c.state == RunState::Running).count();
        let (label, hint) = if checking {
            ("Start now", "the rest finishes in the background".to_string())
        } else if left > 0 {
            ("Start", format!("{left} {} still running · every word can change later in Settings", if left == 1 { "check is" } else { "checks are" }))
        } else {
            ("Start", "Every word can change later in Settings.".to_string())
        };
        let body = if checking { self.checklist(&m, &t, cx) } else { self.sentences(&m, &t, window.scale_factor()) };
        let foot = div()
            .flex()
            .items_center()
            .gap(px(sp::S10))
            .child(Grp::new("first-run-start", &t, vec![GrpItem::new(label, Some("↵"), GrpTone::On)]).on_pick({
                let view = cx.entity();
                move |_, _, cx| view.update(cx, |this, cx| this.start(cx))
            }))
            .child(div().text_size(px(ty::ROW)).text_color(if left > 0 && !checking { t.running } else { t.text_muted }).child(SharedString::from(hint)));
        div()
            .id("first-run")
            .key_context("FirstRun")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::on_key))
            .on_mouse_down(gpui::MouseButton::Left, cx.listener(|this, _, window, _| window.focus(&this.focus)))
            .flex()
            .flex_col()
            .size_full()
            .overflow_y_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .max_w(px(PAGE_W))
                    .px(px(sp::S36))
                    .py(px(sp::S24))
                    .gap(px(sp::S16))
                    .child(body)
                    .child(div().flex_1())
                    .child(foot),
            )
    }
}
