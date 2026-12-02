//! `Grp`, the button group: one border round the group, 1 px splits, one primary filled.

use super::{kc, kc_on, r, sp, ty};
use crate::theme::Tokens;
use gpui::{
    App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, Window, div, px,
};
use std::rc::Rc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GrpTone {
    #[default]
    Plain,
    /// The primary choice: `accent` fill, `accent_fg` text.
    On,
    /// A choice that widens what is allowed: `warn` text.
    Wide,
    /// The no: `text_muted`.
    No,
}

/// What a click on item `n` does.
type OnPick = dyn Fn(usize, &mut Window, &mut App);

#[derive(Clone, Debug, Default)]
pub struct GrpItem {
    pub label: SharedString,
    /// The key hint after the label (`1`, `Tab`).
    pub key: Option<SharedString>,
    pub tone: GrpTone,
}

impl GrpItem {
    pub fn new(label: impl Into<SharedString>, key: Option<&str>, tone: GrpTone) -> GrpItem {
        GrpItem { label: label.into(), key: key.map(|k| SharedString::from(k.to_string())), tone }
    }
}

/// A button group. `tall` is the 26 px of a card footer (24 elsewhere); `focused` draws the 2 px `focus` ring round one item.
#[derive(IntoElement)]
pub struct Grp {
    id: ElementId,
    items: Vec<GrpItem>,
    tall: bool,
    focused: Option<usize>,
    tokens: Tokens,
    on_pick: Option<Rc<OnPick>>,
}

impl Grp {
    pub fn new(id: impl Into<ElementId>, tokens: &Tokens, items: Vec<GrpItem>) -> Grp {
        Grp { id: id.into(), items, tall: false, focused: None, tokens: *tokens, on_pick: None }
    }

    pub fn tall(mut self) -> Grp {
        self.tall = true;
        self
    }

    pub fn focused(mut self, at: Option<usize>) -> Grp {
        self.focused = at;
        self
    }

    pub fn on_pick(mut self, f: impl Fn(usize, &mut Window, &mut App) + 'static) -> Grp {
        self.on_pick = Some(Rc::new(f));
        self
    }
}

impl RenderOnce for Grp {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let t = self.tokens;
        let h = if self.tall { 26.0 } else { 24.0 };
        // Never wider than the room it is given: past it the longest labels are cut with "…", the keys kept.
        let mut group = div().flex().max_w_full().min_w(px(0.0)).border_1().border_color(t.border_subtle).rounded(px(r::BUTTON)).overflow_hidden();
        for (n, item) in self.items.into_iter().enumerate() {
            let on = item.tone == GrpTone::On;
            let mut b = div()
                .id(n)
                .flex()
                .items_center()
                .gap(px(sp::S6))
                .h(px(h))
                .min_w(px(0.0))
                .px(px(sp::S10))
                .text_size(px(ty::ROW))
                .whitespace_nowrap()
                .cursor_pointer();
            if n > 0 {
                b = b.border_l_1().border_color(t.border_subtle);
            }
            b = match item.tone {
                GrpTone::On => b.bg(t.accent).text_color(t.accent_fg).font_weight(FontWeight::SEMIBOLD),
                GrpTone::Wide => b.text_color(t.warn).hover(move |s| s.bg(t.selection)),
                GrpTone::No => b.text_color(t.text_muted).hover(move |s| s.bg(t.selection)),
                GrpTone::Plain => b.text_color(t.text).hover(move |s| s.bg(t.selection)),
            };
            if self.focused == Some(n) {
                b = b.border_2().border_color(t.focus);
            }
            b = b.child(div().min_w(px(0.0)).truncate().child(item.label));
            if let Some(key) = item.key {
                b = b.child(div().flex_none().child(if on { kc_on(&t, key) } else { kc(&t, key) }));
            }
            if let Some(pick) = self.on_pick.clone() {
                b = b.on_click(move |_, window, cx| pick(n, window, cx));
            }
            group = group.child(b);
        }
        div().id(self.id).flex().max_w_full().min_w(px(0.0)).child(group)
    }
}
