//! Logins you can see: a turn a program refuses for its login marks that login and goes on once as another login of the same program,
//! the chat says why, and the list of logins holds the operator's own login even when no account names it. The front, the loop, the
//! failure rows and the accounts book are the real ones, wired as the binary wires them; `claude` is a script that refuses a run made with
//! an account's config folder in the words Claude Code uses for a subscription it cannot use, and answers one made with none.

use crate::run_cases::Dirs;
use crate::screen_drive::{Operator, wait_idle};
use j4n::cli::{Approval, Opts};
use j4n::wire::{self, Setup, World};
use j4n_core::gate::grant::here_dir;
use j4n_core::task::Mode;
use j4n_core::value::Value;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What the program says when the subscription of the login it runs on cannot be used.
const REFUSED: &str = "Claude Code can't use your Claude subscription, usually because a payment is past due · Pay or renew at https://claude.ai/settings/billing (if you just paid, try again shortly), or use an Anthropic API key instead";

fn opts() -> Opts {
    Opts { doer: None, model: None, approval: Some(Approval::Ask), wall: None, usd: None, mode: Mode::Write, place: None, shape: false, anywhere: false }
}

/// A `claude` that answers `--version` and `auth status` (signed in as `user@example.com`), and plays one turn for each line it is
/// sent: refused as above when it runs with an account's config folder, `done` when it runs on the operator's own login.
fn fake_claude(dir: &Path) -> PathBuf {
    let session = "00000000-0000-4000-8000-0000000000c1";
    let refused = REFUSED.replace('\'', "'\\''");
    let body = format!(
        r#"#!/bin/sh
case "$1" in
  --version) echo "2.1.340 (Claude Code)"; exit 0;;
  auth) echo '{{"loggedIn": true, "authMethod": "claude.ai", "email": "user@example.com", "orgName": "Example", "subscriptionType": "max"}}'; exit 0;;
esac
while IFS= read -r line; do
  case "$line" in
    *'"type":"user"'*)
      echo '{{"type":"system","subtype":"init","cwd":"/work","session_id":"{session}","model":"claude-haiku-5-5","permissionMode":"default","tools":["Read"]}}'
      if [ -n "$CLAUDE_CONFIG_DIR" ]; then
        echo "{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":true,\"result\":\"$(printf '%s' '{refused}')\",\"session_id\":\"{session}\",\"usage\":{{\"input_tokens\":1,\"output_tokens\":1}}}}"
      else
        echo '{{"type":"assistant","message":{{"role":"assistant","content":[{{"type":"text","text":"done"}}]}},"session_id":"{session}"}}'
        echo '{{"type":"result","subtype":"success","is_error":false,"result":"done","session_id":"{session}","usage":{{"input_tokens":1,"output_tokens":1}}}}'
      fi;;
  esac
done
"#
    );
    let p = dir.join("bin/claude");
    fs::write(&p, body).unwrap();
    fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn put(dir: &Path, rel: &str, text: &str) {
    let p = dir.join(rel);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(p, text).unwrap();
}

fn open(d: &Dirs, claude: &Path) -> World {
    let setup = Setup { root: d.project(), home: d.j4n_home(), claude: Some(claude.display().to_string()) };
    crate::support::opened(|| wire::open(setup.clone(), &opts(), true, "main"))
}

fn events(world: &World, kind: &str) -> Vec<j4n_core::log::Ev> {
    world.front.log().sync();
    world.front.log().read(0).filter(|e| e.kind == kind).collect()
}

fn wait(world: &World, op: &mut Operator, what: &str, done: impl Fn() -> bool) {
    let end = Instant::now() + crate::support::PATIENCE;
    while !done() {
        if Instant::now() >= end {
            world.front.log().sync();
            let tail: Vec<String> = world.front.log().read(0).map(|e| format!("{} {}", e.kind, e.data)).collect();
            panic!("never saw {what}; the Log ends\n{}\nthe screen is\n{}", tail[tail.len().saturating_sub(40)..].join("\n"), op.look());
        }
        op.look();
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn get<'a>(row: &'a Value, k: &str) -> Option<&'a str> {
    match row {
        Value::Map(m) => match m.get(k) {
            Some(Value::Str(s)) => Some(s.as_str()),
            _ => None,
        },
        _ => None,
    }
}

#[test]
fn a_project_pinned_to_a_login_with_no_subscription_runs_once_on_the_next_login_that_works_and_says_why() {
    let d = Dirs::new("login-fallback");
    d.offload_off();
    let claude = fake_claude(&d.dir);
    // the project is pinned to the account `work` of claude, whose config folder is there and whose subscription cannot be used
    let here = here_dir(&d.j4n_home(), &d.project());
    put(&here, "account/work.toml", "api = 1\n[[account]]\nid = \"work\"\nconnector = \"claude\"\n");
    put(&here, "lane.toml", "api = 1\n[[setting]]\nid = \"lane.doer\"\nvalue = \"claude\"\n[[setting]]\nid = \"lane.account\"\nvalue = \"work\"\n");
    fs::create_dir_all(d.j4n_home().join("accounts/work/home")).unwrap();
    let world = open(&d, &claude);
    let mut op = Operator::sit(&world);
    wait_idle(&world);
    op.type_line("say hello");
    // the turn on `work` is refused for its login, and goes on as the operator's own login, which works
    wait(&world, &mut op, "the turn that ran on the next login", || events(&world, "task.settled").iter().any(|e| e.data["ok"] == true));
    let errors = events(&world, "run.error");
    let refused = errors.iter().find(|e| e.data["account"] == "work").expect("a run on `work`");
    assert_eq!(refused.data["class"], "permanent", "{:?}", refused.data);
    assert_eq!(refused.data["login"], "no subscription", "{:?}", refused.data);
    let queued = events(&world, "task.queued");
    let first = refused.task.clone().unwrap();
    let again: Vec<_> = queued.iter().filter(|e| e.data["spec"]["follows"] == first.as_str()).collect();
    assert_eq!(again.len(), 1, "one turn again, and only one: {:?}", queued.iter().map(|e| &e.data["spec"]).collect::<Vec<_>>());
    assert!(again[0].data["spec"]["account"].is_null(), "it runs on the operator's own login: {:?}", again[0].data["spec"]);
    // the login is marked with where it stands and why
    let marks = events(&world, "login.state");
    let mark = marks.iter().find(|e| e.data["account"] == "work").expect("the mark of `work`");
    assert_eq!(mark.data["state"], "no subscription");
    assert!(mark.data["reason"].as_str().unwrap_or_default().contains("payment is past due"), "{:?}", mark.data);
    assert_eq!(mark.class, j4n_core::schema::DataClass::Private);
    // the chat says it, in plain words
    let notes: Vec<String> = events(&world, "chat.note").iter().map(|e| e.data["text"].as_str().unwrap_or_default().to_string()).collect();
    assert!(notes.iter().any(|n| n.contains("has no subscription; ran on")), "{notes:?}");
    // the list says it too: the login `work` stands at "no subscription" with the reason, the own login worked
    wait_idle(&world);
    let rows = world.front.login_rows();
    let work = rows.iter().find(|r| get(r, "id") == Some("claude/work")).expect("the row of `work`");
    assert_eq!(get(work, "state"), Some("no subscription"));
    assert!(get(work, "reason").unwrap_or_default().contains("payment is past due"));
    assert_eq!(get(work, "paid"), Some("subscription"));
    let own = rows.iter().find(|r| get(r, "id") == Some("claude")).expect("the operator's own login");
    assert_eq!(get(own, "state"), Some("works"));
    // the chat is still pinned to `work`: the next line is not sent to it again, but runs on the next login at once, and says so
    let before = events(&world, "task.queued").len();
    op.type_line("say it again");
    wait(&world, &mut op, "the second turn", || events(&world, "task.settled").iter().filter(|e| e.data["ok"] == true).count() >= 2);
    let queued = events(&world, "task.queued");
    let next: Vec<_> = queued[before..].iter().collect();
    assert_eq!(next.len(), 1, "{:?}", next.iter().map(|e| &e.data["spec"]).collect::<Vec<_>>());
    assert!(next[0].data["spec"]["account"].is_null(), "{:?}", next[0].data["spec"]);
    assert_eq!(events(&world, "run.error").len(), 1, "the marked login is not run on again");
    let notes: Vec<String> = events(&world, "chat.note").iter().map(|e| e.data["text"].as_str().unwrap_or_default().to_string()).collect();
    assert!(notes.iter().any(|n| n.contains("(the chat is pinned to it) has no subscription; this turn runs on")), "{notes:?}");
    // what runs the chat, in four parts, as the screen's header gets it: the program, the model, how it is paid and the login
    let runs = &world.front.chat_here("")["runs"];
    assert_eq!(runs["program"], "Claude Code", "{runs}");
    assert_eq!(runs["paid"], "subscription via login", "{runs}");
    // named by its program and plan, never by its e-mail
    assert_eq!(runs["login"], "Claude Code max", "{runs}");
    assert_eq!(runs["login_id"], "claude", "{runs}");
    assert_eq!(runs["model"], "claude-haiku-5-5", "{runs}");
    world.close();
}

#[test]
fn the_list_of_logins_holds_the_operators_own_login_with_what_its_program_says_and_no_account_rows() {
    let d = Dirs::new("login-own");
    let claude = fake_claude(&d.dir);
    // a model list J4n read from a program in an earlier run, kept in the home's cache: the program's login shows it in the model menu
    j4n_core::listing::Cache::new(&d.j4n_home()).put("own", 1, &["cached/one".into()]).unwrap();
    let world = open(&d, &claude);
    assert!(events(&world, "edit.applied").is_empty());
    let end = Instant::now() + crate::support::PATIENCE;
    let own = loop {
        let rows = world.front.login_rows();
        if let Some(r) = rows.into_iter().find(|r| get(r, "id") == Some("claude") && get(r, "email").is_some()) {
            break r;
        }
        assert!(Instant::now() < end, "the own login never showed its facts: {:?}", world.front.login_rows());
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(get(&own, "account"), Some(""));
    assert_eq!(get(&own, "program"), Some("Claude Code"));
    assert_eq!(get(&own, "email"), Some("user@example.com"));
    assert_eq!(get(&own, "plan"), Some("max"));
    assert_eq!(get(&own, "org"), Some("Example"));
    assert_eq!(get(&own, "method"), Some("claude.ai"));
    // the label is its program and plan when nobody named it, never the e-mail; a fact the program did not give is not there
    assert_eq!(get(&own, "label"), Some("Claude Code max"));
    assert_eq!(get(&own, "name"), Some("Claude Code max"));
    assert_eq!(get(&own, "expires"), None);
    assert!(!world.front.login_rows().iter().any(|r| get(r, "id").is_some_and(|i| i.contains('/'))), "no account row, no account login");
    // a program paid per token is a login too, with no key set here: paid by its key, and no e-mail
    let rows = world.front.login_rows();
    let own_agent = rows.iter().find(|r| get(r, "id") == Some("own")).expect("J4n's own agent is a login");
    assert_eq!(get(own_agent, "paid"), Some("key"));
    assert_eq!(get(own_agent, "program"), Some("J4n's own agent"));
    assert_eq!(get(own_agent, "email"), None);
    let models = match own_agent {
        Value::Map(m) => m.get("models").cloned(),
        _ => None,
    };
    assert!(format!("{models:?}").contains("cached/one"), "a list kept from an earlier run is the login's: {models:?}");
    assert!(rows.iter().any(|r| get(r, "id") == Some("light") && get(r, "paid") == Some("key")), "J4n's own short read is a login");
    // and what runs one of J4n's own reads is said in the same four parts
    let runs = world.front.runs_of("light", "some-model", None);
    assert_eq!(runs["program"], "J4n's own short read", "{runs}");
    assert_eq!(runs["paid"], "per-token key", "{runs}");
    assert_eq!(runs["login"], "J4n's own short read key", "{runs}");
    assert_eq!(runs["model"], "some-model", "{runs}");
    world.close();
}

#[test]
fn a_login_kept_in_the_home_is_pinned_from_a_project_with_the_pack_accounts_off() {
    let d = Dirs::new("login-use-off");
    let claude = fake_claude(&d.dir);
    // the account `work` was made for another project: its folder is in the J4n home, its row in that project's folder only
    put(&d.j4n_home(), "projects/other/account/work.toml", "api = 1\n[[account]]\nid = \"work\"\nconnector = \"claude\"\n");
    fs::create_dir_all(d.j4n_home().join("accounts/work/home")).unwrap();
    put(&d.j4n_home(), "harness.toml", "api = 1\n[[enable]]\nid = \"accounts\"\non = false\n");
    let world = open(&d, &claude);
    wait_idle(&world);
    assert!(!world.front.screen().packs.iter().any(|p| p.id == "accounts" && p.on), "the pack accounts is off here");
    // what the app's "Use for this project" sends
    let said = world.front.say("main", ":login use claude/work");
    assert!(!matches!(said, j4n_core::front::Said::Refused(_)), "pinning a login needs no pack: {said:?}");
    let end = Instant::now() + crate::support::PATIENCE;
    while !world.front.accounts_now().iter().any(|(c, a)| c == "claude" && a == "work") {
        assert!(Instant::now() < end, "the account row never loaded: {:?}", world.front.accounts_now());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(here_dir(&d.j4n_home(), &d.project()).join("account/work.toml").is_file(), "the project has the row of the login it is pinned to");
    world.close();
}
