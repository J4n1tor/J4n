//! The shared parts (GPUI-DESIGN "Shared parts"): every screen draws with these and nothing else draws its own. Sizes are
//! logical pixels; colours are role tokens.

mod grp;
mod input;
mod label;
mod menu;
mod motion;
mod scroll;
mod state;

pub use grp::{Grp, GrpItem, GrpTone};
pub use input::{INPUT_H, Submit, TextField, find_box};
pub use label::{age, fit_words, model_label, one_line, tick_for, time, usd};
pub use menu::{MenuItem, dd, menu};
pub use motion::{OPEN_MS, PULSE_TICK, appear, pulse, take_pulsing};
pub use scroll::scrollbar;
pub use state::{Dot, agent_dot, mark, mark_words, plain_dot, status_dot, switch};

use crate::model::{Place, PlaceKind};
use crate::theme::Tokens;
use gpui::{Div, Hsla, IntoElement, ParentElement, SharedString, Styled, div, px};

/// The UI family and the mono family, embedded and named exactly.
pub const UI_FONT: &str = "Hanken Grotesk";
pub const MONO_FONT: &str = "Fragment Mono";
/// The wordmark's face (it is part of the logo), and nothing else.
pub const WORDMARK_FONT: &str = "Rubik Mono One";

/// The spacing scale: 2 · 4 · 6 · 8 · 10 · 12 · 16 · 24 · 36. Boards of a view are split by 1 px `border_subtle` lines, not
/// margins.
pub mod sp {
    pub const S2: f32 = 2.0;
    pub const S4: f32 = 4.0;
    pub const S6: f32 = 6.0;
    pub const S8: f32 = 8.0;
    pub const S10: f32 = 10.0;
    pub const S12: f32 = 12.0;
    pub const S16: f32 = 16.0;
    pub const S24: f32 = 24.0;
    pub const S36: f32 = 36.0;
}

/// The type scale. Line height 1.6 for prose, 1 for rows.
pub mod ty {
    /// Key hints.
    pub const KEY: f32 = 10.0;
    /// Caps headers, tags, places.
    pub const CAPS: f32 = 11.0;
    /// Secondary text and rows.
    pub const ROW: f32 = 12.0;
    /// UI body.
    pub const BODY: f32 = 13.0;
    /// Chat prose.
    pub const PROSE: f32 = 14.0;
    /// The first run's sentences.
    pub const SENTENCE: f32 = 17.0;
    /// Page titles.
    pub const TITLE: f32 = 18.0;
    /// The wordmark.
    pub const WORD: f32 = 20.0;
    pub const PROSE_LINE: f32 = 1.6;
}

/// Radii: key hint 3 · tag, place 4 · button, group, input 6 · card, message 8 · OS-window frame 10.
pub mod r {
    pub const KEY: f32 = 3.0;
    pub const TAG: f32 = 4.0;
    pub const BUTTON: f32 = 6.0;
    pub const CARD: f32 = 8.0;
    pub const FRAME: f32 = 10.0;
}

/// `Kc`, a key hint: mono 10/14, pad 0 4, 1 px `border_subtle`. It goes after its label with a 6 gap ([`with_key`]), never
/// inside it.
pub fn kc(t: &Tokens, keys: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .font_family(MONO_FONT)
        .text_size(px(ty::KEY))
        .line_height(px(14.0))
        .px(px(sp::S4))
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::KEY))
        .text_color(t.text_faint)
        .child(keys.into())
}

/// A key hint on a primary (`accent`) button: `accent_fg` at 0.6.
pub fn kc_on(t: &Tokens, keys: impl Into<SharedString>) -> Div {
    kc(t, keys).text_color(t.accent_fg.opacity(0.6)).border_color(t.accent_fg.opacity(0.6))
}

/// A label followed by its key hint, 6 apart.
pub fn with_key(t: &Tokens, label: impl IntoElement, keys: impl Into<SharedString>) -> Div {
    div().flex().items_center().gap(px(sp::S6)).child(label).child(kc(t, keys))
}

/// The caps header: 11 px, upper case, `text_faint`. The spec's +0.05em letter spacing is left out: gpui 0.2.2's text style has
/// no letter spacing (no field in `TextStyle`, `TextRun` or `Font`), so it cannot be drawn short of placing each glyph by hand.
pub fn caps(t: &Tokens, text: &str) -> Div {
    div().text_size(px(ty::CAPS)).text_color(t.text_faint).child(SharedString::from(text.to_uppercase()))
}

/// The `Place` tag: h 18, pad 0 6, 11 px, 1 px `border_subtle`; an account's place carries its account colour dot.
/// A place with no label (J4n has not said where yet) draws nothing.
pub fn place(t: &Tokens, p: &Place) -> Div {
    if p.label.is_empty() {
        return div();
    }
    let mut tag = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S4))
        .h(px(18.0))
        .px(px(sp::S6))
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::TAG))
        .text_size(px(ty::CAPS))
        .text_color(t.text_muted)
        .whitespace_nowrap();
    if let (PlaceKind::Browser, Some(slot)) = (p.kind, p.account) {
        tag = tag.child(agent_dot(t, slot, 6.0));
    }
    tag.child(SharedString::from(p.label.clone()))
}

/// A word tag in the `Place` tag's measure (h 18, pad 0 6, 11 px, 1 px border, radius 4): `quarantined`, `widens`. A `tone`
/// colours the words and the border (`experimental` in `warn`); none is `text_muted` on `border_subtle`.
pub fn tag(t: &Tokens, text: impl Into<SharedString>, tone: Option<Hsla>) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .h(px(18.0))
        .px(px(sp::S6))
        .border_1()
        .border_color(tone.unwrap_or(t.border_subtle))
        .rounded(px(r::TAG))
        .text_size(px(ty::CAPS))
        .text_color(tone.unwrap_or(t.text_muted))
        .whitespace_nowrap()
        .child(text.into())
}

/// A filter chip: pad 3 9, radius 12, 12 px; off `text_muted`, on a `selection` fill.
pub fn chip(t: &Tokens, text: impl Into<SharedString>, on: bool) -> Div {
    let c = div()
        .flex_none()
        .py(px(3.0))
        .px(px(9.0))
        .rounded(px(12.0))
        .border_1()
        .text_size(px(ty::ROW))
        .whitespace_nowrap()
        .child(text.into());
    if on {
        c.bg(t.selection).border_color(t.selection).text_color(t.text)
    } else {
        c.border_color(t.border_subtle).text_color(t.text_muted)
    }
}

/// The key ring, at its native grids: 16 cells, and 32 for a window at twice the scale, so it is never resampled.
static RING_16: &[u8] = include_bytes!("../../../assets/png/mark-16.png");
static RING_32: &[u8] = include_bytes!("../../../assets/png/mark-32.png");

/// The logo: the key ring, then `J4n` in Rubik Mono One (a face of capitals) with the 4 in `accent`. `size` is the
/// wordmark's; the ring is 16 high, or 32 from a `size` of 24 up. `scale`: the window's, to pick the ring's grid.
pub fn wordmark(t: &Tokens, size: f32, scale: f32) -> Div {
    let ring_px = if size >= 24.0 { 32.0 } else { 16.0 };
    let bytes = if ring_px * scale >= 32.0 { RING_32 } else { RING_16 };
    let ring = gpui::img(std::sync::Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, bytes.to_vec()))).size(px(ring_px)).flex_none();
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .child(ring)
        .child(
            div()
                .flex()
                .font_family(WORDMARK_FONT)
                .text_size(px(size))
                .text_color(t.text)
                .child("J")
                .child(div().text_color(t.accent).child("4"))
                .child("n"),
        )
}
