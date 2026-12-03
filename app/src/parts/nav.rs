//! The way around the window: an icon, a count badge, and an item of the rail or the bottom bar.

use super::{Press, sp, ty};
use crate::icons::Icon;
use crate::shell::layout::Nav;
use crate::theme::Tokens;
use gpui::{AnyElement, Div, ElementId, FontWeight, Hsla, InteractiveElement, ParentElement, Stateful, Styled, Svg, div, prelude::FluentBuilder, px, svg};

/// A badge's height, and its least width (a round one for one digit).
const BADGE_H: f32 = 14.0;
const BADGE_DIGITS: f32 = 10.0;
/// A rail or bar item's icon, and a status-line button's.
const NAV_ICON: f32 = 20.0;
pub const STATUS_ICON: f32 = 16.0;
/// The labelled rail's item, the icon rail's square, their corner.
const LABELLED_W: f32 = 56.0;
const LABELLED_H: f32 = 52.0;
const SQUARE: f32 = 36.0;
const ITEM_R: f32 = 8.0;
/// A name under an icon: 11 on a 14 line.
const NAME_LINE: f32 = 14.0;
/// The current item's stub: 2 thick, 24 long.
const STUB: f32 = 24.0;

/// An icon, `size` px square, in `colour`. The colour goes on the svg itself: gpui paints an svg in its own text colour,
/// inherits none, and draws nothing without one.
pub fn icon(i: Icon, size: f32, colour: Hsla) -> Svg {
    svg().path(i.path()).size(px(size)).flex_none().text_color(colour)
}

/// What a badge counts, which sets its fill.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Count {
    Running,
    Waiting,
    /// J4n is not there: the number is as last heard.
    Stale,
}

/// A count: 14 high, at least 14 wide, 10 px digits, `9+` past 9. None at 0.
pub fn badge(t: &Tokens, n: usize, tone: Count) -> Option<Div> {
    if n == 0 {
        return None;
    }
    let (fill, digits) = match tone {
        Count::Running => (t.running, t.ground),
        Count::Waiting => (t.warn, t.ground),
        Count::Stale => (t.raised, t.text_faint),
    };
    let words = if n > 9 { "9+".to_string() } else { n.to_string() };
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(BADGE_H))
            .min_w(px(BADGE_H))
            .px(px(sp::S4))
            .rounded(px(BADGE_H / 2.0))
            .bg(fill)
            .text_color(digits)
            .text_size(px(BADGE_DIGITS))
            .line_height(px(BADGE_H))
            .font_weight(FontWeight::SEMIBOLD)
            .child(words),
    )
}

/// A rail or bar item: the icon (`accent` when current), its badge on the icon's top right, and its name under it in the
/// labelled rail and the bar. The current item has a 2 px `accent` stub on the outer edge: the rail's left, the bar's top.
/// The whole item is the hit area; the caller adds the click and the tooltip.
pub fn nav_item(id: impl Into<ElementId>, t: &Tokens, i: Icon, name: &'static str, form: Nav, current: bool, count: Option<AnyElement>) -> Stateful<Div> {
    let glyph = div()
        .relative()
        .flex_none()
        .size(px(NAV_ICON))
        .child(icon(i, NAV_ICON, if current { t.accent } else { t.text_muted }))
        // Held by its right edge, 8 past the icon's: a one-digit badge starts 6 short of the icon's right, and a wider one
        // (`9+`) grows over the icon, not past the icon rail's edge (the icon is 12 from it).
        .when_some(count, |d, b| d.child(div().absolute().top(px(-sp::S4)).right(px(-sp::S8)).child(b)));
    let label = || {
        div()
            .text_size(px(ty::CAPS))
            .line_height(px(NAME_LINE))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .text_color(if current { t.text } else { t.text_muted })
            .child(name)
    };
    let accent = t.accent;
    let item = div().id(id).relative().flex().flex_col().items_center().press(t);
    let item = match form {
        Nav::Labels => item.w(px(LABELLED_W)).h(px(LABELLED_H)).rounded(px(ITEM_R)).pt(px(sp::S8)).gap(px(sp::S4)).child(glyph).child(label()),
        Nav::Icons => item.size(px(SQUARE)).rounded(px(ITEM_R)).justify_center().child(glyph),
        Nav::Bar => item.flex_1().min_w(px(0.0)).h_full().pt(px(sp::S4)).gap(px(sp::S4)).child(glyph).child(label()),
    };
    item.when(current, |d| match form {
        // The rail's left edge is 4 left of the item; the stub is centred on the icon (its middle 18 down).
        Nav::Labels | Nav::Icons => d.child(div().absolute().left(px(-sp::S4)).top(px(sp::S6)).w(px(sp::S2)).h(px(STUB)).bg(accent)),
        Nav::Bar => d.child(div().absolute().top_0().left_0().right_0().flex().justify_center().child(div().w(px(STUB)).h(px(sp::S2)).bg(accent))),
    })
}
