//! Call-time permission requests.
//!
//! When a call needs a human decision the gateway records an ask and waits.
//! The user answers from the desktop app or the command line. No answer in time
//! is a denial. A short preview of the arguments is kept only while the ask is
//! pending and is erased when it is answered or expires.

use crate::review::ReviewError;
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub(crate) const PREVIEW_LIMIT: usize = 600;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// Only tools with an "ask" rule prompt.
    #[default]
    Off,
    /// Tools that are not clearly read-only prompt.
    Risky,
    /// Every call prompts.
    All,
}

impl Mode {
    pub(crate) fn parse(text: &str) -> Option<Self> {
        match text {
            "off" => Some(Self::Off),
            "risky" => Some(Self::Risky),
            "all" => Some(Self::All),
            _ => None,
        }
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Risky => "risky",
            Self::All => "all",
        }
    }
}

/// True unless the definition clearly describes a read-only tool. The
/// annotation is the tool's own claim, so it only counts together with an
/// operation label that agrees with it. A tool that says nothing is risky.
pub(crate) fn risky(definition: &Value) -> bool {
    let annotations = &definition["annotations"];
    if annotations["readOnlyHint"] != true || annotations["destructiveHint"] == true {
        return true;
    }
    // Every operation named anywhere in the definition counts, not only the
    // first one found, so a harmless name cannot hide what the text says.
    let text = ["name", "title", "description"]
        .iter()
        .filter_map(|key| definition[*key].as_str())
        .collect::<Vec<_>>()
        .join(". ");
    let operations = crate::catalog::decision_operations(&text);
    if operations.iter().any(|operation| {
        matches!(
            *operation,
            "write" | "execute" | "delete" | "transmit" | "authenticate"
        )
    }) {
        return true;
    }
    let resources = crate::catalog::labels(definition)["resources"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    resources.iter().any(|resource| {
        matches!(
            resource.as_str(),
            Some("credentials" | "payment" | "process")
        )
    })
}

/// Why a call needs a decision, in words the prompt can show.
pub(crate) fn reason(definition: &Value, by_rule: bool, mode: Mode) -> String {
    if by_rule {
        return "A rule asks before this tool runs.".to_owned();
    }
    if mode == Mode::All {
        return "The workspace asks before every call.".to_owned();
    }
    let labels = crate::catalog::labels(definition);
    let names = |key: &str| {
        labels[key]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let (operations, resources) = (names("operations"), names("resources"));
    match (operations.is_empty(), resources.is_empty()) {
        (false, false) => format!("This tool can {operations} ({resources})."),
        (false, true) => format!("This tool can {operations}."),
        (true, false) => format!("This tool touches {resources} and does not say it is read-only."),
        (true, true) => "This tool does not say that it is read-only.".to_owned(),
    }
}

/// A bounded, readable copy of the arguments with secrets hidden.
pub(crate) fn preview(arguments: &Value) -> String {
    fn mask(value: &Value, secret_key: bool) -> Value {
        match value {
            Value::String(text) => {
                if secret_key || !crate::taint::secret_tokens(text).is_empty() {
                    Value::String("•••".to_owned())
                } else {
                    Value::String(text.clone())
                }
            }
            Value::Array(items) => {
                Value::Array(items.iter().map(|item| mask(item, secret_key)).collect())
            }
            Value::Object(map) => Value::Object(
                map.iter()
                    .map(|(key, item)| {
                        let lower = key.to_ascii_lowercase();
                        let secret = secret_key
                            || [
                                "password",
                                "secret",
                                "token",
                                "api_key",
                                "apikey",
                                "authorization",
                                "private_key",
                            ]
                            .iter()
                            .any(|name| lower.contains(name));
                        (key.clone(), mask(item, secret))
                    })
                    .collect(),
            ),
            other => other.clone(),
        }
    }
    let text = serde_json::to_string(&mask(arguments, false)).unwrap_or_default();
    if text.chars().count() <= PREVIEW_LIMIT {
        text
    } else {
        let cut: String = text.chars().take(PREVIEW_LIMIT).collect();
        format!("{cut}…")
    }
}

pub(crate) fn settings(db: &Connection) -> Result<(Mode, u64)> {
    let saved: Option<(String, i64)> = db
        .query_row(
            "SELECT mode,timeout_seconds FROM ask_settings WHERE id=1",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?;
    Ok(saved.map_or((Mode::Off, 45), |(mode, timeout)| {
        (
            Mode::parse(&mode).unwrap_or_default(),
            u64::try_from(timeout).unwrap_or(45).clamp(5, 300),
        )
    }))
}

pub(crate) fn save_settings(db: &Connection, request: &Value) -> Result<Value> {
    let mode = request["mode"]
        .as_str()
        .and_then(Mode::parse)
        .ok_or(ReviewError("Choose off, risky or all."))?;
    let timeout = match request.get("timeout_seconds") {
        None | Some(Value::Null) => settings(db)?.1 as i64,
        Some(value) => value
            .as_i64()
            .filter(|seconds| (5..=300).contains(seconds))
            .ok_or(ReviewError("Choose a timeout from 5 to 300 seconds."))?,
    };
    db.execute(
        "INSERT INTO ask_settings VALUES(1,?1,?2)
         ON CONFLICT(id) DO UPDATE SET mode=excluded.mode,timeout_seconds=excluded.timeout_seconds",
        params![mode.name(), timeout],
    )?;
    Ok(json!({"mode":mode.name(),"timeout_seconds":timeout}))
}

pub(crate) fn already_allowed(
    db: &Connection,
    source: &str,
    tool: &str,
    sha256: &str,
) -> Result<bool> {
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM ask_allowed WHERE server_id=?1 AND tool_name=?2 AND sha256=?3)",
        params![source, tool, sha256],
        |row| row.get(0),
    )?)
}

/// True when an "ask" rule applies to this server and tool.
pub(crate) fn rule_applies(db: &Connection, source: &str, tool: &str) -> Result<bool> {
    let server = source
        .strip_prefix("gateway:")
        .and_then(|rest| rest.split_once(':'))
        .map_or(source, |(_, server)| server);
    Ok(db.query_row(
        "SELECT EXISTS(SELECT 1 FROM argument_rules WHERE kind='ask'
            AND server_id IN (?1,'*') AND tool_name IN (?2,'*'))",
        params![server, tool],
        |row| row.get(0),
    )?)
}

pub(crate) fn create(
    db: &Connection,
    source: &str,
    session: &str,
    tool: &str,
    sha256: &str,
    preview: &str,
    reason: &str,
    timeout: u64,
) -> Result<i64> {
    let now = Utc::now();
    db.execute(
        "INSERT INTO pending_asks(source,session,tool,sha256,preview,reason,created_at,expires_at,state)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8,'pending')",
        params![
            source,
            session,
            tool,
            sha256,
            preview,
            reason,
            now.to_rfc3339(),
            (now + chrono::Duration::seconds(timeout as i64)).to_rfc3339()
        ],
    )?;
    Ok(db.last_insert_rowid())
}

/// `(state, scope)` for an ask. `None` if it no longer exists.
pub(crate) fn state(db: &Connection, id: i64) -> Result<Option<(String, Option<String>)>> {
    Ok(db
        .query_row(
            "SELECT state,scope FROM pending_asks WHERE id=?1",
            [id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()?)
}

pub(crate) fn expire(db: &Connection, id: i64) -> Result<()> {
    db.execute(
        "UPDATE pending_asks SET state='expired',preview=NULL,decided_at=?2 WHERE id=?1 AND state='pending'",
        params![id, Utc::now().to_rfc3339()],
    )?;
    Ok(())
}

pub(crate) fn list(db: &Connection) -> Result<Value> {
    let mut query = db.prepare(
        "SELECT id,source,tool,sha256,preview,reason,created_at,expires_at FROM pending_asks
         WHERE state='pending' AND expires_at>?1 ORDER BY id",
    )?;
    let rows = query
        .query_map([Utc::now().to_rfc3339()], |row| {
            let source: String = row.get(1)?;
            let mut parts = source.splitn(3, ':');
            let (_, client, server) = (parts.next(), parts.next(), parts.next());
            Ok(json!({
                "id":row.get::<_,i64>(0)?, "source":source,
                "client":client, "server_id":server,
                "tool_name":row.get::<_,String>(2)?, "sha256":row.get::<_,String>(3)?,
                "preview":row.get::<_,Option<String>>(4)?,
                "reason":row.get::<_,String>(5)?,
                "created_at":row.get::<_,String>(6)?, "expires_at":row.get::<_,String>(7)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

/// Records the user's answer. Returns the stored `(source, tool, sha256)` so
/// the caller can write an audit event. A decision on an ask that is no longer
/// pending is rejected.
pub(crate) fn answer(
    db: &Connection,
    request: &Value,
) -> Result<(String, String, String, String, String)> {
    let id = request["id"]
        .as_i64()
        .ok_or(ReviewError("Choose the request to answer."))?;
    let decision = match request["decision"].as_str() {
        Some(value @ ("allow" | "deny")) => value,
        _ => return Err(ReviewError("Choose allow or deny.").into()),
    };
    let scope = request["scope"].as_str().unwrap_or("once");
    if !matches!(scope, "once" | "session" | "version") {
        return Err(ReviewError("Choose once, session or version.").into());
    }
    let row: Option<(String, String, String)> = db
        .query_row(
            "SELECT source,tool,sha256 FROM pending_asks WHERE id=?1 AND state='pending' AND expires_at>?2",
            params![id, Utc::now().to_rfc3339()],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let (source, tool, sha256) = row.ok_or(ReviewError(
        "This request was already answered or has expired.",
    ))?;
    let state = if decision == "allow" {
        "allowed"
    } else {
        "denied"
    };
    db.execute(
        "UPDATE pending_asks SET state=?2,scope=?3,preview=NULL,decided_at=?4 WHERE id=?1",
        params![id, state, scope, Utc::now().to_rfc3339()],
    )?;
    if decision == "allow" && scope == "version" {
        db.execute(
            "INSERT OR IGNORE INTO ask_allowed VALUES(?1,?2,?3)",
            params![source, tool, sha256],
        )?;
    }
    Ok((source, tool, sha256, state.to_owned(), scope.to_owned()))
}

/// Removes answered asks older than a day. Previews are already gone.
pub(crate) fn prune(db: &Connection) -> Result<()> {
    db.execute(
        "DELETE FROM pending_asks WHERE created_at<?1",
        [(Utc::now() - chrono::Duration::days(1)).to_rfc3339()],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tool(name: &str, description: &str, read_only: Option<bool>) -> Value {
        let mut tool =
            json!({"name":name,"description":description,"inputSchema":{"type":"object"}});
        if let Some(flag) = read_only {
            tool["annotations"] = json!({"readOnlyHint":flag});
        }
        tool
    }

    #[test]
    fn only_clearly_read_only_tools_skip_the_prompt() {
        assert!(!risky(&tool("read_note", "Read a note.", Some(true))));
        assert!(!risky(&tool(
            "list_items",
            "List the items in a project.",
            Some(true)
        )));
        assert!(risky(&tool("read_note", "Read a note.", None)), "no claim");
        assert!(risky(&tool("read_note", "Read a note.", Some(false))));
        assert!(
            risky(&tool(
                "fetch_page",
                "Delete the page and upload it elsewhere.",
                Some(true)
            )),
            "the claim disagrees with the description"
        );
        assert!(risky(&tool(
            "run_script",
            "Run a shell command.",
            Some(true)
        )));
        let mut destructive = tool("read_note", "Read a note.", Some(true));
        destructive["annotations"]["destructiveHint"] = json!(true);
        assert!(risky(&destructive));
        assert!(
            risky(&tool("get_token", "Read the stored token.", Some(true))),
            "credentials"
        );
    }

    #[test]
    fn reasons_name_what_the_tool_can_do() {
        let write = tool("write_file", "Write a file in a folder.", Some(false));
        assert_eq!(
            reason(&write, false, Mode::Risky),
            "This tool can write (filesystem)."
        );
        assert!(reason(&write, true, Mode::Off).contains("rule"));
        assert!(reason(&write, false, Mode::All).contains("every call"));
        let vague = tool("do_it", "Does it.", None);
        assert!(reason(&vague, false, Mode::Risky).contains("does not say"));
    }

    #[test]
    fn previews_hide_secrets_and_are_bounded() {
        let shown = preview(&json!({"path":"/tmp/a.txt","password":"hunter2hunter2",
            "nested":{"api_key":"abc","note":"ghp_abcdefghijklmnopqrstuvwxyz0123456789"},
            "list":["ok", "AKIAIOSFODNN7EXAMPLE"]}));
        assert!(shown.contains("/tmp/a.txt"));
        assert!(!shown.contains("hunter2"));
        assert!(!shown.contains("ghp_"));
        assert!(!shown.contains("AKIA"));
        assert!(!shown.contains("\"abc\""));
        assert!(shown.contains("•••"));
        let long = preview(&json!({"text":"x".repeat(5000)}));
        assert_eq!(long.chars().count(), PREVIEW_LIMIT + 1);
        assert!(long.ends_with('…'));
    }

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE pending_asks(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL,
                session TEXT NOT NULL, tool TEXT NOT NULL, sha256 TEXT NOT NULL, preview TEXT,
                reason TEXT NOT NULL, created_at TEXT NOT NULL, expires_at TEXT NOT NULL,
                state TEXT NOT NULL, scope TEXT, decided_at TEXT);
             CREATE TABLE ask_allowed(server_id TEXT NOT NULL, tool_name TEXT NOT NULL,
                sha256 TEXT NOT NULL, PRIMARY KEY(server_id,tool_name,sha256));
             CREATE TABLE ask_settings(id INTEGER PRIMARY KEY CHECK(id=1), mode TEXT NOT NULL,
                timeout_seconds INTEGER NOT NULL);",
        )
        .unwrap();
        db
    }

    #[test]
    fn an_answer_is_final_and_erases_the_preview() {
        let db = database();
        let id = create(
            &db,
            "gateway:cursor:files",
            "s",
            "write_file",
            "abc",
            "{\"a\":1}",
            "why",
            30,
        )
        .unwrap();
        assert_eq!(list(&db).unwrap().as_array().unwrap().len(), 1);
        assert_eq!(list(&db).unwrap()[0]["client"], "cursor");
        assert_eq!(list(&db).unwrap()[0]["server_id"], "files");
        assert!(answer(&db, &json!({"id":id,"decision":"maybe"})).is_err());
        assert!(answer(&db, &json!({"id":id,"decision":"allow","scope":"forever"})).is_err());
        answer(&db, &json!({"id":id,"decision":"allow","scope":"version"})).unwrap();
        assert!(already_allowed(&db, "gateway:cursor:files", "write_file", "abc").unwrap());
        assert!(!already_allowed(&db, "gateway:cursor:files", "write_file", "other").unwrap());
        let (state, scope) = state(&db, id).unwrap().unwrap();
        assert_eq!(
            (state.as_str(), scope.as_deref()),
            ("allowed", Some("version"))
        );
        let kept: Option<String> = db
            .query_row(
                "SELECT preview FROM pending_asks WHERE id=?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, None, "arguments are not retained after the answer");
        assert!(
            answer(&db, &json!({"id":id,"decision":"deny"})).is_err(),
            "no second answer"
        );
        assert!(list(&db).unwrap().as_array().unwrap().is_empty());
    }

    #[test]
    fn expired_requests_cannot_be_answered() {
        let db = database();
        let id = create(
            &db,
            "gateway:cursor:files",
            "s",
            "t",
            "abc",
            "{}",
            "why",
            30,
        )
        .unwrap();
        db.execute(
            "UPDATE pending_asks SET expires_at=?1",
            [(Utc::now() - chrono::Duration::seconds(1)).to_rfc3339()],
        )
        .unwrap();
        assert!(answer(&db, &json!({"id":id,"decision":"allow"})).is_err());
        assert!(list(&db).unwrap().as_array().unwrap().is_empty());
        expire(&db, id).unwrap();
        assert_eq!(state(&db, id).unwrap().unwrap().0, "expired");
    }

    #[test]
    fn settings_default_to_off_and_are_validated() {
        let db = database();
        assert_eq!(settings(&db).unwrap(), (Mode::Off, 45));
        save_settings(&db, &json!({"mode":"risky","timeout_seconds":60})).unwrap();
        assert_eq!(settings(&db).unwrap(), (Mode::Risky, 60));
        save_settings(&db, &json!({"mode":"all"})).unwrap();
        assert_eq!(settings(&db).unwrap(), (Mode::All, 60), "timeout is kept");
        assert!(save_settings(&db, &json!({"mode":"sometimes"})).is_err());
        assert!(save_settings(&db, &json!({"mode":"all","timeout_seconds":1})).is_err());
    }
}
