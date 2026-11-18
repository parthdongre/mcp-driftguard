//! A single downstream MCP session for all servers in one gateway registry.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::PathBuf;
use std::time::Duration;

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use tokio::time::{self, MissedTickBehavior};

use crate::gateway::{self, Downstream, Gateway, McpOperations};
use crate::review::ReviewError;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const PAGE_BYTES: usize = 512 * 1024;

struct Aggregate {
    db: PathBuf,
    routes: BTreeMap<String, Gateway>,
    addresses: BTreeMap<String, (String, String)>,
    remaining: VecDeque<(Value, usize)>,
    cursor: Option<String>,
    taint: std::sync::Arc<std::sync::Mutex<crate::taint::Taint>>,
}

fn public_name(server: &str, tool: &str) -> String {
    let mut hash = Sha256::new();
    hash.update(server);
    hash.update([0]);
    hash.update(tool);
    format!("dg_{}", URL_SAFE_NO_PAD.encode(hash.finalize()))
}

impl Aggregate {
    fn drop_route(&mut self, name: &str) {
        if let Some(mut gateway) = self.routes.remove(name) {
            let _ = gateway.disconnect();
        }
        self.addresses.retain(|_, (server, _)| server != name);
    }

    fn heartbeat(&mut self) {
        let failed: Vec<_> = self
            .routes
            .iter()
            .filter(|(_, gateway)| gateway.heartbeat().is_err())
            .map(|(name, _)| name.clone())
            .collect();
        for name in failed {
            self.drop_route(&name);
        }
    }

    async fn refresh_catalog(&mut self) -> Result<()> {
        self.remaining.clear();
        self.cursor = None;
        let registered = crate::servers::list(&self.db)?;
        let names: BTreeSet<_> = registered
            .as_array()
            .ok_or(ReviewError("Invalid gateway registry."))?
            .iter()
            .filter_map(|row| row["server_id"].as_str())
            .collect();

        self.heartbeat();
        let removed: Vec<_> = self
            .routes
            .keys()
            .filter(|name| !names.contains(name.as_str()))
            .cloned()
            .collect();
        for name in removed {
            self.drop_route(&name);
        }
        self.addresses.clear();

        for name in names {
            if !self.routes.contains_key(name) {
                let Ok(mut route) = gateway::open_registered(self.db.clone(), name).await else {
                    continue;
                };
                route.share_taint(self.taint.clone());
                self.routes.insert(name.to_owned(), route);
            }
            let route = self.routes.get_mut(name).unwrap();
            let Ok(result) = route.list_tools(None).await else {
                self.drop_route(name);
                continue;
            };

            let tools = result["tools"]
                .as_array()
                .ok_or(ReviewError("Invalid route catalog."))?;
            for mut tool in tools.iter().cloned() {
                let upstream = tool["name"]
                    .as_str()
                    .ok_or(ReviewError("Invalid tool name."))?
                    .to_owned();
                let alias = public_name(name, &upstream);
                if self
                    .addresses
                    .insert(alias.clone(), (name.to_owned(), upstream.clone()))
                    .is_some()
                {
                    self.addresses.clear();
                    self.remaining.clear();
                    return Err(
                        ReviewError("Duplicate tool identity in the gateway catalog.").into(),
                    );
                }
                tool["name"] = json!(alias);
                tool["title"] = json!(format!("{name} · {upstream}"));
                let bytes = serde_json::to_vec(&tool)?.len() + 1;
                self.remaining.push_back((tool, bytes));
            }
        }
        Ok(())
    }
}

impl Drop for Aggregate {
    fn drop(&mut self) {
        for gateway in self.routes.values_mut() {
            let _ = gateway.disconnect();
        }
    }
}

impl McpOperations for Aggregate {
    fn list_changed(&self) -> bool {
        false
    }

    async fn list_tools(&mut self, cursor: Option<&str>) -> Result<Value> {
        if let Some(cursor) = cursor {
            if self.cursor.as_deref() != Some(cursor) {
                return Err(ReviewError("This catalog cursor is invalid or expired.").into());
            }
        } else {
            self.refresh_catalog().await?;
        }

        let mut tools = Vec::new();
        let mut bytes = 0;
        while self
            .remaining
            .front()
            .is_some_and(|(_, size)| bytes + size <= PAGE_BYTES)
        {
            let (tool, size) = self.remaining.pop_front().unwrap();
            tools.push(tool);
            bytes += size;
        }
        self.cursor = (!self.remaining.is_empty()).then(|| uuid::Uuid::new_v4().to_string());
        let mut page = json!({"tools":tools});
        if let Some(cursor) = &self.cursor {
            page["nextCursor"] = json!(cursor);
        }
        Ok(page)
    }

    async fn call_tool(
        &mut self,
        name: &str,
        arguments: &Value,
    ) -> Result<std::result::Result<Value, &'static str>> {
        let Some((server, upstream)) = self.addresses.get(name).cloned() else {
            return Ok(Err("tool_unavailable"));
        };
        let Some(route) = self.routes.get_mut(&server) else {
            return Ok(Err("tool_unavailable"));
        };
        match route.call_tool(&upstream, arguments).await {
            Ok(result) => Ok(result),
            Err(_) => {
                self.drop_route(&server);
                Ok(Err("upstream_unavailable"))
            }
        }
    }
}

pub async fn serve(db: PathBuf) -> Result<()> {
    let mut session = Aggregate {
        db,
        routes: BTreeMap::new(),
        addresses: BTreeMap::new(),
        remaining: VecDeque::new(),
        cursor: None,
        taint: std::sync::Arc::new(std::sync::Mutex::new(crate::taint::Taint::new())),
    };
    let mut downstream = Downstream::default();
    let mut messages = gateway::stdin_messages();
    let mut tick = time::interval(Duration::from_secs(2));
    tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            line = messages.recv() => {
                let Some(line) = line else { return Ok(()); };
                let Ok(request) = crate::input::parse(&line) else {
                    gateway::emit(&gateway::error(&Value::Null, -32700, "Invalid MCP JSON."))?;
                    continue;
                };
                let id = request["id"].clone();
                match downstream.handle(&mut session, request).await {
                    Ok(Some(reply)) => gateway::emit(&reply)?,
                    Ok(None) => {}
                    Err(_) if !id.is_null() => {
                        gateway::emit(&gateway::error(&id, -32603, "Gateway catalog or policy check failed."))?;
                    }
                    Err(_) => {}
                }
            }
            _ = tick.tick() => session.heartbeat(),
        }
    }
}
