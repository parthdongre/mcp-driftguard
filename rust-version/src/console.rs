//! A long-lived channel for the desktop app.
//!
//! `driftguard-rust --db PATH watch` reads one request per line on stdin and
//! answers each on stdout, like the one-shot bridge. It also pushes events when
//! the database changes, so the app does not poll:
//!
//! ```text
//! -> {"id":7,"request":{"action":"overview"}}
//! <- {"id":7,"ok":true,"data":{...}}
//! <- {"event":"changed"}
//! <- {"event":"asks","asks":[{"id":3,"tool_name":"write_file",...}]}
//! ```
//!
//! Only the process that started it can reach the channel. It carries the same
//! requests the one-shot bridge accepts and adds no new authority.

use rusqlite::Connection;
use serde_json::{json, Value};
use std::io::{BufRead, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const MAX_REQUEST: u64 = 2_100_000;
const POLL: Duration = Duration::from_millis(300);

type Out = Arc<Mutex<std::io::Stdout>>;

fn send(out: &Out, message: &Value) {
    if let Ok(guard) = out.lock() {
        let mut stdout = guard.lock();
        let _ = serde_json::to_writer(&mut stdout, message);
        let _ = stdout.write_all(b"\n");
        let _ = stdout.flush();
    }
}

fn reply(id: &Value, result: Result<Value, Box<dyn std::error::Error>>) -> Value {
    match result {
        Ok(data) => json!({"id":id,"ok":true,"data":data}),
        Err(error) => json!({"id":id,"ok":false,"error":{
            "code":"request_failed",
            "message":error
                .downcast_ref::<crate::review::ReviewError>()
                .map_or("The local request could not be completed.", |error| error.0),
        }}),
    }
}

/// Ids of pending permission requests, in order.
fn pending_ids(asks: &Value) -> Vec<i64> {
    asks.as_array()
        .into_iter()
        .flatten()
        .filter_map(|ask| ask["id"].as_i64())
        .collect()
}

fn watch_database(db: PathBuf, out: Out) {
    let Ok(connection) = Connection::open(&db) else {
        return;
    };
    let version = |connection: &Connection| {
        connection
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .unwrap_or(-1)
    };
    let mut last = version(&connection);
    let mut announced: Option<Vec<i64>> = None;
    loop {
        let current = version(&connection);
        let changed = current != last;
        last = current;
        if changed {
            send(&out, &json!({"event":"changed"}));
        }
        if changed || announced.is_none() {
            if let Ok(asks) = crate::asks::list(&connection) {
                let ids = pending_ids(&asks);
                if announced.as_ref() != Some(&ids) {
                    // The first snapshot is only sent when something is waiting.
                    if announced.is_some() || !ids.is_empty() {
                        send(&out, &json!({"event":"asks","asks":asks}));
                    }
                    announced = Some(ids);
                }
            }
        }
        std::thread::sleep(POLL);
    }
}

pub(crate) fn serve(db: &Path) -> Result<(), Box<dyn std::error::Error>> {
    // Make sure the schema exists before watching it.
    crate::review::ReviewStore::open(db)?;
    let out: Out = Arc::new(Mutex::new(std::io::stdout()));
    {
        let (db, out) = (db.to_path_buf(), out.clone());
        std::thread::spawn(move || watch_database(db, out));
    }
    send(&out, &json!({"event":"ready"}));
    let stdin = std::io::stdin();
    let mut input = stdin.lock();
    loop {
        let mut line = Vec::new();
        let read = (&mut input)
            .take(MAX_REQUEST + 1)
            .read_until(b'\n', &mut line);
        match read {
            Ok(0) | Err(_) => return Ok(()),
            Ok(_) => {}
        }
        if line.len() as u64 > MAX_REQUEST || line.last() != Some(&b'\n') {
            send(&out, &reply(&Value::Null, Err("too large".into())));
            return Ok(());
        }
        let envelope = match crate::input::parse(&line) {
            Ok(value) => value,
            Err(_) => {
                send(&out, &reply(&Value::Null, Err("invalid".into())));
                continue;
            }
        };
        let id = envelope["id"].clone();
        let (db, out) = (db.to_path_buf(), out.clone());
        // Slow requests must not hold up the others or the event stream.
        std::thread::spawn(move || {
            let request = envelope["request"].clone();
            let result = if request.is_object() {
                crate::bridge(&db, &request)
            } else {
                Err(crate::review::ReviewError("Expected a request object.").into())
            };
            send(&out, &reply(&id, result));
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_carry_the_request_id_and_hide_internal_errors() {
        let ok = reply(&json!(4), Ok(json!({"a":1})));
        assert_eq!(ok, json!({"id":4,"ok":true,"data":{"a":1}}));
        let known = reply(
            &json!("x"),
            Err(crate::review::ReviewError("Choose off, label or block.").into()),
        );
        assert_eq!(known["error"]["message"], "Choose off, label or block.");
        let internal = reply(&json!(1), Err("secret path /home/someone/db".into()));
        assert_eq!(internal["ok"], false);
        assert!(!internal.to_string().contains("/home/someone"));
    }

    #[test]
    fn pending_ids_ignore_malformed_entries() {
        assert_eq!(
            pending_ids(&json!([{"id":2},{"id":"x"},{}, {"id":9}])),
            vec![2, 9]
        );
        assert!(pending_ids(&json!({})).is_empty());
    }
}
