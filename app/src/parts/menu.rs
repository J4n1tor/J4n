//! The dropdown: a trigger (`value ▾`, h 24, the group's border and radius) and the list it opens under itself, drawn above
//! everything (`deferred` + `anchored`, gpui 0.2.2 has no menu). A click outside or a pick closes it.

use super::{r, sp, ty};
use crate::theme::Tokens;
use gpui::{
    AnyElement, App, Corner, Div, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, SharedString, Stateful,
    StatefulInteractiveElement, Styled, Window, anchored, deferred, div, px,
};
use std::rc::Rc;

/// The trigger: what is picked now, then `▾`. The caller adds the click.
pub fn dd(t: &Tokens, id: impl Into<ElementId>, open: bool, content: impl IntoElement) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S6))
        .h(px(24.0))
        .px(px(sp::S8))
        .border_1()
        .border_color(if open { t.focus } else { t.border_subtle })
        .rounded(px(r::BUTTON))
        .text_size(px(ty::ROW))
        .text_color(t.text)
        .whitespace_nowrap()
        .cursor_pointer()
        .hover(|s| s.bg(t.selection))
        .child(content)
        .child(div().text_color(t.text_faint).child("▾"))
}

/// One choice of a menu: an optional mark before the words (a dot, swatches), and whether it is the one picked now.
pub struct MenuItem {
    pub lead: Option<AnyElement>,
    pub label: SharedString,
    pub on: bool,
}

type OnPick = dyn Fn(usize, &mut Window, &mut App);
type OnClose = dyn Fn(&mut Window, &mut App);

/// The open list, under the trigger's right edge: put it in the trigger's `relative` wrapper. `overlay` surface, 1 px
/// `border_strong`, radius 8; rows 26 high; the one picked now on `selection`.
///
/// A press anywhere outside the list calls `on_close`, a press on the trigger too: the trigger's own click comes after it and
/// must not open the list again when that same press closed it.
pub fn menu(
    t: &Tokens,
    id: impl Into<ElementId>,
    items: Vec<MenuItem>,
    on_pick: impl Fn(usize, &mut Window, &mut App) + 'static,
    on_close: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let on_pick: Rc<OnPick> = Rc::new(on_pick);
    let on_close: Rc<OnClose> = Rc::new(on_close);
    let t = *t;
    let mut list = div()
        .id(id)
        .occlude()
        .flex()
        .flex_col()
        .min_w(px(160.0))
        .max_h(px(320.0))
        .overflow_y_scroll()
        .p(px(sp::S4))
        .bg(t.overlay)
        .border_1()
        .border_color(t.border_strong)
        .rounded(px(r::CARD))
        .shadow_lg()
        .on_mouse_down_out(move |_, window, cx| on_close(window, cx));
    for (n, item) in items.into_iter().enumerate() {
        let pick = on_pick.clone();
        let mut row = div()
            .id(n)
            .flex()
            .items_center()
            .gap(px(sp::S6))
            .h(px(26.0))
            .px(px(sp::S8))
            .rounded(px(r::TAG))
            .text_size(px(ty::ROW))
            .whitespace_nowrap()
            .cursor_pointer()
            .hover(move |s| s.bg(t.selection))
            .on_click(move |_, window, cx| pick(n, window, cx));
        row = if item.on { row.bg(t.selection).text_color(t.text).font_weight(FontWeight::SEMIBOLD) } else { row.text_color(t.text_muted) };
        list = list.child(row.children(item.lead).child(item.label));
    }
    div()
        .absolute()
        .top(px(28.0))
        .right_0()
        .child(deferred(anchored().anchor(Corner::TopRight).snap_to_window_with_margin(px(sp::S8)).child(list)).with_priority(1))
        .into_any_element()
}
