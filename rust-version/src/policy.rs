//! Argument policy: per-tool rules that restrict what a call may touch.
//!
//! Rules are evaluated before a call is authorized and forwarded. A rule that
//! cannot be verified (a relative path, a malformed URL, an unexpected value
//! type) denies the call. Rules never inspect results.

use crate::review::ReviewError;
use chrono::Utc;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const KINDS: [&str; 4] = ["path_prefix", "url_host", "max_calls", "ask"];
const MAX_RULES: i64 = 500;

/// A rule that denied a call.
#[derive(Debug, PartialEq)]
pub(crate) struct Violation {
    pub rule_id: i64,
    pub kind: String,
}

pub(crate) fn list(db: &Connection) -> Result<Value> {
    let mut query = db.prepare(
        "SELECT id,server_id,tool_name,arg,kind,config,created_at FROM argument_rules ORDER BY id",
    )?;
    let rows = query
        .query_map([], |row| {
            let config: String = row.get(5)?;
            Ok(json!({
                "id":row.get::<_,i64>(0)?, "server_id":row.get::<_,String>(1)?,
                "tool_name":row.get::<_,String>(2)?, "arg":row.get::<_,String>(3)?,
                "kind":row.get::<_,String>(4)?,
                "config":serde_json::from_str::<Value>(&config).unwrap_or(Value::Null),
                "created_at":row.get::<_,String>(6)?,
            }))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Value::Array(rows))
}

pub(crate) fn set(db: &Connection, request: &Value) -> Result<Value> {
    let name = |key: &str, max: usize| -> Result<String> {
        request[key]
            .as_str()
            .filter(|text| {
                !text.is_empty() && text.len() <= max && !text.chars().any(char::is_control)
            })
            .map(str::to_owned)
            .ok_or_else(|| ReviewError("Enter a valid rule field.").into())
    };
    let server = name("server_id", 128)?;
    let tool = name("tool_name", 128)?;
    let kind = name("kind", 32)?;
    if !KINDS.contains(&kind.as_str()) {
        return Err(ReviewError("Choose a supported rule type.").into());
    }
    let arg = if kind == "max_calls" || kind == "ask" {
        String::new()
    } else {
        name("arg", 128)?
    };
    let config = &request["config"];
    validate_config(&kind, config)?;
    let count: i64 = db.query_row("SELECT COUNT(*) FROM argument_rules", [], |row| row.get(0))?;
    if count >= MAX_RULES {
        return Err(ReviewError("Remove an argument rule before adding another.").into());
    }
    db.execute(
        "INSERT INTO argument_rules(server_id,tool_name,arg,kind,config,created_at) VALUES(?1,?2,?3,?4,?5,?6)",
        params![server, tool, arg, kind, config.to_string(), Utc::now().to_rfc3339()],
    )?;
    Ok(json!({"id":db.last_insert_rowid()}))
}

pub(crate) fn remove(db: &Connection, request: &Value) -> Result<Value> {
    let id = request["id"]
        .as_i64()
        .ok_or(ReviewError("Choose the rule to remove."))?;
    let removed = db.execute("DELETE FROM argument_rules WHERE id=?1", [id])?;
    Ok(json!({"removed":removed}))
}

fn validate_config(kind: &str, config: &Value) -> Result<()> {
    let list = |key: &str| -> Result<Vec<String>> {
        let items = config[key]
            .as_array()
            .filter(|items| !items.is_empty() && items.len() <= 64)
            .ok_or(ReviewError("The rule needs a non-empty allow list."))?;
        items
            .iter()
            .map(|item| {
                item.as_str()
                    .filter(|text| !text.is_empty() && text.len() <= 512 && !text.contains('\0'))
                    .map(str::to_owned)
                    .ok_or_else(|| ReviewError("Allow list entries must be short text.").into())
            })
            .collect()
    };
    match kind {
        "path_prefix" => {
            for entry in list("allow")? {
                if lexical(&entry).is_none() {
                    return Err(ReviewError("Allowed paths must be absolute.").into());
                }
            }
        }
        "url_host" => {
            for entry in list("allow")? {
                let host = entry.strip_prefix("*.").unwrap_or(&entry);
                if host.is_empty()
                    || !host
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
                {
                    return Err(ReviewError("Allowed hosts must be domain names.").into());
                }
            }
        }
        "ask" => {}
        _ => {
            let max = config["max"]
                .as_i64()
                .filter(|value| (1..=100_000).contains(value));
            let window = config["window_seconds"]
                .as_i64()
                .filter(|value| (1..=86_400).contains(value));
            if max.is_none() || window.is_none() {
                return Err(ReviewError("Set a call limit and a window in seconds.").into());
            }
        }
    }
    Ok(())
}

/// Checks `arguments` against every rule that applies to this route's server
/// and tool. Returns the first violated rule.
pub(crate) fn check(
    db: &Connection,
    source: &str,
    tool: &str,
    arguments: &Value,
) -> Result<Option<Violation>> {
    let server = source
        .strip_prefix("gateway:")
        .and_then(|rest| rest.split_once(':'))
        .map_or(source, |(_, server)| server);
    let mut query = db.prepare(
        "SELECT id,arg,kind,config FROM argument_rules
         WHERE server_id IN (?1,'*') AND tool_name IN (?2,'*') ORDER BY id",
    )?;
    let rules = query
        .query_map(params![server, tool], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (id, arg, kind, config) in rules {
        let config: Value = serde_json::from_str(&config).unwrap_or(Value::Null);
        let allowed = match kind.as_str() {
            "path_prefix" => leaves(arguments, &arg)
                .iter()
                .all(|leaf| path_allowed(leaf, &config)),
            "url_host" => leaves(arguments, &arg)
                .iter()
                .all(|leaf| url_allowed(leaf, &config)),
            "max_calls" => within_rate(db, server, tool, &config)?,
            // Handled by the ask flow, which runs after these checks.
            "ask" => true,
            // An unknown stored rule type is not silently ignored.
            _ => false,
        };
        if !allowed {
            return Ok(Some(Violation { rule_id: id, kind }));
        }
    }
    Ok(None)
}

fn within_rate(db: &Connection, server: &str, tool: &str, config: &Value) -> Result<bool> {
    let (Some(max), Some(window)) = (config["max"].as_i64(), config["window_seconds"].as_i64())
    else {
        return Ok(false);
    };
    let cutoff = (Utc::now() - chrono::Duration::seconds(window)).to_rfc3339();
    let used: i64 = db.query_row(
        "SELECT COUNT(*) FROM sentinel_calls
         WHERE sha256 IS NOT NULL AND tool=?2 AND started_at>=?3
           AND substr(source, 9 + instr(substr(source, 9), ':'))=?1",
        params![server, tool, cutoff],
        |row| row.get(0),
    )?;
    Ok(used < max)
}

/// Values at the rule's argument path. `*` selects every string in the call.
/// A value that is neither a string nor null is returned as `Null`-free
/// non-string so the caller can reject it.
fn leaves<'a>(arguments: &'a Value, arg: &str) -> Vec<Leaf<'a>> {
    let mut out = Vec::new();
    if arg == "*" {
        every_string(arguments, &mut out);
    } else {
        walk(arguments, &arg.split('.').collect::<Vec<_>>(), &mut out);
    }
    out
}

enum Leaf<'a> {
    Text(&'a str),
    Other,
}

fn every_string<'a>(value: &'a Value, out: &mut Vec<Leaf<'a>>) {
    match value {
        Value::String(text) => out.push(Leaf::Text(text)),
        Value::Array(items) => items.iter().for_each(|item| every_string(item, out)),
        Value::Object(map) => map.values().for_each(|item| every_string(item, out)),
        _ => {}
    }
}

fn walk<'a>(value: &'a Value, path: &[&str], out: &mut Vec<Leaf<'a>>) {
    if let Value::Array(items) = value {
        items.iter().for_each(|item| walk(item, path, out));
        return;
    }
    match path.split_first() {
        None => match value {
            Value::String(text) => out.push(Leaf::Text(text)),
            Value::Null => {}
            _ => out.push(Leaf::Other),
        },
        Some((head, rest)) => {
            if let Some(next) = value.get(*head) {
                walk(next, rest, out);
            }
        }
    }
}

impl Leaf<'_> {
    fn text(&self) -> Option<&str> {
        match self {
            Leaf::Text(text) => Some(text),
            Leaf::Other => None,
        }
    }
}

fn path_allowed(leaf: &Leaf<'_>, config: &Value) -> bool {
    let Some(raw) = leaf.text() else { return false };
    let Some(candidate) = resolve(raw) else {
        return false;
    };
    config["allow"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter_map(resolve)
        .any(|prefix| starts_with(&candidate, &prefix))
}

/// Component-wise prefix test, so `/work` does not admit `/workshop`.
pub(crate) fn starts_with(path: &[String], prefix: &[String]) -> bool {
    path.len() >= prefix.len() && path.iter().zip(prefix).all(|(a, b)| a == b)
}

/// Splits an absolute path into its root and the rest, after turning `\` into
/// `/`. `None` for anything that cannot be verified: relative paths, `~`,
/// URLs, control characters, NUL and incomplete UNC roots.
fn split_root(raw: &str) -> Option<(String, String)> {
    if raw.is_empty() || raw.chars().any(char::is_control) || raw.contains("://") {
        return None;
    }
    let text = raw.replace('\\', "/");
    if let Some(rest) = text.strip_prefix("//") {
        let mut parts = rest.splitn(3, '/');
        let (host, share) = (parts.next()?, parts.next()?);
        if host.is_empty() || share.is_empty() {
            return None;
        }
        Some((
            format!("//{host}/{share}"),
            parts.next().unwrap_or("").to_owned(),
        ))
    } else if let Some(rest) = text.strip_prefix('/') {
        Some(("/".to_owned(), rest.to_owned()))
    } else if text.len() >= 3
        && text.as_bytes()[0].is_ascii_alphabetic()
        && text.as_bytes()[1] == b':'
        && text.as_bytes()[2] == b'/'
    {
        Some((text[..2].to_owned(), text[3..].to_owned()))
    } else {
        None
    }
}

/// Lexical normalization into components, without touching the file system.
/// `..` removes the previous component and stops at the root.
pub(crate) fn lexical(raw: &str) -> Option<Vec<String>> {
    let (root, rest) = split_root(raw)?;
    let mut parts = vec![fold(&root)];
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.len() > 1 {
                    parts.pop();
                }
            }
            other => parts.push(fold(other)),
        }
    }
    Some(parts)
}

#[cfg(any(target_os = "macos", windows))]
fn fold(part: &str) -> String {
    part.to_lowercase()
}
#[cfg(not(any(target_os = "macos", windows)))]
fn fold(part: &str) -> String {
    part.to_owned()
}

fn root_path(root: &str) -> PathBuf {
    if cfg!(windows) {
        if let Some(unc) = root.strip_prefix("//") {
            return PathBuf::from(format!(r"\\{}\", unc.replace('/', r"\")));
        }
        if root.len() == 2 {
            return PathBuf::from(format!(r"{root}\"));
        }
    }
    PathBuf::from(root)
}

/// Resolves the path one component at a time. Existing components are replaced
/// by their real location, so a symlink inside an allowed folder cannot lead
/// outside it, and `..` means the real parent of what came before. Components
/// that do not exist yet are kept as written. A symlink that cannot be
/// resolved denies the call, because its target could be created later.
fn resolve(raw: &str) -> Option<Vec<String>> {
    let (root, rest) = split_root(raw)?;
    let mut real = root_path(&root);
    for part in rest.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                real.pop();
            }
            other => {
                real.push(other);
                if let Ok(meta) = std::fs::symlink_metadata(&real) {
                    match std::fs::canonicalize(&real) {
                        Ok(canonical) => real = canonical,
                        Err(_) if meta.file_type().is_symlink() => return None,
                        Err(_) => {}
                    }
                }
            }
        }
    }
    lexical(&strip_verbatim(&real))
}

fn strip_verbatim(path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    if let Some(rest) = text.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = text.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        text
    }
}

fn url_allowed(leaf: &Leaf<'_>, config: &Value) -> bool {
    let Some(raw) = leaf.text() else { return false };
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    let schemes: Vec<&str> = config["schemes"]
        .as_array()
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .filter(|items: &Vec<&str>| !items.is_empty())
        .unwrap_or_else(|| vec!["https"]);
    if !schemes.contains(&url.scheme()) || !url.username().is_empty() || url.password().is_some() {
        return false;
    }
    let Some(host) = url.host_str().map(str::to_ascii_lowercase) else {
        return false;
    };
    let host = host.trim_end_matches('.');
    config["allow"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_ascii_lowercase)
        .any(|entry| match entry.strip_prefix("*.") {
            Some(domain) => host.ends_with(&format!(".{domain}")),
            None => host == entry,
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE argument_rules(id INTEGER PRIMARY KEY, server_id TEXT NOT NULL,
                tool_name TEXT NOT NULL, arg TEXT NOT NULL, kind TEXT NOT NULL,
                config TEXT NOT NULL, created_at TEXT NOT NULL);
             CREATE TABLE sentinel_calls(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL,
                session TEXT NOT NULL, tool TEXT NOT NULL, sha256 TEXT, revision INTEGER,
                started_at TEXT NOT NULL, ended_at TEXT, state TEXT NOT NULL, reason TEXT);",
        )
        .unwrap();
        db
    }

    fn rule(db: &Connection, tool: &str, arg: &str, kind: &str, config: Value) {
        set(
            db,
            &json!({"server_id":"files","tool_name":tool,"arg":arg,"kind":kind,"config":config}),
        )
        .unwrap();
    }

    fn denied(db: &Connection, tool: &str, arguments: Value) -> bool {
        check(db, "gateway:codex:files", tool, &arguments)
            .unwrap()
            .is_some()
    }

    #[test]
    fn path_rules_stop_traversal_prefix_tricks_and_relative_paths() {
        let db = database();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let inside = root.join("work");
        std::fs::create_dir_all(&inside).unwrap();
        rule(
            &db,
            "read_file",
            "path",
            "path_prefix",
            json!({"allow":[inside.to_str().unwrap()]}),
        );
        let ask = |path: &str| denied(&db, "read_file", json!({"path":path}));
        assert!(!ask(inside.join("notes.txt").to_str().unwrap()));
        assert!(
            !ask(inside.join("new/deeper/file.txt").to_str().unwrap()),
            "new files inside are allowed"
        );
        assert!(
            ask(root.join("work/../secret.txt").to_str().unwrap()),
            "dot-dot escape"
        );
        assert!(
            ask(root.join("workshop/file.txt").to_str().unwrap()),
            "shared name prefix"
        );
        assert!(
            !ask(inside.join("missing/../notes2.txt").to_str().unwrap()),
            "a dot-dot that stays inside is allowed even when the folder does not exist"
        );
        assert!(ask("notes.txt"), "relative path cannot be verified");
        assert!(ask("~/notes.txt"));
        assert!(ask("file:///etc/passwd"));
        assert!(
            denied(&db, "read_file", json!({"path":42})),
            "non-string value"
        );
        assert!(!denied(&db, "read_file", json!({})), "absent argument");
        assert!(
            !denied(&db, "other_tool", json!({"path":"/etc/passwd"})),
            "rule is per tool"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_inside_the_allowed_folder_cannot_lead_outside() {
        let db = database();
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let (inside, outside) = (root.join("work"), root.join("private"));
        std::fs::create_dir_all(&inside).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("key.txt"), "secret").unwrap();
        std::os::unix::fs::symlink(&outside, inside.join("link")).unwrap();
        rule(
            &db,
            "read_file",
            "path",
            "path_prefix",
            json!({"allow":[inside.to_str().unwrap()]}),
        );
        assert!(denied(
            &db,
            "read_file",
            json!({"path":inside.join("link/key.txt").to_str().unwrap()})
        ));
        assert!(denied(
            &db,
            "read_file",
            json!({"path":inside.join("link/new.txt").to_str().unwrap()})
        ));
    }

    #[test]
    fn windows_style_paths_are_normalized() {
        assert_eq!(
            lexical(r"C:\Users\Me\..\Other"),
            Some(vec![fold("C:"), fold("Users"), fold("Other")])
        );
        assert!(lexical(r"\\server\share\a\..\..\b").is_some());
        assert!(lexical(r"\\server").is_none());
        assert!(lexical("C:relative").is_none());
        assert!(lexical("a\0b").is_none());
    }

    #[test]
    fn url_rules_check_scheme_host_and_credentials() {
        let db = database();
        rule(
            &db,
            "fetch",
            "url",
            "url_host",
            json!({"allow":["docs.example.com","*.cloudflare.com"]}),
        );
        let ask = |url: &str| denied(&db, "fetch", json!({"url":url}));
        assert!(!ask("https://docs.example.com/page"));
        assert!(!ask("https://DOCS.example.com./page"));
        assert!(!ask("https://api.cloudflare.com/x"));
        assert!(ask("http://docs.example.com/page"), "https only by default");
        assert!(ask("https://evil.com/?u=docs.example.com"));
        assert!(
            ask("https://docs.example.com@evil.com/"),
            "credentials in the URL"
        );
        assert!(
            ask("https://notcloudflare.com/"),
            "suffix must be a whole label"
        );
        assert!(ask("https://cloudflare.com.evil.com/"));
        assert!(ask("https://127.0.0.1/"));
        assert!(ask("not a url"));
    }

    #[test]
    fn rate_limits_count_authorized_calls_in_the_window() {
        let db = database();
        rule(
            &db,
            "*",
            "",
            "max_calls",
            json!({"max":2,"window_seconds":60}),
        );
        let now = Utc::now().to_rfc3339();
        let old = (Utc::now() - chrono::Duration::seconds(600)).to_rfc3339();
        let add = |started: &str, sha: Option<&str>| {
            db.execute(
                "INSERT INTO sentinel_calls(source,session,tool,sha256,started_at,state) VALUES('gateway:cursor:files','s','read_file',?1,?2,'finished')",
                params![sha, started],
            )
            .unwrap();
        };
        add(&old, Some("a"));
        add(&now, None);
        add(&now, Some("a"));
        assert!(
            !denied(&db, "read_file", json!({})),
            "one recent authorized call"
        );
        add(&now, Some("a"));
        assert!(
            denied(&db, "read_file", json!({})),
            "limit reached across harnesses"
        );
    }

    #[test]
    fn rules_are_validated_when_saved() {
        let db = database();
        let bad = |value: Value| set(&db, &value).is_err();
        assert!(bad(
            json!({"server_id":"files","tool_name":"t","arg":"p","kind":"path_prefix","config":{"allow":["relative"]}})
        ));
        assert!(bad(
            json!({"server_id":"files","tool_name":"t","arg":"p","kind":"url_host","config":{"allow":["bad host"]}})
        ));
        assert!(bad(
            json!({"server_id":"files","tool_name":"t","kind":"max_calls","config":{"max":0,"window_seconds":5}})
        ));
        assert!(bad(
            json!({"server_id":"files","tool_name":"t","arg":"p","kind":"regex","config":{}})
        ));
        assert_eq!(list(&db).unwrap(), json!([]));
    }
}
