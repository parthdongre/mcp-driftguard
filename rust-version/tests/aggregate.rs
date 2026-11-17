use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

use serde_json::{json, Value};

#[test]
fn a_single_session_discovers_registered_servers_and_enforces_live_blocks() {
    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("guard.sqlite3");
    let engine = env!("CARGO_BIN_EXE_driftguard-rust");
    let command = || {
        let mut command = Command::new(engine);
        command.args(["--db", db.to_str().unwrap()]);
        command.env("DRIFTGUARD_HARNESS_HOME", root.path());
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        command
    };
    let bridge = |request: Value| {
        let mut child = command().spawn().unwrap();
        writeln!(child.stdin.take().unwrap(), "{request}").unwrap();
        let output = child.wait_with_output().unwrap();
        let reply: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(reply["ok"], true, "{reply}");
        reply["data"].clone()
    };

    let register = |name, subcommand| {
        bridge(json!({
            "action":"save_gateway_server","server_id":name,"transport":"stdio",
            "argv":[engine,subcommand],"pass_env":[],"cwd":root.path()
        }));
    };
    bridge(json!({"action":"set_approval_mode","mode":"all_eligible"}));
    register("one", "sample-server");
    register("offline", "unsupported-command");

    let mut child = command().args(["serve", "--aggregate"]).spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    let mut id = 0;
    let mut request = |method: &str, params: Value| {
        let mut message = json!({"jsonrpc":"2.0","method":method,"params":params});
        if method == "notifications/initialized" {
            writeln!(input, "{message}").unwrap();
            return Value::Null;
        }
        id += 1;
        message["id"] = json!(id);
        writeln!(input, "{message}").unwrap();
        let mut line = String::new();
        assert_ne!(output.read_line(&mut line).unwrap(), 0);
        let reply: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["id"], id);
        reply
    };

    let initialized = request("initialize", json!({"protocolVersion":"2025-11-25"}));
    assert!(initialized["result"].is_object());
    request("notifications/initialized", json!({}));

    let catalog = request("tools/list", json!({}));
    let first = catalog["result"]["tools"].as_array().unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(first[0]["title"], "one · read_sample");
    let one = first[0]["name"].clone();

    register("two", "sample-server");
    let catalog = request("tools/list", json!({}));
    let tools = catalog["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2);
    assert_eq!(tools[0]["name"], one);
    let two = tools[1]["name"].clone();
    assert_ne!(one, two);

    for name in [&one, &two] {
        let reply = request("tools/call", json!({"name":name,"arguments":{}}));
        assert!(reply["result"].is_object(), "{reply}");
        assert_ne!(reply["result"]["isError"], true);
    }

    bridge(json!({
        "action":"block_tool_all","server_id":"gateway:direct:one","tool_name":"read_sample"
    }));
    let blocked = request("tools/call", json!({"name":one,"arguments":{}}));
    assert_eq!(blocked["error"]["data"]["reason"], "tool_blocked");
    let remaining = request("tools/list", json!({}));
    assert_eq!(remaining["result"]["tools"].as_array().unwrap().len(), 1);
    assert_eq!(remaining["result"]["tools"][0]["name"], two);

    drop(input);
    assert!(child.wait().unwrap().success());
}
