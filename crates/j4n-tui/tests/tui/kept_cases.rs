//! The lines of a chat kept between frames. A frame lays out again only the turns whose lines would differ: a turn that shows the loading
//! sign or the breath when they move, one whose words of time change, and every turn when what they are all made from changes (the rows, the
//! width, the look, the folds, the keys' place, the questions, the clock). A screen that keeps its lines draws what a first frame draws.

use crate::world::hello;
use j4n_proto::{AskView, Cell, Down, Field, FieldKind, Json, Node, Present, Row, Shape, Tone, json};
use j4n_tui::App;
use j4n_tui::headless::{Headless, KeyCode, KeyEvent, Snap, press, typed};
use ratatui::crossterm::event::KeyModifiers;
use j4n_tui::theme::{Settings, Theme};
use std::time::{Duration, Instant};

const NOON: u64 = 1_700_000_000_000;

fn unicode() -> Settings {
    Settings { marks: "unicode".into(), you: "mark".into(), ..Settings::default() }
}

fn started() -> App {
    let mut a = App::new();
    a.start();
    a.down(hello());
    let chat = Node { id: "chat".into(), field: Some(Field { kind: FieldKind::Chat, bind: "chat:main".into(), props: Json::Null }), ..Node::default() };
    a.down(Down::Tree { node: Node { id: "root".into(), present: Present::Stack, children: vec![chat], ..Node::default() } });
    a.theme = Theme::build(&unicode(), &[]).expect("a theme");
    a
}

fn row(key: &str, what: &str, icon: &str, parent: &str) -> Row {
    Row { key: key.into(), cells: vec![Cell::with_icon(icon, what, Tone::Plain), Cell::new("", Tone::Dim)], parent: (!parent.is_empty()).then(|| parent.to_string()), ..Row::default() }
}

/// A turn of the operator's, `at_ms` when it was said, with the text of the time of day the core made.
fn turn(key: &str, what: &str, at_ms: u64) -> Row {
    let mut r = row(key, what, "", "");
    r.cells.push(Cell::new("12:10", Tone::Dim));
    r.data = Some(json!({ "at_ms": at_ms }));
    r
}

/// `n` turns that are over: each a line, a lane that is done and folds, a step under it, and the answer.
fn settled(n: usize) -> Vec<Row> {
    (0..n)
        .flat_map(|i| {
            let mut lane = row(&format!("a{i}"), "claude", "done", &format!("t{i}"));
            lane.data = Some(json!({ "lane": { "doer": "claude", "own": true } }));
            [
                turn(&format!("t{i}"), &format!("what does part {i} of the parser do"), NOON - 3_600_000 + i as u64 * 60_000),
                lane,
                row(&format!("s{i}"), "src/parser.rs", "read", &format!("a{i}")),
                row(&format!("w{i}"), &format!("Part {i} reads the **tokens** and builds the tree."), "", &format!("a{i}")),
            ]
        })
        .collect()
}

fn send(a: &mut App, rows: Vec<Row>) {
    let total = rows.len() as u64;
    a.down(Down::Rows { bind: "chat:main".into(), rows, total, from: 0, rev: 1 });
}

fn snap(a: &mut App, cols: u16, rows: u16) -> Snap {
    Headless::new(cols, rows).snap(a)
}

/// The frame drawn with the lines kept is the frame drawn with none kept, text and style.
fn like_a_first_frame(a: &mut App, cols: u16, rows: u16, after: &str) {
    let kept = snap(a, cols, rows);
    a.forget_lines();
    let first = snap(a, cols, rows);
    assert_eq!(kept.text, first.text, "after {after}: the kept lines differ in their words from the lines laid out again");
    assert_eq!(kept.ansi, first.ansi, "after {after}: the kept lines differ in their style from the lines laid out again");
}

#[test]
fn a_frame_that_only_moves_the_loading_sign_lays_out_only_the_turn_that_shows_it() {
    let mut a = started();
    let t0 = Instant::now();
    a.set_wall(NOON, t0);
    a.tick(t0);
    send(&mut a, settled(30));
    snap(&mut a, 100, 40);
    // a line is sent, and the core shows its turn: nothing has started under it, so the turn has the track and its loading sign
    for k in typed("and the server, what does it do", false) {
        a.key(k);
    }
    a.key(press(KeyCode::Enter));
    let mut rows = settled(30);
    rows.push(turn("t30", "and the server, what does it do", NOON));
    send(&mut a, rows);
    let s = snap(&mut a, 100, 40);
    assert!(s.text.contains("routing"), "the turn shows where its line is:\n{}", s.text);
    assert!(a.wake(t0).is_some_and(|w| w <= Duration::from_millis(120)), "the loading sign wakes the screen");
    // the sign moves on: only its turn is laid out again
    let laid = a.turns_laid();
    a.tick(t0 + Duration::from_millis(130));
    assert!(a.take_redraw(), "the sign moved");
    let moved = snap(&mut a, 100, 40);
    assert_eq!(a.turns_laid() - laid, 1, "the frame laid out the turns it shows, not only the one whose sign moved:\n{}", moved.text);
    like_a_first_frame(&mut a, 100, 40, "the sign moved");
    // a key typed in the composer lays out no turn at all
    let laid = a.turns_laid();
    a.key(press(KeyCode::Char('x')));
    snap(&mut a, 100, 40);
    assert_eq!(a.turns_laid() - laid, 0, "a key in the composer laid out turns of the transcript");
}

#[test]
fn the_kept_lines_are_the_lines_a_first_frame_lays_out_after_each_thing_they_are_made_from_changes() {
    let mut a = started();
    let t0 = Instant::now();
    a.set_wall(NOON, t0);
    a.tick(t0);
    send(&mut a, settled(6));
    like_a_first_frame(&mut a, 100, 40, "the rows came");
    // the clock: a minute on, every turn is a minute older
    a.tick(t0 + Duration::from_secs(61));
    like_a_first_frame(&mut a, 100, 40, "a minute went by");
    let s = snap(&mut a, 100, 40);
    assert!(s.text.contains("1h1m") || s.text.contains("1h2m"), "the oldest turn says its new age:\n{}", s.text);
    // the width
    like_a_first_frame(&mut a, 70, 40, "the screen got narrower");
    // the look, put in place of the old one on a screen that has drawn
    a.theme = Theme::build(&Settings { you: "band".into(), ..unicode() }, &[]).expect("a theme");
    like_a_first_frame(&mut a, 100, 40, "the theme was replaced");
    a.theme = Theme::build(&unicode(), &[]).expect("a theme");
    // the keys go up the transcript, and a lane is opened
    a.key(KeyEvent::new(KeyCode::Up, KeyModifiers::CONTROL));
    like_a_first_frame(&mut a, 100, 40, "the keys went to the newest turn");
    a.key(press(KeyCode::Up));
    a.key(press(KeyCode::Up));
    like_a_first_frame(&mut a, 100, 40, "the keys went up two lines");
    a.key(press(KeyCode::Char(' ')));
    like_a_first_frame(&mut a, 100, 40, "a lane was opened");
    a.key(press(KeyCode::Esc));
    like_a_first_frame(&mut a, 100, 40, "the keys went back to the composer");
    // a question on a row of the chat
    a.down(Down::Asks { open: vec![AskView { ask: "s5".into(), shape: Shape::YesNo, question: "read src/parser.rs again?".into(), ..AskView::default() }] });
    like_a_first_frame(&mut a, 100, 40, "a question came");
    a.down(Down::Asks { open: Vec::new() });
    like_a_first_frame(&mut a, 100, 40, "the question went");
    // the rows again, one answer changed
    let mut rows = settled(6);
    let last = rows.len() - 1;
    rows[last].cells[0].text = "Part 5 reads the tokens, builds the tree and says where it failed.".into();
    send(&mut a, rows);
    like_a_first_frame(&mut a, 100, 40, "an answer changed");
    // the words of time as the time of day
    a.down(Down::Theme { look: j4n_proto::Look { palette: "jjj".into(), marks: "unicode".into(), frame: "pipes".into(), corners: "round".into(), title_place: "inside".into(), density: "normal".into(), fill: "match".into(), you: "mark".into(), motion: true, mouse: "on".into(), read: Default::default(), time: "clock".into(), chart: "dither".into() } });
    like_a_first_frame(&mut a, 100, 40, "look.time became clock");
    assert!(snap(&mut a, 100, 40).text.contains("12:10"), "the time of day the core made");
    // a glossary of the project's ids, which an answer is read with
    a.down(Down::Value { bind: j4n_proto::TERMS.into(), value: json!({ "PARSER": "the part that reads tokens" }), rev: 1 });
    like_a_first_frame(&mut a, 100, 40, "the glossary came");
}

/// What the screen asks for older turns: the `Window`s on the chat that the next tick sends.
fn asked_older(a: &mut App, at: Instant) -> usize {
    a.tick(at).into_iter().filter(|u| matches!(u, j4n_proto::Up::Window { bind, .. } if bind == "chat:main")).count()
}

#[test]
fn the_oldest_turn_in_sight_asks_for_the_turns_the_core_left_out_once_and_only_then() {
    let mut a = started();
    let t0 = Instant::now();
    a.set_wall(NOON, t0);
    a.tick(t0);
    // forty turns, and turns before them left out: the chat ends in sight, its oldest turn is not
    let rows = settled(40);
    let total = rows.len() as u64 + 12;
    a.down(Down::Rows { bind: "chat:main".into(), rows: rows.clone(), total, from: 12, rev: 1 });
    snap(&mut a, 100, 40);
    assert_eq!(asked_older(&mut a, t0), 0, "the oldest turn is not in sight: nothing is asked");
    // scrolled back to the top: the turns before are asked for, once, and the ask wakes the screen at once
    let (mut asks, mut woke) = (0, true);
    for i in 0..80u64 {
        let at = t0 + Duration::from_millis(100 * i);
        a.key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        snap(&mut a, 100, 40);
        let zero = a.wake(at).is_some_and(|w| w.is_zero());
        let n = asked_older(&mut a, at);
        woke &= n == 0 || zero;
        asks += n;
    }
    let s = snap(&mut a, 100, 40);
    assert!(s.text.contains("part 0 of the parser"), "the oldest turn is in sight:\n{}", s.text);
    assert_eq!((asks, woke), (1, true), "the turns before are asked for once, at once");
    // they came, and none is left out now: nothing more is asked
    let all = settled(52);
    a.down(Down::Rows { bind: "chat:main".into(), rows: all.clone(), total: all.len() as u64, from: 0, rev: 2 });
    let mut asks = 0;
    for i in 80..160u64 {
        a.key(KeyEvent::new(KeyCode::PageUp, KeyModifiers::NONE));
        snap(&mut a, 100, 40);
        asks += asked_older(&mut a, t0 + Duration::from_millis(100 * i));
    }
    assert_eq!(asks, 0, "nothing is left out");
}

#[test]
fn rows_that_come_at_another_from_let_the_screen_ask_again() {
    let mut a = started();
    let t0 = Instant::now();
    a.set_wall(NOON, t0);
    a.tick(t0);
    // a few turns, the oldest in sight at once, and turns before them left out
    let rows = |from: u64| Down::Rows { bind: "chat:main".into(), rows: settled(3), total: from + 12, from, rev: 1 };
    let ask = |a: &mut App| {
        snap(a, 100, 40);
        asked_older(a, t0)
    };
    a.down(rows(12));
    assert_eq!(ask(&mut a), 1, "the oldest turn is in sight");
    assert_eq!(ask(&mut a), 0, "asked once");
    // what was asked came, and turns are still left out before it
    a.down(rows(5));
    assert_eq!(ask(&mut a), 1, "the turns before those");
    // asked at 12 again; before it is in sight another chat comes, then this one again, from where it began: asked again
    a.down(rows(12));
    assert_eq!(ask(&mut a), 1);
    a.down(rows(30));
    a.down(rows(12));
    assert_eq!(ask(&mut a), 1, "the chat came again: its older turns are asked for again");
}
