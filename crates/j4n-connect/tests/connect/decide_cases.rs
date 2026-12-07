//! The deciders (`systemone`, `decisions`) and the model answerer against a gateway on the loopback, and the walk of a chain
//! with them in it: what is asked, what comes back, what fails, what the egress Gate keeps from leaving, and the breaker
//! with a real client behind it.

use crate::bench::base_layer;
use crate::mock::{Kept, KeptSay, Mock, Proxy as Fixture, Say};
use crate::world::Scratch;
use j4n_connect::decide::{Decider, DeciderConfig, DeciderWire, ModelAnswerer, ModelConfig, zone_of};
use j4n_connect::model::openai::Openai;
use j4n_connect::model::Client;
use j4n_connect::net::{Net, Proxy};
use j4n_core::answer::chain::{Ledger, Registry, Walk, walk};
use j4n_core::answer::point::points;
use j4n_core::answer::state::Answerers;
use j4n_core::answer::{Answerer, AskPoint, Offer, Paid, Question, described};
use j4n_core::ask::{Answer, AskShape, Opt};
use j4n_core::change::Actor;
use j4n_core::clock::{Clock, ManualClock};
use j4n_core::fold::Folds;
use j4n_core::front::INTAKE;
use j4n_core::gate::Gate;
use j4n_core::gate::check::Gates;
use j4n_core::gate::grant::Grants;
use j4n_core::log::{Log, New, Opts, Scope};
use j4n_core::redact::Redactor;
use j4n_core::table::Tables;
use serde_json::{Value, json};
use std::sync::Arc;
use std::time::Duration;

fn net() -> Net {
    Net::new().with_env(|_| None)
}

fn decider(mock: &Mock, wire: DeciderWire) -> Decider {
    Decider::new(DeciderConfig { id: "jev".into(), wire, base: mock.url(), key: "k-secret".into(), model: "jev-latest".into(), zone: None, net: net(), backoff: vec![Duration::ZERO; 2] })
}

fn opts(ids: &[&str]) -> AskShape {
    AskShape::Choice { options: ids.iter().map(|id| Opt { id: (*id).into(), label: format!("the {id} way"), recommended: false, note: String::new() }).collect() }
}

fn question(shape: AskShape) -> Question {
    Question { ask: "pick#1".into(), point: "pick".into(), asker: "front".into(), thread: None, text: "which one?".into(), shape, goal: "fix the build".into(), act: None }
}

fn said(o: Offer) -> (Answer, f32) {
    match o {
        Offer::Answer { answer, conf, .. } => (answer, conf),
        other => panic!("not an answer: {other:?}"),
    }
}

fn failed(o: Offer) -> String {
    match o {
        Offer::Failed { why } => why,
        other => panic!("not a failure: {other:?}"),
    }
}

fn judgment(answers: Value) -> Say {
    Say::Json(200, json!({ "model": "jev-latest", "answers": answers, "usage": { "input_tokens": 9, "output_tokens": 0 } }))
}

#[test]
fn a_yes_no_goes_to_systemone_as_a_noul_and_comes_back_as_the_likelier_side() {
    let mock = Mock::start(|_, n| judgment(json!({ "q": { "type": "noul", "noul": if n == 0 { 0.83 } else { 0.2 } } })));
    let d = decider(&mock, DeciderWire::Systemone);
    let (a, c) = said(d.offer(&question(AskShape::YesNo)));
    assert_eq!((a, (c * 100.0).round()), (Answer::Yes, 83.0));
    let (a, c) = said(d.offer(&question(AskShape::YesNo)));
    assert_eq!((a, (c * 100.0).round()), (Answer::No, 80.0));
    let half = Mock::start(|_, _| judgment(json!({ "q": { "type": "noul", "noul": 0.5 } })));
    let (a, c) = said(decider(&half, DeciderWire::Systemone).offer(&question(AskShape::YesNo)));
    assert_eq!((a, c), (Answer::Yes, 0.5), "half is yes, and as unsure as it gets");
    let seen = &mock.seen()[0];
    assert_eq!((seen.method.as_str(), seen.path.as_str()), ("POST", "/v1/systemone"));
    assert_eq!(seen.headers.get("authorization").map(String::as_str), Some("Bearer k-secret"));
    let b = seen.json();
    assert_eq!(b["model"], "jev-latest");
    assert_eq!(b["state"], json!({ "point": "pick", "question": "which one?", "goal": "fix the build" }));
    assert_eq!(b["questions"]["q"]["type"], "noul");
    assert!(b["questions"]["q"]["instructions"].as_str().unwrap().contains("which one?"));
    assert_eq!(d.id(), "decider:jev");
    assert_eq!(d.model(), "jev-latest@systemone");
}

#[test]
fn a_choice_goes_to_systemone_with_its_options_and_comes_back_as_one_of_them() {
    let mock = Mock::start(|_, n| {
        if n == 0 {
            judgment(json!({ "q": { "type": "choice", "choice": "safe", "confidence": 0.91, "probabilities": { "safe": 0.91, "risky": 0.09 } } }))
        } else {
            judgment(json!({ "q": { "type": "choice", "choice": "risky", "probabilities": { "safe": 0.3, "risky": 0.7 } } }))
        }
    });
    let d = decider(&mock, DeciderWire::Systemone);
    let q = question(opts(&["safe", "risky"]));
    let (a, c) = said(d.offer(&q));
    assert_eq!((a, (c * 100.0).round()), (Answer::Pick { id: "safe".into() }, 91.0));
    let (a, c) = said(d.offer(&q));
    assert_eq!((a, (c * 100.0).round()), (Answer::Pick { id: "risky".into() }, 70.0), "no confidence: the probability of the choice");
    let b = mock.seen()[0].json();
    assert_eq!(b["questions"]["q"]["type"], "choice");
    assert_eq!(b["questions"]["q"]["criteria"], json!({ "safe": "the safe way", "risky": "the risky way" }));
}

/// The request jev gets for the first line of a thread, built as `Front::intake` builds it (the five ids of
/// `INTAKE`, bare, the line as both the question and the goal) and sent through the real client to a gateway on the loopback.
/// The same bytes go to the decider in a benchmark run: nothing in what J4n sends may move the combo intake under its floor. A change
/// of these words, their order, the options or the state is a change of what jev is asked, and a decision of its own.
#[test]
fn the_intake_request_is_the_line_five_options_with_their_says_and_nothing_that_leans_to_task() {
    let line = "This folder holds several small projects. Do all of these:\n\nIn `p1/` (a project of its own; work from inside that folder): Answer these questions about the project, writing `answer.json`. Do not change any file.\n\nIn `p2/`: `make ci` fails; fix it with the smallest change.\n\nThen add one `- ` line for each project to CHANGELOG.md.";
    let tables = tables();
    let says = j4n_core::answer::point::says(&tables);
    let bare = AskShape::Choice { options: INTAKE.iter().map(|id| Opt { id: (*id).into(), label: (*id).into(), recommended: *id == "task", note: String::new() }).collect() };
    let q = Question { ask: "intake#1-0".into(), point: "intake".into(), asker: "front".into(), thread: Some("run-1".into()), text: line.into(), shape: described(bare, &says, "intake"), goal: line.into(), act: None };
    let mock = Mock::start(|_, _| judgment(json!({ "q": { "type": "choice", "choice": "flow", "confidence": 0.9 } })));
    assert!(matches!(decider(&mock, DeciderWire::Systemone).offer(&q), Offer::Answer { .. }));
    let b = mock.seen()[0].json();
    let mut keys: Vec<&str> = b.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort();
    assert_eq!(keys, ["model", "questions", "state"], "no other field rides along");
    assert_eq!(b["state"], json!({ "point": "intake", "question": line, "goal": line }), "the goal is the line itself, not a story in front of it");
    let says = [
        ("answer", "the line asks to be told something, and no work is done"),
        ("command", "the line is a command of the tool itself"),
        ("setting", "the line asks to change a setting of the tool"),
        ("task", "the line asks for one piece of work, which a doer does in one go"),
        ("flow", "the line asks for a plan first and then the work in several steps, or lists the steps"),
    ];
    let instructions: String = format!("Question: {line}\nOptions:\n") + &says.iter().map(|(id, line)| format!("- {id}: {line}\n")).collect::<String>();
    assert_eq!(b["questions"]["q"]["instructions"], instructions, "the options in the order of INTAKE, each with its line, no `What is being done`, no mark on `task`");
    assert_eq!(b["questions"]["q"]["type"], "choice");
    let criteria = b["questions"]["q"]["criteria"].as_object().unwrap();
    assert_eq!(criteria.len(), 5);
    for (id, line) in says {
        assert_eq!(criteria[id], line, "{id}");
    }
    assert!(!b.to_string().to_lowercase().contains("recommend"), "{b}");
}

#[test]
fn the_decisions_dialect_asks_one_noul_for_each_option_and_takes_the_likeliest() {
    let mock = Mock::start(|_, _| judgment(json!({ "q__c0": { "type": "noul", "noul": 0.2 }, "q__c1": { "type": "noul", "noul": 0.77 }, "q__c2": { "type": "noul", "noul": 0.1 } })));
    let d = decider(&mock, DeciderWire::Decisions);
    let (a, c) = said(d.offer(&question(opts(&["a", "b", "c"]))));
    assert_eq!((a, (c * 100.0).round()), (Answer::Pick { id: "b".into() }, 77.0));
    let seen = &mock.seen()[0];
    assert_eq!(seen.path, "/api/alpha/decisions");
    let b = seen.json();
    assert!(b["state"].is_string(), "this contract takes the state as a string");
    let fans = b["questions"].as_object().unwrap();
    assert_eq!(fans.keys().collect::<Vec<_>>(), ["q__c0", "q__c1", "q__c2"]);
    assert!(fans["q__c1"]["instructions"].as_str().unwrap().contains("under test is: b"));
    assert_eq!(fans["q__c1"]["type"], "noul");
    // a yes/no is one plain noul
    let yn = Mock::start(|_, _| judgment(json!({ "q": { "type": "noul", "noul": 0.9 } })));
    assert_eq!(said(decider(&yn, DeciderWire::Decisions).offer(&question(AskShape::YesNo))).0, Answer::Yes);
    // a tie goes to the first option offered
    let tie = Mock::start(|_, _| judgment(json!({ "q__c0": { "noul": 0.5 }, "q__c1": { "noul": 0.5 } })));
    assert_eq!(said(decider(&tie, DeciderWire::Decisions).offer(&question(opts(&["x", "y"])))).0, Answer::Pick { id: "x".into() });
}

#[test]
fn a_decider_takes_no_text_and_no_approval_and_sends_nothing_for_them() {
    let mock = Mock::start(|_, _| judgment(json!({})));
    let d = decider(&mock, DeciderWire::Systemone);
    for shape in [AskShape::Text, AskShape::Approval { action: "rm".into(), risk: 90 }, AskShape::Choice { options: vec![] }] {
        assert!(matches!(d.offer(&question(shape)), Offer::Pass { .. }));
    }
    assert!(mock.seen().is_empty());
}

#[test]
fn a_decider_that_cannot_be_read_has_failed_and_a_default_never_stands_in() {
    for (script, says) in [
        (Say::Json(401, json!({ "error": { "message": "bad key" } })), "HTTP 401"),
        (Say::Text(200, "<html>nope</html>".into()), "not JSON"),
        (Say::Json(200, json!({ "answers": {} })), "no answer for `q`"),
        (Say::Json(200, json!({ "answers": { "q": { "type": "noul" } } })), "no probability"),
    ] {
        let mock = Mock::start({
            let body = match &script {
                Say::Json(c, v) => Say::Json(*c, v.clone()),
                Say::Text(c, t) => Say::Text(*c, t.clone()),
                _ => unreachable!(),
            };
            let cell = std::sync::Mutex::new(Some(body));
            move |_, _| cell.lock().unwrap().take().unwrap_or(Say::Drop)
        });
        let why = failed(decider(&mock, DeciderWire::Systemone).offer(&question(AskShape::YesNo)));
        assert!(why.contains(says), "{why}");
        assert_eq!(mock.seen().len(), 1, "a status that will not mend is not tried again: {says}");
    }
    let choice = Mock::start(|_, _| judgment(json!({ "q": { "type": "choice" } })));
    assert!(failed(decider(&choice, DeciderWire::Systemone).offer(&question(opts(&["a"])))).contains("no choice"));
}

#[test]
fn a_limit_or_a_busy_gateway_is_tried_again_and_then_it_is_a_failure() {
    let mock = Mock::start(|_, n| if n < 2 { Say::Json(503, json!({ "error": "busy" })) } else { judgment(json!({ "q": { "type": "noul", "noul": 0.9 } })) });
    assert_eq!(said(decider(&mock, DeciderWire::Systemone).offer(&question(AskShape::YesNo))).0, Answer::Yes);
    assert_eq!(mock.seen().len(), 3);
    let down = Mock::start(|_, _| Say::Json(429, json!({ "error": { "message": "slow" } })));
    let why = failed(decider(&down, DeciderWire::Systemone).offer(&question(AskShape::YesNo)));
    assert!(why.contains("HTTP 429") && why.contains("slow"), "{why}");
    assert_eq!(down.seen().len(), 3, "three tries");
    let gone = Mock::start(|_, _| Say::Drop);
    assert!(failed(decider(&gone, DeciderWire::Systemone).offer(&question(AskShape::YesNo))).contains("could not reach it"));
    assert_eq!(gone.seen().len(), 3);
}

#[test]
fn each_try_of_an_ask_is_counted_and_a_failure_says_what_every_try_got() {
    let mock = Mock::start(|_, n| if n < 2 { Say::Json(503, json!({ "error": "busy" })) } else { judgment(json!({ "q": { "type": "noul", "noul": 0.9 } })) });
    let (offer, _, trip) = decider(&mock, DeciderWire::Systemone).offer_traced(&question(AskShape::YesNo));
    assert_eq!((said(offer).0, trip.map(|t| t.tries)), (Answer::Yes, Some(3)), "two busy replies, then the answer");
    let fine = Mock::start(|_, _| judgment(json!({ "q": { "type": "noul", "noul": 0.9 } })));
    assert_eq!(decider(&fine, DeciderWire::Systemone).offer_traced(&question(AskShape::YesNo)).2.map(|t| t.tries), Some(1));
    let busy = Mock::start(|_, n| Say::Json(if n == 2 { 502 } else { 503 }, json!({ "error": format!("busy {n}") })));
    let (offer, _, trip) = decider(&busy, DeciderWire::Systemone).offer_traced(&question(AskShape::YesNo));
    let why = failed(offer);
    assert!(why.starts_with("HTTP 502") && why.contains("the last of 3 tries") && why.matches("HTTP 503").count() == 2, "the last try first, then each before it: {why}");
    assert_eq!(trip.map(|t| t.tries), Some(3));
    let one = Mock::start(|_, _| Say::Json(401, json!({ "error": "bad key" })));
    let why = failed(decider(&one, DeciderWire::Systemone).offer(&question(AskShape::YesNo)));
    assert!(!why.contains("tries"), "one try says only what it got: {why}");
}

// ---- a decider behind a point whose question holds a line ----

/// The point `chats` with a deadline of `ms`, and a decider at `base` that pauses `pauses` ms between its tries.
fn held(base: String, ms: u64, pauses: &[u64]) -> (AskPoint, Registry) {
    let p = AskPoint { deadline_ms: Some(ms), ..point("chats") };
    let backoff = pauses.iter().map(|ms| Duration::from_millis(*ms)).collect();
    let mut reg = Registry::new().with_egress(Arc::new(gate()));
    reg.register(Arc::new(Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base, key: "k".into(), model: "jev-latest".into(), zone: None, net: net(), backoff })));
    (p, reg)
}

/// `times` lines one after another, each asking `p`, their notes written to a Log the breaker's fold is attached to: the decider's
/// steps, how long each walk took, and whether the breaker is open at the end.
fn asked_in_turn(p: &AskPoint, reg: &Registry, times: usize, dir: &str) -> (Vec<Value>, Vec<Duration>, bool) {
    let dir = Scratch::new(dir);
    let clock = Arc::new(ManualClock::at(1_000));
    let (log, _) = Log::open(&dir.join(".j4n"), Scope::Project, Opts { segment_bytes: 8 << 20, max_line: 1 << 20, checkpoint_every: 1000, clock: clock.clone() }, Redactor::new()).unwrap();
    let state = Answerers::new();
    let folds = Folds::new(&dir.join("folds"));
    assert!(folds.add(Box::new(state.clone()), 0).is_empty());
    folds.attach(&log).unwrap();
    let (mut steps, mut took) = (Vec::new(), Vec::new());
    for i in 0..times {
        clock.advance(1_000);
        let q = Question { ask: format!("chats#{i}"), point: "chats".into(), asker: "front".into(), thread: None, text: format!("line {i}"), shape: opts(&["new", "c1"]), goal: "x".into(), act: None };
        let t = std::time::Instant::now();
        let (w, notes) = walk(p, &q, reg, &state, &Ledger::new(), clock.now_ms(), true);
        took.push(t.elapsed());
        assert!(matches!(w, Walk::Fallback(_)), "the fallback stands in: {w:?}");
        for n in notes {
            if n.kind == "ask.step" && n.data["answerer"] == "decider:jev" {
                steps.push(n.data.clone());
            }
            log.append(New::of(&n.kind, Actor::Core, n.data)).unwrap();
        }
        log.sync();
    }
    let off = matches!(j4n_core::answer::StateView::state(&state, "decider:jev", clock.now_ms()), j4n_core::answer::State::Off { .. });
    (steps, took, off)
}

fn outcomes(steps: &[Value]) -> Vec<&str> {
    steps.iter().map(|s| s["outcome"].as_str().unwrap()).collect()
}

#[test]
fn a_busy_decider_behind_a_held_line_fails_within_the_time_and_three_such_lines_switch_it_off() {
    // its pauses between tries make the whole deadline, as a decider's 2 s and 4 s make the 6 s of a line
    let gw = Mock::start(|_, _| Say::Json(503, json!({ "error": "busy" })));
    let (p, reg) = held(gw.url(), 600, &[200, 400]);
    let (steps, took, off) = asked_in_turn(&p, &reg, 4, "s-busy");
    assert_eq!(outcomes(&steps), ["failed", "failed", "failed", "skipped"], "{steps:?}");
    for s in &steps[..3] {
        assert_eq!(s["tries"], 2, "a try its pause would bring past the deadline is not made: {s}");
        let why = s["why"].as_str().unwrap();
        assert!(why.starts_with("HTTP 503") && why.contains("the last of 2 tries") && why.contains("would not begin in the time"), "{why}");
    }
    assert!(took[..3].iter().all(|t| *t < Duration::from_millis(600)), "each fails before the deadline: {took:?}");
    assert!(off, "the third failure switches it off, as without a deadline");
    assert_eq!(gw.seen().len(), 6, "the fourth line makes no call");
}

#[test]
fn a_decider_that_cannot_be_reached_behind_a_held_line_fails_within_the_time_and_three_such_lines_switch_it_off() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let (p, reg) = held(format!("http://127.0.0.1:{port}"), 600, &[200, 400]);
    let (steps, took, off) = asked_in_turn(&p, &reg, 4, "s-refused");
    assert_eq!(outcomes(&steps), ["failed", "failed", "failed", "skipped"], "{steps:?}");
    assert!(steps[..3].iter().all(|s| s["why"].as_str().unwrap().starts_with("could not reach it") && s["tries"] == 2), "no reply, and its tries counted: {steps:?}");
    assert!(took[..3].iter().all(|t| *t < Duration::from_millis(600)), "{took:?}");
    assert!(off);
}

#[test]
fn a_call_the_deadline_cuts_off_names_each_of_its_tries_in_its_step() {
    let gw = Mock::start(|_, n| if n == 0 { Say::Json(503, json!({ "error": "busy" })) } else { Say::After(Duration::from_secs(3), Box::new(Say::Json(503, json!({ "error": "late" })))) });
    let (p, reg) = held(gw.url(), 600, &[100, 100]);
    let (steps, took, off) = asked_in_turn(&p, &reg, 1, "s-cut");
    let s = &steps[0];
    assert_eq!((s["outcome"].as_str(), s["tries"].as_u64()), (Some("timeout"), Some(2)), "{s}");
    let why = s["why"].as_str().unwrap();
    assert!(why.contains("600 ms") && why.contains("HTTP 503: ") && why.contains("no reply yet"), "the try still out first, then the busy one: {why}");
    assert!(why.find("no reply yet") < why.find("HTTP 503"), "the last try first: {why}");
    assert!(took[0] >= Duration::from_millis(600) && took[0] < Duration::from_secs(2), "{took:?}");
    assert!(!off);
}

// ---- the model answerer ----

fn model_answerer(mock: &Mock) -> ModelAnswerer {
    let client = Client::new(Box::new(Openai), net(), &format!("{}/v1", mock.url()), "k-secret");
    ModelAnswerer::new(ModelConfig { id: "light".into(), model: "vendor/small".into(), zone: None, base: mock.url() }, client)
}

fn chat(text: &str) -> Say {
    Say::Sse(vec![json!({ "choices": [{ "delta": { "content": text } }] }).to_string(), json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] }).to_string()])
}

#[test]
fn a_model_is_asked_for_one_json_object_and_nothing_else() {
    let mock = Mock::start(|_, _| chat("Sure!\n```json\n{\"answer\": \"risky\", \"confidence\": 0.7, \"why\": \"the build is red\"}\n```"));
    let m = model_answerer(&mock);
    let (a, c) = said(m.offer(&question(opts(&["safe", "risky"]))));
    assert_eq!((a, (c * 10.0).round()), (Answer::Pick { id: "risky".into() }, 7.0));
    let req = mock.seen()[0].json();
    assert_eq!(req["max_tokens"], 512);
    assert!(req["messages"][0]["content"].as_str().unwrap().contains("only a JSON object"));
    let ask = req["messages"][1]["content"].as_str().unwrap();
    assert!(ask.contains("which one?") && ask.contains("fix the build") && ask.contains("- safe: the safe way") && ask.contains("- risky: the risky way"), "{ask}");
    assert!(req.get("tools").is_none());
    assert_eq!((m.id(), m.model().as_str()), ("model:light", "vendor/small"));
    let yes = Mock::start(|_, _| chat("{\"answer\":\"Yes\",\"confidence\":0.95,\"why\":\"x\"}"));
    assert_eq!(said(model_answerer(&yes).offer(&question(AskShape::YesNo))).0, Answer::Yes);
}

#[test]
fn a_model_that_does_not_answer_as_asked_has_failed() {
    for (reply, says) in [
        ("I think the second.", "not the JSON object"),
        ("{\"answer\":\"maybe\",\"confidence\":0.5}", "not one that was offered"),
        ("{\"answer\":\"safe\"}", "no confidence"),
        ("", "not the JSON object"),
    ] {
        let mock = Mock::start(move |_, _| chat(reply));
        let shape = if reply.contains("maybe") { AskShape::YesNo } else { opts(&["safe", "risky"]) };
        let why = failed(model_answerer(&mock).offer(&question(shape)));
        assert!(why.contains(says), "{reply}: {why}");
    }
    let down = Mock::start(|_, _| Say::Text(500, "oops".into()));
    assert!(failed(model_answerer(&down).offer(&question(AskShape::YesNo))).contains("HTTP 500"));
    let none = Mock::start(|_, _| chat("{}"));
    assert!(matches!(model_answerer(&none).offer(&question(AskShape::Text)), Offer::Pass { .. }));
    assert!(none.seen().is_empty());
}

#[test]
fn a_decider_says_what_its_reply_reported_it_cost_and_otherwise_it_is_unknown() {
    // tokens only (the shape of `judgment`): the tokens are known, the price is not, and it is not guessed
    let mock = Mock::start(|_, _| judgment(json!({ "q": { "type": "noul", "noul": 0.9 } })));
    let (offer, paid) = decider(&mock, DeciderWire::Systemone).offer_paid(&question(AskShape::YesNo));
    assert_eq!(said(offer).0, Answer::Yes);
    assert_eq!(paid, Some(Paid { usd: None, tokens_in: 9, tokens_out: 0 }));
    // a usage with a price
    let priced = Mock::start(|_, _| Say::Json(200, json!({ "answers": { "q": { "type": "noul", "noul": 0.9 } }, "usage": { "input_tokens": 120, "output_tokens": 7, "cost_usd": 0.0004 } })));
    let (_, paid) = decider(&priced, DeciderWire::Systemone).offer_paid(&question(AskShape::YesNo));
    assert_eq!(paid, Some(Paid { usd: Some(0.0004), tokens_in: 120, tokens_out: 7 }));
    // no usage at all: nothing is known of it
    let bare = Mock::start(|_, _| Say::Json(200, json!({ "answers": { "q": { "type": "noul", "noul": 0.9 } } })));
    let (_, paid) = decider(&bare, DeciderWire::Systemone).offer_paid(&question(AskShape::YesNo));
    assert_eq!(paid, Some(Paid { usd: None, tokens_in: 0, tokens_out: 0 }));
    // a reply that could not be read was still a reply that was paid for
    let odd = Mock::start(|_, _| Say::Json(200, json!({ "answers": {}, "usage": { "input_tokens": 5, "output_tokens": 1 } })));
    let (offer, paid) = decider(&odd, DeciderWire::Systemone).offer_paid(&question(AskShape::YesNo));
    failed(offer);
    assert_eq!(paid.map(|p| (p.usd, p.tokens_in)), Some((None, 5)));
    // nothing was sent, or nothing came back: nothing was billed, and that is known
    let (offer, paid) = decider(&mock, DeciderWire::Systemone).offer_paid(&question(AskShape::Text));
    assert!(matches!(offer, Offer::Pass { .. }));
    assert_eq!(paid, Some(Paid { usd: Some(0.0), tokens_in: 0, tokens_out: 0 }));
    let down = Mock::start(|_, _| Say::Text(400, "no".into()));
    let (_, paid) = decider(&down, DeciderWire::Systemone).offer_paid(&question(AskShape::YesNo));
    assert_eq!(paid.and_then(|p| p.usd), Some(0.0));
}

#[test]
fn a_model_says_what_its_usage_reported_it_cost_and_otherwise_it_is_unknown() {
    let said_cost = |usage: Value| {
        let usage = usage.clone();
        Mock::start(move |_, _| {
            let words = "{\"answer\": \"safe\", \"confidence\": 0.9, \"why\": \"x\"}";
            Say::Sse(vec![
                json!({ "choices": [{ "delta": { "content": words } }] }).to_string(),
                json!({ "choices": [{ "delta": {}, "finish_reason": "stop" }] }).to_string(),
                json!({ "choices": [], "usage": usage }).to_string(),
            ])
        })
    };
    let priced = said_cost(json!({ "prompt_tokens": 120, "completion_tokens": 7, "cost": 0.0003 }));
    let (offer, paid) = model_answerer(&priced).offer_paid(&question(opts(&["safe", "risky"])));
    assert_eq!(said(offer).0, Answer::Pick { id: "safe".into() });
    assert_eq!(paid, Some(Paid { usd: Some(0.0003), tokens_in: 120, tokens_out: 7 }));
    let unpriced = said_cost(json!({ "prompt_tokens": 120, "completion_tokens": 7 }));
    let (_, paid) = model_answerer(&unpriced).offer_paid(&question(opts(&["safe", "risky"])));
    assert_eq!(paid, Some(Paid { usd: None, tokens_in: 120, tokens_out: 7 }), "a gateway that gives no price leaves it unknown");
    let none = Mock::start(|_, _| chat("{}"));
    let (_, paid) = model_answerer(&none).offer_paid(&question(AskShape::Text));
    assert_eq!(paid, Some(Paid { usd: Some(0.0), tokens_in: 0, tokens_out: 0 }), "nothing was sent for a text");
}

// ---- the walk, with real answerers in it ----

fn tables() -> Tables {
    Tables::load(vec![base_layer()]).0
}

fn point(id: &str) -> AskPoint {
    points(&tables()).0.into_iter().find(|p| p.id == id).unwrap()
}

fn gate() -> Gate {
    Gate::new(Gates::load(&tables()).0, Grants::new("s"))
}

#[test]
fn where_a_question_is_going_decides_whether_it_goes() {
    let gateway = Mock::start(|_, _| judgment(json!({ "q": { "type": "choice", "choice": "a", "confidence": 0.9 } })));
    // a gateway on another host, reached by the proxy that stands in for the network
    let proxy = Fixture::start(gateway.addr);
    let remote = |zone: Option<&str>| {
        Arc::new(Decider::new(DeciderConfig {
            id: "jev".into(),
            wire: DeciderWire::Systemone,
            base: format!("http://gateway.test:{}", gateway.addr.port()),
            key: "k".into(),
            model: "jev-latest".into(),
            zone: zone.map(String::from),
            net: net().proxied(Proxy::Url(proxy.url())),
            backoff: vec![],
        }))
    };
    let p = point("pick");
    let mut q = question(opts(&["a", "b"]));
    q.point = "pick".into();
    let steps = |notes: &[j4n_core::answer::chain::Note], kind: &str| notes.iter().filter(|n| n.kind == kind).count();
    let state = Answerers::new();
    let mk = |reg: Registry| walk(&p, &q, &reg, &state, &Ledger::new(), 1_000, true);

    // project data may go to a remote zone: the question leaves, and the Log is told that it did
    let mut reg = Registry::new().with_egress(Arc::new(gate()));
    reg.register(remote(None));
    let (w, notes) = mk(reg);
    assert!(matches!(w, Walk::Answered(_)), "{w:?}");
    assert_eq!(steps(&notes, "ask.egress"), 1);
    let eg = notes.iter().find(|n| n.kind == "ask.egress").unwrap();
    assert_eq!((eg.data["zone"].clone(), eg.data["class"].clone(), eg.data["answerer"].clone()), (json!("any"), json!("project"), json!("decider:jev")));
    assert_eq!(proxy.calls().len(), 1);

    // private data does not go to a remote zone without a yes, which a decider cannot be given: skipped, nothing sent
    let mut private = p.clone();
    private.data = j4n_core::schema::DataClass::Private;
    let mut reg = Registry::new().with_egress(Arc::new(gate()));
    reg.register(remote(None));
    let (w, notes) = walk(&private, &q, &reg, &state, &Ledger::new(), 1_000, true);
    assert!(matches!(w, Walk::Fallback(_)), "{w:?}");
    assert_eq!((steps(&notes, "ask.egress"), proxy.calls().len()), (0, 1));
    let skipped = notes.iter().find(|n| n.data["answerer"] == "decider:jev" && n.data["outcome"] == "skipped").unwrap();
    assert!(skipped.data["why"].as_str().unwrap().contains("needs a yes"), "{skipped:?}");

    // secret data never goes anywhere
    let mut secret = p.clone();
    secret.data = j4n_core::schema::DataClass::Secret;
    let (_, notes) = walk(&secret, &q, &reg, &state, &Ledger::new(), 1_000, true);
    assert!(notes.iter().any(|n| n.data["why"].as_str().is_some_and(|w| w.contains("blocked"))));
    assert_eq!(proxy.calls().len(), 1);

    // with nothing to check it, an answerer with a zone is not called at all
    let mut bare = Registry::new();
    bare.register(remote(None));
    let (w, notes) = walk(&p, &q, &bare, &state, &Ledger::new(), 1_000, true);
    assert!(matches!(w, Walk::Fallback(_)));
    assert!(notes.iter().any(|n| n.data["why"].as_str().is_some_and(|w| w.contains("nothing checks"))));
    assert_eq!(proxy.calls().len(), 1);

    // and a gateway on this machine is the local zone, where private data may go
    let local = Arc::new(decider(&gateway, DeciderWire::Systemone));
    let mut reg = Registry::new().with_egress(Arc::new(gate()));
    reg.register(local);
    let (w, notes) = walk(&private, &q, &reg, &state, &Ledger::new(), 1_000, true);
    assert!(matches!(w, Walk::Answered(_)), "{w:?}");
    assert_eq!(notes.iter().find(|n| n.kind == "ask.egress").unwrap().data["zone"], "local");
    assert_eq!(zone_of("http://[::1]:9/x", Some("trusted")), "local");
    assert_eq!(zone_of("https://api.example.com/v1", Some("trusted")), "trusted");
    assert_eq!(zone_of("https://api.example.com/v1", None), "any");
}

#[test]
fn a_decider_that_keeps_failing_is_not_called_and_nothing_leaves_after_the_third() {
    let gateway = Mock::start(|_, _| Say::Json(500, json!({ "error": "down" })));
    let dir = Scratch::new("s10");
    let clock = Arc::new(ManualClock::at(1_000));
    let (log, problems) = Log::open(&dir.join(".j4n"), Scope::Project, Opts { segment_bytes: 8 << 20, max_line: 1 << 20, checkpoint_every: 1000, clock: clock.clone() }, Redactor::new()).unwrap();
    assert!(problems.is_empty());
    let state = Answerers::new();
    let folds = Folds::new(&dir.join("folds"));
    assert!(folds.add(Box::new(state.clone()), 0).is_empty());
    folds.attach(&log).unwrap();
    let mut reg = Registry::new().with_egress(Arc::new(gate()));
    reg.register(Arc::new(Decider::new(DeciderConfig { backoff: vec![], ..decider_cfg(&gateway) })));
    let p = point("retry");
    let q = |i: usize| Question { ask: format!("retry#{i}"), point: "retry".into(), asker: "front".into(), thread: None, text: format!("how heavy {i}"), shape: opts(&["retry", "escalate", "stop"]), goal: "x".into(), act: None };
    let ask = |i: usize| {
        let (w, notes) = walk(&p, &q(i), &reg, &state, &Ledger::new(), clock.now_ms(), true);
        for n in notes {
            log.append(New::of(&n.kind, Actor::Core, n.data)).unwrap();
        }
        log.sync();
        w
    };
    for i in 0..3 {
        clock.advance(1_000);
        assert!(matches!(ask(i), Walk::Fallback(_)), "the fallback stands in");
    }
    assert_eq!(gateway.seen().len(), 3);
    let egress = log.read(0).filter(|e| e.kind == "ask.egress").count();
    assert_eq!(egress, 3);
    clock.advance(1_000);
    assert!(matches!(ask(3), Walk::Fallback(_)));
    assert_eq!(gateway.seen().len(), 3, "the fourth ask makes no call");
    assert_eq!(log.read(0).filter(|e| e.kind == "ask.egress").count(), 3, "and no egress event");
}

fn decider_cfg(mock: &Mock) -> DeciderConfig {
    DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: mock.url(), key: "k".into(), model: "jev-latest".into(), zone: None, net: net(), backoff: vec![] }
}

#[test]
fn keyless_the_answers_are_the_fallbacks() {
    // no decider and no model installed: every point still answers, by its rule, its rank or its fallback
    let reg = Registry::new().with_egress(Arc::new(gate()));
    let state = Answerers::new();
    for id in ["pick", "retry"] {
        let p = point(id);
        let q = Question { ask: format!("{id}#1"), point: id.into(), asker: "front".into(), thread: None, text: "q".into(), shape: opts(&["none", "retry", "escalate", "stop"]), goal: "g".into(), act: None };
        let (w, notes) = walk(&p, &q, &reg, &state, &Ledger::new(), 1_000, true);
        assert!(matches!(w, Walk::Fallback(_)), "{id}: {w:?}");
        assert!(notes.iter().all(|n| n.kind != "ask.egress"), "{id}: nothing left");
    }
}

// ---- the kept connections ----

fn yes() -> KeptSay {
    KeptSay::Json(json!({ "model": "jev-latest", "answers": { "q": { "type": "noul", "noul": 0.9 } }, "usage": { "input_tokens": 9, "output_tokens": 0 } }))
}

fn kept_decider(gw: &Kept, net: Net, backoff: Vec<Duration>) -> Decider {
    Decider::new(DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: gw.url(), key: "k-secret".into(), model: "jev-latest".into(), zone: None, net, backoff })
}

#[test]
fn the_asks_of_one_decider_go_over_one_kept_connection() {
    let gw = Kept::start(|_, _| yes());
    let d = kept_decider(&gw, net(), vec![]);
    for _ in 0..3 {
        assert_eq!(said(d.offer(&question(AskShape::YesNo))).0, Answer::Yes);
    }
    assert_eq!((gw.connections(), gw.seen().len()), (1, 3), "three asks, one connection");
}

#[test]
fn a_kept_connection_the_server_drops_under_an_ask_is_tried_again_at_once_on_a_new_one() {
    // the second request on any connection is read and dropped, as a server that closed a kept connection just then
    let gw = Kept::start(|_, on_conn| if on_conn == 1 { KeptSay::Close } else { yes() });
    let d = kept_decider(&gw, net(), vec![Duration::from_secs(3)]);
    assert_eq!(said(d.offer(&question(AskShape::YesNo))).0, Answer::Yes);
    let t = std::time::Instant::now();
    assert_eq!(said(d.offer(&question(AskShape::YesNo))).0, Answer::Yes);
    assert!(t.elapsed() < Duration::from_secs(2), "tried again at once, not after the 3 s pause: {:?}", t.elapsed());
    assert_eq!((gw.connections(), gw.seen().len()), (2, 3), "the dropped one, then once more on a new connection");
}

#[test]
fn two_accounts_never_share_a_kept_connection() {
    let gw = Kept::start(|_, _| yes());
    // each connector's client is its own, as `Connector::net` makes one per connector
    let (a, b) = (kept_decider(&gw, net(), vec![]), kept_decider(&gw, net(), vec![]));
    for d in [&a, &b, &a, &b] {
        assert_eq!(said(d.offer(&question(AskShape::YesNo))).0, Answer::Yes);
    }
    assert_eq!((gw.connections(), gw.seen().len()), (2, 4), "one connection each, kept for that account's next ask");
}

#[test]
fn each_answer_says_whether_it_came_over_a_kept_connection_and_when_its_reply_came() {
    let gw = Kept::start(|_, on_conn| if on_conn == 1 { KeptSay::After(Duration::from_millis(150), Box::new(yes())) } else { yes() });
    let d = kept_decider(&gw, net(), vec![]);
    let (first, _, a) = d.offer_traced(&question(AskShape::YesNo));
    let (second, _, b) = d.offer_traced(&question(AskShape::YesNo));
    assert_eq!((said(first).0, said(second).0), (Answer::Yes, Answer::Yes));
    let (a, b) = (a.expect("a trip"), b.expect("a trip"));
    assert!(!a.reused && b.reused, "{a:?} {b:?}");
    assert!(b.first_byte_ms >= 150, "the reply's head came after the server's wait: {b:?}");
    // nothing sent, no trip
    assert_eq!(d.offer_traced(&question(AskShape::Text)).2, None);
}

#[test]
fn a_kept_connection_that_hears_nothing_fails_within_the_idle_wait() {
    // a kept connection waits for its reply's head with no bound of its own: the client's round is bounded instead
    let gw = Kept::start(|_, on_conn| if on_conn == 1 { KeptSay::After(Duration::from_secs(5), Box::new(yes())) } else { yes() });
    let d = kept_decider(&gw, net().idle(Duration::from_millis(400)), vec![]);
    assert_eq!(said(d.offer(&question(AskShape::YesNo))).0, Answer::Yes);
    let t = std::time::Instant::now();
    let why = failed(d.offer(&question(AskShape::YesNo)));
    assert!(t.elapsed() < Duration::from_secs(2), "{why} after {:?}", t.elapsed());
    assert_eq!(gw.seen().len(), 2, "a call that timed out is not sent again at once: {why}");
}

#[test]
fn getting_ready_opens_the_connections_a_line_s_questions_then_go_over_and_asks_nothing() {
    let gw = Kept::start_with_heads(4, |_, _| yes());
    let d = Arc::new(kept_decider(&gw, net(), vec![]));
    d.warm();
    let heads = || gw.seen().iter().filter(|s| s.method == "HEAD").count();
    let t = std::time::Instant::now();
    while heads() < 4 && t.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!((heads(), gw.connections()), (4, 4), "four, as many as a line's questions at once");
    assert!(gw.seen().iter().all(|s| s.method == "HEAD" && !s.headers.contains_key("authorization") && s.body.is_empty()), "no key, no body, no question");
    // the four questions a line puts at once each find a connection ready
    let asks: Vec<_> = (0..4).map(|_| { let d = d.clone(); std::thread::spawn(move || d.offer_traced(&question(AskShape::YesNo)).2) }).collect();
    let trips: Vec<_> = asks.into_iter().map(|h| h.join().unwrap().expect("a trip")).collect();
    assert!(trips.iter().all(|t| t.reused), "{trips:?}");
    assert_eq!(gw.connections(), 4);
    // a route that just carried calls is not warmed again
    d.warm();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(heads(), 4);
    // with no key there is nothing to get ready for
    let keyless = Kept::start(|_, _| yes());
    let none = Decider::new(DeciderConfig { key: String::new(), ..decider_cfg_at(&keyless.url()) });
    none.warm();
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(keyless.connections(), 0);
}

fn decider_cfg_at(base: &str) -> DeciderConfig {
    DeciderConfig { id: "jev".into(), wire: DeciderWire::Systemone, base: base.into(), key: "k".into(), model: "jev-latest".into(), zone: None, net: net(), backoff: vec![] }
}

#[test]
fn asks_that_all_find_their_kept_connections_dropped_at_once_keep_the_new_ones_they_open() {
    // while `dropping`, an ask on a connection that has carried one is read, held a while so that all four are in, and dropped; every
    // answer is held a while too, so the four asks and the four sent again each overlap
    let dropping = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let held = |say: KeptSay| KeptSay::After(Duration::from_millis(300), Box::new(say));
    let gw = Kept::start({
        let dropping = dropping.clone();
        move |_, on_conn| if on_conn >= 1 && dropping.load(std::sync::atomic::Ordering::SeqCst) { held(KeptSay::Close) } else { held(yes()) }
    });
    let d = Arc::new(kept_decider(&gw, net(), vec![]));
    let four = || -> Vec<j4n_core::answer::Trip> {
        let asks: Vec<_> = (0..4).map(|_| { let d = d.clone(); std::thread::spawn(move || d.offer_traced(&question(AskShape::YesNo))) }).collect();
        asks.into_iter().map(|h| { let (offer, _, trip) = h.join().unwrap(); assert_eq!(said(offer).0, Answer::Yes); trip.expect("a trip") }).collect()
    };
    four();
    assert_eq!(gw.connections(), 4, "four asks at once, four connections kept");
    dropping.store(true, std::sync::atomic::Ordering::SeqCst);
    four();
    assert_eq!((gw.connections(), gw.seen().len()), (8, 12), "each dropped ask sent once more, on a new connection");
    dropping.store(false, std::sync::atomic::Ordering::SeqCst);
    let after = four();
    assert!(after.iter().all(|t| t.reused), "the next asks find the connections the asks sent again opened: {after:?}");
    assert_eq!(gw.connections(), 8, "all four were kept, not only the last one's");
}

#[test]
fn a_decider_whose_key_is_read_live_is_got_ready_and_says_how_its_call_went() {
    // the four heads are answered together: on a loaded machine one of them could otherwise end before the last began and lend it its connection
    let gw = Kept::start_with_heads(4, |_, _| yes());
    let (jev, keys) = live_decider(&gw.url());
    assert!(!jev.ready(), "made with no key, as where keys are read live");
    keys.put("jev", "k-typed-later");
    assert!(jev.ready(), "the key typed while J4n runs");
    jev.warm();
    let t = std::time::Instant::now();
    while gw.seen().iter().filter(|s| s.method == "HEAD").count() < 4 && t.elapsed() < Duration::from_secs(90) {
        std::thread::sleep(Duration::from_millis(10));
    }
    // the client gives a connection back to its pool once it has read the head; nothing outside it says when, so the ask waits a while
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(gw.connections(), 4, "got ready through the wrapper of a live key");
    let (offer, _, trip) = jev.offer_traced(&question(AskShape::YesNo));
    assert_eq!(said(offer).0, Answer::Yes);
    assert!(trip.is_some_and(|t| t.reused), "the wrapper says how the call went: {trip:?}");
}

#[test]
fn a_decider_whose_key_is_read_live_makes_no_try_past_the_time_a_held_line_gives() {
    let gw = Mock::start(|_, _| Say::Json(503, json!({ "error": "busy" })));
    let (jev, keys) = live_decider(&gw.url());
    keys.put("jev", "k-typed-later");
    let t = std::time::Instant::now();
    let (offer, _, trip) = jev.offer_within(&question(AskShape::YesNo), &j4n_core::answer::Within::new(t + Duration::from_secs(1)));
    let why = failed(offer);
    assert!(why.contains("would not begin in the time"), "its 2 s pause would end past the second it has: {why}");
    assert!(t.elapsed() < Duration::from_secs(1), "{:?}", t.elapsed());
    assert_eq!((trip.map(|t| t.tries), gw.seen().len()), (Some(1), 1));
}

/// The connector `jev` at `url` as the start makes it where keys are read live, and the folder its key is typed into.
fn live_decider(url: &str) -> (Arc<dyn Answerer>, Scratch) {
    let text = format!("api = 1\n[[connector]]\nid = \"jev\"\nis = \"decider\"\ndialect = \"systemone\"\nurl = \"{url}\"\nkey = \"env:J4N_NOBODY_SETS_THIS_DECIDER_KEY\"\n");
    let (tables, problems) = Tables::load(vec![j4n_core::table::Layer::new(j4n_core::table::LayerKind::User, "mine", vec![j4n_core::table::SourceFile { path: "connectors/mine.toml".into(), text }])]);
    assert!(problems.is_empty(), "{problems:?}");
    let (mut list, problems) = j4n_connect::manifest::Connectors::load(&tables);
    assert!(problems.is_empty(), "{problems:?}");
    let keys = Scratch::new("live-keys");
    list.keep_keys(keys.path(), &[]);
    let read = |_: &str, r: &str| -> Result<String, String> { r.strip_prefix("file:").and_then(|p| std::fs::read_to_string(p).ok()).map(|v| v.trim().to_string()).ok_or_else(|| "not set".into()) };
    list.set_secret(Arc::new(read));
    let all = list.answerers(&read);
    let [jev] = all.as_slice() else { panic!("one answerer: {:?}", all.iter().map(|a| a.id()).collect::<Vec<_>>()) };
    (jev.clone(), keys)
}
