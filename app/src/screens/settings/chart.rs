//! U2's chart: an account's 5h window over time. The line is the window's use so far (2 px, the agent's `chart_n`),
//! ending in a dot ringed in the surface; a dashed line carries the pace on to the reset; the limit (100%, dashed `error`) and
//! the stop line (dotted `text_faint`) run across. One axis, 0–100%; time runs from the window's start to its reset.

use crate::model::settings::Account;
use crate::parts::{age, r, sp, ty};
use crate::theme::Tokens;
use gpui::prelude::FluentBuilder;
use gpui::{
    App, Bounds, Hsla, IntoElement, ParentElement, PathBuilder, Pixels, SharedString, Styled, Window, canvas, div, fill, point, px, relative,
    size,
};
use std::cell::Cell;
use std::rc::Rc;

/// The chart's height, and the room kept over the 100% line for its label.
pub const HEIGHT: f32 = 220.0;
const TOP: f32 = 18.0;
/// The window's length.
const WINDOW_MS: u64 = 5 * 3_600_000;

/// The chart's data in fractions of the plot: x 0–1 from the window's start to its reset, y as percent.
pub struct Plot {
    pub points: Vec<(f32, f32)>,
    /// Where now is, 0–1.
    pub now_x: f32,
    /// The pace carried to the reset: the last point to this one.
    pub ahead: Option<(f32, f32)>,
    pub stop: f32,
    /// The window's start and end, ms.
    pub span: (u64, u64),
}

impl Plot {
    /// None when the account has no series yet.
    pub fn of(a: &Account, now: u64) -> Option<Plot> {
        let first = a.series.first()?;
        let end = a.resets_at(now).unwrap_or(now).max(now);
        let start = first.at_ms.min(end.saturating_sub(WINDOW_MS));
        let len = (end - start).max(1) as f32;
        let x = |at: u64| (at.saturating_sub(start) as f32 / len).clamp(0.0, 1.0);
        let points: Vec<(f32, f32)> = a.series.iter().map(|p| (x(p.at_ms), p.pct.clamp(0.0, 100.0))).collect();
        let last = *points.last()?;
        let ahead = a.pace_per_h().filter(|p| *p > 0.0).map(|pace| {
            let hours = (end.saturating_sub(a.series.last().map(|p| p.at_ms).unwrap_or(now))) as f32 / 3_600_000.0;
            (1.0, (last.1 + pace * hours).min(100.0))
        });
        Some(Plot { points, now_x: x(now), ahead, stop: a.stop_pct, span: (start, end) })
    }

    /// The point nearest to `x` (0–1), with its index.
    pub fn nearest(&self, x: f32) -> Option<(usize, (f32, f32))> {
        self.points.iter().copied().enumerate().min_by(|a, b| (a.1.0 - x).abs().total_cmp(&(b.1.0 - x).abs()))
    }
}

/// y of a percent inside a plot of height `h`.
fn y_of(pct: f32, h: f32) -> f32 {
    TOP + (1.0 - pct / 100.0) * (h - TOP - 1.0)
}

/// The chart: the canvas and, over it, the two line labels and the hovered point's words. `seen` takes the canvas's bounds
/// each frame, for the hover to map the mouse to a point.
pub fn window_chart(t: &Tokens, colour: Hsla, plot: Plot, hover: Option<f32>, seen: Rc<Cell<Option<Bounds<Pixels>>>>, now: u64) -> impl IntoElement {
    let lit = hover.and_then(|x| plot.nearest(x));
    let tip = lit.map(|(n, (x, pct))| {
        let at = plot.span.0 + ((plot.span.1 - plot.span.0) as f32 * x) as u64;
        let when = if n + 1 == plot.points.len() && now.saturating_sub(at) < 60_000 { "now".to_string() } else { format!("{} ago", age(now.saturating_sub(at))) };
        (x, format!("{pct:.0}% · {when}"))
    });
    let (stop, t2) = (plot.stop, *t);
    let label = |text: String, top: f32, colour: Hsla| {
        div().absolute().left(px(sp::S6)).top(px(top)).text_size(px(ty::CAPS)).text_color(colour).child(SharedString::from(text))
    };
    let draw = canvas(
        move |bounds, _, _| {
            seen.set(Some(bounds));
            bounds
        },
        move |bounds, _, window: &mut Window, _: &mut App| paint(&t2, colour, &plot, lit.map(|l| l.1), bounds, window),
    )
    .size_full();
    div()
        .relative()
        .w_full()
        .h(px(HEIGHT))
        .child(draw)
        .child(label("limit".into(), y_of(100.0, HEIGHT) - 16.0, t.error))
        .child(label(format!("stop at {stop:.0}%"), y_of(stop, HEIGHT) + 3.0, t.text_faint))
        .when_some(tip, |d, (x, words)| {
            d.child(
                div()
                    .absolute()
                    .top(px(0.0))
                    .left(relative(x.clamp(0.0, 0.8)))
                    .px(px(sp::S6))
                    .py(px(sp::S2))
                    .bg(t.overlay)
                    .border_1()
                    .border_color(t.border_subtle)
                    .rounded(px(r::BUTTON))
                    .text_size(px(ty::ROW))
                    .text_color(t.text)
                    .whitespace_nowrap()
                    .child(SharedString::from(words)),
            )
        })
}

fn paint(t: &Tokens, colour: Hsla, plot: &Plot, lit: Option<(f32, f32)>, b: Bounds<Pixels>, window: &mut Window) {
    let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
    let (w, h) = (f32::from(b.size.width), f32::from(b.size.height));
    let at = |x: f32, pct: f32| point(px(x0 + x * (w - 1.0) + 1.0), px(y0 + y_of(pct, h)));
    let line = |from: gpui::Point<Pixels>, to: gpui::Point<Pixels>, width: f32, dash: Option<[f32; 2]>, colour: Hsla, window: &mut Window| {
        let mut p = PathBuilder::stroke(px(width));
        if let Some([on, off]) = dash {
            p = p.dash_array(&[px(on), px(off)]);
        }
        p.move_to(from);
        p.line_to(to);
        if let Ok(path) = p.build() {
            window.paint_path(path, colour);
        }
    };
    // The axes: hairlines on the left and at 0%.
    window.paint_quad(fill(Bounds::new(point(px(x0), px(y0 + TOP)), size(px(1.0), px(h - TOP))), t.border_subtle));
    window.paint_quad(fill(Bounds::new(point(px(x0), px(y0 + h - 1.0)), size(px(w), px(1.0))), t.border_subtle));
    line(at(0.0, 100.0), at(1.0, 100.0), 1.0, Some([4.0, 4.0]), t.error, window);
    line(at(0.0, plot.stop), at(1.0, plot.stop), 1.0, Some([2.0, 3.0]), t.text_faint, window);
    // Now: a faint upright line.
    window.paint_quad(fill(Bounds::new(point(px(x0 + plot.now_x * (w - 1.0)), px(y0 + TOP)), size(px(1.0), px(h - TOP - 1.0))), t.border_subtle));
    if let Some(&(lx, lp)) = plot.points.last() {
        if let Some((ax, ap)) = plot.ahead {
            line(at(lx, lp), at(ax, ap), 2.0, Some([4.0, 4.0]), colour, window);
        }
        if plot.points.len() > 1 {
            let mut p = PathBuilder::stroke(px(2.0));
            p.move_to(at(plot.points[0].0, plot.points[0].1));
            for &(x, pct) in &plot.points[1..] {
                p.line_to(at(x, pct));
            }
            if let Ok(path) = p.build() {
                window.paint_path(path, colour);
            }
        }
        dot(at(lx, lp), colour, t.ground, window);
    }
    if let Some((x, pct)) = lit {
        let c = at(x, pct);
        window.paint_quad(fill(Bounds::new(point(c.x, px(y0 + TOP)), size(px(1.0), px(h - TOP - 1.0))), t.text_faint));
        dot(c, colour, t.ground, window);
    }
}

/// A marker 8 across, ringed 2 px in the surface.
fn dot(c: gpui::Point<Pixels>, colour: Hsla, ring: Hsla, window: &mut Window) {
    for (r, bg) in [(6.0, ring), (4.0, colour)] {
        window.paint_quad(fill(Bounds::new(point(c.x - px(r), c.y - px(r)), size(px(r * 2.0), px(r * 2.0))), bg).corner_radii(px(r)));
    }
}
