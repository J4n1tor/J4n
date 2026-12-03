//! The cap on what the kit's calls to Jev spend in a UTC day (`kit.jev_usd`). Code in a box can reach the kit's socket, so the
//! cap is held here, in the core, not in the library a cell imports.
//!
//! - **The total** is shared by every kit host of one J4n process: filled once from this project's Log's `py.cell` rows of the day,
//!   at the first request ([`JevCap::with_log`]), then each request adds to it. A new UTC day starts it again at 0.
//! - **Each request reserves its worst price before it is sent** ([`JevCap::reserve`]), so the requests of one `jev_many`, which
//!   run together, cannot pass the cap between them. The wire has no `max_tokens`: the worst is every byte of the request as a token
//!   in and [`OUT_PER_QUESTION`] tokens out for each question, at the dearest of the row's two prices. It settles to the real price
//!   when the request ends ([`JevCap::settle`]): the reply's `usd`, else its tokens at the row's price, else what was reserved.
//! - **A price that is not known** is counted at the dearest Jev row's price, and with no row at all at [`FLOOR_PER_MTOK`]: never 0.
//! - A request past the cap is refused with the reason; the others of its batch still run.

use j4n_core::log::Ev;
use serde_json::{Value as Json, json};
use std::sync::{Arc, Mutex};

/// The tokens a request is counted to answer with, for each of its questions, in its worst price.
pub const OUT_PER_QUESTION: u64 = 256;
/// Dollars per million tokens when no Jev row names a price: a floor well above the Jev row's own price, so an unknown price is never 0.
pub const FLOOR_PER_MTOK: f64 = 1.0;
const DAY_MS: u64 = 86_400_000;

/// A model row's price, in dollars per million tokens in and out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Price {
    pub p_in: f64,
    pub p_out: f64,
}

impl Price {
    fn top(&self) -> f64 {
        self.p_in.max(self.p_out)
    }

    pub fn of(&self, tokens_in: u64, tokens_out: u64) -> f64 {
        (tokens_in as f64 * self.p_in + tokens_out as f64 * self.p_out) / 1e6
    }
}

/// Where a refusal is told (a `guard.alert` row).
pub type Alert = Arc<dyn Fn(Json) + Send + Sync>;
/// Milliseconds since the epoch.
pub type Clock = Arc<dyn Fn() -> u64 + Send + Sync>;
/// The Log's `py.cell` events from a time (ms) on: read once, at the first request, so starting J4n reads no more of the Log.
pub type Loader = Box<dyn FnOnce(u64) -> Vec<Ev> + Send>;

#[derive(Default)]
struct Day {
    day: u64,
    spent: f64,
    held: f64,
}

/// One request's reservation: what was held, on which day.
#[derive(Debug, Clone, Copy)]
pub struct Hold {
    pub usd: f64,
    day: u64,
}

pub struct JevCap {
    /// The cap in dollars; 0 is none.
    cap: f64,
    /// The price of the Jev row; none, and the dearest row's (or the floor) stands for it.
    price: Option<Price>,
    dearest: Price,
    day: Mutex<Day>,
    now: Clock,
    alert: Option<Alert>,
    load: Mutex<Option<Loader>>,
}

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl JevCap {
    /// `cap` dollars a UTC day (0: none); `price` the Jev row's, `rows` every decider row's, for the dearest.
    pub fn new(cap: f64, price: Option<Price>, rows: &[Price]) -> JevCap {
        let floor = Price { p_in: FLOOR_PER_MTOK, p_out: FLOOR_PER_MTOK };
        let dearest = rows.iter().copied().filter(|p| p.top() > 0.0 && p.top().is_finite()).max_by(|a, b| a.top().total_cmp(&b.top())).unwrap_or(floor);
        let price = price.filter(|p| p.top() > 0.0 && p.top().is_finite());
        let now: Clock = Arc::new(now_ms);
        let day = Day { day: now() / DAY_MS, ..Day::default() };
        JevCap { cap: if cap.is_finite() { cap.max(0.0) } else { 0.0 }, price, dearest, day: Mutex::new(day), now, alert: None, load: Mutex::new(None) }
    }

    pub fn with_clock(mut self, now: Clock) -> JevCap {
        self.day = Mutex::new(Day { day: now() / DAY_MS, ..Day::default() });
        self.now = now;
        self
    }

    pub fn with_alert(mut self, alert: Option<Alert>) -> JevCap {
        self.alert = alert;
        self
    }

    /// Where the day's total so far is read from, once, at the first request.
    pub fn with_log(self, load: Loader) -> JevCap {
        *self.load.lock().unwrap_or_else(|e| e.into_inner()) = Some(load);
        self
    }

    pub fn cap(&self) -> f64 {
        self.cap
    }

    /// The price requests are counted at: the Jev row's, else the dearest row's.
    pub fn price(&self) -> Price {
        self.price.unwrap_or(self.dearest)
    }

    fn today(&self) -> std::sync::MutexGuard<'_, Day> {
        let mut d = self.day.lock().unwrap_or_else(|e| e.into_inner());
        let day = (self.now)() / DAY_MS;
        if day != d.day {
            *d = Day { day, ..Day::default() };
        }
        // the Log is read under the day's lock: a request that comes while it is read waits for the day's total, never reserves against 0
        if let Some(load) = self.load.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let events = load(day * DAY_MS);
            d.spent += self.sum(events.iter(), day);
        }
        d
    }

    /// What the rows of the Log's `py.cell` events of the day add to the total: a row's `charged`, else its `usd`, else its tokens at
    /// the price. Only `jev_many` rows count (a `model` call is another provider's spend).
    fn sum<'a>(&self, events: impl IntoIterator<Item = &'a Ev>, day: u64) -> f64 {
        let (start, price) = (day * DAY_MS, self.price());
        events
            .into_iter()
            .filter(|e| e.kind == "py.cell" && e.at_ms >= start && e.at_ms < start + DAY_MS)
            .map(|ev| ev.data["host"].as_array().into_iter().flatten().map(|r| row_usd(r, price)).sum::<f64>())
            .sum()
    }

    /// What has been spent today, held requests not counted.
    pub fn spent(&self) -> f64 {
        self.today().spent
    }

    /// The worst price of one request: every byte of it as a token in, and [`OUT_PER_QUESTION`] out for each question.
    pub fn worst(&self, request: &Json) -> f64 {
        let bytes = request.to_string().len() as u64;
        let questions = request["questions"].as_object().map_or(1, serde_json::Map::len).max(1) as u64;
        let top = self.price().top();
        (bytes + OUT_PER_QUESTION * questions) as f64 * top / 1e6
    }

    /// Hold `usd` against today's total, or say why not. With no cap, it is held all the same, so the total stays true.
    pub fn reserve(&self, usd: f64) -> Result<Hold, String> {
        let mut d = self.today();
        if self.cap > 0.0 && d.spent + d.held + usd > self.cap {
            return Err(format!(
                "refused, nothing was sent: Jev's spend today would pass the cap kit.jev_usd (${:.4} spent, ${:.4} held by requests running, this one up to ${usd:.4}, cap ${:.2}); it starts again at 0 at midnight UTC, or raise kit.jev_usd in J4n's home",
                d.spent, d.held, self.cap
            ));
        }
        d.held += usd;
        Ok(Hold { usd, day: d.day })
    }

    /// The request ended: what it really cost replaces what it held. `real` none keeps nothing: only for a request that was never
    /// sent. One that was sent and failed (no reply in time, a reply that is not JSON) may have been billed, so it keeps what it held.
    pub fn settle(&self, hold: Hold, real: Option<f64>) -> f64 {
        let mut d = self.today();
        let real = real.filter(|u| u.is_finite() && *u >= 0.0).unwrap_or(0.0);
        if d.day == hold.day {
            d.held = (d.held - hold.usd).max(0.0);
        }
        d.spent += real;
        real
    }

    /// What a reply cost: its `usd`, else its tokens at the price, else what it held (a reply that says nothing is never free).
    pub fn real_of(&self, paid: &j4n_core::answer::Paid, hold: &Hold) -> f64 {
        match paid.usd {
            Some(u) => u,
            None if paid.tokens_in + paid.tokens_out > 0 => self.price().of(paid.tokens_in, paid.tokens_out),
            None => hold.usd,
        }
    }

    /// Tell the Log that requests were refused (one alert for the call).
    pub fn tell(&self, refused: usize, of: usize, why: &str) {
        if let Some(a) = &self.alert {
            a(json!({ "kind": "jev_cap", "refused": refused, "of": of, "cap": self.cap, "spent": self.spent(), "text": why }));
        }
    }
}

/// What one host row of a `py.cell` event cost Jev's account.
fn row_usd(r: &Json, price: Price) -> f64 {
    if r["call"] != "jev_many" {
        return 0.0;
    }
    let num = |k: &str| r[k].as_f64().filter(|u| u.is_finite() && *u >= 0.0);
    num("charged").or_else(|| num("usd")).unwrap_or_else(|| price.of(r["tokens_in"].as_u64().unwrap_or(0), r["tokens_out"].as_u64().unwrap_or(0)))
}
