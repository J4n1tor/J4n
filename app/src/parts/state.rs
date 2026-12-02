//! State parts: the status dot, the switch, and the mark `Mk` of what the stop made of a task.

use super::{motion, r, ty};
use crate::model::{Mark, MarkKind, RunState};
use crate::theme::{Theme, Tokens};
use gpui::{AnyElement, Div, ElementId, Hsla, IntoElement, ParentElement, SharedString, Stateful, Styled, div, px, InteractiveElement};

/// What a status dot says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dot {
    /// `ok`: it works.
    Works,
    /// `warn`: it needs you.
    NeedsYou,
    /// `error`: it failed.
    Failed,
    /// `running`: it runs (the dot pulses).
    Runs,
    /// `running`, still: it waits out a limit window, so nothing moves.
    Cools,
    /// `text_faint`: off.
    Off,
}

impl Dot {
    pub fn of(state: RunState) -> Dot {
        match state {
            RunState::Running => Dot::Runs,
            RunState::Cooling => Dot::Cools,
            RunState::Waiting => Dot::NeedsYou,
            RunState::Done => Dot::Works,
            RunState::Failed => Dot::Failed,
            RunState::Stopped | RunState::Idle => Dot::Off,
        }
    }
}

/// A round dot of one colour, 6–8 across: the one shape every status and agent dot is drawn with.
pub fn plain_dot(colour: Hsla, size: f32) -> Div {
    div().flex_none().size(px(size.clamp(6.0, 8.0))).rounded_full().bg(colour)
}

/// An agent's identity dot, in its colour slot (1–6).
pub fn agent_dot(t: &Tokens, slot: u8, size: f32) -> Div {
    plain_dot(t.agent(slot), size)
}

/// A round status dot, 6–8 across. A running dot pulses (opacity 0.5↔1 over 1.2 s) unless motion is off.
pub fn status_dot(theme: &Theme, _id: impl Into<ElementId>, dot: Dot, size: f32) -> AnyElement {
    let t = &theme.t;
    let colour = match dot {
        Dot::Works => t.ok,
        Dot::NeedsYou => t.warn,
        Dot::Failed => t.error,
        Dot::Runs | Dot::Cools => t.running,
        Dot::Off => t.text_faint,
    };
    let d = plain_dot(colour, size);
    if dot == Dot::Runs { motion::pulse(theme, d) } else { d.into_any_element() }
}

/// The switch: 28 × 16, knob 12; on `accent`, off `border_subtle`. The caller adds the click (a `widens` pack asks first).
pub fn switch(theme: &Theme, id: impl Into<ElementId>, on: bool) -> Stateful<Div> {
    let t = &theme.t;
    let knob = div().size(px(12.0)).rounded_full().bg(if on { t.accent_fg } else { t.text_muted });
    let track = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .w(px(28.0))
        .h(px(16.0))
        .px(px(2.0))
        .rounded(px(8.0))
        .cursor_pointer()
        .bg(if on { t.accent } else { t.border_subtle });
    // The knob sits right when on.
    let track = if on { track.justify_end() } else { track.justify_start() };
    track.child(knob)
}

/// The words of a mark: `proved`, `held, then proved`, `unproven · 3 holds`.
pub fn mark_words(m: &Mark) -> String {
    let head = match m.kind {
        MarkKind::Proved => "proved",
        MarkKind::HeldProved => "held, then proved",
        MarkKind::Unproven => "unproven",
        MarkKind::Tampered => "tampered",
        MarkKind::Stuck => "stuck",
        MarkKind::NoPlan => "no plan seen",
    };
    if m.detail.is_empty() { head.to_string() } else { format!("{head} · {}", m.detail) }
}

/// `Mk`: h 18, radius 4, 11 px on a tinted fill; tampered is `risk_high` on `risk_high_bg`; no plan seen has no fill.
pub fn mark(theme: &Theme, m: &Mark) -> Div {
    let t = &theme.t;
    let (fg, bg) = match m.kind {
        MarkKind::Proved | MarkKind::HeldProved => (t.ok, Some(t.ok.opacity(0.16))),
        MarkKind::Unproven | MarkKind::Stuck => (t.warn, Some(t.warn.opacity(0.16))),
        MarkKind::Tampered => (t.risk_high, Some(t.risk_high_bg)),
        MarkKind::NoPlan => (t.text_faint, None),
    };
    let mut tag = div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.0))
        .px(px(6.0))
        .rounded(px(r::TAG))
        .text_size(px(ty::CAPS))
        .whitespace_nowrap()
        .text_color(fg)
        .child(SharedString::from(mark_words(m)));
    if let Some(bg) = bg {
        tag = tag.bg(bg);
    }
    tag
}
