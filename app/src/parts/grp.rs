//! `Grp`, the button group: one border round the group, 1 px splits, one primary filled. A group that [`Grp::fit`]s measures its
//! labels against the room it is given: when one would be cut it is drawn as full-width numbered rows instead, every word shown.

use super::{MONO_FONT, UI_FONT, kc, kc_on, r, sp, ty};
use crate::theme::Tokens;
use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, ElementId, FontWeight, InteractiveElement, IntoElement, ParentElement, RenderOnce, SharedString, StatefulInteractiveElement,
    Styled, TextRun, Window, canvas, div, font, px,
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
    /// A line under the label, drawn only when the group is stacked (it has no room in a row).
    pub detail: Option<SharedString>,
}

impl GrpItem {
    pub fn new(label: impl Into<SharedString>, key: Option<&str>, tone: GrpTone) -> GrpItem {
        GrpItem { label: label.into(), key: key.map(|k| SharedString::from(k.to_string())), tone, detail: None }
    }

    pub fn detail(mut self, detail: &str) -> GrpItem {
        self.detail = (!detail.is_empty()).then(|| SharedString::from(detail.to_string()));
        self
    }
}

/// Whether a group whose buttons need `needs` px each (label, padding, key hint) is stacked in `room` px: when their sum and the
/// splits and border between them would not fit, a row would cut a label. `room` 0 is not measured yet: stacked, so a label is
/// never cut, not even for a frame.
pub fn stacks(needs: &[f32], room: f32) -> bool {
    if room <= 0.0 {
        return true;
    }
    let splits = needs.len().saturating_sub(1) as f32 + 2.0;
    needs.iter().sum::<f32>() + splits > room - SLACK
}

/// Room kept free in a row: the measure is of the words as shaped, and a pixel more than they took cuts them.
const SLACK: f32 = 4.0;

/// A button group. `tall` is the 26 px of a card footer (24 elsewhere); `focused` draws the 2 px `focus` ring round one item.
#[derive(IntoElement)]
pub struct Grp {
    id: ElementId,
    items: Vec<GrpItem>,
    tall: bool,
    focused: Option<usize>,
    tokens: Tokens,
    on_pick: Option<Rc<OnPick>>,
    /// Measures its labels and stacks when one would be cut.
    fit: bool,
}

impl Grp {
    pub fn new(id: impl Into<ElementId>, tokens: &Tokens, items: Vec<GrpItem>) -> Grp {
        Grp { id: id.into(), items, tall: false, focused: None, tokens: *tokens, on_pick: None, fit: false }
    }

    /// The group takes the whole width it is given and stacks its choices as numbered rows when a label would be cut there.
    pub fn fit(mut self) -> Grp {
        self.fit = true;
        self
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

/// The width of `text` in `family` at `size` and `weight`, as shaped.
fn shaped_w(text: &str, family: &'static str, size: f32, weight: FontWeight, window: &mut Window) -> f32 {
    let face = gpui::Font { weight, ..font(family) };
    let runs = [TextRun { len: text.len(), font: face, color: gpui::black(), background_color: None, underline: None, strikethrough: None }];
    f32::from(window.text_system().shape_line(SharedString::from(text.to_string()), px(size), &runs, None).width)
}

/// What a button of the row needs: its padding, its label in the weight it is drawn in, and its key hint with the gap before it.
fn need(item: &GrpItem, window: &mut Window) -> f32 {
    let weight = if item.tone == GrpTone::On { FontWeight::SEMIBOLD } else { FontWeight::NORMAL };
    let label = shaped_w(&item.label, UI_FONT, ty::ROW, weight, window);
    let key = item.key.as_ref().map_or(0.0, |k| sp::S6 + shaped_w(k, MONO_FONT, ty::KEY, FontWeight::NORMAL, window) + 2.0 * sp::S4 + 2.0);
    2.0 * sp::S10 + label + key
}

impl Grp {
    /// The choices as full-width rows: the key, the label wrapping as it needs (never cut), its detail under it.
    fn stacked(self) -> AnyElement {
        let t = self.tokens;
        let mut rows = div().flex().flex_col().min_w(px(0.0)).gap(px(sp::S2));
        for (n, item) in self.items.into_iter().enumerate() {
            let on = item.tone == GrpTone::On;
            let colour = match item.tone {
                GrpTone::On | GrpTone::Plain => t.text,
                GrpTone::Wide => t.warn,
                GrpTone::No => t.text_muted,
            };
            let mut row = div()
                .id(n)
                .flex()
                .min_w(px(0.0))
                .items_start()
                .gap(px(sp::S8))
                .px(px(sp::S8))
                .py(px(sp::S6))
                .rounded(px(r::BUTTON))
                .border_1()
                .border_color(if on { t.accent } else { t.border_subtle })
                .when(on, |d| d.bg(t.selection))
                .text_size(px(ty::ROW))
                .cursor_pointer()
                .hover(move |s| s.bg(t.selection))
                .when(self.focused == Some(n), |d| d.border_2().border_color(t.focus))
                .when_some(item.key, |d, key| d.child(div().flex_none().pt(px(1.0)).child(kc(&t, key))))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w(px(0.0))
                        .gap(px(sp::S2))
                        .child(div().text_color(colour).when(on, |d| d.font_weight(FontWeight::SEMIBOLD)).child(item.label))
                        .when_some(item.detail, |d, detail| d.child(div().text_color(t.text_muted).child(detail))),
                );
            if let Some(pick) = self.on_pick.clone() {
                row = row.on_click(move |_, window, cx| pick(n, window, cx));
            }
            rows = rows.child(row);
        }
        rows.into_any_element()
    }
}

impl RenderOnce for Grp {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        if self.fit {
            // The room is the width this group was given in the last frame, read where it is painted; a new width draws again.
            let room = window.use_keyed_state(ElementId::NamedChild(Box::new(self.id.clone()), "room".into()), cx, |_, _| 0.0f32);
            let needs: Vec<f32> = self.items.iter().map(|i| need(i, window)).collect();
            let stack = stacks(&needs, *room.read(cx));
            let probe = canvas(
                move |bounds, _, cx| {
                    let w = f32::from(bounds.size.width);
                    room.update(cx, |r, cx| {
                        if (*r - w).abs() > 0.5 {
                            *r = w;
                            cx.notify();
                        }
                    });
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            let id = self.id.clone();
            let body = if stack { self.stacked() } else { self.row().into_any_element() };
            // stretched by the column it sits in, never a share of it: a percentage of a width the dock has not fixed yet
            // resolves to the words' least, and the rows broke a letter a line
            return div().id(id).relative().flex().flex_col().min_w(px(0.0)).child(probe).child(body).into_any_element();
        }
        let id = self.id.clone();
        div().id(id).flex().max_w_full().min_w(px(0.0)).child(self.row()).into_any_element()
    }
}

impl Grp {
    /// One row of buttons.
    fn row(self) -> gpui::Div {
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
        div().flex().child(group)
    }
}

#[cfg(test)]
mod tests {
    use super::stacks;

    /// One row while every button fits beside the others; stacked as soon as one would be cut, and before the room is known.
    #[test]
    fn a_group_stacks_only_when_a_label_would_be_cut() {
        assert!(!stacks(&[80.0, 90.0, 60.0], 400.0), "230 of 400: one row");
        assert!(stacks(&[180.0, 160.0, 150.0], 400.0), "490 of 400: stacked");
        assert!(stacks(&[130.0, 130.0, 130.0], 394.0), "the splits, the border and the slack count");
        assert!(!stacks(&[130.0, 130.0, 130.0], 400.0));
        assert!(stacks(&[40.0], 0.0), "not measured yet: stacked, never cut");
        assert!(stacks(&[120.0, 120.0, 120.0], 300.0), "a narrow window stacks short labels too");
    }
}
