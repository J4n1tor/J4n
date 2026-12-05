//! The terminal of a task (DRIVE DV2): one program on a PTY that J4n holds, its screen kept by `alacritty_terminal`'s `Term` on a read
//! thread of J4n's own, and five verbs over it (start, read, send, wait, close; the tool is `j4n-connect`'s `drivetool`).
//!
//! - **A session belongs to a task**, found by its name: it outlives a cell, a kernel restart and the doer's turn, and ends with `close`,
//!   the task's end, or [`Terms::idle`] with no verb on it. At most [`PER_TASK`] a task and [`PER_PROCESS`] in all.
//! - **The program starts with no shell in between**, behind the walls of [`wall`]: in a memory scope of its own and, where the task's
//!   place does not cut the network itself, in a network namespace with no route. No cut, no start; no scope, no start.
//! - **What leaves**: rows of text and colour runs in ANSI 16, after the Redactor; OSC 52 (the clipboard) is off in the emulator and a
//!   window title is never passed on. The program's replies to the terminal's questions (where is the cursor) are written back.
//! - **A change counter** ([`Screen::seq`]) moves with every read of the PTY that changed the screen, so a wait starts from the last screen a
//!   verb returned and nothing between two calls is lost.
//! - **The operator's own terminals** are a second [`Terms`] ([`Terms::operator`]): the task [`YOU`], the operator's shell in the operator's
//!   environment, no walls (the operator types there), no idle close, at most [`PER_YOU`]. No verb of a task reaches them: a task finds its
//!   sessions in the agents' [`Terms`] only. The data socket shows them in full colour ([`Session::value`]) and scrolls them back.

pub mod class;
pub mod keys;
pub mod marks;
pub mod wall;

use alacritty_terminal::event::{Event, EventListener};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Config, Osc52, Term, TermMode};
use alacritty_terminal::vte::ansi::{Color, NamedColor, Processor};
use j4n_core::redact::Redactor;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Sessions a task may hold, and the process.
pub const PER_TASK: usize = 4;
pub const PER_PROCESS: usize = 8;
/// The task of the operator's own terminals, and how many it holds.
pub const YOU: &str = "you";
pub const PER_YOU: usize = 6;
/// A session with no verb on it this long is closed.
pub const IDLE: Duration = Duration::from_secs(600);
/// The size of a screen when the start gives none, and the bounds of one.
pub const COLS: u16 = 80;
pub const ROWS: u16 = 24;
const MAX_COLS: u16 = 400;
const MAX_ROWS: u16 = 200;
/// The lines a main-screen session keeps above its screen (an alt-screen session keeps none).
const HISTORY: usize = 1000;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a start asks for.
#[derive(Debug, Clone, Default)]
pub struct Spec {
    pub task: String,
    pub name: String,
    pub argv: Vec<String>,
    pub cwd: PathBuf,
    pub cols: u16,
    pub rows: u16,
    /// The child's whole environment (nothing of J4n's own is passed on).
    pub env: Vec<(String, String)>,
    /// The program is a file of the task's project (its screen is then the project's words, its network being cut).
    pub project: bool,
}

/// A run of cells of one look in a row: `[from, to)` in characters, ANSI 16 colours (none: the default), dim, inverse, underline, bold.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub from: usize,
    pub to: usize,
    pub fg: Option<u8>,
    pub bg: Option<u8>,
    pub dim: bool,
    pub inv: bool,
    pub ul: bool,
    pub bold: bool,
}

impl Run {
    pub fn json(&self) -> Json {
        let mut v = json!({ "from": self.from, "to": self.to });
        if let Some(c) = self.fg {
            v["fg"] = json!(c);
        }
        if let Some(c) = self.bg {
            v["bg"] = json!(c);
        }
        for (k, on) in [("dim", self.dim), ("inv", self.inv), ("ul", self.ul), ("bold", self.bold)] {
            if on {
                v[k] = json!(true);
            }
        }
        v
    }
}

/// A cell's colour in full: an index of the 256 (the 16 named ones first), or an RGB the program set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Col {
    Idx(u8),
    Rgb(u8, u8, u8),
}

impl Col {
    /// The colour of a cell; the default colours are none.
    pub fn of(c: Color) -> Option<Col> {
        match c {
            Color::Named(n) => {
                let i = n as usize;
                match n {
                    NamedColor::Foreground | NamedColor::Background | NamedColor::Cursor | NamedColor::BrightForeground | NamedColor::DimForeground => None,
                    _ if i < 16 => Some(Col::Idx(i as u8)),
                    // the dim colours sit after the 16 and the defaults, in the same order
                    _ if (259..267).contains(&i) => Some(Col::Idx((i - 259) as u8)),
                    _ => None,
                }
            }
            Color::Indexed(i) => Some(Col::Idx(i)),
            Color::Spec(rgb) => Some(Col::Rgb(rgb.r, rgb.g, rgb.b)),
        }
    }

    /// The nearest of ANSI 16, as [`ansi16`] says it.
    pub fn ansi16(self) -> Option<u8> {
        match self {
            Col::Idx(i) => ansi16(Color::Indexed(i)),
            Col::Rgb(r, g, b) => ansi16(Color::Spec(alacritty_terminal::vte::ansi::Rgb { r, g, b })),
        }
    }

    /// An index as a number, an RGB as `#rrggbb`.
    pub fn json(self) -> Json {
        match self {
            Col::Idx(i) => json!(i),
            Col::Rgb(r, g, b) => json!(format!("#{r:02x}{g:02x}{b:02x}")),
        }
    }
}

/// A run in full colour, with italics: what the data socket shows of a screen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Full {
    pub from: usize,
    pub to: usize,
    pub fg: Option<Col>,
    pub bg: Option<Col>,
    pub dim: bool,
    pub inv: bool,
    pub ul: bool,
    pub bold: bool,
    pub italic: bool,
}

impl Full {
    fn look(&self) -> (Option<Col>, Option<Col>, bool, bool, bool, bool, bool) {
        (self.fg, self.bg, self.dim, self.inv, self.ul, self.bold, self.italic)
    }

    fn says(&self) -> bool {
        self.fg.is_some() || self.bg.is_some() || self.dim || self.inv || self.ul || self.bold || self.italic
    }

    pub fn json(&self) -> Json {
        let mut v = json!({ "from": self.from, "to": self.to });
        if let Some(c) = self.fg {
            v["fg"] = c.json();
        }
        if let Some(c) = self.bg {
            v["bg"] = c.json();
        }
        for (k, on) in [("dim", self.dim), ("inv", self.inv), ("ul", self.ul), ("bold", self.bold), ("it", self.italic)] {
            if on {
                v[k] = json!(true);
            }
        }
        v
    }
}

/// Runs in full colour as ANSI 16 runs: what a task's verbs read. Runs that look the same once cut to 16 are one run.
fn cut16(full: &[Full]) -> Vec<Run> {
    let mut out: Vec<Run> = Vec::new();
    for f in full {
        let r = Run { from: f.from, to: f.to, fg: f.fg.and_then(Col::ansi16), bg: f.bg.and_then(Col::ansi16), dim: f.dim, inv: f.inv, ul: f.ul, bold: f.bold };
        if !(r.fg.is_some() || r.bg.is_some() || r.dim || r.inv || r.ul || r.bold) {
            continue;
        }
        match out.last_mut() {
            Some(l) if l.to == r.from && (l.fg, l.bg, l.dim, l.inv, l.ul, l.bold) == (r.fg, r.bg, r.dim, r.inv, r.ul, r.bold) => l.to = r.to,
            _ => out.push(r),
        }
    }
    out
}

/// The screen as it leaves the core: redacted rows, their runs, the cursor and the modes.
#[derive(Debug, Clone, Default)]
pub struct Screen {
    pub rows: Vec<String>,
    pub runs: Vec<Vec<Run>>,
    /// The same runs in full colour.
    pub full: Vec<Vec<Full>>,
    /// How far the view is scrolled back, and the lines kept above the screen.
    pub offset: usize,
    pub history: usize,
    /// The program asked for bracketed paste.
    pub paste: bool,
    /// Row and column.
    pub cursor: (usize, usize),
    /// The program shows its cursor (a game hides it).
    pub cursor_on: bool,
    pub alt: bool,
    pub cols: u16,
    pub lines: u16,
    /// The program's exit code once it ended (`-1`: by a signal).
    pub exited: Option<i32>,
    pub seq: u64,
}

impl Screen {
    pub fn json(&self, cells: bool) -> Json {
        let mut v = json!({ "rows": self.rows, "cursor": [self.cursor.0, self.cursor.1], "cursor_on": self.cursor_on, "alt": self.alt, "size": [self.cols, self.lines], "exited": self.exited.is_some(), "seq": self.seq });
        if let Some(c) = self.exited {
            v["exit"] = json!(c);
        }
        if cells {
            v["runs"] = Json::Array(self.runs.iter().map(|r| Json::Array(r.iter().map(Run::json).collect())).collect());
        }
        v
    }
}

struct Size(usize, usize);

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.1
    }
    fn screen_lines(&self) -> usize {
        self.1
    }
    fn columns(&self) -> usize {
        self.0
    }
}

/// Where the emulator's events go: the program's replies (to be written back) and nothing else. A title, a clipboard store or load,
/// a colour or size question are dropped here, so none of them leaves the core.
#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<String>>>);

impl EventListener for Sink {
    fn send_event(&self, event: Event) {
        if let Event::PtyWrite(s) = event {
            lock(&self.0).push(s);
        }
    }
}

struct Emu {
    term: Term<Sink>,
    parser: Processor,
    marks: marks::Marks,
}

/// The last move a send made, for the `term` topic's strip: who chose it and how.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Move {
    pub key: String,
    pub by: String,
    pub p: Option<f64>,
    pub ms: u64,
    /// Sends so far, by who chose them.
    pub counts: std::collections::BTreeMap<String, u64>,
}

/// One program on a PTY.
pub struct Session {
    pub task: String,
    pub name: String,
    pub argv: Vec<String>,
    /// The argv that ran (the walls around the program).
    pub launched: Vec<String>,
    pub project: bool,
    pub pid: i32,
    master: Mutex<File>,
    emu: Mutex<Emu>,
    sink: Sink,
    seq: Mutex<u64>,
    changed: Condvar,
    exit: Mutex<Option<i32>>,
    last: Mutex<Instant>,
    /// The change counter of the last screen a verb returned: a wait for a change starts here.
    seen: AtomicU64,
    closed: AtomicBool,
    red: Redactor,
    pub last_move: Mutex<Option<Move>>,
    /// The change counter at the last pick, and how many picks in a row found it unchanged (the stall rule).
    pub stall: Mutex<(u64, u32)>,
    /// Bumped when the operator types: a wait in flight ends with `interrupted_by_user`, and code sends no more moves.
    pub typed: AtomicU64,
    /// The order of the starts in this process: the `term` topic follows the newest.
    pub born: u64,
    /// How the app draws it: `raw`, `blocks` or `compact` (the last two need the shell's marks).
    look: Mutex<String>,
    /// A view a task made for the operator ([`Terms::view`]): its program runs walled.
    pub view: AtomicBool,
}

/// ANSI 16 of a colour: named colours as they are, the 256-colour cube and RGB to the nearest; the default colours are none.
pub fn ansi16(c: Color) -> Option<u8> {
    const BASE: [(u8, u8, u8); 16] = [(0, 0, 0), (205, 0, 0), (0, 205, 0), (205, 205, 0), (0, 0, 238), (205, 0, 205), (0, 205, 205), (229, 229, 229), (127, 127, 127), (255, 0, 0), (0, 255, 0), (255, 255, 0), (92, 92, 255), (255, 0, 255), (0, 255, 255), (255, 255, 255)];
    let near = |r: u8, g: u8, b: u8| -> u8 {
        let d = |&(x, y, z): &(u8, u8, u8)| (i32::from(x) - i32::from(r)).pow(2) + (i32::from(y) - i32::from(g)).pow(2) + (i32::from(z) - i32::from(b)).pow(2);
        (0..16).min_by_key(|i| d(&BASE[*i])).unwrap_or(7) as u8
    };
    match c {
        Color::Named(n) => {
            let i = n as usize;
            match n {
                NamedColor::Foreground | NamedColor::Background | NamedColor::Cursor | NamedColor::BrightForeground | NamedColor::DimForeground => None,
                _ if i < 16 => Some(i as u8),
                // the dim colours sit after the 16 and the defaults, in the same order
                _ if (259..267).contains(&i) => Some((i - 259) as u8),
                _ => None,
            }
        }
        Color::Indexed(i) if i < 16 => Some(i),
        Color::Indexed(i) if i >= 232 => {
            let v = 8 + 10 * (i - 232);
            Some(near(v, v, v))
        }
        Color::Indexed(i) => {
            let k = i - 16;
            let step = |x: u8| if x == 0 { 0 } else { 55 + 40 * x };
            Some(near(step(k / 36), step((k / 6) % 6), step(k % 6)))
        }
        Color::Spec(rgb) => Some(near(rgb.r, rgb.g, rgb.b)),
    }
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Session").field("task", &self.task).field("name", &self.name).field("argv", &self.argv).field("pid", &self.pid).finish()
    }
}

impl Session {
    /// The operator's keys (the `term` topic's `term.input`): written as typed, not gated, and they take the keys from code.
    pub fn type_in(&self, bytes: &[u8]) -> Result<(), String> {
        self.typed.fetch_add(1, Ordering::SeqCst);
        {
            let mut lm = lock(&self.last_move);
            let mut counts = lm.take().map(|m| m.counts).unwrap_or_default();
            *counts.entry("you".into()).or_insert(0) += 1;
            *lm = Some(Move { key: String::new(), by: "you".into(), counts, ..Move::default() });
        }
        self.changed.notify_all();
        // a key typed while the view is scrolled back brings it to the program's screen, as in any terminal
        self.scroll(0);
        self.write(bytes)
    }

    /// Scroll the view back `lines` (forward when negative); 0 brings it to the program's screen.
    pub fn scroll(&self, lines: i32) {
        use alacritty_terminal::grid::Scroll;
        let moved = {
            let mut emu = lock(&self.emu);
            let before = emu.term.grid().display_offset();
            emu.term.scroll_display(if lines == 0 { Scroll::Bottom } else { Scroll::Delta(lines) });
            emu.term.grid().display_offset() != before
        };
        if moved {
            *lock(&self.seq) += 1;
            self.changed.notify_all();
        }
    }

    /// What a picker calls the session: its program with its arguments, a shell by its name alone.
    pub fn title(&self) -> String {
        let prog = self.argv.first().map(|p| p.rsplit('/').next().unwrap_or(p).to_string()).unwrap_or_default();
        // a question J4n opened as a form: its spec is no title
        if prog == "j4n" && self.argv.get(1).is_some_and(|w| w == "form") {
            return "j4n form".into();
        }
        if matches!(prog.as_str(), "sh" | "bash" | "zsh" | "fish" | "dash" | "ksh" | "nu") {
            // a command line run through the shell ([`Terms::run`]) is called by its line
            return match self.argv.get(1..3) {
                Some([c, line]) if c == "-c" => line.clone(),
                _ => prog,
            };
        }
        std::iter::once(prog).chain(self.argv.iter().skip(1).cloned()).collect::<Vec<_>>().join(" ")
    }

    /// Draw it as `raw`, `blocks` or `compact`.
    pub fn set_look(&self, look: &str) -> Result<(), String> {
        if !matches!(look, "raw" | "blocks" | "compact") {
            return Err(format!("`{look}` is no look of a terminal: raw, blocks or compact"));
        }
        *lock(&self.look) = look.to_string();
        *lock(&self.seq) += 1;
        self.changed.notify_all();
        Ok(())
    }

    /// Whether the operator typed into this session: code's sends are refused from then on.
    pub fn taken(&self) -> bool {
        self.typed.load(Ordering::SeqCst) > 0
    }

    /// The `term` topic's value: the screen with its runs, who drives and the last move.
    pub fn value(&self) -> Json {
        let sc = self.screen();
        let mut v = sc.json(false);
        v["runs"] = Json::Array(sc.full.iter().map(|r| Json::Array(r.iter().map(Full::json).collect())).collect());
        v["offset"] = json!(sc.offset);
        v["history"] = json!(sc.history);
        v["paste"] = json!(sc.paste);
        v["task"] = json!(self.task);
        v["session"] = json!(self.name);
        let look = lock(&self.look).clone();
        // the blocks go only to a client that draws them: the value is sent again at each change of the screen
        let marks = {
            let emu = lock(&self.emu);
            emu.marks.json(&emu.term, look != "raw")
        };
        if let (Some(o), Json::Object(m)) = (v.as_object_mut(), marks) {
            o.extend(m);
        }
        v["look"] = json!(look);
        // the argv as the screen is: after the Redactor, since a client of the socket shows it
        v["argv"] = json!(self.argv.iter().map(|w| self.red.scrub(w)).collect::<Vec<_>>());
        let lm = lock(&self.last_move).clone();
        v["driver"] = json!(if self.taken() { "you".to_string() } else { lm.as_ref().map_or_else(String::new, |m| m.by.clone()) });
        if let Some(m) = lm {
            v["last_move"] = json!({ "key": m.key, "by": m.by, "p": m.p, "ms": m.ms, "counts": m.counts });
        }
        v
    }

    pub fn key(task: &str, name: &str) -> String {
        format!("{task}/{name}")
    }

    /// The screen now.
    pub fn screen(&self) -> Screen {
        let seq = *lock(&self.seq);
        let emu = lock(&self.emu);
        let term = &emu.term;
        let (cols, lines) = (term.columns(), term.screen_lines());
        let grid = term.grid();
        let mut texts: Vec<String> = Vec::with_capacity(lines);
        let mut runs: Vec<Vec<Full>> = Vec::with_capacity(lines);
        let mut wraps: Vec<bool> = Vec::with_capacity(lines);
        let offset = grid.display_offset();
        for l in 0..lines {
            let row = &grid[Line(l as i32 - offset as i32)];
            let mut text = String::with_capacity(cols);
            let mut rr: Vec<Full> = Vec::new();
            let mut at = 0usize;
            for c in 0..cols {
                let cell = &row[Column(c)];
                if cell.flags.contains(Flags::WIDE_CHAR_SPACER) || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
                    continue;
                }
                let ch = if cell.flags.contains(Flags::HIDDEN) { ' ' } else { cell.c };
                text.push(ch);
                let look = Full {
                    from: at,
                    to: at + 1,
                    fg: Col::of(cell.fg),
                    bg: Col::of(cell.bg),
                    dim: cell.flags.intersects(Flags::DIM),
                    inv: cell.flags.contains(Flags::INVERSE),
                    ul: cell.flags.intersects(Flags::ALL_UNDERLINES),
                    bold: cell.flags.contains(Flags::BOLD),
                    italic: cell.flags.contains(Flags::ITALIC),
                };
                match rr.last_mut() {
                    Some(r) if r.to == at && r.look() == look.look() => r.to += 1,
                    _ => rr.push(look),
                }
                at += 1;
            }
            wraps.push(row[Column(cols - 1)].flags.contains(Flags::WRAPLINE));
            texts.push(text);
            runs.push(rr);
        }
        // the Redactor reads a line the program wrote, so rows the terminal wrapped are read joined: a key cut by the edge is still a key
        let mut rows: Vec<String> = texts.iter().map(|t| t.trim_end().to_string()).collect();
        let mut l = 0;
        while l < lines {
            let mut end = l;
            while end + 1 < lines && wraps[end] {
                end += 1;
            }
            let joined: String = (l..=end).map(|i| if i < end { texts[i].clone() } else { rows[i].clone() }).collect();
            let scrubbed = self.red.scrub(&joined);
            if scrubbed != joined {
                // the rows the Redactor changed lose their runs: they no longer line up
                let chars: Vec<char> = scrubbed.chars().collect();
                for (k, i) in (l..=end).enumerate() {
                    let piece: String = if i == end { chars.iter().skip(k * cols).collect() } else { chars.iter().skip(k * cols).take(cols).collect() };
                    rows[i] = piece.trim_end().to_string();
                    runs[i].clear();
                }
            }
            l = end + 1;
        }
        for (i, rr) in runs.iter_mut().enumerate() {
            let n = rows[i].chars().count();
            // a run past the text that only colours letters says nothing
            for r in rr.iter_mut() {
                if r.bg.is_none() && !r.inv {
                    r.to = r.to.min(n);
                }
            }
            rr.retain(|r| r.to > r.from && r.says());
        }
        let point = grid.cursor.point;
        let alt = term.mode().contains(TermMode::ALT_SCREEN);
        // scrolled back, the cursor moves down with its line, and off the screen it is not shown
        let at = point.line.0.max(0) as usize + offset;
        let cursor_on = term.mode().contains(TermMode::SHOW_CURSOR) && at < lines;
        let (history, paste) = (grid.history_size(), term.mode().contains(TermMode::BRACKETED_PASTE));
        drop(emu);
        let cut: Vec<Vec<Run>> = runs.iter().map(|r| cut16(r)).collect();
        Screen { rows, runs: cut, full: runs, offset, history, paste, cursor: (at.min(lines.saturating_sub(1)), point.column.0), cursor_on, alt, cols: cols as u16, lines: lines as u16, exited: *lock(&self.exit), seq }
    }

    /// Whether the program reads arrows as an application's (`ESC O A`).
    pub fn app_cursor(&self) -> bool {
        lock(&self.emu).term.mode().contains(TermMode::APP_CURSOR)
    }

    pub fn exited(&self) -> Option<i32> {
        *lock(&self.exit)
    }

    pub fn idle_for(&self) -> Duration {
        lock(&self.last).elapsed()
    }

    fn touch(&self) {
        *lock(&self.last) = Instant::now();
    }

    /// The change counter now.
    pub fn seq(&self) -> u64 {
        *lock(&self.seq)
    }

    /// Note that a verb returned this screen: a wait for a change starts from it.
    pub fn saw(&self, s: &Screen) {
        self.seen.fetch_max(s.seq, Ordering::SeqCst);
    }

    /// Write bytes to the program.
    pub fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.touch();
        if self.exited().is_some() {
            return Err("the program has ended; nothing was sent".into());
        }
        let mut m = lock(&self.master);
        m.write_all(bytes).and_then(|()| m.flush()).map_err(|e| format!("the keys could not be written: {e}"))
    }

    /// Wait until the screen changed past the last one a verb returned, it holds a text, it stayed still for a while, or the program
    /// ended; at most `timeout`. The screen, and `met`, `exited`, `timeout` or `interrupted_by_user` (the operator typed meanwhile).
    pub fn wait(&self, until: &Until, timeout: Duration) -> (Screen, &'static str) {
        self.touch();
        let start = Instant::now();
        let typed0 = self.typed.load(Ordering::SeqCst);
        let from = self.seen.load(Ordering::SeqCst);
        let mut last_change = (self.seq(), Instant::now());
        loop {
            if self.typed.load(Ordering::SeqCst) != typed0 {
                let s = self.screen();
                self.saw(&s);
                return (s, "interrupted_by_user");
            }
            let seq = self.seq();
            if seq != last_change.0 {
                last_change = (seq, Instant::now());
            }
            let met = match until {
                Until::Change => seq > from,
                Until::Exit => self.exited().is_some(),
                Until::Idle(d) => last_change.1.elapsed() >= *d,
                Until::Text(re) => self.screen().rows.iter().any(|r| re.is_match(r)),
            };
            if met || self.exited().is_some() {
                let s = self.screen();
                self.saw(&s);
                return (s, if met { "met" } else { "exited" });
            }
            let left = timeout.saturating_sub(start.elapsed());
            if left.is_zero() {
                let s = self.screen();
                self.saw(&s);
                return (s, "timeout");
            }
            let g = lock(&self.seq);
            drop(self.changed.wait_timeout(g, left.min(Duration::from_millis(25))));
        }
    }

    /// Resize the screen and the PTY (the program gets `SIGWINCH`, behind a wall that gave it a session of its own too).
    pub fn resize(&self, cols: u16, rows: u16) {
        let (cols, rows) = (cols.clamp(10, MAX_COLS), rows.clamp(3, MAX_ROWS));
        set_size(lock(&self.master).as_raw_fd(), cols, rows);
        if self.pid > 0 && self.exited().is_none() {
            for p in left_session(self.pid) {
                // SAFETY: a signal whose default is to be ignored, to a process this session started (a descendant of its child)
                unsafe {
                    libc::kill(p, libc::SIGWINCH);
                }
            }
        }
        lock(&self.emu).term.resize(Size(cols as usize, rows as usize));
        *lock(&self.seq) += 1;
        self.changed.notify_all();
    }

    /// End the program: its whole process group, gently first.
    pub fn kill(&self) {
        self.closed.store(true, Ordering::SeqCst);
        if self.pid > 0 && self.exited().is_none() {
            // SAFETY: a signal to the session's own process group, which this session started as its leader
            unsafe {
                libc::kill(-self.pid, libc::SIGHUP);
            }
            let end = Instant::now() + Duration::from_millis(300);
            while self.exited().is_none() && Instant::now() < end {
                std::thread::sleep(Duration::from_millis(10));
            }
            if self.exited().is_none() {
                // SAFETY: as above
                unsafe {
                    libc::kill(-self.pid, libc::SIGKILL);
                }
            }
        }
    }
}

/// What a wait waits for.
pub enum Until {
    Change,
    Idle(Duration),
    Text(regex::Regex),
    Exit,
}

impl Until {
    /// `change`, `exit`, `idle(ms)` or `text(re)`.
    pub fn parse(word: &str) -> Result<Until, String> {
        let w = word.trim();
        match w {
            "change" => Ok(Until::Change),
            "exit" => Ok(Until::Exit),
            _ if w.starts_with("idle(") && w.ends_with(')') => w[5..w.len() - 1].trim().parse::<u64>().map(|ms| Until::Idle(Duration::from_millis(ms.min(60_000)))).map_err(|_| "idle takes milliseconds: idle(300)".into()),
            _ if w.starts_with("text(") && w.ends_with(')') => regex::Regex::new(&w[5..w.len() - 1]).map(Until::Text).map_err(|e| format!("the text pattern is not a regex: {e}")),
            _ => Err("until is change, idle(ms), text(re) or exit".into()),
        }
    }
}

/// The operator's environment for a terminal of theirs: J4n's own, with the terminal's names set and no task's mark.
fn their_env() -> Vec<(String, String)> {
    let mut env: Vec<(String, String)> = std::env::vars().filter(|(k, _)| !matches!(k.as_str(), "TERM" | "COLORTERM" | "COLUMNS" | "LINES" | "J4N_IN_TASK")).collect();
    env.extend([("TERM".to_string(), "xterm-256color".to_string()), ("COLORTERM".to_string(), "truecolor".to_string())]);
    env
}

/// The processes under `leader` (the child, which leads the PTY's session) that are in another session: a wall that starts its program
/// in a session of its own (bwrap `--new-session`, against a typed-in command) leaves it no controlling terminal, so the kernel's
/// `SIGWINCH`, which goes to the PTY's foreground group, never reaches it. Read from `/proc` (`pid (comm) state ppid pgrp session …`).
fn left_session(leader: i32) -> Vec<i32> {
    let procs: Vec<(i32, i32, i32)> = std::fs::read_dir("/proc")
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let pid: i32 = e.file_name().to_str()?.parse().ok()?;
            let stat = std::fs::read_to_string(e.path().join("stat")).ok()?;
            let mut f = stat.get(stat.rfind(')')? + 2..)?.split_whitespace().skip(1);
            let ppid = f.next()?.parse().ok()?;
            let sid = f.nth(1)?.parse().ok()?;
            Some((pid, ppid, sid))
        })
        .collect();
    let mut below = vec![leader];
    let mut i = 0;
    while i < below.len() {
        let parent = below[i];
        below.extend(procs.iter().filter(|(p, pp, _)| *pp == parent && !below.contains(p)).map(|(p, ..)| *p).collect::<Vec<_>>());
        i += 1;
    }
    procs.iter().filter(|(p, _, sid)| *p != leader && *sid != leader && below.contains(p)).map(|(p, ..)| *p).collect()
}

fn set_size(fd: i32, cols: u16, rows: u16) {
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: TIOCSWINSZ with a valid winsize on a PTY descriptor this session owns
    unsafe {
        libc::ioctl(fd, libc::TIOCSWINSZ, &ws);
    }
}

/// The sessions of every task of this process.
pub struct Terms {
    sessions: Mutex<HashMap<String, Arc<Session>>>,
    pub idle: Duration,
    /// How many sessions a task may hold, and all of them; whether idle ones are closed.
    per_task: usize,
    cap: usize,
    reaps: bool,
    /// The walls a start puts around a program (the scope's tool may be left out in tests).
    pub walls: wall::Walls,
    red: Redactor,
    reaper: std::sync::Once,
    /// The size the app's pane last gave a session: a new one starts at it, so a program draws once for the pane it is shown in.
    pane: Mutex<(u16, u16)>,
    /// Where the rc files that add the prompt marks to an operator's shell are written; none: the shell starts without them.
    rc: Mutex<Option<PathBuf>>,
}

impl Terms {
    pub fn new(walls: wall::Walls, red: Redactor, idle: Duration) -> Arc<Terms> {
        Arc::new(Terms { sessions: Mutex::default(), idle, walls, red, reaper: std::sync::Once::new(), per_task: PER_TASK, cap: PER_PROCESS, reaps: true, pane: Mutex::default(), rc: Mutex::default() })
    }

    /// The operator's own terminals: the task [`YOU`], at most [`PER_YOU`], none closed for being idle, started with no walls by
    /// [`Terms::open`]. Apart from the agents' sessions: a task's verbs never see them.
    pub fn operator(red: Redactor) -> Arc<Terms> {
        let walls = wall::Walls { mem: None, path: None, manager: Vec::new() };
        Arc::new(Terms { sessions: Mutex::default(), idle: Duration::MAX, walls, red, reaper: std::sync::Once::new(), per_task: PER_YOU, cap: PER_YOU, reaps: false, pane: Mutex::default(), rc: Mutex::default() })
    }

    /// The folder the rc files of the operator's shells are written to: from then on a bash or a zsh started with no program speaks the
    /// prompt marks, so the app can draw it as blocks.
    pub fn marks_in(&self, dir: PathBuf) {
        *lock(&self.rc) = Some(dir);
    }

    /// The operator's login shell (`$SHELL`), with the prompt marks where it is a bash or a zsh and the rc folder is set: bash reads the
    /// J4n rc (the login files, then the marks) in place of its own, zsh starts from a `ZDOTDIR` of J4n's that hands it back.
    fn shell(&self, env: &mut Vec<(String, String)>) -> Vec<String> {
        let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
        let login = vec![shell.clone(), "-l".into()];
        let Some(dir) = lock(&self.rc).clone() else { return login };
        let write = |name: &str, text: &str| std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(dir.join(name), text)).is_ok();
        match shell.rsplit('/').next().unwrap_or_default() {
            "bash" if write("bashrc", marks::BASHRC) => vec![shell, "--rcfile".into(), dir.join("bashrc").display().to_string(), "-i".into()],
            "zsh" if marks::zsh().iter().all(|(name, text)| write(&format!("zsh/{name}"), text)) => {
                let theirs = env.iter().find(|(k, _)| k == "ZDOTDIR").map(|(_, v)| v.clone());
                env.retain(|(k, _)| k != "ZDOTDIR");
                env.push(("ZDOTDIR".into(), dir.join("zsh").display().to_string()));
                env.extend(theirs.map(|v| ("J4N_ZDOTDIR".to_string(), v)));
                login
            }
            _ => login,
        }
    }

    /// Start a terminal of the operator's: `argv` (none: the operator's login shell, with the prompt marks where it can have them) in
    /// `cwd`, in the operator's own environment with the terminal's names set, as the lowest free name `1`…`6`.
    pub fn open(self: &Arc<Self>, argv: Vec<String>, cwd: PathBuf, cols: u16, rows: u16) -> Result<Arc<Session>, String> {
        let mut env = their_env();
        let argv = if argv.iter().all(|w| w.trim().is_empty()) { self.shell(&mut env) } else { argv };
        self.place(argv.clone(), argv, cwd, (cols, rows), env)
    }

    /// Start a view a task made for the operator in a terminal of the operator's: `argv` as the picker names it, `launched` as the task's
    /// walls made it, in `env` (the task's, not the operator's).
    pub fn view(self: &Arc<Self>, argv: Vec<String>, launched: Vec<String>, cwd: PathBuf, env: Vec<(String, String)>) -> Result<Arc<Session>, String> {
        let s = self.place(argv, launched, cwd, (0, 0), env)?;
        s.view.store(true, Ordering::SeqCst);
        Ok(s)
    }

    fn place(self: &Arc<Self>, argv: Vec<String>, launched: Vec<String>, cwd: PathBuf, (cols, rows): (u16, u16), env: Vec<(String, String)>) -> Result<Arc<Session>, String> {
        if !cwd.is_dir() {
            return Err(format!("{} is not a folder", cwd.display()));
        }
        let name = {
            let m = lock(&self.sessions);
            (1..=self.per_task).map(|n| n.to_string()).find(|n| m.get(&Session::key(YOU, n)).is_none_or(|s| s.exited().is_some()))
        };
        let name = name.ok_or_else(|| format!("at most {} terminals are open at once; close one first", self.per_task))?;
        // an ended terminal of that name gives its place to the new one
        self.close(YOU, &name);
        let (cols, rows) = if cols == 0 || rows == 0 { *lock(&self.pane) } else { (cols, rows) };
        let spec = Spec { task: YOU.into(), name, argv, cwd, cols, rows, env, project: false };
        self.start(&spec, launched).map(|(s, _)| s)
    }

    /// Start the command line `line` in a terminal of the operator's, through their shell (`$SHELL -c`), in `cwd`: the line runs as it
    /// was written, its quotes, pipes and `&&` as the shell reads them.
    pub fn run(self: &Arc<Self>, line: &str, cwd: PathBuf) -> Result<Arc<Session>, String> {
        self.run_walled(line, cwd, &|argv| Ok((argv, Vec::new())))
    }

    /// [`Terms::run`] behind walls: `wall` makes the argv that starts `$SHELL -c LINE` (a task's place puts it in the task's box) and
    /// names it sets besides, or says why it cannot start. The operator's environment, as `run`'s.
    pub fn run_walled(self: &Arc<Self>, line: &str, cwd: PathBuf, wall: &Wall<'_>) -> Result<Arc<Session>, String> {
        if line.trim().is_empty() {
            return Err("no command line to run".into());
        }
        let shell = std::env::var("SHELL").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| "/bin/sh".into());
        let argv = vec![shell, "-c".into(), line.trim().to_string()];
        let (launched, set) = wall(argv.clone())?;
        let mut env = their_env();
        env.retain(|(k, _)| !set.iter().any(|(s, _)| s == k));
        env.extend(set);
        self.place(argv, launched, cwd, (0, 0), env)
    }

    /// The app's pane is `cols` × `rows` now: the size a new session starts at.
    pub fn sized(&self, cols: u16, rows: u16) {
        *lock(&self.pane) = (cols, rows);
    }

    /// Every session with what a picker shows of it: `you/1`, the task, the name, the title, `you` or `agent`, and whether its
    /// program runs.
    pub fn list(&self) -> Vec<Json> {
        let mut v = self.all();
        v.sort_by_key(|s| s.born);
        v.iter()
            .map(|s| json!({ "id": Session::key(&s.task, &s.name), "task": s.task, "session": s.name, "title": s.red.scrub(&s.title()), "kind": if s.view.load(Ordering::SeqCst) { "view" } else if s.task == YOU { "you" } else { "agent" }, "alive": s.exited().is_none() }))
            .collect()
    }

    pub fn get(&self, task: &str, name: &str) -> Option<Arc<Session>> {
        lock(&self.sessions).get(&Session::key(task, name)).cloned()
    }

    /// Every live session, by task and name.
    pub fn all(&self) -> Vec<Arc<Session>> {
        let mut v: Vec<Arc<Session>> = lock(&self.sessions).values().cloned().collect();
        v.sort_by(|a, b| (a.task.as_str(), a.name.as_str()).cmp(&(b.task.as_str(), b.name.as_str())));
        v
    }

    /// The session started last that is still held: the one the `term` topic shows.
    pub fn newest(&self) -> Option<Arc<Session>> {
        lock(&self.sessions).values().max_by_key(|s| s.born).cloned()
    }

    /// The sessions of `task`.
    pub fn of(&self, task: &str) -> Vec<Arc<Session>> {
        self.all().into_iter().filter(|s| s.task == task).collect()
    }

    /// Close `task`'s session `name`.
    pub fn close(&self, task: &str, name: &str) -> bool {
        let s = lock(&self.sessions).remove(&Session::key(task, name));
        s.map(|s| s.kill()).is_some()
    }

    fn take_where(&self, pick: impl Fn(&Session) -> bool) -> Vec<Arc<Session>> {
        let mut m = lock(&self.sessions);
        let keys: Vec<String> = m.iter().filter(|(_, s)| pick(s)).map(|(k, _)| k.clone()).collect();
        keys.iter().filter_map(|k| m.remove(k)).collect()
    }

    /// Close every session of `task` (its end).
    pub fn end(&self, task: &str) {
        self.take_where(|s| s.task == task).iter().for_each(|s| s.kill());
    }

    /// Close the sessions idle past [`Terms::idle`].
    pub fn reap(&self) {
        self.take_where(|s| s.idle_for() >= self.idle).iter().for_each(|s| s.kill());
    }

    fn reap_on(self: &Arc<Self>) {
        let weak = Arc::downgrade(self);
        self.reaper.call_once(|| {
            std::thread::spawn(move || {
                while let Some(t) = weak.upgrade() {
                    t.reap();
                    let every = (t.idle / 4).clamp(Duration::from_millis(50), Duration::from_secs(30));
                    drop(t);
                    std::thread::sleep(every);
                }
            });
        });
    }

    /// Start `spec` on a PTY as `launched` (the argv the walls made: [`wall::Walls::argv`]). A live session of the same name in the task
    /// with the same argv is returned as it is (`true`: resumed); with another argv the start is refused.
    pub fn start(self: &Arc<Self>, spec: &Spec, launched: Vec<String>) -> Result<(Arc<Session>, bool), String> {
        if self.reaps {
            self.reap_on();
        }
        let key = Session::key(&spec.task, &spec.name);
        let mut m = lock(&self.sessions);
        if let Some(s) = m.get(&key) {
            if s.argv != spec.argv {
                return Err(format!("the name `{}` holds another program; close it first or start under another name", spec.name));
            }
            if s.exited().is_none() {
                s.touch();
                return Ok((s.clone(), true));
            }
        }
        // an ended program under the same name and argv: a new start replaces it
        if let Some(old) = m.remove(&key) {
            old.kill();
        }
        if m.values().filter(|s| s.task == spec.task).count() >= self.per_task {
            return Err(format!("a task holds at most {} terminal sessions; close one first", self.per_task));
        }
        if m.len() >= self.cap {
            return Err(format!("J4n holds at most {} terminal sessions at once; close one first", self.cap));
        }
        let (spec2, red) = (spec.clone(), self.red.clone());
        let s = on_spawner(move || spawn(&spec2, launched, red))?;
        m.insert(key, s.clone());
        Ok((s, false))
    }
}

impl Drop for Terms {
    fn drop(&mut self) {
        for s in lock(&self.sessions).drain().map(|(_, s)| s) {
            s.kill();
        }
    }
}

static BORN: AtomicU64 = AtomicU64::new(1);

type Job = Box<dyn FnOnce() + Send>;

/// Run `f` on the one thread that starts every PTY child, and wait for it. The net cut's `--die-with-parent` ends the child when the
/// *thread* that forked it ends (Linux's parent-death signal follows the thread), and the verbs run on short-lived threads of the
/// bridge: started there, a program would die with the call that started it.
fn on_spawner<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> T {
    static SPAWNER: std::sync::OnceLock<Mutex<std::sync::mpsc::Sender<Job>>> = std::sync::OnceLock::new();
    let tx = SPAWNER.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new().name("j4n-term-spawn".into()).spawn(move || rx.into_iter().for_each(|job| job())).expect("a thread for the terminal's children");
        Mutex::new(tx)
    });
    let (back, got) = std::sync::mpsc::sync_channel(1);
    let job: Job = Box::new(move || drop(back.send(f())));
    lock(tx).send(job).expect("the spawner thread lives as long as the process");
    got.recv().expect("the spawner answers every job")
}

fn spawn(spec: &Spec, launched: Vec<String>, red: Redactor) -> Result<Arc<Session>, String> {
    let (cols, rows) = (if spec.cols == 0 { COLS } else { spec.cols.clamp(10, MAX_COLS) }, if spec.rows == 0 { ROWS } else { spec.rows.clamp(3, MAX_ROWS) });
    let (mut master, mut slave) = (-1, -1);
    let ws = libc::winsize { ws_row: rows, ws_col: cols, ws_xpixel: 0, ws_ypixel: 0 };
    // SAFETY: openpty fills two descriptors it opens; the name and termios are left out
    let r = unsafe { libc::openpty(&mut master, &mut slave, std::ptr::null_mut(), std::ptr::null(), &ws) };
    if r != 0 {
        return Err(format!("no PTY could be opened: {}", std::io::Error::last_os_error()));
    }
    // SAFETY: both descriptors were just opened by openpty and are owned here alone
    let (master, slave) = unsafe { (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave)) };
    // SAFETY: FD_CLOEXEC on the master, so no child keeps it open
    unsafe {
        libc::fcntl(master.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC);
    }
    let (prog, args) = launched.split_first().ok_or("nothing to start")?;
    // nothing of J4n's environment is handed on: the child's is only what the spec lists
    let mut cmd = { let mut c = Command::new(prog); c.env_clear(); c };
    cmd.args(args).current_dir(&spec.cwd).envs(spec.env.iter().cloned());
    let io = |fd: &OwnedFd| fd.try_clone().map(Stdio::from).map_err(|e| format!("the PTY could not be shared: {e}"));
    cmd.stdin(io(&slave)?).stdout(io(&slave)?).stderr(io(&slave)?);
    // SAFETY: only async-signal-safe calls between fork and exec: a new session, and the PTY (fd 0) as its controlling terminal
    unsafe {
        cmd.pre_exec(|| {
            if libc::setsid() < 0 {
                return Err(std::io::Error::last_os_error());
            }
            if libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let child = cmd.spawn().map_err(|e| format!("could not start {}: {e}", spec.argv.first().map_or("it", String::as_str)))?;
    drop(cmd);
    drop(slave);
    let pid = child.id() as i32;
    let file = File::from(master);
    let reader = file.try_clone().map_err(|e| format!("the PTY could not be read: {e}"))?;
    let sink = Sink::default();
    let term = Term::new(Config { scrolling_history: HISTORY, osc52: Osc52::Disabled, ..Config::default() }, &Size(cols as usize, rows as usize), sink.clone());
    let s = Arc::new(Session {
        task: spec.task.clone(),
        name: spec.name.clone(),
        argv: spec.argv.clone(),
        launched,
        project: spec.project,
        pid,
        master: Mutex::new(file),
        emu: Mutex::new(Emu { term, parser: Processor::new(), marks: marks::Marks::default() }),
        sink,
        seq: Mutex::new(0),
        changed: Condvar::new(),
        exit: Mutex::new(None),
        last: Mutex::new(Instant::now()),
        seen: AtomicU64::new(0),
        closed: AtomicBool::new(false),
        red,
        last_move: Mutex::new(None),
        stall: Mutex::new((0, 0)),
        typed: AtomicU64::new(0),
        born: BORN.fetch_add(1, Ordering::SeqCst),
        look: Mutex::new("raw".into()),
        view: AtomicBool::new(false),
    });
    // the reaper of the child: its exit code, and the wake of every waiter
    {
        let s = Arc::downgrade(&s);
        let mut child = child;
        std::thread::spawn(move || {
            let code = child.wait().map(|st| st.code().unwrap_or(-1)).unwrap_or(-1);
            if let Some(s) = s.upgrade() {
                // the last bytes the program wrote are read before the end is said
                std::thread::sleep(Duration::from_millis(30));
                *lock(&s.exit) = Some(code);
                *lock(&s.seq) += 1;
                s.changed.notify_all();
            }
        });
    }
    // the read thread: read, advance the emulator, write its replies back, count the change, wake the waiters
    {
        let s = Arc::downgrade(&s);
        let mut reader = reader;
        std::thread::spawn(move || {
            let mut buf = [0u8; 8192];
            loop {
                let n = match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                let Some(s) = s.upgrade() else { break };
                let replies = {
                    let mut emu = lock(&s.emu);
                    let Emu { term, parser, marks } = &mut *emu;
                    // the bytes up to each prompt mark first, so the mark is taken where the cursor is at it
                    let mut at = 0;
                    for (end, m) in marks.scan.feed(&buf[..n]) {
                        parser.advance(term, &buf[at..end]);
                        marks.take(m, term, &s.red);
                        at = end;
                    }
                    parser.advance(term, &buf[at..n]);
                    std::mem::take(&mut *lock(&s.sink.0))
                };
                if !replies.is_empty() && !s.closed.load(Ordering::SeqCst) {
                    let mut m = lock(&s.master);
                    for r in replies {
                        let _ = m.write_all(r.as_bytes());
                    }
                }
                *lock(&s.seq) += 1;
                s.changed.notify_all();
            }
        });
    }
    Ok(s)
}

/// What walls a program's argv: the argv to start and what its environment takes beyond the task's.
pub type Wall<'a> = dyn Fn(Vec<String>) -> Result<Walled, String> + 'a;
/// A walled start: its argv and the names its environment takes beyond the task's.
pub type Walled = (Vec<String>, Vec<(String, String)>);
