//! No made-up key is in a golden. The files `release/fake-secrets.txt` lists hold keys that are made up on purpose (the tests, the
//! redactor's and the gate's rule tables), and the release's leak scan skips their shapes there, goldens included, since goldens live
//! under the tests. A golden is what a screen or a client was shown: a key in one is a key that got past the redactor. So every file
//! of a golden folder (each file under a crate's `tests/` that is not Rust) is looked through for each made-up key the listed files hold,
//! for the canary's keys of no vendor's shape, and for any word of a key's shape at all.

use crate::key_canary::{VALUES, forms};
use crate::support::{assert_clean, read_text, rel, root, walk};
use j4n_core::eval::glob_match;
use std::path::PathBuf;

/// The heads a key of a vendor's shape starts with, and how many characters of a key word must follow.
const SHAPES: [(&str, usize); 17] = [
    ("sk-ant-", 20),
    ("sk-or-v1-", 40),
    ("sk-proj-", 32),
    ("sk-", 32),
    ("ghp_", 30),
    ("gho_", 30),
    ("ghu_", 30),
    ("ghs_", 30),
    ("ghr_", 30),
    ("github_pat_", 40),
    ("AKIA", 16),
    ("ASIA", 16),
    ("AIza", 35),
    ("xoxb-", 10),
    ("xoxp-", 10),
    ("xoxa-", 10),
    ("xoxs-", 10),
];

/// The words of `text` a key is made of: runs of letters, digits, `_` and `-`.
fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).filter(|w| !w.is_empty())
}

/// Whether `word` has a key's shape: a vendor's head and enough after it, or a token in three parts as a JWT is.
fn keyish(word: &str) -> bool {
    SHAPES.iter().any(|(head, n)| word.strip_prefix(head).is_some_and(|rest| rest.len() >= *n && (*head != "sk-" || rest.chars().all(|c| c.is_ascii_alphanumeric()))))
}

/// The JWTs of `text`: three parts joined by dots, the first two opening a JSON object.
fn jwts(text: &str) -> usize {
    text.split(|c: char| c.is_whitespace() || "\"'`,;()[]{}<>=".contains(c))
        .filter(|t| {
            let p: Vec<&str> = t.split('.').collect();
            p.len() == 3 && p[0].starts_with("eyJ") && p[1].starts_with("eyJ") && p[0].len() >= 18 && p[1].len() >= 18 && p[2].len() >= 10
        })
        .count()
}

/// The made-up keys a text holds, each once.
fn keys_in(text: &str) -> Vec<String> {
    let mut keys: Vec<String> = words(text).filter(|w| keyish(w)).map(str::to_string).collect();
    keys.sort();
    keys.dedup();
    keys
}

/// What a golden holds that it must not: the place of each made-up key (by its number in `needles`, never its value), each word of a
/// key's shape, each JWT and each private key's head line.
fn hits(name: &str, text: &str, needles: &[String]) -> Vec<String> {
    let mut found: Vec<String> = needles.iter().enumerate().filter(|(_, n)| text.contains(n.as_str())).map(|(i, _)| format!("{name}: made-up key #{i}")).collect();
    let shaped = words(text).filter(|w| keyish(w)).count() + jwts(text);
    if shaped > 0 {
        found.push(format!("{name}: {shaped} word(s) of a key's shape"));
    }
    if text.contains("PRIVATE KEY-----") {
        found.push(format!("{name}: a private key"));
    }
    found
}

/// The patterns of `release/fake-secrets.txt`.
fn fake_globs() -> Vec<String> {
    let text = read_text(&root().join("release/fake-secrets.txt")).expect("release/fake-secrets.txt");
    text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).map(str::to_string).collect()
}

/// A golden: a file under a crate's `tests/` that is not Rust (screens, scenes, transcripts, JSON lines).
fn golden(rel: &str) -> bool {
    rel.starts_with("crates/") && rel.split('/').nth(2) == Some("tests") && !rel.ends_with(".rs")
}

fn files() -> Vec<(String, PathBuf)> {
    ["crates", "packs"].iter().flat_map(|d| walk(&root().join(d))).map(|p| (rel(&p), p)).collect()
}

/// The keys to look for: every key-shaped word of the files the list names (goldens aside), and each form of the canary's keys.
fn needles() -> Vec<String> {
    let globs = fake_globs();
    let mut all: Vec<String> = files()
        .into_iter()
        .filter(|(r, _)| !golden(r) && globs.iter().any(|g| glob_match(g, r)))
        .filter_map(|(_, p)| read_text(&p))
        .flat_map(|t| keys_in(&t))
        .collect();
    all.extend(VALUES.iter().flat_map(|c| forms(c.value)));
    with_tails(all)
}

/// The keys and the last [`TAIL`] characters of each long one: a frame that cuts a line shows a key's tail alone.
fn with_tails(keys: Vec<String>) -> Vec<String> {
    let tails: Vec<String> = keys.iter().filter(|k| k.len() >= 2 * TAIL).filter_map(|k| k.get(k.len() - TAIL..)).map(str::to_string).collect();
    let mut all: Vec<String> = keys.into_iter().chain(tails).collect();
    all.sort();
    all.dedup();
    all
}

/// How much of a long key's end is looked for alone.
const TAIL: usize = 12;

#[test]
fn no_golden_holds_a_made_up_key() {
    let needles = needles();
    // the list's files hold keys of several vendors' shapes besides the canary's: none of them means the list or the walk lost them
    let shaped = needles.iter().filter(|n| keyish(n)).count();
    assert!(shaped >= 5, "only {shaped} made-up keys of a vendor's shape were found in the files of release/fake-secrets.txt");
    let goldens: Vec<(String, PathBuf)> = files().into_iter().filter(|(r, _)| golden(r)).collect();
    assert!(goldens.len() >= 2000, "only {} goldens were found", goldens.len());
    let found: Vec<String> = goldens.iter().filter_map(|(r, p)| read_text(p).map(|t| hits(r, &t, &needles))).flatten().collect();
    assert_clean("no made-up key in a golden", &found);
}

#[test]
fn a_key_from_a_test_file_or_of_a_keys_shape_in_a_golden_is_found_and_not_named() {
    let source = r#"let key = "sk-ant-api03-Zq9fake0key0made0up0for0the0law";"#;
    let needles = with_tails(keys_in(source).into_iter().chain(forms(VALUES[0].value)).collect());
    assert_eq!(needles.len(), 10, "{needles:?}");
    // the screen shows the key whole, or only its tail where a frame cut it: the tail is no key's shape, so it is found as a made-up key
    let whole = hits("a.txt", "│ key: sk-ant-api03-Zq9fake0key0made0up0for0the0law │", &needles);
    assert_eq!(whole.len(), 3, "the key, its tail and its shape: {whole:?}");
    let tail = hits("a.txt", "│ …0made0up0for0the0law │", &needles);
    assert_eq!(tail.len(), 1, "{tail:?}");
    let canary = hits("b.jsonl", &format!("{{\"text\":{}}}", serde_json::to_string(VALUES[0].value).unwrap()), &needles);
    assert!(!canary.is_empty() && canary.iter().all(|h| h.starts_with("b.jsonl: made-up key #")), "the canary's key as JSON writes it: {canary:?}");
    // a key of a shape no test file holds, a JWT, a private key's head
    for text in [
        "token ghp_0123456789abcdefghijklmnopqrstuvwxyz".to_string(),
        format!("{}.{}.sig0123456789", "eyJhbGciOiJIUzI1NiJ9abc", "eyJzdWIiOiJ4In0abcdefgh"),
        "-----BEGIN OPENSSH PRIVATE KEY-----".to_string(),
    ] {
        assert_eq!(hits("c.txt", &text, &needles).len(), 1, "{text}");
    }
    // no value is named in what is said
    assert!(whole.iter().chain(&canary).all(|h| !h.contains("Zq9fake") && !h.contains(&VALUES[0].value[..6])), "{whole:?}");
    // the words of a screen that are no key are not one
    assert!(hits("d.txt", "sk-learn ghp_ AKIA ask-anything key: «secret:openrouter» sk-0123", &needles).is_empty());
}
