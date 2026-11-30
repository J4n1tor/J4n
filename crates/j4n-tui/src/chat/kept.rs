//! The transcript kept between frames. The tree of a chat's rows (which row hangs from which, the turns) is made once for each set of rows
//! the core sends, and the lines of each turn are kept while nothing they were made from has changed. A frame that only moves the loading sign,
//! the breath or the clock lays out again only the turns that show one of them, and only the rows of a turn it lays out get their words of
//! time: a long chat costs a frame what the turns in sight cost, not what all of its rows do.

use super::Look;
use super::plan::{Out, Plan, Tree};
use crate::app::App;
use j4n_proto::{AskView, Field, Row};
use std::collections::{BTreeSet, HashMap};

/// The rows a chat's lines are made from: the core's, by when they came, and the lines sent that it has not shown yet.
#[derive(PartialEq)]
struct Source {
    rev: u64,
    pending: Vec<Row>,
}

/// What the lines of every turn are made from beside the rows. When one of these is not what it was, no line is kept: the list of the chats
/// (a turn's track reads it), the chat's options, the folds, the row the keys are on, the lane `⌃t` aims at, the questions, the turns
/// whose line is being taken, how prose is read, the theme, and whether there is a clock and its words are how long ago.
#[derive(PartialEq)]
struct Made {
    pinned: u64,
    look: Look,
    flip: BTreeSet<String>,
    focus: Option<String>,
    aim: Option<String>,
    asks: Vec<AskView>,
    live: Vec<String>,
    read: crate::read::Opts,
    theme: crate::theme::Theme,
    clock: bool,
    ago: bool,
}

/// The lines of one turn, and what in them moves by itself: the tick of the breath when the turn has the lane that breathes, the frame
/// of the loading sign when it has one, and the screen's time it was laid out at with the moment a word of time in it changes.
struct Turn {
    lines: Vec<Out>,
    phase: Option<u8>,
    sign: Option<u8>,
    at: Option<u64>,
    due: Option<u64>,
}

impl Turn {
    /// Whether the lines are still what laying the turn out again would give.
    fn holds(&self, phase: u8, sign: u8, now: Option<u64>) -> bool {
        let timed = match (self.due, self.at, now) {
            (None, ..) => true,
            (Some(due), Some(at), Some(now)) => at <= now && now < due,
            _ => false,
        };
        timed && self.phase.is_none_or(|p| p == phase) && self.sign.is_none_or(|s| s == sign)
    }
}

/// What is kept of one chat.
#[derive(Default)]
pub(crate) struct Kept {
    source: Option<Source>,
    made: Option<Made>,
    /// The rows, each with the words of time it was last laid out with.
    rows: Vec<Row>,
    tree: Tree,
    /// The lines of each turn, by the place of its row and the width they were laid out at.
    turns: HashMap<(usize, usize), Turn>,
}

/// The lines of the turns, newest last, built from the end: only as many turns as the screen needs, and the one the keys are on. Comes back
/// with how far the chat is scrolled up, whether a lane that breathes was laid out, whether a loading sign was, and whether the oldest
/// turn is among the lines.
pub(super) fn build(app: &mut App, f: &Field, width: usize, room: usize) -> (Vec<Out>, usize, bool, bool, bool) {
    let (flip, focus) = app.wins.get(&f.bind).map(|w| (w.flip.clone(), w.at.clone())).unwrap_or_default();
    let up = app.scroll.get(&f.bind).copied().unwrap_or(0);
    // the lines sent that the core has not shown yet are turns after its own
    let (pending, live) = app.pending(&f.bind);
    let mut kept = app.kept.remove(&f.bind).unwrap_or_default();
    let source = Source { rev: app.rows_rev(&f.bind), pending };
    let core = app.rows.get(&f.bind).map_or(&[][..], Vec::as_slice);
    if kept.source.as_ref() != Some(&source) {
        kept.rows = core.iter().chain(&source.pending).cloned().collect();
        kept.tree = Tree::of(&kept.rows);
        kept.turns.clear();
        kept.source = Some(source);
    }
    let made = Made {
        pinned: app.rows_rev(j4n_proto::CHATS),
        look: Look::of(f),
        flip,
        focus,
        aim: app.aim.clone(),
        asks: app.asks.clone(),
        live,
        read: app.read.clone(),
        theme: app.theme.clone(),
        clock: app.now_ms.is_some(),
        ago: app.time_ago,
    };
    if kept.made.as_ref() != Some(&made) {
        kept.turns.clear();
    }
    let turns = kept.tree.turns().to_vec();
    let mut blocks: Vec<Vec<Out>> = Vec::new();
    let (mut have, mut seen) = (0, made.focus.is_none());
    let (mut breathes, mut signs, mut laid, mut oldest) = (false, false, 0, true);
    for (n, root) in turns.iter().enumerate().rev() {
        let at = (*root, width);
        if !kept.turns.get(&at).is_some_and(|t| t.holds(app.phase, app.sign, app.now_ms)) {
            let turn = lay(app, &mut kept, &made, core, *root, width);
            kept.turns.insert(at, turn);
            laid += 1;
        }
        let turn = &kept.turns[&at];
        // a word of time kept from an earlier frame still wakes the screen when it changes
        if let (Some(now), Some(due)) = (app.now_ms, turn.due) {
            app.age_note(now, due.saturating_sub(now));
        }
        (breathes, signs) = (breathes || turn.phase.is_some(), signs || turn.sign.is_some());
        let mut lines = turn.lines.clone();
        // a blank row between turns, and above the first when the operator's line is a band
        if n > 0 || app.theme.you != crate::theme::You::Mark {
            lines.insert(0, Plan::gap());
        }
        have += lines.len();
        seen |= lines.iter().any(|o| o.head.as_deref() == made.focus.as_deref());
        blocks.push(lines);
        if have >= room + up && seen {
            oldest = n == 0;
            break;
        }
    }
    // the lines of another width (a resize, or the keys walking a chat narrower than the screen) are let go once they are as many as the turns
    if kept.turns.len() > 2 * turns.len() {
        kept.turns.retain(|(_, w), _| *w == width);
    }
    kept.made = Some(made);
    app.kept.insert(f.bind.clone(), kept);
    app.laid += laid;
    (blocks.into_iter().rev().flatten().collect(), up, breathes, signs, oldest)
}

/// Lay out the turn at `root`: its rows get their words of time as the screen's clock says them now, and the rest are as they were kept.
fn lay(app: &App, kept: &mut Kept, made: &Made, core: &[Row], root: usize, width: usize) -> Turn {
    let pending = kept.source.as_ref().map_or(&[][..], |s| s.pending.as_slice());
    let mut due: Option<u64> = None;
    for &i in kept.tree.timed(root) {
        let Some(sent) = core.get(i).or_else(|| pending.get(i - core.len())) else { continue };
        let mut r = sent.clone();
        if let Some(now) = app.now_ms
            && let Some(wait) = app.age_row(&mut r, now)
        {
            due = Some(due.map_or(now + wait, |d| d.min(now + wait)));
        }
        kept.rows[i] = r;
    }
    let mut plan = Plan::new(&made.theme, &kept.rows, &kept.tree, &made.flip, &made.look, width, made.focus.as_deref()).aimed(made.aim.as_deref());
    plan.phase = app.phase;
    plan.sign = app.sign;
    plan.asks = &made.asks;
    plan.read = &made.read;
    plan.live = &made.live;
    plan.pinned = app.pinned();
    let lines = plan.turn(root);
    Turn { lines, phase: plan.breathes.then_some(app.phase), sign: plan.signs.then_some(app.sign), at: app.now_ms, due }
}
