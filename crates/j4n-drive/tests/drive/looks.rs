//! The terminal as a surface: a shell's prompt marks made into command blocks, and `j4n form`'s spec, keys and answers.

use super::{env, scratch, terms};
use j4n_drive::form::{self, Form, Key};
use j4n_drive::term::marks::{BASHRC, Mark, Scan};
use j4n_drive::term::{Spec, Until};
use serde_json::json;
use std::time::Duration;

/// A mark is found whichever way the reads cut it, ended by BEL or by ESC \; another OSC, or one too long to be a mark, is not one.
#[test]
fn the_marks_are_found_across_reads_and_nothing_else_is_one() {
    let mut s = Scan::default();
    let bytes = b"\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]0;title\x07\x1b]133;C\x1b\\out\r\n\x1b]133;D;2\x07";
    let mut got = Vec::new();
    for chunk in bytes.chunks(3) {
        got.extend(s.feed(chunk).into_iter().map(|(_, m)| m));
    }
    assert_eq!(got, vec![Mark::Prompt, Mark::Line, Mark::Output, Mark::Done(Some(2))]);
    let mut s = Scan::default();
    let all = s.feed(b"x\x1b]133;D\x07");
    assert_eq!(all, vec![(9, Mark::Done(None))], "the offset is just past the mark");
    assert!(Scan::default().feed(b"\x1b]133;Aaaaaaaaaaaaaaaaaaaaaaaaaaa\x07").is_empty());
    assert!(Scan::default().feed(b"\x1b]1337;A\x07\x1b[31m").is_empty());
}

/// A bash with J4n's rc speaks the marks: three commands become three blocks, each with its line, its output and its exit status, and
/// the value carries them only to a look that draws them.
#[test]
fn a_bash_with_the_marks_gives_a_block_per_command() {
    if std::process::Command::new("bash").arg("--version").output().is_err() {
        return;
    }
    let dir = scratch("marks");
    std::fs::write(dir.join("rc"), BASHRC).unwrap();
    // a home of its own: the operator's login files are not read here
    let mut e = env();
    e.push(("HOME".into(), dir.display().to_string()));
    std::fs::write(dir.join(".bash_profile"), "PS1='$ '\n").unwrap();
    let argv: Vec<String> = vec!["bash".into(), "--rcfile".into(), dir.join("rc").display().to_string(), "-i".into()];
    let t = terms();
    let spec = Spec { task: "m1".into(), name: "sh".into(), argv: argv.clone(), cwd: dir.clone(), cols: 60, rows: 12, env: e, ..Spec::default() };
    let s = t.start(&spec, t.walls.argv(&argv, false).unwrap()).unwrap().0;
    let count = |s: &j4n_drive::term::Session| s.value()["count"].as_u64().unwrap_or(0);
    for (n, line) in ["echo one", "false", "printf 'a\\nb\\n'"].iter().enumerate() {
        s.type_in(format!("{line}\r").as_bytes()).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while count(&s) < n as u64 + 1 && std::time::Instant::now() < end {
            s.wait(&Until::Change, Duration::from_millis(200));
        }
    }
    let v = s.value();
    assert_eq!(v["marks"], json!(true), "{v}");
    assert!(v.get("blocks").is_none(), "a raw look gets no blocks: {v}");
    s.set_look("blocks").unwrap();
    assert!(s.set_look("fancy").is_err());
    let v = s.value();
    let b = v["blocks"].as_array().unwrap_or_else(|| panic!("{v}"));
    assert_eq!(b.len(), 3, "{v}");
    assert_eq!((b[0]["cmd"].clone(), b[0]["out"].clone(), b[0]["exit"].clone()), (json!("echo one"), json!(["one"]), json!(0)), "{v}");
    assert_eq!((b[1]["cmd"].clone(), b[1]["exit"].clone()), (json!("false"), json!(1)), "{v}");
    assert_eq!(b[2]["out"], json!(["a", "b"]), "{v}");
    assert_eq!(b[0]["prompt"], json!("$"), "{v}");
    assert_eq!(v["look"], json!("blocks"));
    assert!(v["live"]["from"].is_u64() && v["live"].get("cmd").is_none(), "at the prompt: {v}");
    // past a full history the rows still line up: the command after a long output is a block of its own
    for (n, line) in ["seq 1 1500", "echo after"].iter().enumerate() {
        s.type_in(format!("{line}\r").as_bytes()).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while count(&s) < n as u64 + 4 && std::time::Instant::now() < end {
            s.wait(&Until::Change, Duration::from_millis(200));
        }
    }
    let v = s.value();
    let b = v["blocks"].as_array().unwrap_or_else(|| panic!("{v}"));
    assert_eq!(b.len(), 5, "{v}");
    assert_eq!((b[3]["more"].clone(), b[4]["cmd"].clone(), b[4]["out"].clone()), (json!(320), json!("echo after"), json!(["after"])), "{v}");
    assert_eq!(b[4]["prompt"], json!("$"), "{v}");
    t.end("m1");
}

/// A zsh started from J4n's `ZDOTDIR` speaks the same marks through precmd and preexec, after the operator's own `.zshrc`: a block per
/// command with its line, output and exit status. Skipped where no zsh is installed.
#[test]
fn a_zsh_with_the_marks_gives_a_block_per_command() {
    if !std::process::Command::new("sh").args(["-c", "command -v zsh"]).output().is_ok_and(|o| o.status.success()) {
        eprintln!("no zsh here: skipped");
        return;
    }
    let dir = scratch("zmarks");
    let zdot = dir.join("zdot");
    std::fs::create_dir_all(&zdot).unwrap();
    for (name, text) in j4n_drive::term::marks::zsh() {
        std::fs::write(zdot.join(name), text).unwrap();
    }
    // the operator's own files, in a home of its own: a prompt, and a precmd of theirs the marks go round
    std::fs::write(dir.join(".zshrc"), "PS1='%% '\nunsetopt PROMPT_SP\nmine() { : }\nprecmd_functions+=(mine)\n").unwrap();
    let mut e = env();
    e.push(("HOME".into(), dir.display().to_string()));
    e.push(("ZDOTDIR".into(), zdot.display().to_string()));
    let argv: Vec<String> = vec!["zsh".into(), "-i".into()];
    let t = terms();
    let spec = Spec { task: "z1".into(), name: "zsh".into(), argv: argv.clone(), cwd: dir.clone(), cols: 60, rows: 12, env: e, ..Spec::default() };
    let s = t.start(&spec, t.walls.argv(&argv, false).unwrap()).unwrap().0;
    let count = |s: &j4n_drive::term::Session| s.value()["count"].as_u64().unwrap_or(0);
    for (n, line) in ["echo one", "false", "printf 'a\\nb\\n'"].iter().enumerate() {
        s.type_in(format!("{line}\r").as_bytes()).unwrap();
        let end = std::time::Instant::now() + Duration::from_secs(5);
        while count(&s) < n as u64 + 1 && std::time::Instant::now() < end {
            s.wait(&Until::Change, Duration::from_millis(200));
        }
    }
    s.set_look("blocks").unwrap();
    let v = s.value();
    assert_eq!(v["marks"], json!(true), "{v}");
    let b = v["blocks"].as_array().unwrap_or_else(|| panic!("{v}"));
    assert_eq!(b.len(), 3, "{v}");
    assert_eq!((b[0]["cmd"].clone(), b[0]["out"].clone(), b[0]["exit"].clone()), (json!("echo one"), json!(["one"]), json!(0)), "{v}");
    assert_eq!((b[1]["cmd"].clone(), b[1]["exit"].clone()), (json!("false"), json!(1)), "{v}");
    assert_eq!(b[2]["out"], json!(["a", "b"]), "{v}");
    assert_eq!(b[0]["prompt"], json!("%"), "{v}");
    t.end("z1");
}

/// A spec reads with its kinds and options, refuses what is not one, and loses its control characters.
#[test]
fn a_form_spec_reads_and_refuses() {
    let spec = form::parse(r#"{"title": "Pick", "questions": [{"id": "c", "kind": "choice", "text": "Which?\u001b[2J", "options": ["red", {"id": "b", "label": "blue"}]}, {"kind": "text", "text": "Why?"}]}"#).unwrap();
    assert_eq!(spec.questions.len(), 2);
    assert_eq!(spec.questions[0].options, vec![("red".to_string(), "red".to_string()), ("b".to_string(), "blue".to_string())]);
    assert!(!spec.questions[0].text.contains('\u{1b}'), "{:?}", spec.questions[0].text);
    assert_eq!(spec.questions[1].id, "q2", "an id is made when none is given");
    for bad in [r#"{"questions": []}"#, r#"{"questions": [{"kind": "choice", "text": "x"}]}"#, r#"{"questions": [{"kind": "slider", "text": "x"}]}"#, r#"{"questions": [{"id": "a", "text": "x"}, {"id": "a", "text": "y"}]}"#, "nope"] {
        assert!(form::parse(bad).is_err(), "{bad}");
    }
}

/// A choice and a text answered by keys print the answers by id; a one-question form is a reply to an ask; Esc cancels.
#[test]
fn a_form_is_answered_by_keys() {
    let spec = form::parse(r#"{"questions": [{"id": "colour", "kind": "choice", "text": "Which colour?", "options": ["red", "green", "blue"]}, {"id": "why", "kind": "text", "text": "Why?"}]}"#).unwrap();
    let mut f = Form::new(spec);
    for k in form::keys(b"\x1b[B\x1bOB\r") {
        f.key(k);
    }
    assert_eq!(f.at, 1, "down twice and Enter picked blue");
    for k in form::keys("it is calm\x7fm\r".as_bytes()) {
        f.key(k);
    }
    assert_eq!(f.result(), json!({ "answers": { "colour": "blue", "why": "it is calm" } }));
    assert!(f.draw(60, 20).contains("Which colour?"), "the answered question stays in view");
    assert_eq!(f.reply(), None, "two questions are no reply to one ask");

    let one = |text: &str, keys: &[u8]| {
        let mut f = Form::new(form::parse(text).unwrap());
        form::keys(keys).into_iter().for_each(|k| f.key(k));
        f
    };
    let pick = one(r#"{"questions": [{"kind": "choice", "text": "x", "options": ["a", "b"]}]}"#, b"2");
    assert_eq!(pick.reply(), Some(json!({ "reply": "pick", "id": "b" })));
    let text = one(r#"{"questions": [{"kind": "text", "text": "x"}]}"#, b"\rhi\r");
    assert_eq!(text.reply(), Some(json!({ "reply": "text", "text": "hi" })), "an empty line is no answer");
    let yes = one(r#"{"questions": [{"kind": "yesno", "text": "x"}]}"#, b"n");
    assert_eq!((yes.result(), yes.reply()), (json!({ "answers": { "q1": false } }), None), "a yes or a no answers no ask");
    let multi = one(r#"{"questions": [{"kind": "multi", "text": "x", "options": ["a", "b", "c"]}]}"#, b" \x1b[B\x1b[B \r");
    assert_eq!(multi.result(), json!({ "answers": { "q1": ["a", "c"] } }));
    let gone = one(r#"{"questions": [{"kind": "text", "text": "x"}]}"#, b"ab\x1b");
    assert_eq!((gone.result(), gone.reply()), (json!({ "cancelled": true }), None));
    assert_eq!(form::keys(b"\x1b"), vec![Key::Esc]);
}
