//! The message box: `raised`, radius 8; the field, the dashed `done when: … ▾` chip, the `in: … ▾` place chip
//! and its key `Ctrl+P`. The place picker opens above it. A chip longer than its most is cut with `…`.

use super::ChatView;
use crate::model::Place;
use crate::parts::{Press, appear, caps, fit_words, kc, place, r, sp, ty};
use crate::theme::ThemeExt;
use gpui::prelude::FluentBuilder;
use gpui::{Context, Div, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};

/// The chips in the box are 22 high, a little more than a place tag, to sit on the field's line.
const CHIP_H: f32 = 22.0;
/// The longest a chip of the box grows before it clips, in a wide pane and in a narrow one.
const CHIP_MAX: f32 = 240.0;
const CHIP_MAX_COMPACT: f32 = 150.0;
/// The picker's width, and the height of one place in it.
const PICKER_W: f32 = 300.0;
const PICKER_ROW_H: f32 = 28.0;
/// The picker sits 4 above the box: the box is a chip high, with its padding and 1 px borders.
const ABOVE_BOX: f32 = CHIP_H + 2.0 * sp::S8 + 2.0 + sp::S4;

/// A `place` tag drawn as a chip of the box, its words cut with `…` to fit `max_w` (the tag's padding, border and account
/// dot taken off first).
fn box_chip(t: &crate::theme::Tokens, label: &str, like: &Place, max_w: f32, cx: &gpui::App) -> Div {
    let dot = if like.account.is_some() && like.kind == crate::model::PlaceKind::Browser { 6.0 + sp::S4 } else { 0.0 };
    let room = max_w - 2.0 * sp::S6 - 2.0 - dot;
    let label = fit_words(label, ty::CAPS, gpui::FontWeight::NORMAL, room, cx).to_string();
    place(t, &Place { kind: like.kind, label, account: like.account }).h(px(CHIP_H))
}

pub(super) fn message_box(view: &mut ChatView, next_done: &str, next: &Place, places: &[Place], picker: bool, compact: bool, cx: &mut Context<ChatView>) -> Div {
    let t = cx.theme().t;
    // New, §Data "Done when, open count": the next line's `say {done}`; empty is the default, the project check.
    let done = if next_done.is_empty() { "check green" } else { next_done };
    let most = if compact { CHIP_MAX_COMPACT } else { CHIP_MAX };
    let done_chip = box_chip(&t, &format!("done when: {done} ▾"), &Place::default(), most, cx)
        .border_dashed()
        .id("done-chip")
        .press_with(&t, |s| s.text_color(t.text))
        .on_click(cx.listener(|this, _, window, cx| this.start_done(window, cx)));
    // With no place named and none to pick, there is nothing to choose: the chip and its key are left out.
    let place_chip = (!places.is_empty() || !next.label.is_empty()).then(|| {
        let in_label = if next.label.is_empty() { "in: ▾".to_string() } else { format!("in: {} ▾", next.label) };
        box_chip(&t, &in_label, next, most, cx)
            .id("place-chip")
            .press_with(&t, |s| s.text_color(t.text))
            .on_click(cx.listener(|this, _, window, cx| this.flip_picker(window, cx)))
    });
    let has_chip = place_chip.is_some();
    let mut bar = div()
        .relative()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(sp::S8))
        .mx(px(sp::S16))
        .mb(px(sp::S16))
        .px(px(sp::S10))
        .py(px(sp::S8))
        .bg(t.raised)
        .border_1()
        .border_color(t.border_subtle)
        .rounded(px(r::CARD))
        .child(view.field.clone())
        .child(done_chip)
        .children(place_chip)
        // The chip before it names the place, so its key stands alone.
        .when(has_chip, |d| d.child(kc(&t, "Ctrl+P")));
    if picker {
        let theme = cx.theme().clone();
        bar = bar.child(appear(&theme, "place-picker", picker_el(view, next, places, cx)));
    }
    bar
}

/// The place picker, above the box at its right: the places a line can run in, numbered; ↑↓ Enter or 1–9 pick, Esc closes.
fn picker_el(view: &mut ChatView, next: &Place, places: &[Place], cx: &mut Context<ChatView>) -> gpui::Stateful<Div> {
    let t = cx.theme().t;
    let mut list = div()
        .id("place-picker")
        .track_focus(&view.picker_focus)
        .key_context("PlacePicker")
        .on_key_down(cx.listener(ChatView::picker_key))
        .occlude()
        .absolute()
        .right(px(0.0))
        .bottom(px(ABOVE_BOX))
        .w(px(PICKER_W))
        .flex()
        .flex_col()
        .p(px(sp::S6))
        .gap(px(sp::S2))
        .bg(t.overlay)
        .border_1()
        .border_color(t.border_strong)
        .rounded(px(r::CARD))
        .child(div().px(px(sp::S6)).py(px(sp::S4)).child(caps(&t, "the next line runs in")));
    if places.is_empty() {
        list = list.child(div().px(px(sp::S6)).py(px(sp::S4)).text_size(px(ty::ROW)).text_color(t.text_muted).child("J4n has named no places yet"));
    }
    for (n, p) in places.iter().enumerate() {
        let current = p == next;
        let under = n == view.pick;
        list = list.child(
            div()
                .id(("place", n))
                .flex()
                .items_center()
                .gap(px(sp::S8))
                .h(px(PICKER_ROW_H))
                .px(px(sp::S6))
                .rounded(px(r::BUTTON))
                .when(under, |d| d.bg(t.selection))
                .press_on(&t, under)
                .on_click(cx.listener(move |this, _, window, cx| this.choose(n, window, cx)))
                .when(n < 9, |d| d.child(kc(&t, (n + 1).to_string())))
                .child(place(&t, p))
                .child(div().flex_1())
                .when(current, |d| d.child(div().text_size(px(ty::ROW)).text_color(t.text_faint).child("now"))),
        );
    }
    list
}
