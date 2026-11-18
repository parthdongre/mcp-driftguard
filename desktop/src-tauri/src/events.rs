//! Forwards the engine's push events to the window.
//!
//! The engine's `watch` channel reports database changes and pending permission
//! requests. This module keeps that channel running, restarts it with a growing
//! delay if it stops, and emits each event to the window as `driftguard-event`.
//! The window uses these to refresh instead of polling. A request that needs an
//! answer also raises a system notification and updates the tray tooltip, so it
//! is seen even when the window is behind other apps.

use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_notification::NotificationExt;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

const MAX_EVENT_BYTES: usize = 2_000_000;

/// Text for a notification about a request, or `None` when it has nothing to say.
pub fn notification_text(ask: &Value) -> Option<(String, String)> {
    let tool = ask["tool_name"].as_str()?;
    let server = ask["server_id"].as_str().unwrap_or("a server");
    let client = ask["client"].as_str().unwrap_or("an AI app");
    let reason = ask["reason"].as_str().unwrap_or("It needs your decision.");
    Some((
        format!("{client} wants to run {tool}"),
        format!("{server}: {reason}"),
    ))
}

/// Text for a notification about a changed tool that was approved automatically.
pub fn approval_notification_text(item: &Value) -> Option<(String, String)> {
    let tool = item["tool_name"].as_str()?;
    let server = item["server_id"].as_str().unwrap_or("a server");
    let reason = item["reason"]
        .as_str()
        .unwrap_or("Only the wording changed.");
    Some((
        format!("{tool} changed and stayed approved"),
        format!("{server}: {reason} Open Security review to see what changed."),
    ))
}

/// Ids of automatic approvals already shown. Bounded, oldest dropped first.
pub fn first_time(seen: &mut std::collections::VecDeque<i64>, id: i64) -> bool {
    if seen.contains(&id) {
        return false;
    }
    if seen.len() >= 200 {
        seen.pop_front();
    }
    seen.push_back(id);
    true
}

/// Tray tooltip for the number of waiting requests.
pub fn tooltip(waiting: usize) -> String {
    match waiting {
        0 => "DriftGuard".to_owned(),
        1 => "DriftGuard: 1 request is waiting".to_owned(),
        count => format!("DriftGuard: {count} requests are waiting"),
    }
}

/// Requests that have not been announced before, in order.
pub fn new_asks<'a>(asks: &'a [Value], announced: &mut HashSet<i64>) -> Vec<&'a Value> {
    announced.retain(|id| asks.iter().any(|ask| ask["id"].as_i64() == Some(*id)));
    asks.iter()
        .filter(|ask| ask["id"].as_i64().is_some_and(|id| announced.insert(id)))
        .collect()
}

fn window_in_front(app: &AppHandle) -> bool {
    app.get_webview_window("main")
        .is_some_and(|window| window.is_focused().unwrap_or(false))
}

fn handle(
    app: &AppHandle,
    event: &Value,
    announced: &mut HashSet<i64>,
    approvals: &mut std::collections::VecDeque<i64>,
) {
    let _ = app.emit("driftguard-event", event.clone());
    if event["event"] == "auto_approved" {
        let front = window_in_front(app);
        for item in event["items"].as_array().into_iter().flatten().take(5) {
            let Some(id) = item["id"].as_i64() else {
                continue;
            };
            if !first_time(approvals, id) || front {
                continue;
            }
            if let Some((title, body)) = approval_notification_text(item) {
                let _ = app.notification().builder().title(title).body(body).show();
            }
        }
        return;
    }
    if event["event"] != "asks" {
        return;
    }
    let asks = event["asks"].as_array().cloned().unwrap_or_default();
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(tooltip(asks.len())));
    }
    for ask in new_asks(&asks, announced) {
        if window_in_front(app) {
            continue;
        }
        if let Some((title, body)) = notification_text(ask) {
            let _ = app.notification().builder().title(title).body(body).show();
        }
    }
}

pub fn start(app: AppHandle, engine: PathBuf, db: PathBuf) {
    tauri::async_runtime::spawn(async move {
        let mut delay = Duration::from_secs(1);
        let mut announced = HashSet::new();
        let mut approvals = std::collections::VecDeque::new();
        loop {
            let started = Instant::now();
            let mut command = Command::new(&engine);
            command
                .arg("--db")
                .arg(&db)
                .arg("watch")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .kill_on_drop(true);
            #[cfg(windows)]
            command.creation_flags(0x0800_0000);
            if let Ok(mut child) = command.spawn() {
                // Holding stdin open keeps the channel alive. Closing it ends the engine.
                let stdin = child.stdin.take();
                if let Some(stdout) = child.stdout.take() {
                    let mut lines = BufReader::new(stdout).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        if line.len() > MAX_EVENT_BYTES {
                            continue;
                        }
                        if let Ok(event) = serde_json::from_str::<Value>(&line) {
                            if event.get("event").is_some() {
                                handle(&app, &event, &mut announced, &mut approvals);
                            }
                        }
                    }
                }
                drop(stdin);
                let _ = child.wait().await;
            }
            // A channel that ran for a while earns a fresh start. One that
            // keeps failing waits longer each time, up to 30 seconds.
            delay = if started.elapsed() > Duration::from_secs(20) {
                Duration::from_secs(1)
            } else {
                (delay * 2).min(Duration::from_secs(30))
            };
            let _ = app.emit(
                "driftguard-event",
                serde_json::json!({"event":"disconnected"}),
            );
            tokio::time::sleep(delay).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn notifications_name_the_app_tool_and_reason() {
        let ask = json!({"id":1,"tool_name":"write_file","server_id":"files","client":"cursor",
            "reason":"This tool can write (filesystem)."});
        let (title, body) = notification_text(&ask).unwrap();
        assert_eq!(title, "cursor wants to run write_file");
        assert_eq!(body, "files: This tool can write (filesystem).");
        assert!(notification_text(&json!({"id":2})).is_none());
        let sparse = notification_text(&json!({"tool_name":"t"})).unwrap();
        assert!(sparse.0.starts_with("an AI app wants to run t"));
    }

    #[test]
    fn automatic_approvals_are_described_and_shown_once() {
        let item = json!({"id":4,"tool_name":"read_file","server_id":"files","reason":"Only the wording changed."});
        let (title, body) = approval_notification_text(&item).unwrap();
        assert_eq!(title, "read_file changed and stayed approved");
        assert!(body.starts_with("files: Only the wording changed."));
        assert!(approval_notification_text(&json!({"id":1})).is_none());
        let mut seen = std::collections::VecDeque::new();
        assert!(first_time(&mut seen, 4));
        assert!(!first_time(&mut seen, 4));
        for id in 0..300 {
            first_time(&mut seen, 1000 + id);
        }
        assert_eq!(seen.len(), 200);
    }

    #[test]
    fn tooltips_count_waiting_requests() {
        assert_eq!(tooltip(0), "DriftGuard");
        assert_eq!(tooltip(1), "DriftGuard: 1 request is waiting");
        assert_eq!(tooltip(3), "DriftGuard: 3 requests are waiting");
    }

    #[test]
    fn a_request_is_announced_once_and_forgotten_after_it_is_answered() {
        let mut seen = HashSet::new();
        let first = vec![json!({"id":1}), json!({"id":2})];
        assert_eq!(new_asks(&first, &mut seen).len(), 2);
        assert_eq!(new_asks(&first, &mut seen).len(), 0, "no repeat");
        let later = vec![json!({"id":2}), json!({"id":3})];
        let fresh = new_asks(&later, &mut seen);
        assert_eq!(fresh.len(), 1);
        assert_eq!(fresh[0]["id"], 3);
        assert!(!seen.contains(&1), "answered requests are dropped");
        assert!(new_asks(&[json!({"id":"x"}), json!({})], &mut seen).is_empty());
    }
}
