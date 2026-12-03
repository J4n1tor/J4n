//! The walls around a PTY child (DRIVE §4.4), as an argv: a memory scope of its own (`systemd-run --user --scope -p MemoryMax=…`) in
//! every place, and where the task's place does not cut the network itself, a network namespace with no route: `bwrap --unshare-net
//! --die-with-parent --dev-bind / / --` (DV0 (a): curses starts in 53 ms, a resize and keys arrive, the uid stays the operator's, TCP
//! is refused), else `unshare --net --map-current-user --`. No cut, no start; no scope, no start.

use std::path::Path;

/// How a start is walled.
#[derive(Debug, Clone)]
pub struct Walls {
    /// The scope's memory cap, as systemd reads it (`1G`); none: no scope (only a test's launcher, which runs no transient unit).
    pub mem: Option<String>,
    /// The folders on `PATH` the wall tools are looked for in; none: the process's `PATH`.
    pub path: Option<String>,
    /// What `systemd-run` reaches the user's manager by (`XDG_RUNTIME_DIR`, `DBUS_SESSION_BUS_ADDRESS`), given to it alone: the
    /// child's environment is cleared. [`Walls::manager`] reads them from J4n's own.
    pub manager: Vec<(String, String)>,
}

impl Default for Walls {
    fn default() -> Walls {
        Walls { mem: Some("1G".into()), path: None, manager: Walls::manager() }
    }
}

fn on_path(path: &str, name: &str) -> Option<String> {
    std::env::split_paths(path).map(|d| d.join(name)).find(|p| Path::new(p).is_file()).map(|p| p.display().to_string())
}

/// The net cut there is: the bwrap form, else the unshare form, else none.
pub fn cut(path: &str) -> Option<Vec<String>> {
    if let Some(b) = on_path(path, "bwrap") {
        return Some([b.as_str(), "--unshare-net", "--die-with-parent", "--dev-bind", "/", "/", "--"].map(String::from).to_vec());
    }
    on_path(path, "unshare").map(|u| [u.as_str(), "--net", "--map-current-user", "--"].map(String::from).to_vec())
}

impl Walls {
    /// The names of J4n's environment that reach the user's systemd, as they are set.
    pub fn manager() -> Vec<(String, String)> {
        ["XDG_RUNTIME_DIR", "DBUS_SESSION_BUS_ADDRESS"].iter().filter_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()).map(|v| (k.to_string(), v))).collect()
    }

    fn path(&self) -> String {
        self.path.clone().or_else(|| std::env::var("PATH").ok()).unwrap_or_else(|| "/usr/local/bin:/usr/bin:/bin".into())
    }

    /// The scope's prefix, or why there is none. The child's environment is cleared, so `systemd-run` is handed the two names it
    /// reaches the user's manager by (from J4n's own environment) through `env`, and `env -u` takes them away again inside the
    /// scope: the program never sees the session bus's address.
    pub fn scope(&self) -> Result<Vec<String>, String> {
        let Some(mem) = &self.mem else { return Ok(Vec::new()) };
        let path = self.path();
        let run = on_path(&path, "systemd-run").ok_or("no memory scope can be made here (systemd-run is not on the PATH), so the program was not started")?;
        let env = on_path(&path, "env").ok_or("no memory scope can be made here (env is not on the PATH), so the program was not started")?;
        if !self.manager.iter().any(|(k, _)| k == "XDG_RUNTIME_DIR") {
            return Err("no memory scope can be made here (XDG_RUNTIME_DIR is not set, so the user's systemd cannot be reached), so the program was not started".into());
        }
        let mut v = vec![env.clone()];
        v.extend(self.manager.iter().map(|(k, val)| format!("{k}={val}")));
        v.extend([run, "--user".into(), "--scope".into(), "--quiet".into(), "--collect".into(), "-p".into(), format!("MemoryMax={mem}"), "-p".into(), "MemorySwapMax=0".into(), "--".into()]);
        v.extend([env, "-u".into(), "XDG_RUNTIME_DIR".into(), "-u".into(), "DBUS_SESSION_BUS_ADDRESS".into()]);
        Ok(v)
    }

    /// The argv that starts `program`: the scope, then the net cut unless `place_cuts` (the task's box cut the network already), then
    /// the program as the place made it.
    pub fn argv(&self, program: &[String], place_cuts: bool) -> Result<Vec<String>, String> {
        let mut v = self.scope()?;
        if !place_cuts {
            v.extend(cut(&self.path()).ok_or("no network cut can be made here (neither bwrap nor unshare is on the PATH), so the program was not started")?);
        }
        v.extend(program.iter().cloned());
        Ok(v)
    }
}
