//! Tamper evidence for the event log.
//!
//! Every event is linked to the one before it by a SHA-256 hash that covers the
//! event's content. Editing a row, removing one from the middle, inserting one
//! without a link, or deleting links changes the chain, and `verify` reports
//! the first event that no longer matches.
//!
//! This detects changes to old records. It cannot detect that the newest
//! records were cut off together with their links, because an attacker who can
//! write the database can recompute every later link. Record the head from
//! `verify` somewhere the database owner cannot write, and pass it back as
//! `expected_head` to detect that case.

use rusqlite::{params, Connection, OptionalExtension, Transaction};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const GENESIS: &str = "0000000000000000000000000000000000000000000000000000000000000000";

fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

fn link(prev: &str, id: i64, row: &Row) -> String {
    let mut hash = Sha256::new();
    field(&mut hash, prev.as_bytes());
    field(&mut hash, &id.to_le_bytes());
    field(&mut hash, row.kind.as_bytes());
    field(&mut hash, row.source.as_bytes());
    match &row.tool {
        Some(tool) => {
            hash.update([1]);
            field(&mut hash, tool.as_bytes());
        }
        None => hash.update([0]),
    }
    field(&mut hash, row.timestamp.as_bytes());
    field(&mut hash, row.detail.as_bytes());
    format!("{:x}", hash.finalize())
}

struct Row {
    kind: String,
    source: String,
    tool: Option<String>,
    timestamp: String,
    detail: String,
}

fn read_row(db: &Connection, id: i64) -> rusqlite::Result<Option<Row>> {
    db.query_row(
        "SELECT kind,source,tool,timestamp,detail FROM events WHERE id=?1",
        [id],
        |row| {
            Ok(Row {
                kind: row.get(0)?,
                source: row.get(1)?,
                tool: row.get(2)?,
                timestamp: row.get(3)?,
                detail: row.get(4)?,
            })
        },
    )
    .optional()
}

/// Links the event `id`, which was just inserted in `tx`, to the chain.
pub(crate) fn append(tx: &Transaction<'_>, id: i64) -> Result<()> {
    let prev: String = tx
        .query_row(
            "SELECT hash FROM event_chain ORDER BY id DESC LIMIT 1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .unwrap_or_else(|| GENESIS.to_owned());
    let row = read_row(tx, id)?.ok_or("The new event was not found.")?;
    tx.execute(
        "INSERT INTO event_chain(id,hash) VALUES(?1,?2)",
        params![id, link(&prev, id, &row)],
    )?;
    Ok(())
}

/// Checks the whole chain. Optional `expected_head` and `expected_count` in
/// the request compare against values recorded earlier outside the database.
pub(crate) fn verify(db: &Connection, request: &Value) -> Result<Value> {
    let bad = |id: i64, reason: &str| json!({"ok":false,"first_bad_event":id,"reason":reason});
    let mut chain = db.prepare("SELECT id,hash FROM event_chain ORDER BY id")?;
    let links = chain
        .query_map([], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut prev = GENESIS.to_owned();
    for (id, stored) in &links {
        let Some(row) = read_row(db, *id)? else {
            return Ok(bad(*id, "event_deleted"));
        };
        let expected = link(&prev, *id, &row);
        if expected != *stored {
            return Ok(bad(*id, "event_or_link_changed"));
        }
        prev = expected;
    }
    let first = links.first().map(|(id, _)| *id);
    let (unchained, legacy) = match first {
        Some(first) => (
            db.query_row(
                "SELECT MIN(id) FROM events WHERE id>=?1 AND id NOT IN (SELECT id FROM event_chain)",
                [first],
                |row| row.get::<_, Option<i64>>(0),
            )?,
            db.query_row("SELECT COUNT(*) FROM events WHERE id<?1", [first], |row| {
                row.get::<_, i64>(0)
            })?,
        ),
        None => (
            None,
            db.query_row("SELECT COUNT(*) FROM events", [], |row| row.get::<_, i64>(0))?,
        ),
    };
    if let Some(id) = unchained {
        return Ok(bad(id, "event_not_chained"));
    }
    let head = if links.is_empty() { None } else { Some(prev) };
    if let Some(expected) = request["expected_count"].as_i64() {
        if (links.len() as i64) < expected {
            return Ok(json!({"ok":false,"reason":"events_removed_from_the_end",
                "chained":links.len(),"expected_count":expected}));
        }
    }
    if let Some(expected) = request["expected_head"].as_str() {
        let present = links.is_empty() || {
            // The recorded head must still be part of the chain.
            let mut found = false;
            let mut running = GENESIS.to_owned();
            for (id, _) in &links {
                if let Some(row) = read_row(db, *id)? {
                    running = link(&running, *id, &row);
                    if running == expected {
                        found = true;
                        break;
                    }
                }
            }
            found
        };
        if !present {
            return Ok(json!({"ok":false,"reason":"recorded_head_not_found"}));
        }
    }
    Ok(json!({"ok":true,"chained":links.len(),"head":head,
        "before_chain_started":legacy}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE events(id INTEGER PRIMARY KEY, kind TEXT NOT NULL, source TEXT NOT NULL,
                tool TEXT, timestamp TEXT NOT NULL, detail TEXT NOT NULL);
             CREATE TABLE event_chain(id INTEGER PRIMARY KEY, hash TEXT NOT NULL);",
        )
        .unwrap();
        db
    }

    fn add(db: &mut Connection, kind: &str, tool: Option<&str>) {
        let tx = db.transaction().unwrap();
        tx.execute(
            "INSERT INTO events(kind,source,tool,timestamp,detail) VALUES(?1,'s',?2,'2026-01-01T00:00:00Z','{}')",
            params![kind, tool],
        )
        .unwrap();
        let id = tx.last_insert_rowid();
        append(&tx, id).unwrap();
        tx.commit().unwrap();
    }

    fn filled() -> Connection {
        let mut db = database();
        for (kind, tool) in [
            ("a", Some("t")),
            ("b", None),
            ("c", Some("")),
            ("d", Some("u")),
        ] {
            add(&mut db, kind, tool);
        }
        db
    }

    fn status(db: &Connection) -> Value {
        verify(db, &json!({})).unwrap()
    }

    #[test]
    fn an_untouched_chain_verifies_and_reports_its_head() {
        let db = filled();
        let result = status(&db);
        assert_eq!(result["ok"], true);
        assert_eq!(result["chained"], 4);
        assert_eq!(result["head"].as_str().unwrap().len(), 64);
        assert_eq!(status(&database())["ok"], true);
    }

    #[test]
    fn editing_a_field_is_detected_at_that_event() {
        for column in ["kind", "source", "tool", "timestamp", "detail"] {
            let db = filled();
            db.execute(
                &format!("UPDATE events SET {column}='changed' WHERE id=2"),
                [],
            )
            .unwrap();
            let result = status(&db);
            assert_eq!(result["ok"], false, "{column}");
            assert_eq!(result["first_bad_event"], 2, "{column}");
        }
    }

    #[test]
    fn an_empty_tool_differs_from_no_tool() {
        let db = filled();
        db.execute("UPDATE events SET tool=NULL WHERE id=3", [])
            .unwrap();
        assert_eq!(status(&db)["first_bad_event"], 3);
    }

    #[test]
    fn removing_events_or_links_is_detected() {
        let db = filled();
        db.execute("DELETE FROM events WHERE id=2", []).unwrap();
        assert_eq!(status(&db)["reason"], "event_deleted");

        let db = filled();
        db.execute("DELETE FROM event_chain WHERE id=2", [])
            .unwrap();
        assert_eq!(status(&db)["ok"], false);

        let db = filled();
        db.execute("DELETE FROM events WHERE id=2", []).unwrap();
        db.execute("DELETE FROM event_chain WHERE id=2", [])
            .unwrap();
        assert_eq!(
            status(&db)["first_bad_event"],
            3,
            "the next link no longer matches"
        );

        let db = filled();
        db.execute("DELETE FROM event_chain WHERE id=1", [])
            .unwrap();
        db.execute("DELETE FROM events WHERE id=1", []).unwrap();
        assert_eq!(
            status(&db)["ok"],
            false,
            "the first link must start from the origin"
        );
    }

    #[test]
    fn an_inserted_event_without_a_link_is_detected() {
        let db = filled();
        db.execute(
            "INSERT INTO events(kind,source,timestamp,detail) VALUES('forged','s','t','{}')",
            [],
        )
        .unwrap();
        let result = status(&db);
        assert_eq!(result["reason"], "event_not_chained");
        assert_eq!(result["first_bad_event"], 5);
    }

    #[test]
    fn truncation_is_caught_only_against_a_recorded_head_or_count() {
        let db = filled();
        let recorded = status(&db);
        db.execute("DELETE FROM events WHERE id>=3", []).unwrap();
        db.execute("DELETE FROM event_chain WHERE id>=3", [])
            .unwrap();
        assert_eq!(
            status(&db)["ok"],
            true,
            "a clean cut looks like a shorter log"
        );
        let by_head = verify(&db, &json!({"expected_head":recorded["head"]})).unwrap();
        assert_eq!(by_head["reason"], "recorded_head_not_found");
        let by_count = verify(&db, &json!({"expected_count":4})).unwrap();
        assert_eq!(by_count["reason"], "events_removed_from_the_end");
        let same = filled();
        assert_eq!(
            verify(
                &same,
                &json!({"expected_head":recorded["head"],"expected_count":4})
            )
            .unwrap()["ok"],
            true
        );
    }

    #[test]
    fn events_from_before_the_chain_are_reported_not_flagged() {
        let mut db = database();
        db.execute(
            "INSERT INTO events(kind,source,timestamp,detail) VALUES('old','s','t','{}')",
            [],
        )
        .unwrap();
        add(&mut db, "new", None);
        let result = status(&db);
        assert_eq!(result["ok"], true);
        assert_eq!(result["before_chain_started"], 1);
        assert_eq!(result["chained"], 1);
    }
}
