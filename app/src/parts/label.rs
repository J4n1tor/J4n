//! The model label, the one time unit, and words cut to one line with an ellipsis.

use super::{UI_FONT, sp, ty};
use crate::model::ModelLabel;
use crate::theme::Tokens;
use gpui::prelude::FluentBuilder;
use gpui::{App, Div, FontWeight, ParentElement, SharedString, Styled, TextRun, div, font, px};

/// Words that fill the room they are given on one line and end in `…` when cut; line breaks are drawn as ` ⏎ `. The caller gives the room (`flex_1` in a row,
/// a width); the line is `line_h` high and takes the text style it sits in.
///
/// gpui 0.2.2's own ellipsis is not enough here: a text keeps the size of its first measure within a frame unless it wraps,
/// and a flex row measures it first at another width than the one it ends with, so a `truncate()` line shows cut with no `…`,
/// and a wrapping one clamped to a line can lose its `…` to the wrap. [`Clipped`] cuts the words to its own painted width.
pub fn one_line(words: impl Into<SharedString>, line_h: f32) -> Div {
    let words: SharedString = words.into();
    let text = if words.contains('\n') { crate::model::flat(&words).into() } else { words };
    div().min_w(px(0.0)).h(px(line_h)).line_height(px(line_h)).child(Clipped { text, natural: false })
}

/// Words as wide as they are where there is room, shrinking with `…` in a row too narrow for them: [`one_line`] for a box
/// with no width of its own (it would leave it empty).
pub fn shrink_line(words: impl Into<SharedString>) -> Clipped {
    Clipped { text: words.into(), natural: true }
}

/// A line of text with no size of its own (it fills its parent), cut with `…` to the width it is painted at.
pub struct Clipped {
    text: SharedString,
    /// sized to its words (shrinking to nothing) rather than filling its parent
    natural: bool,
}

impl gpui::IntoElement for Clipped {
    type Element = Self;

    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for Clipped {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<gpui::ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        window: &mut gpui::Window,
        cx: &mut App,
    ) -> (gpui::LayoutId, ()) {
        let mut style = gpui::Style::default();
        if self.natural {
            let text = window.text_style();
            let size = text.font_size.to_pixels(window.rem_size());
            let runs = [text.to_run(self.text.len())];
            style.size.width = window.text_system().shape_line(self.text.clone(), size, &runs, None).width.ceil().into();
            style.size.height = text.line_height_in_pixels(window.rem_size()).into();
            style.flex_shrink = 1.0;
            style.min_size.width = px(0.0).into();
        } else {
            style.size.width = gpui::relative(1.0).into();
            style.size.height = gpui::relative(1.0).into();
        }
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        _bounds: gpui::Bounds<gpui::Pixels>,
        _layout: &mut (),
        _window: &mut gpui::Window,
        _cx: &mut App,
    ) {
    }

    fn paint(
        &mut self,
        _id: Option<&gpui::GlobalElementId>,
        _inspector: Option<&gpui::InspectorElementId>,
        bounds: gpui::Bounds<gpui::Pixels>,
        _layout: &mut (),
        _prepaint: &mut (),
        window: &mut gpui::Window,
        cx: &mut App,
    ) {
        if self.text.is_empty() {
            return;
        }
        let style = window.text_style();
        let size = style.font_size.to_pixels(window.rem_size());
        let line_h = style.line_height_in_pixels(window.rem_size());
        let mut runs = vec![style.to_run(self.text.len())];
        let text = cx.text_system().line_wrapper(style.font(), size).truncate_line(self.text.clone(), bounds.size.width, "…", &mut runs);
        let line = window.text_system().shape_line(text, size, &runs, None);
        let top = bounds.origin.y + (bounds.size.height - line_h) / 2.0;
        let _ = line.paint(gpui::point(bounds.origin.x, top), line_h, window, cx);
    }
}

/// Words cut to `max_w` in the UI font at `size` and `weight`, ending in `…` when cut: for a chip whose width follows its words up to a
/// most (a box that [`one_line`] would leave empty, as it has no width of its own). The weight is the one the words are drawn in,
/// or a bolder face overruns the cut and loses its `…`.
pub fn fit_words(words: &str, size: f32, weight: FontWeight, max_w: f32, cx: &App) -> SharedString {
    let text = SharedString::from(words.to_string());
    let face = gpui::Font { weight, ..font(UI_FONT) };
    let mut runs = vec![TextRun { len: text.len(), font: face.clone(), color: gpui::black(), background_color: None, underline: None, strikethrough: None }];
    cx.text_system().line_wrapper(face, px(size)).truncate_line(text, px(max_w), "…", &mut runs)
}

/// `agent · model · effort`: the agent in its `agent_n` at 600, the rest `text_muted`. A part the core does not send yet is
/// left out rather than shown empty.
pub fn model_label(t: &Tokens, m: &ModelLabel) -> Div {
    // what runs it in four parts when the core said so: `program · model · paid · login`, never the doer's bare name
    if let Some(runs) = &m.runs {
        // as long as its words where there is room; in a row too narrow the rest gives way first, the program stays
        let rest = runs.rest(crate::private::shown());
        return div()
            .flex()
            .min_w(px(0.0))
            .items_center()
            .gap(px(sp::S4))
            .whitespace_nowrap()
            .text_size(px(ty::ROW))
            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).text_color(t.agent(m.slot)).child(SharedString::from(runs.program.clone())))
            .when(!rest.is_empty(), |d| d.child(div().flex().min_w(px(0.0)).text_color(t.text_muted).child(shrink_line(rest))));
    }
    let rest: Vec<&str> = [m.model.as_str(), m.effort.as_str()].into_iter().filter(|s| !s.is_empty()).collect();
    let mut row = div().flex().flex_none().items_center().gap(px(sp::S4)).whitespace_nowrap().text_size(px(ty::ROW));
    if !m.agent.is_empty() {
        row = row.child(div().font_weight(FontWeight::SEMIBOLD).text_color(t.agent(m.slot)).child(SharedString::from(m.agent.clone())));
    }
    if !rest.is_empty() {
        row = row.child(div().text_color(t.text_muted).child(SharedString::from(rest.join(" · "))));
    }
    row
}

/// [`model_label`] in a box of a set width (a column): the program, then the rest cut with `…` to the room left.
pub fn model_label_in(t: &Tokens, m: &ModelLabel, line_h: f32) -> Div {
    let Some(runs) = &m.runs else { return model_label(t, m) };
    div()
        .flex()
        .flex_1()
        .min_w(px(0.0))
        .items_center()
        .gap(px(sp::S4))
        .text_size(px(ty::ROW))
        .child(div().flex_none().whitespace_nowrap().font_weight(FontWeight::SEMIBOLD).text_color(t.agent(m.slot)).child(SharedString::from(runs.program.clone())))
        .child(one_line(runs.rest(crate::private::shown()), line_h).flex_1().text_color(t.text_muted))
}

/// One unit, rounded down: `12s`, `1m`, `1h`, `2d`.
pub fn age(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        3600..=86_399 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

/// How often a live time of this age must be drawn again: every 1 s under a minute, every 1 m after.
pub fn tick_for(ms: u64) -> u64 {
    if ms < 60_000 { 1000 } else { 60_000 }
}

/// A time as a `text_muted` label.
pub fn time(t: &Tokens, ms: u64) -> Div {
    div().flex_none().text_size(px(ty::ROW)).text_color(t.text_muted).child(SharedString::from(age(ms)))
}

/// Money from micro-dollars: `$0.05`, `$12.40`; under a cent `<$0.01`.
pub fn usd(micros: u64) -> String {
    match micros {
        0 => "$0".into(),
        1..=9_999 => "<$0.01".into(),
        _ => format!("${:.2}", micros as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_unit_rounded_down() {
        assert_eq!(age(12_400), "12s");
        assert_eq!(age(60_000), "1m");
        assert_eq!(age(119_000), "1m");
        assert_eq!(age(3_600_000), "1h");
        assert_eq!(age(2 * 86_400_000 + 5), "2d");
    }

    #[test]
    fn money() {
        assert_eq!(usd(50_000), "$0.05");
        assert_eq!(usd(5_000), "<$0.01");
    }
}
