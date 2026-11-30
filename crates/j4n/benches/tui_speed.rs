//! The speed of the screen: the frame, the key and the first frame, headless, in a release build, each held to a
//! ceiling in `fixtures/tui-bench.toml`. The ceiling is a ratchet: it only goes down. `-- --ratchet` lowers each ceiling to three times
//! what is measured now (where that is lower); a ceiling is raised by hand, in a step that says why.
//! Run: `scripts/t bench -p j4n --bench tui_speed`. Each number is the best of several rounds. A machine that other builds share is slower
//! for the whole run, so a ceiling is held as a quiet machine would take it: it is stretched by how much slower than a quiet machine a fixed
//! piece of work is, timed in this process just before and just after the benches.

use j4n_core::front::window::{Ask, LogRows};
use j4n_core::log::Ev;
use j4n_proto::{Cell, Down, Field, FieldKind, Json, Node, Present, Row, Tone, Up};
use j4n_tui::App;
use j4n_tui::headless::{Headless, KeyCode, press, ctrl, typed};
use std::collections::BTreeMap;
use std::hint::black_box;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

#[allow(dead_code)]
#[path = "support/yardstick.rs"]
mod yardstick;

/// What the screen is held to, in microseconds; a ceiling above it is refused. `None` where it asks for "no visible delay".
const SPEC_US: [(&str, u64); 23] = [
    ("first_frame_main", 100_000),
    ("frame_main_160x48", 1_000),
    ("key_main_160x48", 16_000),
    ("frame_idle_main", 1_000),
    ("nodes_1m_open", 100_000),
    ("nodes_1m_key", 16_000),
    ("nodes_1m_find", 50_000),
    ("log_1m_first", 100_000),
    ("log_1m_key", 16_000),
    ("log_1m_window", 16_000),
    ("log_1m_find", 100_000),
    ("log_1m_sort", 250_000),
    ("flood_frame", 50_000),
    ("resize_main", 16_000),
    ("start_first_log4k", 70_000),
    ("start_main_log4k", 150_000),
    ("start_main_log4k_cold", 250_000),
    ("line_started_code_log4k", 100_000),
    ("line_started_decider_1s", 1_150_000),
    ("line_started_decider_stall", 6_500_000),
    ("turn_first_log4k", 100_000),
    ("key_chat_log4k", 16_000),
    ("frame_wait_chat_log4k", 1_500),
];

/// The cases whose spec is a goal not met yet: each ceiling is three times what was measured when the case came, it only goes down,
/// and it may stand above the spec until the spec is met. A case leaves this list in the change that brings its ceiling under its spec.
const UNMET: [&str; 8] = [
    "start_first_log4k",
    "start_main_log4k",
    "start_main_log4k_cold",
    "line_started_code_log4k",
    "line_started_decider_1s",
    "line_started_decider_stall",
    "turn_first_log4k",
    "frame_wait_chat_log4k",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn hello() -> Down {
    Down::Hello { api: j4n_proto::API, name: "j4n".into(), version: "0.0.0".into(), project: "demo".into() }
}

/// The best of `rounds` rounds of `ops` runs of `f`, per run.
fn best(rounds: u32, ops: u32, mut f: impl FnMut()) -> Duration {
    (0..rounds)
        .map(|_| {
            let t = Instant::now();
            for _ in 0..ops {
                f();
            }
            t.elapsed() / ops
        })
        .min()
        .unwrap_or_default()
}

/// What the reference below takes on a quiet machine in a release build, in microseconds (the best of many goes, on a machine that was not busy).
const QUIET_REFERENCE_US: u64 = 60_000;

/// A fixed piece of work of the kind the benches do (small allocations, text made and sorted, a walk over it), big enough that it does
/// not fit in a cache: what slows a walk over a million titles on a busy machine is the memory that other work is using too.
fn reference() -> u64 {
    let mut v: Vec<String> = (0..400_000u32).map(|n| format!("item-{}", n.wrapping_mul(2_654_435_761) % 2_000_003)).collect();
    v.sort();
    v.iter().fold(0u64, |h, s| h.wrapping_mul(31).wrapping_add(s.len() as u64 + u64::from(s.as_bytes()[5])))
}

/// How many times slower than a quiet machine this one is now, never below one: the reference, timed the way the benches are, against
/// what it takes on a quiet one.
fn slowness() -> f64 {
    let took = best(9, 1, || {
        black_box(reference());
    });
    (took.as_micros() as f64 / QUIET_REFERENCE_US as f64).max(1.0)
}

/// The steps of the scene `main` that the screen is given (messages, keys, text); no pictures.
fn main_scene() -> Vec<toml::Table> {
    let text = std::fs::read_to_string(root().join("crates/j4n-tui/tests/scenes/main.toml")).expect("the scene main");
    let t: toml::Table = text.parse().expect("the scene is TOML");
    t["step"].as_array().expect("steps").iter().filter_map(|s| s.as_table().cloned()).collect()
}

fn play(app: &mut App, steps: &[toml::Table]) {
    app.start();
    let start = Instant::now();
    app.tick(start);
    for s in steps {
        if s.contains_key("down") {
            app.down(toml::Value::Table(s.clone()).try_into::<Down>().expect("a message"));
        } else if let Some(k) = s.get("key").and_then(toml::Value::as_str) {
            app.key(j4n_tui::scene::key(k).expect("a key"));
        } else if let Some(t) = s.get("text").and_then(toml::Value::as_str) {
            typed(t, false).into_iter().for_each(|k| drop(app.key(k)));
        }
    }
}

fn node(id: &str, title: &str, present: Present, children: Vec<Node>) -> Node {
    Node { id: id.into(), title: title.into(), present, children, ..Node::default() }
}

/// 10 tabs × 10 sub-tabs × 100 sections × 100 fields: a million nodes.
fn million() -> Node {
    let tab = |t: usize| {
        let subs = (0..10).map(|s| {
            let sections = (0..100).map(|c| {
                let fields = (0..100).map(|f| node(&format!("f{t}.{s}.{c}.{f}"), &format!("field {f}"), Present::default(), Vec::new())).collect();
                node(&format!("c{t}.{s}.{c}"), &format!("section {c}"), Present::Stack, fields)
            });
            node(&format!("s{t}.{s}"), &format!("sub {s}"), Present::Sections, sections.collect())
        });
        node(&format!("t{t}"), &format!("tab {t}"), Present::Subtabs, subs.collect())
    };
    node("root", "", Present::Tabs, (0..10).map(tab).collect())
}

fn row(i: u64) -> Row {
    let cell = |t: String| Cell::new(t, Tone::Plain);
    Row { key: format!("e{i}"), cells: vec![cell(format!("12:{:02}:{:02}", (i / 60) % 60, i % 60)), cell(format!("event number {i}"))], ..Row::default() }
}

/// An event of the Log: kinds and tasks that come round, and what each carried.
fn event(i: u64) -> Ev {
    let kind = ["task.settled", "run.message", "gate.verdict", "run.tool_call", "chat.note"][(i % 5) as usize];
    Ev { seq: i, at_ms: i, kind: kind.into(), task: Some(format!("t{}", i % 97)), thread: None, by: j4n_core::change::Actor::Core, cause: None, class: Default::default(), data: j4n_proto::json!({ "n": i, "word": format!("w{i}") }) }
}

/// The core of a log of a million events, as the front holds it: each window the screen asks for is answered from the index.
fn serve(a: &mut App, ups: Vec<Up>, log: &mut LogRows) {
    for u in ups {
        if let Up::Window { bind, from, count, sort, find } = u {
            let (rows, total) = log.window(&Ask { from, count, sort, find });
            a.down(Down::Rows { bind, rows, total, from: from.min(total), rev: 1 });
        }
    }
}

fn measure() -> BTreeMap<&'static str, u64> {
    let mut got = BTreeMap::new();
    let mut put = |name: &'static str, d: Duration| {
        got.insert(name, d.as_micros().max(1) as u64);
    };
    let steps = main_scene();

    // the first frame: the hello and the tree, then the frame; the rest of the scene streams in after it
    let first = steps.iter().take(2).cloned().collect::<Vec<_>>();
    put("first_frame_main", best(5, 20, || {
        let mut a = App::new();
        let mut screen = Headless::new(160, 48);
        play(&mut a, &first);
        screen.draw(&mut a);
        black_box(&a);
    }));

    // the Main scene at 160×48: a frame of a screen nothing happens to, a frame after a key, a frame after a resize
    let mut a = App::new();
    play(&mut a, &steps);
    let mut screen = Headless::new(160, 48);
    screen.draw(&mut a);
    put("frame_main_160x48", best(7, 200, || screen.draw(&mut a)));
    put("frame_idle_main", best(7, 200, || {
        // the clock ticks and nothing is in motion: the loop asks whether to draw, and does not
        black_box(a.tick(Instant::now()));
        black_box(a.take_redraw());
    }));
    let mut flip = false;
    put("key_main_160x48", best(7, 100, || {
        flip = !flip;
        a.key(ctrl(if flip { 'u' } else { 't' }));
        a.key(press(if flip { KeyCode::Up } else { KeyCode::Down }));
        screen.draw(&mut a);
    }) / 2);
    let mut wide = false;
    put("resize_main", best(5, 50, || {
        wide = !wide;
        let (c, r) = if wide { (200, 60) } else { (160, 48) };
        screen = Headless::new(c, r);
        a.down(Down::Tree { node: node("x", "", Present::Stack, Vec::new()) }).clear();
        screen.draw(&mut a);
    }));

    // a million nodes
    // (the tree is made by the core, so making it is not timed; taking it and drawing it is)
    let tree = million();
    let mut n = App::new();
    n.start();
    n.down(hello());
    let t = Instant::now();
    n.down(Down::Tree { node: tree });
    let mut screen = Headless::new(160, 48);
    screen.draw(&mut n);
    put("nodes_1m_open", t.elapsed());
    let mut moves = 0;
    put("nodes_1m_key", best(5, 40, || {
        moves += 1;
        n.key(press(if moves % 2 == 0 { KeyCode::Down } else { KeyCode::Char('}') }));
        screen.draw(&mut n);
    }));
    // the jump over a million titles: the slowest of five letters, each drawn
    n.key(ctrl('k'));
    let slowest = typed("sec 9", false)
        .into_iter()
        .map(|k| {
            let t = Instant::now();
            n.key(k);
            screen.draw(&mut n);
            t.elapsed()
        })
        .max()
        .unwrap_or_default();
    put("nodes_1m_find", slowest);

    // a log of a million events, held by the core as the front holds it (making the index is not timed: it is read once, over ticks)
    let total = 1_000_000u64;
    let mut index = LogRows::of((1..=total).map(event));
    let log = || Node { id: "l".into(), field: Some(Field { kind: FieldKind::Log, bind: "log:all".into(), props: Json::Null }), ..Node::default() };
    let open_log = |index: &mut LogRows| {
        let mut l = App::new();
        l.start();
        l.down(hello());
        l.down(Down::Tree { node: node("root", "", Present::Stack, vec![log()]) });
        let mut screen = Headless::new(160, 48);
        let ups = l.down(Down::Rows { bind: "log:all".into(), rows: Vec::new(), total, from: 0, rev: 1 });
        serve(&mut l, ups, index);
        screen.draw(&mut l);
        let ups = l.windows();
        serve(&mut l, ups, index);
        screen.draw(&mut l);
        (l, screen)
    };
    put("log_1m_first", best(5, 1, || drop(black_box(open_log(&mut index)))));
    let (mut l, mut screen) = open_log(&mut index);
    let mut at = 0;
    put("log_1m_key", best(5, 100, || {
        at += 1;
        let ups = l.key(press(if at % 4 == 0 { KeyCode::PageDown } else { KeyCode::Up }));
        serve(&mut l, ups, &mut index);
        screen.draw(&mut l);
    }));
    // what the core makes of one window of the million, in the order they were written
    let mut place = 0;
    put("log_1m_window", best(5, 100, || {
        place = (place + 7_919) % (total - 100);
        black_box(index.window(&Ask { from: place, count: 100, ..Ask::default() }));
    }));
    // a word looked for in a million events, typed to the find of the log and sent with ⏎ (the time of the ⏎ alone): each of three
    // rounds looks for a word it has not looked for
    let found = (1..=3)
        .map(|word| {
            l.key(press(KeyCode::Char('/')));
            typed(&format!("w99999{word}"), false).into_iter().for_each(|k| drop(l.key(k)));
            let t = Instant::now();
            let ups = l.key(press(KeyCode::Enter));
            serve(&mut l, ups, &mut index);
            screen.draw(&mut l);
            let took = t.elapsed();
            let ups = l.key(press(KeyCode::Esc));
            serve(&mut l, ups, &mut index);
            took
        })
        .min()
        .unwrap_or_default();
    put("log_1m_find", found);
    // the million put in the order of a kind, and of a task: a round sorts by the one the last did not
    let mut by = false;
    put("log_1m_sort", best(3, 1, || {
        by = !by;
        black_box(index.window(&Ask { from: 0, count: 100, sort: (if by { "kind" } else { "task" }).into(), find: String::new() }));
    }));

    // a core that sends faster than the screen draws: the rows of a log, one message each, then one frame
    let mut f = App::new();
    f.start();
    f.down(hello());
    f.down(Down::Tree { node: node("root", "", Present::Stack, vec![log()]) });
    let mut screen = Headless::new(160, 48);
    let mut rev = 0;
    put("flood_frame", best(5, 20, || {
        for i in 0..200 {
            rev += 1;
            f.down(Down::Rows { bind: "log:all".into(), rows: vec![row(rev * 1000 + i)], total: 1_000_000, from: 999_999, rev });
        }
        screen.draw(&mut f);
    }));
    got
}

/// How many rounds a case of the real start or the real line takes: each opens a project of a real size, so it is kept to a few.
const REAL_ROUNDS: usize = 3;

/// What an operator gives the screen once it is up, before typing: the start's own work in the background has its moment.
const SETTLE: Duration = Duration::from_millis(500);

/// The best of `times`.
fn least(times: &[Duration]) -> Duration {
    times.iter().copied().min().unwrap_or_default()
}

/// One start of the screen on `project` and `home`, from before the world is opened: the end of the first frame and of the main frame
/// (the one that shows the keys row), and the world and screen, still up.
fn start(project: &Path, home: &Path, claude: &str) -> (Duration, Duration, j4n::wire::World, yardstick::Screen) {
    let t = Instant::now();
    let world = yardstick::open(project, home, claude);
    let said: Vec<&String> = world.notices.iter().filter(|n| n.contains("log") || n.contains("fold")).collect();
    assert!(said.is_empty(), "the start found something to say about the Log or the folds: {said:?}");
    let screen = yardstick::Screen::launch(&world, &["⏎"]);
    screen.until("the main frame", Duration::from_secs(30), |s| s.shown("⏎").is_some());
    let first = screen.sink.first_end().expect("a first frame") - t;
    let main = screen.sink.shown("⏎").expect("the main frame") - t;
    (first, main, world, screen)
}

fn stop(world: j4n::wire::World, screen: yardstick::Screen) {
    screen.close();
    world.close();
}

/// Whether the Decider of `world` has passed every point it has cases for, in this Log.
fn decider_ready(world: &j4n::wire::World) -> bool {
    let due = world.front.asks().prober.as_ref().map_or(0, |p| p.targets(Some("decider:jev")).len());
    world.front.log().sync();
    let passed: std::collections::BTreeSet<String> = world.front.log().read(0).filter(|e| e.kind == "probe.result" && e.data["answerer"] == "decider:jev" && e.data["passed"] == true).map(|e| e.data["point"].as_str().unwrap_or_default().to_string()).collect();
    due > 0 && passed.len() >= due
}

fn wait_ready(world: &j4n::wire::World) {
    let end = Instant::now() + Duration::from_secs(120);
    while !decider_ready(world) {
        assert!(Instant::now() < end, "the loopback Decider never passed its probe cases");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// The `deadline` of the base pack's questions that hold a line.
const LINE_DEADLINE: Duration = Duration::from_secs(6);

/// A first line, on the generated Log, with the Decider at `url`: the line as the miner found it and its time.
fn decider_line(dir: &Path, fresh: &Path, home: &Path, stand: &yardstick::StandIn, wait: Duration) -> (yardstick::Line, Duration) {
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(fresh, &p);
    yardstick::copy_dir(home, &h);
    yardstick::decider_at(&h, stand.url());
    let claude = yardstick::claude(&yardstick::scratch(dir, "bin"), &yardstick::turn(None));
    stand.wait(Duration::ZERO);
    let (_, _, world, screen) = start(&p, &h, &claude);
    wait_ready(&world);
    screen.settle(SETTLE);
    stand.wait(wait);
    let (conns, head) = (stand.connections(), world.front.log().head());
    let (line, _, took) = yardstick::time_line(&world, &screen, "look at the parser and say what it does", Duration::from_secs(900));
    stand.wait(Duration::ZERO);
    world.front.log().sync();
    let kept: Vec<String> = world.front.log().read(head).filter(|e| e.kind == "ask.step" && e.data["answerer"] == "decider:jev").map(|e| format!("{} {}", e.data["ask"], e.data["reused"])).collect();
    println!("bench: the line's asks of the Decider and whether each went over a kept connection: {kept:?}; new connections {}", stand.connections() - conns);
    // a question that holds a line waits on the Decider for its deadline at most
    assert!(!line.rounds.is_empty() && took >= wait.min(LINE_DEADLINE), "the line did not wait for the Decider: {line:?} in {took:?}; it was asked {:?}", stand.asked());
    stop(world, screen);
    (line, took)
}

/// One round of a line in the bound chat of a copy of `template`: the time from ⏎ to its work and to its first word drawn, a key to its
/// frame (the mean of 20), the CPU of one frame while a turn waits, and how many whole-Log reads the line took.
fn line_round(dir: &Path, template: &Path, plain: &Path) -> (Duration, Duration, Duration, Duration, u64) {
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(template, &p);
    yardstick::copy_dir(plain, &h);
    let claude = yardstick::claude(&yardstick::scratch(dir, "bin"), &(yardstick::turn(None) + &yardstick::turn(Some(3.0))));
    let (_, _, world, screen) = start(&p, &h, &claude);
    screen.settle(SETTLE);
    screen.sink.arm(yardstick::FIRST_WORD);
    let reads = world.front.log().reads();
    let (said, enter, took) = yardstick::time_line(&world, &screen, "look at the parser and say what it does", Duration::from_secs(60));
    assert!(said.rounds.is_empty(), "a line in a bound chat asks nothing: {said:?}");
    screen.until("the first word", Duration::from_secs(30), |s| s.shown(yardstick::FIRST_WORD).is_some());
    let word = screen.sink.shown(yardstick::FIRST_WORD).expect("the first word") - enter;
    let reads = world.front.log().reads() - reads;
    screen.settle(Duration::from_millis(300));
    // a letter typed and taken back, each to its frame
    let times: Vec<Duration> = (0..20)
        .map(|i| {
            let before = screen.sink.frames();
            let k = if i % 2 == 0 { press(KeyCode::Char('x')) } else { press(KeyCode::Backspace) };
            let t = Instant::now();
            screen.keys(vec![k]);
            screen.until("the key's frame", Duration::from_secs(10), |s| s.frames() > before);
            screen.sink.last_end().expect("a frame") - t
        })
        .collect();
    let key = times.iter().sum::<Duration>() / times.len() as u32;
    // the second turn waits three seconds before its first word: the frames of its loading sign, on the CPU of the drawing thread
    yardstick::time_line(&world, &screen, "and the server, what does it do", Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(300));
    let (cpu, frames) = (screen.cpu_ns(), screen.sink.frames());
    std::thread::sleep(Duration::from_millis(1_500));
    let drawn = screen.sink.frames() - frames;
    assert!(drawn >= 3, "a waiting turn draws its loading sign: {drawn} frames in 1.5 s");
    let wait = Duration::from_nanos((screen.cpu_ns() - cpu) / drawn as u64);
    stop(world, screen);
    (took, word, key, wait, reads)
}

/// The start and the line on a Log of a real size, through the real open path: the world opened as the binary opens it, the screen
/// loop of the binary drawn into memory, a Claude Code that plays a paced turn, a Decider on the loopback.
fn real(got: &mut BTreeMap<&'static str, u64>) {
    let mut put = |name: &'static str, d: Duration| {
        got.insert(name, d.as_micros().max(1) as u64);
    };
    let dir = std::env::temp_dir().join(format!("j4n-yardstick-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    // the templates: the Log with `main` bound, its folds saved by a start and a quit; the same with none saved; the Log with `main`
    // let go, for a first line
    let (warm, cold, fresh) = (dir.join("warm"), dir.join("cold"), dir.join("fresh"));
    let head = yardstick::write_log(&cold, false, yardstick::EVENTS);
    yardstick::write_log(&fresh, true, yardstick::EVENTS);
    let (plain, jev) = (dir.join("home-plain"), dir.join("home-jev"));
    yardstick::home(&plain, None);
    let claude = yardstick::claude(&dir.join("bin-plain"), &yardstick::turn(None));
    yardstick::copy_dir(&cold, &warm);
    let (_, _, world, screen) = start(&warm, &plain, &claude);
    assert!(world.front.log().head() >= head, "the generated Log was not the one opened");
    println!("bench: the generated Log: {head} events, {} bytes; the start's notices: {:?}", dir_bytes(&cold.join(".j4n/log")), world.notices);
    stop(world, screen);
    let (_, _, world, screen) = start(&fresh, &plain, &claude);
    stop(world, screen);
    assert!(std::fs::read_dir(warm.join(".j4n/folds")).is_ok_and(|d| d.count() > 0), "a start and a quit save the folds");
    // the Decider's probe cases, passed once with no wait: a later start takes the pass from the home's record
    let stand = yardstick::StandIn::start();
    yardstick::home(&jev, Some(stand.url()));
    {
        let p = yardstick::scratch(&dir, "p");
        yardstick::copy_dir(&fresh, &p);
        let world = yardstick::open(&p, &jev, &claude);
        stand.learn(&world);
        // the start runs the cases too, and may have put one before the stand-in learned it: a point that run holds is not run here,
        // so the cases are put again until every point has passed
        let prober = world.front.asks().prober.clone().expect("a prober");
        let end = Instant::now() + Duration::from_secs(120);
        while !decider_ready(&world) {
            assert!(Instant::now() < end, "the loopback Decider never passed its probe cases");
            prober.run(&prober.targets(Some("decider:jev")));
            std::thread::sleep(Duration::from_millis(50));
        }
        world.close();
    }
    // the stalled Decider: one round, on a thread of its own, while the rest is timed (it waits, and takes no CPU)
    let stall = {
        let (dir, fresh, jev) = (dir.clone(), fresh.clone(), jev.clone());
        let stalled = yardstick::StandIn::start();
        stalled.copy_cases(&stand);
        std::thread::spawn(move || {
            let (line, took) = decider_line(&dir, &fresh, &jev, &stalled, Duration::from_secs(40));
            println!("bench: a first line with a Decider that stalls 40 s: {took:?}, rounds {:?} ms", line.rounds);
            took / line.rounds.len() as u32
        })
    };

    let rest = Instant::now();
    // the start: the first frame and the main frame, folds saved and none
    let rounds = |template: &Path, n: usize| -> (Vec<Duration>, Vec<Duration>) {
        (0..n)
            .map(|_| {
                let (p, h) = (yardstick::scratch(&dir, "p"), yardstick::scratch(&dir, "h"));
                yardstick::copy_dir(template, &p);
                yardstick::copy_dir(&plain, &h);
                let (first, main, world, screen) = start(&p, &h, &claude);
                stop(world, screen);
                (first, main)
            })
            .unzip()
    };
    let (first, main) = rounds(&warm, REAL_ROUNDS + 2);
    put("start_first_log4k", least(&first));
    put("start_main_log4k", least(&main));
    let (_, main_cold) = rounds(&cold, REAL_ROUNDS);
    put("start_main_log4k_cold", least(&main_cold));
    let empty = dir.join("empty");
    std::fs::create_dir_all(&empty).expect("an empty project");
    let (_, main_empty) = rounds(&empty, REAL_ROUNDS);
    println!("bench: beside them, the main frame of an empty project: {:?}", least(&main_empty));

    // a line in the bound chat: nothing asked; its first word; a key; a frame while a turn waits
    let (mut line, mut word, mut key, mut wait) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for _ in 0..REAL_ROUNDS {
        let r = line_round(&dir, &warm, &plain);
        println!("bench: a line on the 4k Log: work {:?}, first word {:?}, key {:?}, waiting frame {:?}, whole-Log reads {}", r.0, r.1, r.2, r.3, r.4);
        line.push(r.0);
        word.push(r.1);
        key.push(r.2);
        wait.push(r.3);
    }
    // beside them, the same on a Log that holds the binding alone: the slope is what the 4k Log costs
    let bare = dir.join("bare");
    yardstick::write_log(&bare, false, 0);
    let r = line_round(&dir, &bare, &plain);
    println!("bench: beside them, a line on a Log with no history: work {:?}, first word {:?}, key {:?}, waiting frame {:?}, whole-Log reads {}", r.0, r.1, r.2, r.3, r.4);
    put("line_started_code_log4k", least(&line));
    put("turn_first_log4k", least(&word));
    put("key_chat_log4k", least(&key));
    put("frame_wait_chat_log4k", least(&wait));

    // a first line, with a Decider that answers in a second
    let decided: Vec<Duration> = (0..REAL_ROUNDS)
        .map(|_| {
            let (l, took) = decider_line(&dir, &fresh, &jev, &stand, Duration::from_secs(1));
            println!("bench: a first line with a Decider that answers in 1 s: {took:?}, rounds {:?} ms", l.rounds);
            took
        })
        .collect();
    put("line_started_decider_1s", least(&decided));
    println!("bench: the cases beside the stalled line took {:?}", rest.elapsed());
    put("line_started_decider_stall", stall.join().expect("the stalled round"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The bytes of the files in `dir`.
fn dir_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum()).unwrap_or(0)
}

fn ceilings(path: &PathBuf) -> BTreeMap<String, u64> {
    let text = std::fs::read_to_string(path).unwrap_or_default();
    let t: toml::Table = text.parse().unwrap_or_default();
    t.get("ceiling_us").and_then(toml::Value::as_table).map(|c| c.iter().filter_map(|(k, v)| v.as_integer().map(|n| (k.clone(), n as u64))).collect()).unwrap_or_default()
}

fn main() {
    let path = root().join("fixtures/tui-bench.toml");
    let before = slowness();
    let mut got = measure();
    real(&mut got);
    let slow = before.max(slowness());
    println!("bench: this machine is {slow:.2} times slower than a quiet one (the reference, before and after); each ceiling is stretched by it");
    let have = ceilings(&path);
    let ratchet = std::env::args().any(|a| a == "--ratchet");
    let mut next = BTreeMap::new();
    let mut failed = Vec::new();
    for (name, spec) in SPEC_US {
        let us = got[name];
        let unmet = UNMET.contains(&name);
        // a case whose spec is not met yet has no ceiling until the first ratchet records one
        let ceiling = have.get(name).copied().unwrap_or(if unmet { u64::MAX } else { spec });
        // a ceiling is three times what was measured, never lower than 50 µs (a clock reads that much), and never above the spec
        // unless the spec is not met yet
        let three = ceiling.min(((us as f64 / slow) as u64 * 3).max(50));
        next.insert(name, if unmet { three } else { three.min(spec) });
        let allowed = (ceiling as f64 * slow) as u64;
        println!("bench {name:<26} {us:>9} µs   ceiling {ceiling:>9} µs   spec {spec:>9} µs{}", if unmet { "   (not met yet)" } else { "" });
        if ceiling > spec && !unmet {
            failed.push(format!("{name}: the ceiling {ceiling} µs is above the spec {spec} µs"));
        }
        if ceiling <= spec && unmet {
            failed.push(format!("{name}: the ceiling {ceiling} µs has met the spec {spec} µs: it leaves UNMET"));
        }
        if us > allowed {
            failed.push(format!("{name}: {us} µs is above its ceiling of {ceiling} µs ({allowed} µs on a machine {slow:.2} times slower than a quiet one)"));
        }
    }
    if ratchet {
        let body: String = next.iter().map(|(k, v)| format!("{k} = {v}\n")).collect();
        let head = "# The speed ratchet of the screen (crates/j4n/benches/tui_speed.rs): the most a bench may take, in microseconds.\n# A ceiling only goes down (scripts/t bench -p j4n --bench tui_speed -- --ratchet); raising one is done by hand, with the reason in the commit.\n[ceiling_us]\n";
        std::fs::write(&path, format!("{head}{body}")).expect("write the ceilings");
        println!("bench: ceilings written to fixtures/tui-bench.toml");
    }
    if !failed.is_empty() {
        eprintln!("bench: too slow:\n  {}", failed.join("\n  "));
        std::process::exit(1);
    }
}
