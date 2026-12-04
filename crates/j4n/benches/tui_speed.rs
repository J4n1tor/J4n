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
const SPEC_US: [(&str, u64); 30] = [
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
    ("complete_first_log4k", 16_000),
    ("chat_first_log4k", 16_000),
    ("append_sync_log4k", 16_000),
    ("quit_log4k", 200_000),
    ("wire_attached_key_log4k", 16_000),
    ("wire_attached_line_log4k", 100_000),
    ("wire_delta_row", 200),
];

/// The cases whose spec is a goal not met yet: each ceiling is three times what was measured when the case came, it only goes down,
/// and it may stand above the spec until the spec is met. A case leaves this list in the change that brings its ceiling under its spec.
const UNMET: [&str; 3] = [
    "line_started_decider_1s",
    "line_started_decider_stall",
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

/// The most events the readers of the process may pass over on their way to a read, in the least of the rounds of a line on the
/// generated Log (two lines, their turns and 20 keys): a read from near the head parses a small segment, a few thousand events a round,
/// where one segment that held the whole Log made it pass tens of thousands.
const PASSED_MAX: u64 = 10_000;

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
    // the screen first, as the binary starts it: it draws while the world opens beside it, and takes the core once it is built
    let (screen, give) = yardstick::Screen::launch(&["⏎"]);
    let world = yardstick::open(project, home, claude);
    let said: Vec<&String> = world.notices.iter().filter(|n| n.contains("log") || n.contains("fold")).collect();
    assert!(said.is_empty(), "the start found something to say about the Log or the folds: {said:?}");
    yardstick::Screen::give(&give, &world);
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
/// frame (the mean of 20), the CPU of one frame while a turn waits, how many whole-Log reads the line took, the time from ⏎ to
/// the work of the line after it (the first line of a run reads what a later one does not), and how many events the readers passed
/// over on their way to where they read from, over both lines and turns. With `attached`, a client ([`Attached`]) is on the project's
/// data socket the whole round, watching the chat, the asks and what the core waits on: what it was sent comes back beside.
fn line_round(dir: &Path, template: &Path, plain: &Path, attached: bool) -> (Round, Option<Heard>) {
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(template, &p);
    yardstick::copy_dir(plain, &h);
    let claude = yardstick::claude(&yardstick::scratch(dir, "bin"), &(yardstick::turn(None) + &yardstick::turn(Some(3.0))));
    let (_, _, world, screen) = start(&p, &h, &claude);
    let client = attached.then(|| Attached::on(&world, &p, &h));
    screen.settle(SETTLE);
    screen.sink.arm(yardstick::FIRST_WORD);
    let passed = j4n_core::log::passed();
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
    let (_, _, later) = yardstick::time_line(&world, &screen, "and the server, what does it do", Duration::from_secs(60));
    std::thread::sleep(Duration::from_millis(300));
    let (cpu, frames) = (screen.cpu_ns(), screen.sink.frames());
    std::thread::sleep(Duration::from_millis(1_500));
    let drawn = screen.sink.frames() - frames;
    assert!(drawn >= 3, "a waiting turn draws its loading sign: {drawn} frames in 1.5 s");
    let wait = Duration::from_nanos((screen.cpu_ns() - cpu) / drawn as u64);
    // the second turn ends
    std::thread::sleep(Duration::from_millis(2_000));
    let passed = j4n_core::log::passed() - passed;
    stop(world, screen);
    let heard = client.map(Attached::end);
    if let Some(h) = &heard {
        assert!(h.word, "the attached client was never sent the turn's first word: {} lines", h.lines);
    }
    ((took, word, key, wait, reads, later, passed), heard)
}

/// What a round of a line took: its work, its first word, a key, a waiting frame, whole-Log reads, the next line's work, events passed.
type Round = (Duration, Duration, Duration, Duration, u64, Duration, u64);

/// What a client on the data socket was sent in a round: how many lines and bytes, how many rows of the chat came as changes, whether a
/// row of the chat said the turn's first word, and the largest row of the chat it was sent, as it was sent (in a snapshot or as a change:
/// a window that moves is sent whole, and any row of it can be the next change).
struct Heard {
    lines: usize,
    bytes: usize,
    puts: usize,
    word: bool,
    largest: Option<(usize, Row)>,
}

/// A client on the data socket, as the desktop app attaches: the project's socket served by the world as `wire.on` serves it, a
/// connection that watches the chat, the asks and what the core waits on, and a thread that reads every line as it comes (a client
/// that does not read would be given up on and sent its topics again). The client is a thread of the measured process, not another
/// process: the socket, the peer checks, the key and the feed are the real ones, but its reading of the lines (about 135 KB of JSON a
/// round) takes this process's CPU and allocator, which an app of its own would not, so an attached case is if anything slower here.
struct Attached {
    served: j4n::sock::Served,
    run: std::thread::JoinHandle<Heard>,
}

impl Attached {
    /// Attached, once the chat's snapshot has come: the snapshot is the client's start, not the round's.
    fn on(world: &j4n::wire::World, project: &Path, home: &Path) -> Attached {
        use j4n_wire::{Client, Server, Topic};
        let served = j4n::sock::serve(&world.front, home, project, None, world.you.clone()).expect("the data socket is served");
        let key = std::fs::read_to_string(&j4n::sock::files(home, project)[1]).expect("the socket's key");
        let (mut link, _) = j4n_wire::Link::connect(served.sock(), key.trim(), "bench 0.0.0").expect("the hello is answered");
        // one long bound, never a short one: a read cut off by a timeout loses the part of the line it had read
        link.wait(Some(Duration::from_secs(120))).expect("a bound on a read");
        for (id, topic) in [(1, Topic::Chat), (2, Topic::Asks), (3, Topic::Busy)] {
            link.send(&Client::Watch { id: id.into(), topic, from: None, thread: String::new(), view: String::new(), kinds: String::new(), bind: String::new(), session: String::new() }).expect("a watch is sent");
        }
        let (ready, came) = std::sync::mpsc::channel();
        let run = std::thread::spawn(move || {
            let mut heard = Heard { lines: 0, bytes: 0, puts: 0, word: false, largest: None };
            while let Ok(Some(line)) = link.take() {
                heard.lines += 1;
                heard.bytes += serde_json::to_string(&line).map_or(0, |t| t.len() + 1);
                let Server::Rows { topic: Topic::Chat, reset, rows, put, .. } = line else { continue };
                if reset {
                    let _ = ready.send(());
                }
                let says = |r: &Row| r.cells.iter().any(|c| c.text.contains(yardstick::FIRST_WORD));
                heard.word |= rows.iter().chain(&put).any(says);
                heard.puts += put.len();
                for r in rows.into_iter().chain(put) {
                    let size = serde_json::to_string(&r).map_or(0, |t| t.len());
                    if heard.largest.as_ref().is_none_or(|(n, _)| size > *n) {
                        heard.largest = Some((size, r));
                    }
                }
            }
            heard
        });
        came.recv_timeout(Duration::from_secs(30)).expect("the chat's snapshot comes to the attached client");
        Attached { served, run }
    }

    /// What the client was sent, once the world has closed: the connection ends with the core's duties, and the socket's files go.
    fn end(self) -> Heard {
        let heard = self.run.join().expect("the attached client");
        drop(self.served);
        heard
    }
}

/// The first words typed on a world opened on a copy of `template`, as a screen asks the core to complete them: the time from the window
/// to its answer, how many whole-Log reads the answer took, and how many candidates it held.
fn complete_first(dir: &Path, template: &Path, plain: &Path, claude: &str) -> (Duration, u64, usize) {
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(template, &p);
    yardstick::copy_dir(plain, &h);
    let world = yardstick::open(&p, &h, claude);
    std::thread::sleep(SETTLE);
    let mut serve = j4n_core::front::serve::Serve::new(world.front.clone());
    serve.up(Up::Watch { bind: j4n_proto::COMPLETE.into() });
    let reads = world.front.log().reads();
    let t = Instant::now();
    let (downs, _) = serve.up(Up::Window { bind: j4n_proto::COMPLETE.into(), from: 0, count: 0, sort: String::new(), find: "line look at the".into() });
    let took = t.elapsed();
    let reads = world.front.log().reads() - reads;
    let found = downs.iter().find_map(|d| match d {
        Down::Rows { bind, rows, .. } if bind == j4n_proto::COMPLETE => Some(rows.len().saturating_sub(1)),
        _ => None,
    });
    world.close();
    (took, reads, found.expect("the first window is answered"))
}

/// The chat a screen that has just come is sent, on a world opened on a copy of `template`: the time from its watch to its rows, how
/// many whole-Log reads that took, and how many rows it held.
fn chat_first(dir: &Path, template: &Path, plain: &Path, claude: &str) -> (Duration, u64, usize) {
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(template, &p);
    yardstick::copy_dir(plain, &h);
    let world = yardstick::open(&p, &h, claude);
    std::thread::sleep(SETTLE);
    let mut serve = j4n_core::front::serve::Serve::new(world.front.clone());
    let bind = j4n_core::front::page::chat(serve.thread());
    let reads = world.front.log().reads();
    let t = Instant::now();
    let (downs, _) = serve.up(Up::Watch { bind: bind.clone() });
    let took = t.elapsed();
    let reads = world.front.log().reads() - reads;
    let rows = downs.iter().find_map(|d| match d {
        Down::Rows { bind: b, rows, .. } if *b == bind => Some(rows.len()),
        _ => None,
    });
    world.close();
    (took, reads, rows.expect("the chat is sent"))
}

/// A sync of the Log and the quit, on a world opened on a copy of `template`, with a line written every millisecond from a thread of its
/// own as a turn writes them: the time of one sync alone, the longest a line waited to be written while a sync ran (of five), the time of
/// the quit (the world closed and let go), and how many fold snapshots the quit wrote.
fn sync_round(dir: &Path, template: &Path, plain: &Path, claude: &str) -> (Duration, Duration, Duration, u64) {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};
    let (p, h) = (yardstick::scratch(dir, "p"), yardstick::scratch(dir, "h"));
    yardstick::copy_dir(template, &p);
    yardstick::copy_dir(plain, &h);
    let world = yardstick::open(&p, &h, claude);
    std::thread::sleep(SETTLE);
    let log = world.front.log().clone();
    let tick = |n: u64| j4n_core::log::New::of("bench.tick", j4n_core::change::Actor::Core, serde_json::json!({ "n": n }));
    log.append(tick(0)).expect("a line is written");
    let t = Instant::now();
    log.sync();
    let alone = t.elapsed();
    let (writer, done, took) = (log.clone(), Arc::new(AtomicBool::new(false)), Arc::new(Mutex::new(Vec::<(Instant, Instant)>::new())));
    let (end, kept) = (done.clone(), took.clone());
    let lines = std::thread::spawn(move || {
        for n in 1.. {
            if end.load(Ordering::SeqCst) {
                break;
            }
            let t = Instant::now();
            writer.append(tick(n)).expect("a line is written");
            kept.lock().expect("the times").push((t, Instant::now()));
            std::thread::sleep(Duration::from_millis(1));
        }
    });
    let mut syncs = Vec::new();
    for _ in 0..5 {
        std::thread::sleep(Duration::from_millis(30));
        let t = Instant::now();
        log.sync();
        syncs.push((t, Instant::now()));
    }
    std::thread::sleep(Duration::from_millis(30));
    done.store(true, Ordering::SeqCst);
    lines.join().expect("the lines");
    // a line waited on a sync when its write and the sync overlap
    let took = took.lock().expect("the times").clone();
    let longest = took.iter().filter(|(a, b)| syncs.iter().any(|(s, e)| a < e && b > s)).map(|(a, b)| *b - *a).max().unwrap_or_default();
    log.append(tick(0)).expect("a line is written");
    drop(log);
    let written = j4n_core::fold::written();
    let t = Instant::now();
    world.close();
    drop(world);
    let quit = t.elapsed();
    (alone, longest, quit, j4n_core::fold::written() - written)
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
    let segments = std::fs::read_dir(cold.join(".j4n/log")).map_or(0, |d| d.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".jsonl")).count());
    println!("bench: the generated Log: {head} events, {} bytes in {segments} segments; the start's notices: {:?}", dir_bytes(&cold.join(".j4n/log")), world.notices);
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
    // the chat a screen is sent when it comes: what of the main frame grows with the chat's history
    let chats: Vec<_> = (0..REAL_ROUNDS).map(|_| chat_first(&dir, &warm, &plain, &claude)).collect();
    println!("bench: the chat sent to a screen that comes, on the 4k Log (time, whole-Log reads, rows): {chats:?}");
    assert!(chats.iter().all(|c| c.1 == 0), "the chat a screen is sent read the whole Log: {chats:?}");
    put("chat_first_log4k", least(&chats.iter().map(|c| c.0).collect::<Vec<_>>()));
    // a sync of the Log while lines are written, and the quit
    let syncs: Vec<_> = (0..REAL_ROUNDS).map(|_| sync_round(&dir, &warm, &plain, &claude)).collect();
    println!("bench: a sync on the 4k Log alone, the longest line written during a sync, the quit, the snapshots it wrote: {syncs:?}");
    put("append_sync_log4k", least(&syncs.iter().map(|c| c.1).collect::<Vec<_>>()));
    put("quit_log4k", least(&syncs.iter().map(|c| c.2).collect::<Vec<_>>()));

    // a line in the bound chat: nothing asked; its first word; a key; a frame while a turn waits
    // each round beside one with a client attached on the data socket, so both are taken on the same machine at the same time
    let (mut line, mut word, mut key, mut wait, mut passed) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let (mut wire_line, mut wire_key, mut largest) = (Vec::new(), Vec::new(), None::<(usize, j4n_proto::Row)>);
    for _ in 0..REAL_ROUNDS {
        let (r, _) = line_round(&dir, &warm, &plain, false);
        println!("bench: a line on the 4k Log: work {:?}, first word {:?}, key {:?}, waiting frame {:?}, whole-Log reads {}; the next line's work {:?}; events passed on the way to a read {}", r.0, r.1, r.2, r.3, r.4, r.5, r.6);
        line.push(r.0);
        word.push(r.1);
        key.push(r.2);
        wait.push(r.3);
        passed.push(r.6);
        let (r, heard) = line_round(&dir, &warm, &plain, true);
        let heard = heard.expect("what the attached client was sent");
        println!("bench: the same with a client on the data socket: work {:?}, first word {:?}, key {:?}, waiting frame {:?}, whole-Log reads {}; the next line's work {:?}; events passed on the way to a read {}; the client was sent {} lines, {} bytes, {} rows of the chat as changes", r.0, r.1, r.2, r.3, r.4, r.5, r.6, heard.lines, heard.bytes, heard.puts);
        wire_line.push(r.0);
        wire_key.push(r.2);
        if heard.largest.as_ref().map(|l| l.0) > largest.as_ref().map(|l| l.0) {
            largest = heard.largest;
        }
    }
    let fewest = passed.iter().copied().min().unwrap_or_default();
    assert!(fewest <= PASSED_MAX, "a read from near the head passed over the Log: {fewest} events in the least of the rounds {passed:?}, more than {PASSED_MAX}");
    // beside them, the same on a Log that holds the binding alone: the slope is what the 4k Log costs
    let bare = dir.join("bare");
    yardstick::write_log(&bare, false, 0);
    let (r, _) = line_round(&dir, &bare, &plain, false);
    println!("bench: beside them, a line on a Log with no history: work {:?}, first word {:?}, key {:?}, waiting frame {:?}, whole-Log reads {}; the next line's work {:?}; events passed on the way to a read {}", r.0, r.1, r.2, r.3, r.4, r.5, r.6);
    put("line_started_code_log4k", least(&line));
    put("turn_first_log4k", least(&word));
    put("key_chat_log4k", least(&key));
    put("frame_wait_chat_log4k", least(&wait));
    put("wire_attached_line_log4k", least(&wire_line));
    put("wire_attached_key_log4k", least(&wire_key));
    // the largest row of the chat a client was sent, made into the line of its change as the socket writes it
    let (size, row) = largest.expect("the attached client was sent rows of the chat");
    let delta = j4n_wire::Server::Rows { topic: j4n_wire::Topic::Chat, seq: head, reset: false, rows: Vec::new(), total: 0, from: 0, put: vec![row], drop: Vec::new(), order: None };
    let bytes = serde_json::to_string(&delta).map_or(0, |t| t.len() + 1);
    put("wire_delta_row", best(7, 1_000, || {
        let mut text = serde_json::to_string(black_box(&delta)).expect("a line");
        text.push('\n');
        black_box(text);
    }));
    println!("bench: the largest row of the chat sent: {size} bytes, {bytes} bytes as the line of its change");
    // the first words typed after a start: the core's answer to the first window of plain words
    let (mut first_words, mut first_reads) = (Vec::new(), Vec::new());
    for _ in 0..REAL_ROUNDS {
        let (took, reads, found) = complete_first(&dir, &warm, &plain, &claude);
        // the generated Log's lines all start so: the answer holds them
        assert!(found > 2, "the first window was answered with the Log's lines: {found} candidates");
        first_words.push(took);
        first_reads.push(reads);
    }
    println!("bench: the first window of plain words on the 4k Log: {first_words:?}, whole-Log reads {first_reads:?}");
    let (took, reads, _) = complete_first(&dir, &bare, &plain, &claude);
    println!("bench: beside them, the same on a Log with no history: {took:?}, whole-Log reads {reads}");
    put("complete_first_log4k", least(&first_words));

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
