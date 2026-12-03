//! Where everything goes, from the window's size and the panels shown: one pure function, so every width and every set of
//! panels follows the same rules and the tests can name each case.
//!
//! - The rail is never hidden; it changes form with the width alone ([`Nav`]): names under icons from 1024 (560 of chat, a
//!   400 dock and the 64 rail), icons from 604 (560 and the 44 rail), and under that a 44 px bar of items above the status
//!   line. A shown panel or a dragged dock never changes the form.
//! - The chat keeps at least 560 × 300.
//! - A shown panel docks right or at the bottom only when the chat keeps its minimum. Otherwise it is not drawn (it stays
//!   shown) and only its button or key opens it, as the one overlay drawer. A window that narrows never turns a dock into a
//!   drawer.
//! - The right dock runs the body's full height; the bottom dock sits under the chat area only. A bottom panel without
//!   room for 160 joins the right dock.
//! - Two chats split the chat area when it is at least 2 × 560 wide.

use crate::model::Store;
use crate::model::panels::{Dock, Panel, Panels};

pub const HEADER_H: f32 = 36.0;
pub const STATUS_H: f32 = 26.0;
/// The icon rail, the labelled rail, the bottom bar.
pub const RAIL_W: f32 = 44.0;
pub const RAIL_LABELS_W: f32 = 64.0;
pub const BAR_H: f32 = 44.0;
pub const CHAT_MIN_W: f32 = 560.0;
pub const CHAT_MIN_H: f32 = 300.0;
pub const RIGHT_MIN: f32 = 300.0;
pub const BOTTOM_MIN: f32 = 160.0;
/// The labelled rail from this width: the chat's least, a right dock at its first size, the rail.
pub const LABELS_FROM: f32 = CHAT_MIN_W + crate::model::panels::RIGHT_W + RAIL_LABELS_W;
/// The icon rail from this width; under it the bar.
pub const ICONS_FROM: f32 = CHAT_MIN_W + RAIL_W;
/// A page's wide gutter from this width: 560 of chat, a 300 dock and the icon rail.
pub const WIDE_FROM: f32 = CHAT_MIN_W + RIGHT_MIN + RAIL_W;
/// A drawer leaves this much of the chat showing, to click back to.
pub const DRAWER_GAP: f32 = 48.0;
/// The chat area splits into two panes from this width.
pub const SPLIT_FROM: f32 = 2.0 * CHAT_MIN_W;
/// Prose and the message box sit in a centred column at most this wide.
pub const COLUMN_MAX: f32 = 760.0;
/// A panel's header, and the least body a right dock gives a panel before it folds the lowest ones.
pub const PANEL_HEAD_H: f32 = 30.0;
pub const PANEL_BODY_MIN: f32 = 120.0;

/// A panel in the right dock: its body's height, 0 when it is folded to its header.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stacked {
    pub panel: Panel,
    pub body: f32,
}

/// How the groups (Chats, Tasks, Settings, Connect) are reached at this width.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Nav {
    /// A 64 rail, each icon over its name.
    #[default]
    Labels,
    /// A 44 rail of icons; the name is in the tooltip.
    Icons,
    /// A 44 bar above the status line, its items sharing the width, each icon over its name.
    Bar,
}

impl Nav {
    pub fn of(w: f32) -> Nav {
        if w >= LABELS_FROM {
            Nav::Labels
        } else if w >= ICONS_FROM {
            Nav::Icons
        } else {
            Nav::Bar
        }
    }

    pub fn rail_w(self) -> f32 {
        match self {
            Nav::Labels => RAIL_LABELS_W,
            Nav::Icons => RAIL_W,
            Nav::Bar => 0.0,
        }
    }

    pub fn bar_h(self) -> f32 {
        if self == Nav::Bar { BAR_H } else { 0.0 }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub nav: Nav,
    /// The chat area (the main surface, tab strip included), less the docks.
    pub chat_w: f32,
    pub chat_h: f32,
    /// One pane, or two when split.
    pub panes: usize,
    pub pane_w: f32,
    /// 0: no right dock.
    pub right_w: f32,
    pub right: Vec<Stacked>,
    /// 0: no bottom dock.
    pub bottom_h: f32,
    pub bottom: Vec<Panel>,
    pub drawer: Option<Panel>,
    pub drawer_w: f32,
}

impl Layout {
    pub fn docked(&self, p: Panel) -> bool {
        self.right.iter().any(|s| s.panel == p) || self.bottom.contains(&p)
    }

    /// Docked, or the open drawer: the panel is on screen and its button is on.
    pub fn drawn(&self, p: Panel) -> bool {
        self.docked(p) || self.drawer == Some(p)
    }
}

/// The layout of a `w` × `h` window. `split`: two chats are open, split is on and the surface is a chat.
pub fn place(w: f32, h: f32, panels: &Panels, drawer: Option<Panel>, split: bool) -> Layout {
    let nav = Nav::of(w);
    // Under 406 high the bar leaves the chat less than its 300: a way in comes first.
    let body_h = (h - HEADER_H - STATUS_H - nav.bar_h()).max(0.0);
    let room_w = w - nav.rail_w();
    let docks = |p: &Panel| {
        let st = panels.get(*p);
        st.shown && !st.out
    };
    // Bottom panels first: without room for 160 under 300 of chat, they join the right dock.
    let bottom_fits = body_h - CHAT_MIN_H >= BOTTOM_MIN;
    let wants_bottom = |p: &Panel| panels.get(*p).side == Dock::Bottom;
    let right_want: Vec<Panel> = Panel::ALL.into_iter().filter(docks).filter(|p| !wants_bottom(p) || !bottom_fits).collect();
    let bottom: Vec<Panel> = if bottom_fits { Panel::ALL.into_iter().filter(docks).filter(wants_bottom).collect() } else { Vec::new() };

    let right_room = room_w - CHAT_MIN_W;
    let right_w = if !right_want.is_empty() && right_room >= RIGHT_MIN { panels.right_w.clamp(RIGHT_MIN, right_room) } else { 0.0 };
    let right = if right_w > 0.0 { stack(&right_want, body_h, panels) } else { Vec::new() };
    let bottom_h = if bottom.is_empty() { 0.0 } else { panels.bottom_h.clamp(BOTTOM_MIN, body_h - CHAT_MIN_H) };

    let chat_w = room_w - right_w;
    let chat_h = body_h - bottom_h;
    let panes = if split && chat_w >= SPLIT_FROM { 2 } else { 1 };
    let mut layout = Layout { nav, chat_w, chat_h, panes, pane_w: chat_w / panes as f32, right_w, right, bottom_h, bottom, drawer: None, drawer_w: 0.0 };
    // A drawer is for a shown panel the window cannot dock; one that docks now is drawn docked.
    if let Some(p) = drawer.filter(|p| panels.get(*p).shown && !panels.get(*p).out && !layout.docked(*p)) {
        layout.drawer = Some(p);
        layout.drawer_w = panels.right_w.min(w - DRAWER_GAP).max(0.0);
    }
    layout
}

/// The right dock's panels, top to bottom, with their bodies' heights. Each gets its header and at least 120 of body; when
/// the dock is too short for all, the lowest fold to their header, except the one a click unfolded.
fn stack(want: &[Panel], col_h: f32, panels: &Panels) -> Vec<Stacked> {
    let n = want.len();
    let room = (col_h - n as f32 * PANEL_HEAD_H).max(0.0);
    let open_n = ((room / PANEL_BODY_MIN).floor() as usize).min(n);
    let mut open: Vec<Panel> = Vec::new();
    if let Some(u) = panels.unfold.filter(|u| want.contains(u)) {
        open.push(u);
    }
    for p in want {
        if open.len() >= open_n {
            break;
        }
        if !open.contains(p) {
            open.push(*p);
        }
    }
    open.truncate(open_n);
    let total: f32 = open.iter().map(|p| panels.get(*p).share.max(0.05)).sum();
    want.iter()
        .map(|p| {
            let body = if open.contains(p) { room * panels.get(*p).share.max(0.05) / total } else { 0.0 };
            Stacked { panel: *p, body }
        })
        .collect()
}

/// The layout of the store's window: split when two chats are open, split is on and the surface is a chat.
pub fn of(s: &Store, w: f32, h: f32) -> Layout {
    let split = s.ui.split && s.ui.surface == crate::model::Surface::Chat && s.chats.open(&s.ui.closed).count() > 1 && s.ui.split_tab != s.ui.tab;
    place(w, h, &s.ui.panels, s.ui.drawer, split)
}

/// The right dock's widest: the chat keeps its minimum.
pub fn right_max(w: f32) -> f32 {
    (w - Nav::of(w).rail_w() - CHAT_MIN_W).max(RIGHT_MIN)
}

/// The bottom dock's highest: the chat keeps its minimum.
pub fn bottom_max(w: f32, h: f32) -> f32 {
    (h - HEADER_H - STATUS_H - Nav::of(w).bar_h() - CHAT_MIN_H).max(BOTTOM_MIN)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The panels shown, each on its default side unless named `:right` / `:bottom`.
    fn shown(names: &[&str]) -> Panels {
        let mut p = Panels::default();
        for n in names {
            let (name, side) = n.split_once(':').unwrap_or((n, ""));
            let st = p.get_mut(Panel::by_name(name).expect("a panel"));
            st.shown = true;
            match side {
                "right" => st.side = Dock::Right,
                "bottom" => st.side = Dock::Bottom,
                _ => {}
            }
        }
        p
    }

    fn right(l: &Layout) -> Vec<Panel> {
        l.right.iter().map(|s| s.panel).collect()
    }

    #[test]
    fn none_shown_gives_the_chat_the_whole_width() {
        let l = place(1280.0, 800.0, &shown(&[]), None, false);
        assert_eq!(l.nav, Nav::Labels);
        assert_eq!((l.chat_w, l.chat_h, l.right_w, l.bottom_h), (1216.0, 738.0, 0.0, 0.0));
    }

    #[test]
    fn waiting_docks_right_at_400() {
        let l = place(1280.0, 800.0, &shown(&["waiting"]), None, false);
        assert_eq!((l.right_w, l.chat_w), (400.0, 816.0));
        assert_eq!(right(&l), vec![Panel::Waiting]);
    }

    #[test]
    fn two_right_panels_stack_in_one_column() {
        let l = place(1280.0, 800.0, &shown(&["waiting", "tasks"]), None, false);
        assert_eq!((l.right_w, l.chat_w), (400.0, 816.0));
        assert_eq!(right(&l), vec![Panel::Waiting, Panel::Tasks]);
        assert!(l.right.iter().all(|s| s.body >= PANEL_BODY_MIN), "{:?}", l.right);
    }

    #[test]
    fn the_terminal_docks_at_the_bottom() {
        let l = place(1280.0, 800.0, &shown(&["terminal"]), None, false);
        assert_eq!((l.bottom_h, l.chat_w, l.chat_h), (280.0, 1216.0, 458.0));
        assert_eq!(l.bottom, vec![Panel::Terminal]);
    }

    #[test]
    fn right_runs_full_height_and_bottom_sits_under_the_chat() {
        let l = place(1280.0, 800.0, &shown(&["waiting", "terminal"]), None, false);
        assert_eq!((l.right_w, l.bottom_h, l.chat_w, l.chat_h), (400.0, 280.0, 816.0, 458.0));
        assert_eq!(right(&l), vec![Panel::Waiting]);
    }

    #[test]
    fn a_short_window_shrinks_the_bottom_dock() {
        let l = place(1280.0, 600.0, &shown(&["terminal"]), None, false);
        assert_eq!((l.bottom_h, l.chat_h), (238.0, 300.0));
    }

    #[test]
    fn a_bottom_panel_without_room_joins_the_right_dock() {
        let l = place(1280.0, 500.0, &shown(&["terminal"]), None, false);
        assert_eq!((l.bottom_h, l.right_w, l.chat_w), (0.0, 400.0, 816.0));
        assert_eq!(right(&l), vec![Panel::Terminal]);
    }

    /// The form follows the width alone, at the edges 1024/1023 and 604/603, whatever is shown.
    #[test]
    fn the_rail_changes_form_with_the_width_and_is_never_hidden() {
        for (w, nav) in [(1600.0, Nav::Labels), (1024.0, Nav::Labels), (1023.0, Nav::Icons), (604.0, Nav::Icons), (603.0, Nav::Bar), (480.0, Nav::Bar)] {
            for panels in [shown(&[]), shown(&["waiting", "tasks", "terminal"])] {
                assert_eq!(place(w, 700.0, &panels, None, false).nav, nav, "{w}");
            }
        }
        let mut wide = shown(&["waiting"]);
        wide.right_w = 900.0;
        assert_eq!(place(1100.0, 700.0, &wide, None, false).nav, Nav::Labels, "a dragged dock does not flip the rail");
    }

    #[test]
    fn the_right_dock_shrinks_so_the_chat_keeps_560() {
        let l = place(1024.0, 700.0, &shown(&["waiting"]), None, false);
        assert_eq!((l.nav, l.right_w, l.chat_w), (Nav::Labels, 400.0, 560.0));
        let l = place(1023.0, 700.0, &shown(&["waiting"]), None, false);
        assert_eq!((l.nav, l.right_w, l.chat_w), (Nav::Icons, 400.0, 579.0));
        let l = place(904.0, 700.0, &shown(&["waiting"]), None, false);
        assert_eq!((l.nav, l.right_w, l.chat_w), (Nav::Icons, 300.0, 560.0));
    }

    #[test]
    fn without_room_shown_panels_are_not_drawn_and_a_button_opens_the_drawer() {
        let p = shown(&["waiting"]);
        let l = place(900.0, 700.0, &p, None, false);
        assert_eq!(l.nav, Nav::Icons, "the rail stays; the dock gives way");
        assert!(l.right.is_empty() && !l.drawn(Panel::Waiting), "296 does not fit: not drawn, the button off");
        assert_eq!(l.chat_w, 856.0);
        let l = place(900.0, 700.0, &p, Some(Panel::Waiting), false);
        assert_eq!((l.drawer, l.drawer_w), (Some(Panel::Waiting), 400.0));
        let p = shown(&["waiting", "tasks"]);
        let l = place(860.0, 700.0, &p, None, false);
        assert!(l.right.is_empty() && !l.drawn(Panel::Waiting) && !l.drawn(Panel::Tasks), "neither drawn: buttons off");
        let l = place(860.0, 700.0, &p, Some(Panel::Tasks), false);
        assert_eq!((l.drawer, l.drawer_w), (Some(Panel::Tasks), 400.0));
        assert!(l.drawn(Panel::Tasks) && !l.drawn(Panel::Waiting));
    }

    #[test]
    fn a_narrow_window_still_docks_the_terminal_at_the_bottom() {
        let l = place(860.0, 700.0, &shown(&["terminal"]), None, false);
        assert_eq!(l.nav, Nav::Icons);
        assert_eq!((l.bottom_h, l.chat_w, l.chat_h), (280.0, 816.0, 358.0));
    }

    #[test]
    fn under_604_the_bar_takes_44_of_the_height() {
        let l = place(604.0, 700.0, &shown(&[]), None, false);
        assert_eq!((l.nav, l.chat_w, l.chat_h), (Nav::Icons, 560.0, 638.0));
        let l = place(603.0, 700.0, &shown(&[]), None, false);
        assert_eq!((l.nav, l.chat_w, l.chat_h), (Nav::Bar, 603.0, 594.0));
    }

    #[test]
    fn the_smallest_window_keeps_the_bar_and_draws_the_terminal_only_as_the_drawer() {
        let p = shown(&["terminal"]);
        let l = place(480.0, 360.0, &p, None, false);
        assert_eq!((l.nav, l.chat_w, l.chat_h), (Nav::Bar, 480.0, 254.0), "the bar stays under the chat's 300");
        assert!(!l.drawn(Panel::Terminal));
        let l = place(480.0, 360.0, &p, Some(Panel::Terminal), false);
        assert_eq!((l.drawer, l.drawer_w), (Some(Panel::Terminal), 400.0));
    }

    #[test]
    fn the_docks_most_counts_the_rail_and_the_bar() {
        assert_eq!(right_max(1280.0), 656.0);
        assert_eq!(right_max(1000.0), 396.0);
        assert_eq!(bottom_max(1280.0, 800.0), 438.0);
        assert_eq!(bottom_max(600.0, 800.0), 394.0);
    }

    #[test]
    fn split_needs_1120_of_chat() {
        let l = place(1280.0, 800.0, &shown(&[]), None, true);
        assert_eq!((l.panes, l.pane_w), (2, 608.0));
        let l = place(1600.0, 900.0, &shown(&["waiting"]), None, true);
        assert_eq!((l.chat_w, l.panes, l.pane_w), (1136.0, 2, 568.0));
        let l = place(1500.0, 900.0, &shown(&["waiting"]), None, true);
        assert_eq!((l.chat_w, l.panes), (1036.0, 1), "one pane; split stays on");
    }

    #[test]
    fn a_drawer_for_a_panel_that_docks_is_drawn_docked() {
        let l = place(1280.0, 800.0, &shown(&["waiting"]), Some(Panel::Waiting), false);
        assert_eq!(l.drawer, None);
        assert!(l.docked(Panel::Waiting));
    }

    #[test]
    fn a_short_right_dock_folds_its_lowest_panels() {
        // A body 300 high: four headers take 120, and the 180 left holds one body of 120.
        let mut p = shown(&["waiting", "tasks", "browser", "terminal:right"]);
        let l = place(1280.0, 362.0, &p, None, false);
        let open: Vec<Panel> = l.right.iter().filter(|s| s.body > 0.0).map(|s| s.panel).collect();
        assert_eq!(open, vec![Panel::Waiting], "{:?}", l.right);
        p.unfold = Some(Panel::Terminal);
        let l = place(1280.0, 362.0, &p, None, false);
        let open: Vec<Panel> = l.right.iter().filter(|s| s.body > 0.0).map(|s| s.panel).collect();
        assert_eq!(open, vec![Panel::Terminal], "a click unfolds one and folds another");
    }

    #[test]
    fn popped_out_panels_are_not_in_the_layout() {
        let mut p = shown(&["waiting"]);
        p.waiting.out = true;
        let l = place(1280.0, 800.0, &p, None, false);
        assert!(!l.docked(Panel::Waiting) && l.right_w == 0.0);
    }
}
