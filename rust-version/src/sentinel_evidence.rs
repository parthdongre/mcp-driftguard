//! Compact decision facts live in the hash-chained events. Mutable tables only
//! index them; a missing or conflicting link never borrows a nearby event.
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Default)]
pub(crate) struct ReviewRefs {
    pub approval: Option<i64>,
    pub baseline: Option<i64>,
    pub change: Option<i64>,
}

pub(crate) fn refs(db: &Connection, source: &str, tool: &str) -> Result<ReviewRefs> {
    Ok(db
        .query_row(
            "SELECT r.approval_event_id,r.baseline_event_id,r.change_event_id
         FROM tool_review_refs r JOIN tools t USING(server_id,tool_name)
         WHERE r.server_id=?1 AND r.tool_name=?2 AND r.sha256=t.sha256 AND r.revision=t.revision",
            params![source, tool],
            |r| {
                Ok(ReviewRefs {
                    approval: r.get(0)?,
                    baseline: r.get(1)?,
                    change: r.get(2)?,
                })
            },
        )
        .optional()?
        .unwrap_or_default())
}

pub(crate) fn install(db: &Connection, source: &str, tool: &str, refs: &ReviewRefs) -> Result<()> {
    db.execute(
        "INSERT OR REPLACE INTO tool_review_refs
         SELECT server_id,tool_name,sha256,revision,?3,?4,?5 FROM tools WHERE server_id=?1 AND tool_name=?2",
        params![source,tool,refs.approval,refs.baseline,refs.change],
    )?;
    Ok(())
}

#[derive(Serialize, Deserialize)]
pub(crate) struct Observed {
    sha256: Option<String>,
    review_revision: Option<i64>,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Baseline {
    sha256: String,
    approval_event_id: i64,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Approval {
    source: String,
    event_id: Option<i64>,
    mode: Option<String>,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Change {
    class: String,
    event_id: i64,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Prompt {
    outcome: String,
    ask_id: Option<i64>,
    reused: bool,
}
#[derive(Serialize, Deserialize)]
pub(crate) struct Receipt {
    version: u8,
    call_id: i64,
    decision: String,
    reason: String,
    observed: Observed,
    baseline: Option<Baseline>,
    approval: Option<Approval>,
    change: Option<Change>,
    prompt: Prompt,
    decision_event_id: Option<i64>,
    finish_event_id: Option<i64>,
    delivery: String,
    outcome: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    incomplete: bool,
}

fn event(db: &Connection, id: i64, source: &str, tool: &str) -> Result<Option<(String, Value)>> {
    let row: Option<(String, String)> = db
        .query_row(
            "SELECT kind,detail FROM events WHERE id=?1 AND source=?2 AND tool=?3",
            params![id, source, tool],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    Ok(row.and_then(|(kind, detail)| serde_json::from_str(&detail).ok().map(|v| (kind, v))))
}

/// Called under the same immediate transaction as the decision and call insert.
pub(crate) fn capture(
    db: &Connection,
    call_id: i64,
    allowed: bool,
    reason: &str,
    prompt: &Value,
) -> Result<Value> {
    let (source, tool, digest, revision): (String, String, Option<String>, Option<i64>) = db
        .query_row(
            "SELECT source,tool,sha256,revision FROM sentinel_calls WHERE id=?1",
            [call_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )?;
    let refs = if digest.is_some() {
        refs(db, &source, &tool)?
    } else {
        ReviewRefs::default()
    };
    let mut incomplete = false;
    let baseline = if let Some(id) = refs.baseline {
        match event(db, id, &source, &tool)? {
            Some((kind, v)) if kind == "tool_approved" && v["sha256"].is_string() => {
                Some(Baseline {
                    sha256: v["sha256"].as_str().unwrap().to_owned(),
                    approval_event_id: id,
                })
            }
            _ => {
                incomplete = true;
                None
            }
        }
    } else {
        None
    };
    let approval = if let Some(id) = refs.approval {
        match event(db, id, &source, &tool)? {
            Some((kind, v)) if v["sha256"].as_str() == digest.as_deref() => {
                let origin = match kind.as_str() {
                    "tool_approved" => Some("human"),
                    "tool_auto_approved" => Some("rule"),
                    "model_decision" if v["assessment"]["action"] == "approved" => Some("model"),
                    _ => None,
                };
                origin.map(|origin| Approval {
                    source: origin.into(),
                    event_id: Some(id),
                    mode: v["mode"].as_str().map(str::to_owned),
                })
            }
            _ => {
                incomplete = true;
                None
            }
        }
    } else {
        None
    };
    let approval = approval.or_else(|| {
        allowed.then(|| Approval {
            source: "unknown".into(),
            event_id: None,
            mode: None,
        })
    });
    let change = if let Some(id) = refs.change {
        match event(db, id, &source, &tool)? {
            Some((kind, v))
                if kind == "change_class"
                    && v["sha256"].as_str() == digest.as_deref()
                    && v["class"].is_string() =>
            {
                Some(Change {
                    class: v["class"].as_str().unwrap().into(),
                    event_id: id,
                })
            }
            _ => {
                incomplete = true;
                None
            }
        }
    } else {
        None
    };
    let outcome = match prompt["outcome"].as_str() {
        Some(
            v @ ("not_reached" | "not_required" | "allowed_once" | "allowed_session"
            | "allowed_version" | "denied" | "expired"),
        ) => v,
        _ => "not_reached",
    };
    Ok(serde_json::to_value(Receipt {
        version: 1,
        call_id,
        decision: if allowed { "allowed" } else { "denied" }.into(),
        reason: reason.into(),
        observed: Observed {
            sha256: digest,
            review_revision: revision,
        },
        baseline,
        approval,
        change,
        prompt: Prompt {
            outcome: outcome.into(),
            ask_id: prompt["ask_id"].as_i64().filter(|id| *id > 0),
            reused: prompt["reused"].as_bool().unwrap_or(false),
        },
        decision_event_id: None,
        finish_event_id: None,
        delivery: if allowed { "unknown" } else { "withheld" }.into(),
        outcome: if allowed { "active" } else { "blocked" }.into(),
        incomplete,
    })?)
}

/// Read only the selected call's primary-key links and the exact definition digests.
pub(crate) fn read(db: &Connection, call_id: i64) -> Result<(Value, Value)> {
    let (source,tool,digest,state): (String,String,Option<String>,String) = db.query_row(
        "SELECT c.source,c.tool,c.sha256,CASE WHEN c.state='active' AND NOT EXISTS(
             SELECT 1 FROM gateway_sessions g WHERE g.source=c.source AND g.session=c.session
             AND julianday(g.heartbeat)>julianday('now','-315 seconds')) THEN 'unconfirmed' ELSE c.state END
         FROM sentinel_calls c WHERE c.id=?1",[call_id],|r| Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?)),
    )?;
    let ids: Option<(i64, Option<i64>)> = db
        .query_row(
            "SELECT decision_event_id,finish_event_id FROM sentinel_event_refs WHERE call_id=?1",
            [call_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()?;
    let Some((decision_id, finish_id)) = ids else {
        return Ok((Value::Null, Value::Null));
    };
    let Some((kind, detail)) = event(db, decision_id, &source, &tool)? else {
        return Ok((Value::Null, Value::Null));
    };
    let Ok(mut receipt) = serde_json::from_value::<Receipt>(detail["receipt"].clone()) else {
        return Ok((Value::Null, Value::Null));
    };
    if receipt.version != 1
        || receipt.call_id != call_id
        || receipt.observed.sha256 != digest
        || detail["call_id"] != call_id
        || !matches!(
            (kind.as_str(), receipt.decision.as_str()),
            ("call_authorized", "allowed") | ("gateway_call_blocked", "denied")
        )
    {
        return Ok((Value::Null, Value::Null));
    }
    receipt.decision_event_id = Some(decision_id);
    receipt.finish_event_id = None;
    receipt.outcome = state;
    // Validate supporting events again, rather than presenting conflicting indexes.
    if let Some(ref baseline) = receipt.baseline {
        let valid = event(db, baseline.approval_event_id, &source, &tool)?
            .is_some_and(|(k, v)| k == "tool_approved" && v["sha256"] == baseline.sha256);
        if !valid {
            receipt.baseline = None;
            receipt.incomplete = true;
        }
    }
    if let Some(ref approval) = receipt.approval {
        if let Some(id) = approval.event_id {
            let valid = event(db, id, &source, &tool)?.is_some_and(|(k, v)| {
                v["sha256"].as_str() == digest.as_deref()
                    && match approval.source.as_str() {
                        "human" => k == "tool_approved",
                        "rule" => {
                            k == "tool_auto_approved"
                                && v["mode"].as_str() == approval.mode.as_deref()
                        }
                        "model" => k == "model_decision" && v["assessment"]["action"] == "approved",
                        _ => false,
                    }
            });
            if !valid {
                receipt.approval = None;
                receipt.incomplete = true;
            }
        }
    }
    if let Some(ref change) = receipt.change {
        if !event(db, change.event_id, &source, &tool)?.is_some_and(|(k, v)| {
            k == "change_class"
                && v["sha256"].as_str() == digest.as_deref()
                && v["class"] == change.class
        }) {
            receipt.change = None;
            receipt.incomplete = true;
        }
    }
    if let Some(id) = finish_id {
        match event(db, id, &source, &tool)? {
            Some((kind, v))
                if matches!(kind.as_str(), "call_completed" | "call_failed")
                    && v["call_id"] == call_id =>
            {
                receipt.finish_event_id = Some(id);
                receipt.delivery = if v["delivery"] == "response_received" {
                    "response_received"
                } else {
                    "unknown"
                }
                .into();
            }
            _ => {
                receipt.incomplete = true;
            }
        }
    }
    let approved = match receipt.baseline.as_ref() {
        Some(b) => definition(db, &source, &tool, &b.sha256)?,
        None => Value::Null,
    };
    Ok((serde_json::to_value(receipt)?, approved))
}

pub(crate) fn definition(db: &Connection, source: &str, tool: &str, digest: &str) -> Result<Value> {
    let encoded: Option<String> = db.query_row(
        "SELECT definition FROM history WHERE server_id=?1 AND tool_name=?2 AND sha256=?3 ORDER BY revision DESC LIMIT 1",
        params![source,tool,digest], |r| r.get(0),
    ).optional()?;
    let value = encoded.and_then(|s| serde_json::from_str::<Value>(&s).ok());
    Ok(match value {
        Some(value) if crate::review::ReviewStore::definition_sha(&value)? == digest => value,
        _ => json!(null),
    })
}

/// Anchors for the selected call. Only project references that survived
/// receipt validation, and leave nearby timeline events as separate context.
pub(crate) fn links(receipt: &Value) -> Vec<Value> {
    [
        ("human_baseline", &receipt["baseline"]["approval_event_id"]),
        ("change_classification", &receipt["change"]["event_id"]),
        ("version_approval", &receipt["approval"]["event_id"]),
        ("call_decision", &receipt["decision_event_id"]),
        ("call_outcome", &receipt["finish_event_id"]),
    ]
    .into_iter()
    .filter_map(|(relation, id)| {
        id.as_i64()
            .map(|event_id| json!({ "relation": relation, "event_id": event_id }))
    })
    .collect()
}
