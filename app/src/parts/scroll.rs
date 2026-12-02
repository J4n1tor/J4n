//! The scrollbar gpui 0.2.2 does not have: a 4 px thumb on a 4 px track (6 from the ends, 3 from the sides), drawn from what
//! the `ScrollHandle` measured in the last frame. Nothing shows while the content fits.

use crate::theme::Tokens;
use gpui::{Div, ParentElement, ScrollHandle, Styled, div, px};

const W: f32 = 4.0;
const END: f32 = 6.0;
const MIN_THUMB: f32 = 16.0;

/// The bar beside a scrolled body; put it in a row after the body, which tracks `handle`.
pub fn scrollbar(t: &Tokens, handle: &ScrollHandle) -> Div {
    let track = div().relative().flex_none().w(px(W)).my(px(END)).mx(px(3.0)).rounded(px(W / 2.0));
    let view = f32::from(handle.bounds().size.height);
    let max = f32::from(handle.max_offset().height);
    if max < 1.0 || view <= 2.0 * END {
        return track;
    }
    let room = view - 2.0 * END;
    let thumb = (room * view / (view + max)).clamp(MIN_THUMB, room);
    let top = (-f32::from(handle.offset().y) / max).clamp(0.0, 1.0) * (room - thumb);
    track.bg(t.sunken).child(div().absolute().left_0().top(px(top)).w(px(W)).h(px(thumb)).rounded(px(W / 2.0)).bg(t.border_subtle))
}
