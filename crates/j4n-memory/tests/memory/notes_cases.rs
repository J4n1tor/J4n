//! The project's notes for agents over fixture folders: what is read, what is refused, and how the section is cut.

use j4n_core::brief::tokens;
use j4n_core::front::Reads;
use j4n_memory::{NOTES_TOKENS, NotesReader, imports};
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Dir(PathBuf);

impl Dir {
    fn new() -> Dir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!("j4n-notes-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }

    fn put(&self, path: &str, text: &str) {
        let at = self.0.join(path);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        std::fs::write(at, text).unwrap();
    }

    fn paths(&self) -> Vec<String> {
        NotesReader::new(&self.0).notes().files.into_iter().map(|f| f.path).collect()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn none() -> Reads {
    Reads::default()
}

#[test]
fn notes_an_inline_import_is_followed_one_level() {
    let d = Dir::new();
    d.put("CLAUDE.md", "# Rules\n- the panel → @panel/AGENTS.md, and see @docs/deploy.md.\n- mail user@example.com, not an import\n");
    d.put("panel/AGENTS.md", "# Panel\nrun the panel tests; also @panel/deeper.md\n");
    d.put("panel/deeper.md", "# Deeper\nnot read: two levels down\n");
    d.put("docs/deploy.md", "# Deploy\nship with the script\n");
    assert_eq!(d.paths(), ["CLAUDE.md", "panel/AGENTS.md", "docs/deploy.md"]);
    let g = NotesReader::new(&d.0).guide(&none(), NOTES_TOKENS).unwrap();
    assert!(g.text.contains("### panel/AGENTS.md\n# Panel") && !g.text.contains("Deeper"), "{}", g.text);
    // an import inside code is not one
    assert_eq!(imports("use `@x.md` here\n```\n@y.md\n```\n(@z.md)"), ["z.md"]);
}

#[test]
fn notes_a_link_is_refused_at_any_part_of_its_path() {
    let d = Dir::new();
    let outside = Dir::new();
    outside.put("AGENTS.md", "# Home\nsecret ways\n");
    std::os::unix::fs::symlink(outside.0.join("AGENTS.md"), d.0.join("AGENTS.md")).unwrap();
    std::os::unix::fs::symlink(&outside.0, d.0.join(".claude")).unwrap();
    std::fs::create_dir_all(d.0.join("docs")).unwrap();
    std::os::unix::fs::symlink(outside.0.join("AGENTS.md"), d.0.join("docs/agents.md")).unwrap();
    d.put("CLAUDE.md", "see @.claude/AGENTS.md\n");
    assert_eq!(d.paths(), ["CLAUDE.md"]);
}

#[test]
fn notes_an_import_that_leaves_the_project_is_refused() {
    let d = Dir::new();
    d.put("sub/x.md", "# X\n");
    d.put("AGENTS.md", "read @../outside.md and @/home/user/notes.md and @~/notes.md and @sub/../sub/x.md\n");
    assert_eq!(d.paths(), ["AGENTS.md"]);
}

#[test]
fn notes_a_file_over_the_read_limit_is_left_out() {
    let d = Dir::new();
    d.put("AGENTS.md", &"word ".repeat(60_000));
    d.put("GEMINI.md", "# Gemini\nsmall\n");
    assert_eq!(d.paths(), ["GEMINI.md"]);
}

#[test]
fn notes_two_copies_are_kept_once() {
    let d = Dir::new();
    d.put("AGENTS.md", "# Same\nthe same words\n");
    d.put("CLAUDE.md", "# Same\nthe same words\n");
    d.put(".github/copilot-instructions.md", "# Same\nthe same words\n");
    assert_eq!(d.paths(), ["AGENTS.md"]);
}

#[test]
fn notes_a_cursor_rule_not_always_applied_is_one_line() {
    let d = Dir::new();
    d.put(".cursor/rules/db.mdc", "---\ndescription: how the database is migrated\nglobs: migrations/*.sql\nalwaysApply: false\n---\n# Long\nmany words\n");
    d.put(".cursor/rules/style.mdc", "---\ndescription: style\nalwaysApply: true\n---\n# Style\nfour spaces\n");
    let g = NotesReader::new(&d.0).guide(&none(), NOTES_TOKENS).unwrap();
    assert!(g.text.contains(".cursor/rules/db.mdc: how the database is migrated (for migrations/*.sql)"), "{}", g.text);
    assert!(!g.text.contains("many words") && g.text.contains("four spaces"), "{}", g.text);
}

#[test]
fn notes_an_oversize_file_is_cut_to_its_headings_and_where_the_rest_is() {
    let d = Dir::new();
    let body = (1..=40).map(|n| format!("## Part {n}\n{}\n", "a rule of the project, said at length. ".repeat(12))).collect::<String>();
    d.put("AGENTS.md", &format!("# Guide\n{body}"));
    let g = NotesReader::new(&d.0).guide(&none(), NOTES_TOKENS).unwrap();
    assert!(g.text.contains("# Guide\n## Part 1\n## Part 2") && g.text.ends_with("the rest: read AGENTS.md"), "{}", g.text);
    assert!(tokens(&g.text) + 3 <= NOTES_TOKENS);
    assert_eq!(g.files, ["AGENTS.md"]);
}

#[test]
fn notes_what_the_doer_reads_by_itself_and_its_imports_are_left_out_and_named() {
    let d = Dir::new();
    d.put("CLAUDE.md", "# Rules\nsee @AGENTS.md\n");
    d.put("AGENTS.md", "# Agents\nthe agents' rules\n");
    let claude = Reads { files: vec!["CLAUDE.md|AGENTS.md".into(), ".claude/rules/*".into()], imports: true, lean: false };
    let g = NotesReader::new(&d.0).guide(&claude, NOTES_TOKENS).unwrap();
    assert_eq!((g.text.as_str(), g.files.len()), ("", 0));
    assert_eq!(g.skipped, ["AGENTS.md", "CLAUDE.md"]);
    // a doer that reads what it reads but not its imports is given the import
    let plain = Reads { files: vec!["CLAUDE.md|AGENTS.md".into()], imports: false, lean: false };
    assert_eq!(NotesReader::new(&d.0).guide(&plain, NOTES_TOKENS).unwrap().files, ["AGENTS.md"]);
    // a folder at the top with a guide of its own that nothing imports is named in one line
    d.put("web/AGENTS.md", "# Web\n");
    assert!(NotesReader::new(&d.0).guide(&claude, NOTES_TOKENS).unwrap().text.ends_with("component guides: web/AGENTS.md"));
}

#[test]
fn notes_a_project_with_none_gives_no_guide() {
    let d = Dir::new();
    d.put("README.md", "# Readme\n");
    assert_eq!(NotesReader::new(&d.0).guide(&none(), NOTES_TOKENS), None);
}

#[test]
fn notes_another_tools_files_go_only_to_a_doer_that_reads_no_notes_of_its_own() {
    let d = Dir::new();
    d.put("AGENTS.md", "# Agents\nthe rules\n");
    d.put(".cursor/rules/style.mdc", "---\nalwaysApply: true\n---\nfour spaces\n");
    d.put("docs/agents.md", "# More\nthe deploy\n");
    let pi = Reads { files: vec!["AGENTS.md|CLAUDE.md".into()], imports: false, lean: false };
    let g = NotesReader::new(&d.0).guide(&pi, NOTES_TOKENS).unwrap();
    assert_eq!((g.files.as_slice(), g.skipped.as_slice(), g.others.as_slice()), (&["docs/agents.md".to_string()][..], &["AGENTS.md".to_string()][..], &[".cursor/rules/style.mdc".to_string()][..]));
    // a doer that reads nothing of its own is given all of them
    assert_eq!(NotesReader::new(&d.0).guide(&none(), NOTES_TOKENS).unwrap().files, ["AGENTS.md", ".cursor/rules/style.mdc", "docs/agents.md"]);
}

#[test]
fn notes_the_check_they_name_is_read_by_code_and_a_line_a_shell_would_read_is_not() {
    let d = Dir::new();
    d.put("scripts/verify.sh", "#!/bin/sh\n");
    d.put("AGENTS.md", "# Work\n- run `rm -rf build && make` to clean\n- before you claim done, run `./scripts/verify.sh` (ruff and the tests)\n");
    let hint = NotesReader::new(&d.0).check_hint().unwrap();
    assert_eq!((hint.argv.as_slice(), hint.path.as_str(), hint.line, hint.deploy), (&["./scripts/verify.sh".to_string()][..], "AGENTS.md", 3, false));
    // a line a shell would read, a program that is neither the project's nor a runner, a file that is not there: no check
    for line in ["- test with `pytest -q | tee out`", "- test with `curl example.com`", "- test with `./scripts/none.sh`"] {
        d.put("AGENTS.md", &format!("# Work\n{line}\n"));
        assert_eq!(NotesReader::new(&d.0).check_hint(), None, "{line}");
    }
    // a runner, and a line that says the project is tested by deploying it
    d.put("AGENTS.md", "# Work\n- check with `cargo test`\n- it is tested by deploying it to the stand-in host\n");
    let hint = NotesReader::new(&d.0).check_hint().unwrap();
    assert_eq!((hint.cmd(), hint.deploy), ("cargo test".to_string(), true));
}
