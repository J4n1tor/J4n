//! The scrollbar gpui 0.2.2 does not have: a 4 px thumb on a 4 px track (6 from the ends, 3 from the sides), drawn from what
//! the `ScrollHandle` measured in the last frame. Nothing shows while the content fits.

use crate::theme::Tokens;
use gpui::{Div, Keystroke, ListOffset, ListState, ParentElement, ScrollHandle, Styled, div, point, px};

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

/// A key that moves a scrolled body by the page: PageUp, PageDown, Home, End.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageKey {
    Up,
    Down,
    Home,
    End,
}

impl PageKey {
    /// The key pressed, with no modifier but Ctrl (Ctrl+Home and Ctrl+End reach past a text field, which keeps Home and End).
    pub fn of(k: &Keystroke) -> Option<PageKey> {
        let m = &k.modifiers;
        if m.alt || m.shift || m.platform || m.function {
            return None;
        }
        match k.key.as_str() {
            "pageup" if !m.control => Some(PageKey::Up),
            "pagedown" if !m.control => Some(PageKey::Down),
            "home" => Some(PageKey::Home),
            "end" => Some(PageKey::End),
            _ => None,
        }
    }

    /// Home or End, which a text field takes for its caret.
    pub fn is_ends(self) -> bool {
        matches!(self, PageKey::Home | PageKey::End)
    }
}

/// How much of the last page stays in sight after PageUp or PageDown: about two rows of prose.
const KEEP: f32 = 48.0;

/// Where the top of a body goes on `key`: `top` is how far it is scrolled now, `max` how far it can be, `view` the height it
/// shows. A page is the view less [`KEEP`]; it never passes either end.
pub fn paged(top: f32, max: f32, view: f32, key: PageKey) -> f32 {
    let page = (view - KEEP).max(view / 2.0);
    match key {
        PageKey::Up => (top - page).max(0.0),
        PageKey::Down => (top + page).min(max),
        PageKey::Home => 0.0,
        PageKey::End => max,
    }
}

/// Whether `key` takes a list to its end: End, or a PageDown that reaches `max`.
pub fn reaches_end(top: f32, max: f32, view: f32, key: PageKey) -> bool {
    key == PageKey::End || (key == PageKey::Down && paged(top, max, view, key) >= max)
}

/// `key` on a variable-height list (the chat, the Log). A list that keeps to its newest end (`ListAlignment::Bottom`) goes
/// back to following it at the end.
pub fn page_list(list: &ListState, key: PageKey) {
    let view = f32::from(list.viewport_bounds().size.height);
    let max = f32::from(list.max_offset_for_scrollbar().height);
    // Following the end, the list's top reads as the end of its content: what is drawn starts at `max`.
    let top = (-f32::from(list.scroll_px_offset_for_scrollbar().y)).min(max);
    if key == PageKey::Home {
        list.scroll_to(ListOffset { item_ix: 0, offset_in_item: px(0.0) });
    } else if reaches_end(top, max, view, key) {
        // Not an offset: `max` leaves the list's padding out, and gpui follows the end only at an offset that counts it.
        list.scroll_to(ListOffset { item_ix: list.item_count(), offset_in_item: px(0.0) });
    } else {
        list.set_offset_from_scrollbar(point(px(0.0), px(-paged(top, max, view, key))));
    }
}

/// `key` on a body scrolled by a [`ScrollHandle`] (Settings).
pub fn page_handle(handle: &ScrollHandle, key: PageKey) {
    let view = f32::from(handle.bounds().size.height);
    let max = f32::from(handle.max_offset().height);
    let top = -f32::from(handle.offset().y);
    handle.set_offset(point(px(0.0), px(-paged(top, max, view, key))));
}

#[cfg(test)]
mod tests {
    use super::{PageKey, paged, reaches_end};

    #[test]
    fn a_page_keeps_some_of_the_last_in_sight_and_stops_at_the_ends() {
        // A 600 high view over 2000 of content: a page is 552.
        assert_eq!(paged(1400.0, 1400.0, 600.0, PageKey::Up), 848.0);
        assert_eq!(paged(848.0, 1400.0, 600.0, PageKey::Down), 1400.0);
        assert_eq!(paged(300.0, 1400.0, 600.0, PageKey::Up), 0.0, "never above the top");
        assert_eq!(paged(1200.0, 1400.0, 600.0, PageKey::Down), 1400.0, "never past the end");
        assert_eq!((paged(700.0, 1400.0, 600.0, PageKey::Home), paged(700.0, 1400.0, 600.0, PageKey::End)), (0.0, 1400.0));
        // A view too short to keep 48 still moves half of itself.
        assert_eq!(paged(500.0, 1400.0, 60.0, PageKey::Up), 470.0);
    }

    /// A PageDown that reaches the end goes there as End does, so the chat and the Log follow new output again; one that
    /// stops short, or a PageUp, moves by the page.
    #[test]
    fn a_page_down_onto_the_end_is_the_end() {
        assert!(reaches_end(1200.0, 1400.0, 600.0, PageKey::Down), "a page down past the end");
        assert!(reaches_end(1400.0, 1400.0, 600.0, PageKey::Down), "already at the end, following");
        assert!(reaches_end(0.0, 0.0, 600.0, PageKey::Down), "content shorter than the view");
        assert!(reaches_end(0.0, 1400.0, 600.0, PageKey::End));
        assert!(!reaches_end(300.0, 1400.0, 600.0, PageKey::Down), "a page short of the end");
        assert!(!reaches_end(1400.0, 1400.0, 600.0, PageKey::Up));
    }
}
