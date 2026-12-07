//! J4n's toolbox as the programs see it: `j4n mcp` lists the one table of `j4n_core::toolbox`, in its order and with its schemas, and a
//! program whose row says how (`mcp`) is started with it as its one MCP server, its tools let through without a question.

use crate::run_cases::{Dirs, fake_claude, j4n};
use serde_json::{Value, json};

#[test]
fn j4n_mcp_lists_the_tools_of_the_core_table_and_nothing_else() {
    let d = Dirs::new("mcp-list");
    let input = [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": { "name": "test", "version": "0" } } }),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }),
        json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "part_status", "arguments": {} } }),
    ]
    .iter()
    .map(|m| format!("{m}\n"))
    .collect::<String>();
    let o = j4n(&d, &["mcp"], Some(&input), &[]);
    assert_eq!(o.rc, 0, "{}", o.err);
    let said: Vec<Value> = o.out.lines().map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{e}: {l}"))).collect();
    assert_eq!(said.len(), 3, "a notification has no answer: {said:?}");
    let by = |id: u64| said.iter().find(|m| m["id"] == id).unwrap_or_else(|| panic!("no answer {id}: {said:?}"));
    assert_eq!((by(1)["result"]["serverInfo"]["name"].as_str(), by(1)["result"]["protocolVersion"].as_str()), (Some("j4n"), Some("2025-06-18")));
    let listed = by(2)["result"]["tools"].as_array().expect("a tool list").clone();
    let table: Vec<Value> = j4n_core::toolbox::TOOLS.iter().map(|d| json!({ "name": d.name, "description": d.doc, "inputSchema": j4n_core::toolbox::schema(d) })).collect();
    assert_eq!(listed, table, "the server lists the core table, in its order");
    for t in &listed {
        assert_eq!(t["inputSchema"]["type"], "object", "{t}");
    }
    // started for no task, a call says so and is an error the program reads
    assert_eq!(by(3)["result"]["isError"], true, "{}", by(3));
    assert!(by(3)["result"]["content"][0]["text"].as_str().unwrap_or_default().contains("no task"), "{}", by(3));
}

#[test]
fn claude_is_started_with_j4n_as_its_one_mcp_server_and_its_tools_let_through() {
    let d = Dirs::new("mcp-claude");
    let (program, fixture, log) = fake_claude(&d, "two-turns.jsonl");
    let env = [("J4N_CLAUDE", program.display().to_string()), ("FAKE_FIXTURE", fixture.display().to_string()), ("FAKE_LOG", log.display().to_string())];
    let env: Vec<(&str, &str)> = env.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let o = j4n(&d, &["run", "say hello", "--doer", "claude", "--approval", "deny"], None, &env);
    assert_eq!(o.rc, 0, "{}\n{}", o.out, o.err);
    let starts: Vec<String> = std::fs::read_to_string(&log).unwrap_or_default().lines().filter_map(|l| l.strip_prefix("start ").map(String::from)).collect();
    let first = starts.first().unwrap_or_else(|| panic!("claude never started: {}", o.err));
    let args: Vec<&str> = first.split(' ').collect();
    assert_eq!(args[0], "--mcp-config", "the server comes right after the program's name: {first}");
    assert!(args[1].ends_with(".mcp.json") && args[1].contains("/.j4n/run/"), "the config is the task's, beside its socket: {first}");
    assert_eq!(&args[2..5], ["--strict-mcp-config", "--allowedTools", "mcp__j4n"], "{first}");
    assert!(args[5].starts_with('-'), "the next argument is a flag, so the lists end: {first}");
    // the config is gone with the task
    assert!(!std::path::Path::new(args[1]).exists(), "{}", args[1]);
}
