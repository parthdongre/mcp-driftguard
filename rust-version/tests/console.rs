use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use serde_json::{json, Value};

const ENGINE: &str = env!("CARGO_BIN_EXE_driftguard-rust");

fn bridge(db: &std::path::Path, request: Value) -> Value {
    let mut child = Command::new(ENGINE)
        .arg("--db")
        .arg(db)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    write!(child.stdin.take().unwrap(), "{request}").unwrap();
    let reply: Value = serde_json::from_slice(&child.wait_with_output().unwrap().stdout).unwrap();
    assert_eq!(reply["ok"], true, "{reply}");
    reply["data"].clone()
}

#[test]
fn the_watch_channel_answers_requests_and_pushes_changes() {
    let root = tempfile::tempdir().unwrap();
    let db = root.path().join("review.sqlite");
    let mut child = Command::new(ENGINE)
        .arg("--db")
        .arg(&db)
        .arg("watch")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let (lines, messages) = mpsc::channel::<Value>();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let _ = lines.send(serde_json::from_str(&line).unwrap());
        }
    });
    // Messages that arrive before the one a step wants are kept for later steps.
    let backlog = std::cell::RefCell::new(Vec::<Value>::new());
    let next = |matches: &dyn Fn(&Value) -> bool| -> Value {
        let found = backlog.borrow().iter().position(|message| matches(message));
        if let Some(index) = found {
            return backlog.borrow_mut().remove(index);
        }
        loop {
            let message = messages
                .recv_timeout(Duration::from_secs(10))
                .expect("the channel went quiet");
            if matches(&message) {
                return message;
            }
            backlog.borrow_mut().push(message);
        }
    };
    let event = |name: &'static str| move |message: &Value| message["event"] == name;

    assert_eq!(next(&event("ready"))["event"], "ready");

    // Ordinary requests return their own id, and several can be in flight.
    writeln!(input, "{}", json!({"id":7,"request":{"action":"overview"}})).unwrap();
    writeln!(
        input,
        "{}",
        json!({"id":"b","request":{"action":"ask_settings"}})
    )
    .unwrap();
    let overview = next(&|message| message["id"] == 7);
    assert_eq!(overview["ok"], true, "{overview}");
    assert!(overview["data"]["tools"].is_number());
    let settings = next(&|message| message["id"] == "b");
    assert_eq!(settings["data"]["mode"], "off");

    // A malformed request gets an error, not a crash.
    writeln!(input, "{}", json!({"id":8,"request":"not an object"})).unwrap();
    assert_eq!(next(&|message| message["id"] == 8)["ok"], false);

    // A change made by another process is pushed.
    bridge(&db, json!({"action":"set_output_mode","mode":"block"}));
    next(&event("changed"));

    // A pending request for permission is announced with its details.
    let connection = rusqlite::Connection::open(&db).unwrap();
    let now = chrono::Utc::now();
    connection
        .execute(
            "INSERT INTO pending_asks(source,session,tool,sha256,preview,reason,created_at,expires_at,state)
             VALUES('gateway:cursor:files','s','write_file','abc','{\"path\":\"/tmp/a\"}','why',?1,?2,'pending')",
            rusqlite::params![
                now.to_rfc3339(),
                (now + chrono::Duration::seconds(60)).to_rfc3339()
            ],
        )
        .unwrap();
    let announced = next(&event("asks"));
    assert_eq!(announced["asks"][0]["tool_name"], "write_file");
    assert_eq!(announced["asks"][0]["client"], "cursor");
    let id = announced["asks"][0]["id"].clone();

    // Answering through the channel clears it, and that is pushed too.
    writeln!(
        input,
        "{}",
        json!({"id":9,"request":{"action":"answer_ask","id":id,"decision":"deny"}})
    )
    .unwrap();
    assert_eq!(next(&|message| message["id"] == 9)["ok"], true);
    let cleared = next(&event("asks"));
    assert_eq!(cleared["asks"], json!([]));

    // An automatic approval of a changed tool is announced once, with its reason.
    connection
        .execute(
            "INSERT INTO events(kind,source,tool,timestamp,detail) VALUES('tool_auto_approved','gateway:codex:files',
             'read_file','t','{\"mode\":\"same_capabilities\",\"class\":\"wording_only\",\"reason\":\"Only the wording changed.\"}')",
            [],
        )
        .unwrap();
    let approved = next(&event("auto_approved"));
    assert_eq!(approved["items"][0]["tool_name"], "read_file");
    assert_eq!(approved["items"][0]["reason"], "Only the wording changed.");

    // Closing the input ends the process.
    drop(input);
    assert!(child.wait().unwrap().success());
}
