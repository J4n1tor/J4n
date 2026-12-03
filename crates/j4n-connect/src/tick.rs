//! `j4n.tick` (DRIVE DV1): one state, one closed question, a deadline. The host keeps the deadline, not the cell: a request is posted on
//! a thread of its own and the tick waits for it only until its deadline. What it does then:
//!
//! - **In time**: the decider's choice, which must be one of the options (else the tick fails: never a default), `by: jev`.
//! - **Late**: `none`, `late: true`, and nothing is sent; the request goes on, detached, until its answer or the cut ([`CUT`]), and its answer
//!   is kept for the next tick's row of the same session (`late_done`), never returned to a later call. Its spend settles into the day's cap
//!   (`kit.jev_usd`) when it ends.
//! - **Busy**: while a session has [`LANES`] requests out (two unless the cell says one), a tick is `none` at once with `by: busy`, and
//!   nothing goes to the decider. So a slow tail never piles requests up or takes every kept connection.
//! - **Failed** in time (no reply, a reply that is not the contract): `none` with `by: fail`, and one kept connection is opened again off
//!   the tick's clock.
//!
//! `none` is an opt-in: only a question whose options hold `none` gets it. Without it a late, busy or failed tick is an error, as a
//! `choose` is: fail closed. The first tick of a session waits up to the cut (it opens the connections) and is not counted late.
//!
//! **Provenance.** Every tick's answer gets a pick id, **used once**, **bound to its task and session** and **expired** a second after its
//! deadline. A terminal send that names it (`term_send {pick}`) sends its choice, or nothing for `none`, and its row says who chose it
//! (`by`); an unknown, used, expired or other session's id is refused ([`Ticks::redeem`]).

use crate::decide::{Decider, paid_of};
use crate::jevcap::JevCap;
use serde_json::{Value as Json, json};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// A tick's request is cut here, whatever its deadline (the spike's ceiling: 23 of 3,513 calls passed it).
pub const CUT: Duration = Duration::from_secs(3);
/// How many requests one session may have out at once, unless the cell asks for one: two won 6 and 7 of 10 on a real PTY where one won 4
/// (DRIVE DV0 (a)).
pub const LANES: usize = 2;
/// The shortest and the longest deadline a tick takes.
pub const WITHIN_MIN: Duration = Duration::from_millis(50);
pub const WITHIN_MAX: Duration = Duration::from_millis(2_900);
/// How long a pick may wait to be sent after its deadline.
pub const PICK_GRACE: Duration = Duration::from_secs(1);
/// The late answers a session keeps for its next row.
const LATE_KEPT: usize = 16;

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A tick's answer, as the host recorded it: what the send that names its id may do.
#[derive(Debug, Clone, PartialEq)]
pub struct Pick {
    pub id: String,
    pub task: String,
    pub session: String,
    /// The option, or `none`.
    pub choice: String,
    /// `jev`, `late`, `busy` or `fail`.
    pub by: String,
    pub p: Option<f64>,
    pub ms: u64,
    /// Whether the question offered `none` (a send with `forced` is refused after such a tick).
    pub offered_none: bool,
    until: Instant,
}

#[derive(Default)]
struct Lane {
    out: usize,
    /// The first tick opened the connections.
    warmed: bool,
    /// The answers that came after their tick gave up, for the next row.
    late: Vec<Json>,
    /// Whether the last tick offered `none`.
    offered_none: bool,
}

/// The lanes and the picks of every session of this process.
#[derive(Default)]
pub struct Ticks {
    lanes: Mutex<HashMap<(String, String), Lane>>,
    picks: Mutex<HashMap<String, Pick>>,
    next: AtomicU64,
}

/// The ticks of this process: one registry, so a pick made by one doer's host is redeemed by the terminal of the same task.
pub fn ticks() -> &'static Ticks {
    static TICKS: OnceLock<Ticks> = OnceLock::new();
    TICKS.get_or_init(Ticks::default)
}

fn salt() -> u64 {
    static SALT: OnceLock<u64> = OnceLock::new();
    *SALT.get_or_init(|| {
        let mut b = [0u8; 8];
        use std::io::Read as _;
        if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).is_err() {
            b = (std::process::id() as u64 ^ Instant::now().elapsed().as_nanos() as u64).to_le_bytes();
        }
        u64::from_le_bytes(b)
    })
}

impl Ticks {
    fn pick(&self, task: &str, session: &str, (choice, by, p, ms): (&str, &str, Option<f64>, u64), offered_none: bool, until: Instant) -> Pick {
        let n = self.next.fetch_add(1, Ordering::SeqCst);
        let id = format!("pk{:08x}{n:x}", (salt() ^ n.wrapping_mul(0x9e37_79b9_7f4a_7c15)) as u32);
        let pick = Pick { id: id.clone(), task: task.into(), session: session.into(), choice: choice.into(), by: by.into(), p, ms, offered_none, until };
        let mut picks = lock(&self.picks);
        let now = Instant::now();
        picks.retain(|_, k| k.until > now);
        picks.insert(id, pick.clone());
        pick
    }

    /// The pick `id` for a send on `session` of `task`, taken so it is used once: refused when it is unknown, used, expired or another
    /// session's.
    pub fn redeem(&self, task: &str, session: &str, id: &str) -> Result<Pick, String> {
        let mut picks = lock(&self.picks);
        let Some(p) = picks.get(id) else { return Err(format!("the pick `{}` is not known: it was used, it expired, or it was never made", j4n_core::text::clip(id, 40))) };
        if p.task != task || p.session != session {
            return Err("the pick was made for another session; a pick is sent only on the session that ticked it".into());
        }
        let p = picks.remove(id).expect("present");
        if Instant::now() > p.until {
            return Err(format!("the pick expired: it is sent within {} s of its deadline", PICK_GRACE.as_secs()));
        }
        Ok(p)
    }

    /// Whether the last tick of `session` offered `none`: then no move of it is forced.
    pub fn offered_none(&self, task: &str, session: &str) -> bool {
        lock(&self.lanes).get(&(task.to_string(), session.to_string())).is_some_and(|l| l.offered_none)
    }

    /// How many requests `session` has out now.
    pub fn out(&self, task: &str, session: &str) -> usize {
        lock(&self.lanes).get(&(task.to_string(), session.to_string())).map_or(0, |l| l.out)
    }

    /// Forget the lanes and picks of `task` (its end).
    pub fn end(&self, task: &str) {
        lock(&self.lanes).retain(|(t, _), _| t != task);
        lock(&self.picks).retain(|_, p| p.task != task);
    }
}

/// What one request came back with.
struct Done {
    result: Result<Json, String>,
    ms: u64,
    charged: Option<f64>,
}

#[derive(Default)]
struct Slot {
    done: Option<Done>,
    /// The tick stopped waiting: what comes now is late.
    gone: bool,
}

/// What a tick was asked: checked from the payload of `jev_many`.
struct Asked<'a> {
    session: String,
    state: &'a Json,
    questions: &'a Json,
    qid: String,
    options: Vec<String>,
    none: bool,
    within: Duration,
    lanes: usize,
}

/// Whether a payload of `jev_many` is a tick's (it names a deadline, a warm-up or a session).
pub fn is_tick(p: &Json) -> bool {
    p.get("within_ms").is_some() || p.get("warm").is_some() || p.get("session").is_some()
}

fn session_of(p: &Json) -> Result<String, String> {
    match p.get("session") {
        None | Some(Json::Null) => Ok("tick".into()),
        Some(Json::String(s)) if !s.is_empty() && s.len() <= 64 && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_.".contains(c)) => Ok(s.clone()),
        Some(_) => Err("a tick's session is a name: letters, digits, `-`, `_` and `.`, at most 64".into()),
    }
}

fn asked(p: &Json) -> Result<Asked<'_>, String> {
    let session = session_of(p)?;
    let calls = p["calls"].as_array().filter(|c| c.len() == 1).ok_or("a tick is one request: `calls` holds one {state, questions}")?;
    let questions = &calls[0]["questions"];
    let q = questions.as_object().filter(|m| m.len() == 1).ok_or("a tick asks one question")?;
    let (qid, body) = q.iter().next().expect("one");
    if body["type"] != "choice" {
        return Err("a tick's question is a `choice`".into());
    }
    let options: Vec<String> = body["criteria"].as_object().map(|m| m.keys().cloned().collect()).unwrap_or_default();
    let none = options.iter().any(|o| o == "none");
    if options.len() < 2 && !(none && options.len() == 1) {
        return Err("a tick needs two choices or more (`none` counts)".into());
    }
    let ms = p["within_ms"].as_u64().ok_or("a tick needs `within_ms`, its deadline")?;
    let within = Duration::from_millis(ms);
    if !(WITHIN_MIN..=WITHIN_MAX).contains(&within) {
        return Err(format!("a tick's deadline is between {} and {} ms", WITHIN_MIN.as_millis(), WITHIN_MAX.as_millis()));
    }
    let lanes = match p.get("lanes") {
        None | Some(Json::Null) => LANES,
        Some(v) => v.as_u64().filter(|n| (1..=LANES as u64).contains(n)).ok_or(format!("`lanes` is 1 or {LANES}"))? as usize,
    };
    Ok(Asked { session, state: &calls[0]["state"], questions, qid: qid.clone(), options, none, within, lanes })
}

/// The choice and its confidence in a reply.
fn choice_of(reply: &Json, qid: &str) -> Result<(String, Option<f64>), String> {
    let a = reply.pointer(&format!("/answers/{qid}")).ok_or("its reply has no answer")?;
    let id = a.get("choice").and_then(Json::as_str).ok_or("its answer names no choice")?;
    let p = a.get("confidence").and_then(Json::as_f64).or_else(|| a.pointer(&format!("/probabilities/{id}")).and_then(Json::as_f64)).map(|p| p.clamp(0.0, 1.0));
    Ok((id.to_string(), p))
}

/// A tick for `task`: the reply to write back and the row of the cell's event. `jev` and `cap` are the host's; the caller checked
/// `kit.judge`, the shape's leaks and the egress already.
pub fn tick(jev: &Arc<Decider>, cap: Option<&Arc<JevCap>>, task: &str, p: &Json) -> Result<(Json, Json), String> {
    let reg = ticks();
    if p["warm"] == true {
        let session = session_of(p)?;
        jev.warm_tick(CUT);
        lock(&reg.lanes).entry((task.into(), session.clone())).or_default().warmed = true;
        return Ok((Json::Null, json!({ "call": "tick", "session": session, "warm": true })));
    }
    let a = asked(p)?;
    let key = (task.to_string(), a.session.clone());
    let began = Instant::now();
    let deadline = began + a.within;
    // what came late since the last tick of this session, and whether this one may go out
    let (late, first, busy) = {
        let mut lanes = lock(&reg.lanes);
        let lane = lanes.entry(key.clone()).or_default();
        lane.offered_none = a.none;
        let late = std::mem::take(&mut lane.late);
        let busy = lane.out >= a.lanes;
        let first = !lane.warmed && !busy;
        if !busy {
            lane.out += 1;
            lane.warmed = true;
        }
        (late, first, busy)
    };
    let mut row = json!({ "call": "tick", "session": a.session, "within_ms": a.within.as_millis() as u64, "lanes": a.lanes, "options": a.options.len() });
    let (mut tin, mut tout, mut usd, mut charged) = (0u64, 0u64, 0.0f64, 0.0f64);
    for l in &late {
        tin += l["tokens_in"].as_u64().unwrap_or(0);
        tout += l["tokens_out"].as_u64().unwrap_or(0);
        usd += l["usd"].as_f64().unwrap_or(0.0);
        charged += l["charged"].as_f64().unwrap_or(0.0);
    }
    if !late.is_empty() {
        row["late_done"] = Json::Array(late);
    }
    let fail_closed = |why: String| -> String { format!("{why}; the question offers no `none`, so the tick fails rather than answer for the decider") };
    let answer = |row: &mut Json, (choice, by, conf, ms): (&str, &str, Option<f64>, u64)| -> Json {
        let pick = reg.pick(task, &a.session, (choice, by, conf, ms), a.none, deadline + PICK_GRACE);
        row["by"] = json!(by);
        row["choice"] = json!(choice);
        row["pick"] = json!(pick.id);
        json!({ "choice": choice, "p": conf, "ms": ms, "late": by == "late", "by": by, "id": pick.id })
    };
    let fill = |row: &mut Json, tin: u64, tout: u64, usd: f64, charged: f64| {
        row["tokens_in"] = json!(tin);
        row["tokens_out"] = json!(tout);
        row["usd"] = json!(usd);
        if cap.is_some() {
            row["charged"] = json!(charged);
        }
    };
    if busy {
        fill(&mut row, tin, tout, usd, charged);
        if !a.none {
            return Err(fail_closed(format!("{} requests of this session are still out", a.lanes)));
        }
        let v = answer(&mut row, ("none", "busy", None, 0));
        return Ok((v, row));
    }
    // the request, on a thread of its own: it holds its worst price against the day's cap, and settles when it ends
    let hold = match cap {
        None => None,
        Some(c) => match c.reserve(c.worst(&json!({ "state": a.state, "questions": a.questions }))) {
            Ok(h) => Some(h),
            Err(why) => {
                c.tell(1, 1, &why);
                if let Some(l) = lock(&reg.lanes).get_mut(&key) {
                    l.out = l.out.saturating_sub(1);
                }
                return Err(why);
            }
        },
    };
    let slot: Arc<(Mutex<Slot>, Condvar)> = Arc::default();
    {
        let (slot, jev, cap, key, state, questions) = (slot.clone(), jev.clone(), cap.cloned(), key.clone(), a.state.clone(), a.questions.clone());
        std::thread::spawn(move || {
            let result = jev.tick(&state, &questions, CUT);
            let ms = began.elapsed().as_millis() as u64;
            let charged = match (&cap, hold) {
                (Some(c), Some(h)) => {
                    let real = result.as_ref().map_or(h.usd, |r| c.real_of(&paid_of(r), &h));
                    Some(c.settle(h, Some(real)))
                }
                _ => None,
            };
            if result.is_err() {
                // a cut or a failed request: one connection is opened again, off any tick's clock
                jev.warm_tick(CUT);
            }
            let (m, cv) = &*slot;
            let mut s = lock(m);
            let mut lanes = lock(&ticks().lanes);
            if let Some(l) = lanes.get_mut(&key) {
                l.out = l.out.saturating_sub(1);
                if s.gone {
                    let mut r = json!({ "ms": ms, "ok": result.is_ok() });
                    match &result {
                        Ok(reply) => {
                            let paid = paid_of(reply);
                            (r["tokens_in"], r["tokens_out"], r["usd"]) = (json!(paid.tokens_in), json!(paid.tokens_out), json!(paid.usd.unwrap_or(0.0)));
                            if let Ok((c, _)) = choice_of(reply, &questions.as_object().and_then(|q| q.keys().next().cloned()).unwrap_or_default()) {
                                r["choice"] = json!(c);
                            }
                        }
                        Err(why) => r["error"] = json!(j4n_core::text::clip(why, 200)),
                    }
                    if let Some(c) = charged {
                        r["charged"] = json!(c);
                    }
                    if l.late.len() < LATE_KEPT {
                        l.late.push(r);
                    }
                }
            }
            drop(lanes);
            if !s.gone {
                s.done = Some(Done { result, ms, charged });
                cv.notify_all();
            }
        });
    }
    let (m, cv) = &*slot;
    let wait = if first { CUT + Duration::from_millis(200) } else { a.within };
    let s = lock(m);
    let (mut s, _) = cv.wait_timeout_while(s, wait.saturating_sub(began.elapsed()), |s| s.done.is_none()).unwrap_or_else(|e| e.into_inner());
    let Some(done) = s.done.take() else {
        s.gone = true;
        drop(s);
        fill(&mut row, tin, tout, usd, charged);
        if !a.none {
            return Err(fail_closed(format!("no answer within {} ms", a.within.as_millis())));
        }
        let v = answer(&mut row, ("none", "late", None, began.elapsed().as_millis() as u64));
        return Ok((v, row));
    };
    drop(s);
    charged += done.charged.unwrap_or(0.0);
    if first {
        row["first"] = json!(true);
    }
    match done.result {
        Err(why) => {
            fill(&mut row, tin, tout, usd, charged);
            row["error"] = json!(j4n_core::text::clip(&why, 300));
            if !a.none {
                return Err(fail_closed(why));
            }
            let v = answer(&mut row, ("none", "fail", None, done.ms));
            Ok((v, row))
        }
        Ok(reply) => {
            let paid = paid_of(&reply);
            fill(&mut row, tin + paid.tokens_in, tout + paid.tokens_out, usd + paid.usd.unwrap_or(0.0), charged);
            let (choice, conf) = choice_of(&reply, &a.qid)?;
            if !a.options.contains(&choice) {
                return Err(format!("the decider's pick `{}` is not one of the options", j4n_core::text::clip(&choice, 40)));
            }
            let v = answer(&mut row, (&choice, "jev", conf, done.ms));
            Ok((v, row))
        }
    }
}
