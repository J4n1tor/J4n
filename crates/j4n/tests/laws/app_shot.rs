//! `scripts/app-shot` under a Hyprland with a Lua config (BOX-FIXES U6): it learns the config once, uses only the Lua forms,
//! makes no classic `dispatch` call, and says a refused call on stderr. Every program it drives is a stand-in first on the `PATH`
//! (`hyprctl` logs each call), so the test never touches the real desktop.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

fn script(path: &Path, body: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn under_a_lua_config_app_shot_makes_no_classic_dispatch_and_says_a_refused_call() {
    // the script is for a Linux desktop: it needs `jq` and `flock` (macOS has no `flock`)
    let has = |tool: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|p| p.join(tool).is_file());
    if !cfg!(target_os = "linux") || !["bash", "jq", "flock"].iter().all(|t| has(t)) {
        eprintln!("skipped: app-shot needs Linux with bash, jq and flock");
        return;
    }
    let dir = std::env::temp_dir().join(format!("j4n-app-shot-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let (bin, run) = (dir.join("bin"), dir.join("run"));
    fs::create_dir_all(&run).unwrap();
    // the app's window: a process the stand-in pgrep names, and that cleanup may end
    let mut app = Command::new("sleep").arg("30").stdin(Stdio::null()).spawn().unwrap();
    let calls = dir.join("hyprctl-calls.txt");
    script(
        &bin.join("hyprctl"),
        &format!(
            "printf '%s\\n' \"$*\" >> '{calls}'\ncase \"$1\" in\n  eval) case \"$2\" in *cursor*) echo 'error: refused by the test';; *) echo ok;; esac;;\n  monitors) echo '[{{\"name\":\"eDP-1\",\"focused\":true,\"width\":1920,\"height\":1080,\"scale\":1,\"x\":0,\"y\":0,\"activeWorkspace\":{{\"id\":1}}}}]';;\n  clients) echo '[{{\"pid\":{pid},\"at\":[10,20],\"size\":[100,80]}}]';;\n  cursorpos) echo '5, 6';;\n  getoption) echo 'bool: false';;\n  dispatch) echo \"[string \\\"return hl.dispatch($2)\\\"]: ')' expected\";;\n  *) echo ok;;\nesac",
            calls = calls.display(),
            pid = app.id()
        ),
    );
    script(&bin.join("pgrep"), &format!("echo {}", app.id()));
    script(&bin.join("grim"), "for a; do out=$a; done\n: > \"$out\"");
    let target = dir.join("target");
    script(&target.join("release/j4n-app"), "exit 0");
    let fixture = dir.join("fixture.json");
    fs::write(&fixture, "{}").unwrap();
    let out = dir.join("shot.png");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let o = Command::new("bash")
        .arg(root.join("scripts/app-shot"))
        .args(["chat", fixture.to_str().unwrap(), "100x80", out.to_str().unwrap()])
        .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
        .env("CARGO_TARGET_DIR", &target)
        .env("XDG_RUNTIME_DIR", &run)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let _ = app.kill();
    let _ = app.wait();
    let err = String::from_utf8_lossy(&o.stderr).to_string();
    let said = fs::read_to_string(&calls).unwrap_or_default();
    assert!(o.status.success() && out.exists(), "{err}\n{said}");
    assert!(!said.lines().any(|l| l.starts_with("dispatch")), "no classic dispatch under Lua: {said}");
    assert!(!said.lines().any(|l| l.starts_with("keyword")), "no classic keyword under Lua: {said}");
    assert!(said.lines().any(|l| l.starts_with("eval hl.exec_cmd(")), "the app is launched by hl.exec_cmd: {said}");
    assert!(err.contains("was refused: error: refused by the test"), "a refused call is said: {err}");
    assert!(err.contains("no Lua form for moving the pointer"), "the pointer move is skipped and said: {err}");
    let _ = fs::remove_dir_all(&dir);
}
