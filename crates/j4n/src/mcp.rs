//! `j4n mcp`: J4n's toolbox ([`j4n_core::toolbox`]) as an MCP server on stdin and stdout, one JSON-RPC message a line. A program J4n
//! started is given it for its task (its row's `mcp`); every call goes to that task's socket, which knows the task by its key, so the
//! server holds no power of its own: the front answers, and the task's mode and the Gate decide.

use j4n_core::toolbox::{SERVER, TOOLS, schema};
use serde_json::{Value as Json, json};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

/// The protocol version said when the client names none.
const PROTOCOL: &str = "2025-06-18";

/// The tool list as `tools/list` answers it: the table, in its order.
pub fn listed() -> Json {
    json!({ "tools": TOOLS.iter().map(|d| json!({ "name": d.name, "description": d.doc, "inputSchema": schema(d) })).collect::<Vec<_>>() })
}

/// A tool call made over the task's socket: the tool's name and arguments in, its `(ok, text)` or why it could not be made out.
type Call<'a> = &'a dyn Fn(&str, Json) -> Result<(bool, String), String>;

/// The answer to one message, or none for a notification.
fn answer(msg: &Json, call: Call) -> Option<Json> {
    let id = msg.get("id").cloned()?;
    let method = msg["method"].as_str().unwrap_or_default();
    let result = match method {
        "initialize" => json!({
            "protocolVersion": msg.pointer("/params/protocolVersion").and_then(Json::as_str).unwrap_or(PROTOCOL),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": SERVER, "version": crate::version::line() },
        }),
        "ping" => json!({}),
        "tools/list" => listed(),
        "tools/call" => {
            let name = msg.pointer("/params/name").and_then(Json::as_str).unwrap_or_default();
            let args = msg.pointer("/params/arguments").cloned().unwrap_or_else(|| json!({}));
            let (ok, text) = call(name, args).unwrap_or_else(|why| (false, why));
            json!({ "content": [{ "type": "text", "text": text }], "isError": !ok })
        }
        _ => return Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("no method `{method}`") } })),
    };
    Some(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
}

/// Serve until stdin ends. A call runs on its own thread: a question to the operator waits, and a ping is answered meanwhile.
/// `via`: the chat the server was started for, whose running task it calls (a program that keeps its server over turns calls each turn's).
pub fn serve(task: Option<&str>, via: Option<&str>, dir: Option<PathBuf>) -> i32 {
    let dir = dir.unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
    let (task, via) = (task.map(String::from), via.map(String::from));
    let out = Arc::new(Mutex::new(std::io::stdout()));
    let send = |out: &Arc<Mutex<std::io::Stdout>>, a: Json| {
        let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
        let _ = writeln!(o, "{a}");
        let _ = o.flush();
    };
    let mut calls = Vec::new();
    for line in std::io::stdin().lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Json>(&line) else { continue };
        let (out, dir, task, via) = (out.clone(), dir.clone(), task.clone(), via.clone());
        let call = move |name: &str, args: Json| -> Result<(bool, String), String> {
            let task = match (&task, &via) {
                (Some(t), _) => t.clone(),
                (None, Some(v)) => j4n_connect::kitsock::task_via(&dir, v)?,
                (None, None) => return Err("this server was started for no task".into()),
            };
            j4n_connect::kitsock::tool(&dir, Some(&task), name, args)
        };
        if msg["method"] == "tools/call" {
            calls.push(std::thread::spawn(move || {
                if let Some(a) = answer(&msg, &call) {
                    send(&out, a);
                }
            }));
        } else if let Some(a) = answer(&msg, &call) {
            send(&out, a);
        }
    }
    for c in calls {
        let _ = c.join();
    }
    0
}
