//! A read-only viewer for fixture or workspace Sentinel evidence.
#![forbid(unsafe_code)]

use rune::tok::{self, type_};
use rune::{AppSpec, Cx, El, Latest, ScrollSpec, TextStyle, col, row, text};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::Command;

const FIXTURE: &str =
    include_str!("../../../rust-version/tests/fixtures/sentinel-evidence-v1.json");
const PREVIEW_CHARS: usize = 4096;

#[derive(Clone, Deserialize)]
struct Version {
    sha256: Option<String>,
}
#[derive(Clone, Deserialize)]
struct Approval {
    source: String,
    mode: Option<String>,
}
#[derive(Clone, Deserialize)]
struct Change {
    class: String,
}
#[derive(Clone, Deserialize)]
struct Prompt {
    outcome: String,
    #[serde(default)]
    reused: bool,
}
#[derive(Clone, Deserialize)]
struct Receipt {
    version: u32,
    call_id: u64,
    decision: String,
    reason: String,
    observed: Option<Version>,
    baseline: Option<Version>,
    approval: Option<Approval>,
    change: Option<Change>,
    prompt: Option<Prompt>,
    delivery: String,
    outcome: String,
    #[serde(default)]
    incomplete: bool,
}
#[derive(Clone, Deserialize)]
struct Evidence {
    receipt: Option<Receipt>,
    definition: Option<Value>,
    approved_definition: Option<Value>,
    current_policy: String,
    #[serde(default)]
    evidence_links: Vec<EvidenceLink>,
    #[serde(default)]
    definitions_omitted: bool,
}
#[derive(Clone, Deserialize)]
struct EvidenceLink {
    relation: String,
    event_id: i64,
}
#[derive(Deserialize)]
struct CallSummary {
    id: u64,
    source: String,
    tool: String,
    state: String,
}
#[derive(Deserialize)]
struct CallEntry {
    call: CallSummary,
    evidence: Evidence,
}
#[derive(Deserialize)]
struct Snapshot {
    schema_version: u32,
    calls: Vec<CallEntry>,
}
#[derive(Deserialize)]
struct BridgeResponse {
    ok: bool,
    data: Snapshot,
}

fn load_snapshot(
    engine: Option<PathBuf>,
    db: Option<PathBuf>,
) -> Result<Vec<CallEntry>, &'static str> {
    let (Some(engine), Some(db)) = (engine, db) else {
        return Err("Set both DRIFTGUARD_RUNE_ENGINE and DRIFTGUARD_RUNE_DB.");
    };
    if !engine.is_absolute() || !db.is_absolute() {
        return Err("Use absolute paths for the DriftGuard engine and review database.");
    }
    let output = Command::new(engine)
        .arg("--db")
        .arg(db)
        .arg("sentinel-preview")
        .output()
        .map_err(|_| "Could not start the DriftGuard engine. Check the executable path.")?;
    if !output.status.success() {
        return Err(
            "Could not read the snapshot. Choose an accessible review database created by a current DriftGuard engine.",
        );
    }
    let response: BridgeResponse = serde_json::from_slice(&output.stdout)
        .map_err(|_| "Could not read the engine response. Use a compatible DriftGuard engine.")?;
    if !response.ok || response.data.schema_version != 1 || response.data.calls.len() > 8 {
        return Err("Unsupported Sentinel snapshot. Use a compatible DriftGuard engine.");
    }
    Ok(response.data.calls)
}

#[derive(Deserialize)]
struct Fixtures {
    cases: BTreeMap<String, Evidence>,
}
type WorkspaceSnapshot = Result<Vec<CallEntry>, &'static str>;

enum Source {
    Fixture(Evidence),
    Loading(Latest<WorkspaceSnapshot>),
    Workspace(WorkspaceSnapshot),
}
struct State {
    source: Source,
    selected: usize,
    expanded: bool,
}
impl State {
    fn scene(scene: &str) -> Self {
        let fixtures: Fixtures =
            serde_json::from_str(FIXTURE).expect("valid synthetic evidence fixture");
        Self {
            source: Source::Fixture(fixtures.cases[scene].clone()),
            selected: 0,
            expanded: false,
        }
    }

    fn from_environment() -> Self {
        let engine = std::env::var_os("DRIFTGUARD_RUNE_ENGINE").map(PathBuf::from);
        let db = std::env::var_os("DRIFTGUARD_RUNE_DB").map(PathBuf::from);
        if engine.is_none() && db.is_none() {
            return Self::scene("allowed");
        }
        let request = Latest::default();
        request.request((engine, db), |(engine, db)| load_snapshot(engine, db));
        Self {
            source: Source::Loading(request),
            selected: 0,
            expanded: false,
        }
    }

    fn evidence(&self) -> Option<&Evidence> {
        match &self.source {
            Source::Fixture(evidence) => Some(evidence),
            Source::Workspace(Ok(calls)) => calls.get(self.selected).map(|entry| &entry.evidence),
            Source::Loading(_) | Source::Workspace(Err(_)) => None,
        }
    }
}
fn line(value: impl Into<String>) -> El {
    text(value.into())
        .font(type_::BODY)
        .wrap_anywhere()
        .w_full()
}
fn heading(label: &str) -> El {
    text(label.to_owned())
        .font(TextStyle::new(16.0, 600.0))
        .role("heading")
        .level(2)
        .w_full()
}
fn digest(version: Option<&Version>) -> &str {
    version
        .and_then(|v| v.sha256.as_deref())
        .unwrap_or("Unavailable")
}
fn delivery(value: &str) -> &'static str {
    match value {
        "withheld" => "Withheld before dispatch",
        "response_received" => "Response received",
        _ => "Delivery unknown",
    }
}
fn eligibility(value: &str) -> &'static str {
    match value {
        "tool_blocked" => "Blocked",
        "gateway_inactive" => "Approved version · gateway not running",
        "version_eligible" => "Eligible version",
        "server_stopped" => "Server stopped",
        "version_quarantined" => "Quarantined version",
        "version_not_approved" => "Version requires approval",
        _ => "Eligibility unavailable",
    }
}
fn preview(value: Option<&Value>) -> String {
    let Some(value) = value else {
        return "Definition unavailable in retained history".into();
    };
    let source = serde_json::to_string_pretty(value).expect("JSON value serializes");
    let mut chars = source.chars();
    let mut bounded: String = chars.by_ref().take(PREVIEW_CHARS).collect();
    if chars.next().is_some() {
        bounded.push_str("\n… Preview truncated (4,096 characters)");
    }
    bounded
}
fn definition(key: &str, label: &str, value: Option<&Value>) -> El {
    let t = tok::theme(true);
    col()
        .key(key.to_owned())
        .grow(1.0)
        .min_w(280.0)
        .gap(10.0)
        .padding(16.0)
        .fill(t.card)
        .radius(8.0)
        .child(heading(label))
        .child(
            col()
                .w_full()
                .h(250.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(line(preview(value))),
        )
}
fn evidence_link_label(relation: &str) -> &str {
    match relation {
        "human_baseline" => "Human baseline",
        "change_classification" => "Change classification",
        "version_approval" => "Version approval",
        "call_decision" => "Call decision",
        "call_outcome" => "Call outcome",
        _ => "Recorded event",
    }
}

fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    cx.foreground(t.text);
    cx.web_focus();
    cx.focus_ring(2.0, 3.0, tok::accent(0, true));
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content(s))
}

fn content(s: &State) -> El {
    let t = tok::theme(true);
    let mut content = col().w_full().gap(14.0).padding(24.0).child(
        text("Sentinel · Call evidence")
            .font(TextStyle::new(25.0, 600.0))
            .role("heading")
            .level(1),
    );
    match &s.source {
        Source::Fixture(_) => {
            content = content.child(line("Synthetic fixture").color(t.text_secondary));
        }
        Source::Loading(_) => return content.child(line("Loading recent calls…").role("status")),
        Source::Workspace(Err(message)) => return content.child(line(*message).role("status")),
        Source::Workspace(Ok(calls)) => {
            content = content.child(heading("Recent calls"));
            if calls.is_empty() {
                return content.child(
                    line("No calls recorded. Reopen this viewer after a call is recorded.")
                        .role("status"),
                );
            }
            let mut choices = col().w_full().gap(6.0);
            for (index, entry) in calls.iter().enumerate() {
                let call = &entry.call;
                let selected = index == s.selected;
                let label = format!(
                    "Call {} · {} · {} · {}",
                    call.id, call.tool, call.state, call.source
                );
                let label = if selected {
                    format!("Selected · {label}")
                } else {
                    label
                };
                choices = choices.child(
                    col()
                        .key(format!("call-{}", call.id))
                        .role("button")
                        .label(label.clone())
                        .focusable(true)
                        .w_full()
                        .padding(8.0)
                        .radius(6.0)
                        .fill(if selected { t.control_track } else { t.card })
                        .on_press(move |state: &mut State| {
                            if state.selected != index {
                                state.selected = index;
                                state.expanded = false;
                            }
                        })
                        .child(line(label)),
                );
            }
            content = content.child(choices);
        }
    }
    let Some(evidence) = s.evidence() else {
        return content;
    };
    if let Some(receipt) = evidence.receipt.as_ref().filter(|r| r.version == 1) {
        let decision = match receipt.decision.as_str() {
            "allowed" => "Allowed",
            "denied" => "Denied",
            _ => "Decision unavailable",
        };
        let mut summary = col()
            .w_full()
            .gap(10.0)
            .padding(18.0)
            .fill(t.card)
            .radius(8.0)
            .child(heading("Decision at the time"))
            .child(
                text(format!("{decision} · {}", delivery(&receipt.delivery)))
                    .font(TextStyle::new(19.0, 600.0))
                    .wrap()
                    .w_full(),
            )
            .child(line(format!(
                "Call {} · Reason: {} · Outcome: {}",
                receipt.call_id, receipt.reason, receipt.outcome
            )));
        if let Some(approval) = &receipt.approval {
            summary = summary.child(line(format!(
                "Approval source: {} · Mode: {}",
                approval.source,
                approval.mode.as_deref().unwrap_or("Unavailable")
            )));
        }
        if let Some(change) = &receipt.change {
            summary = summary.child(line(format!(
                "Recorded change: {}",
                match change.class.as_str() {
                    "wording_only" => "Wording only",
                    "capability_expansion" => "Capability expansion",
                    _ => "Classification unavailable",
                }
            )));
        }
        if let Some(prompt) = &receipt.prompt {
            summary = summary.child(line(format!(
                "Call permission: {}{}",
                prompt.outcome,
                if prompt.reused {
                    " (remembered grant)"
                } else {
                    ""
                }
            )));
        }
        if receipt.incomplete {
            summary = summary.child(line("Some recorded evidence is unavailable.").role("status"));
        }
        content = content
            .child(summary)
            .child(heading("Versions at the decision"))
            .child(line(format!(
                "Human-approved version: {}",
                digest(receipt.baseline.as_ref())
            )))
            .child(line(format!(
                "Version evaluated: {}",
                digest(receipt.observed.as_ref())
            )));
    } else {
        content = content.child(line(
            "Detailed decision evidence unavailable for this call.",
        ));
    }
    if !evidence.evidence_links.is_empty() {
        let mut links = col().w_full().gap(6.0).child(heading("Audit references"));
        for link in &evidence.evidence_links {
            links = links.child(line(format!(
                "{} · Event {}",
                evidence_link_label(&link.relation),
                link.event_id
            )));
        }
        content = content.child(links);
    }
    if evidence.definitions_omitted {
        content = content.child(
            line("Large definitions were omitted from this workspace snapshot.").role("status"),
        );
    }
    let definitions_label = if s.expanded {
        "Hide retained tool definitions"
    } else {
        "Compare retained tool definitions"
    };
    content = content.child(
        col()
            .key("definitions-toggle")
            .role("button")
            .label(definitions_label)
            .expanded(s.expanded)
            .focusable(true)
            .w_full()
            .padding(12.0)
            .radius(6.0)
            .fill(t.control_track)
            .on_press(|s: &mut State| s.expanded = !s.expanded)
            .child(line(definitions_label)),
    );
    if s.expanded {
        content = content.child(
            row()
                .key("definition-comparison")
                .w_full()
                .flex_wrap()
                .gap(14.0)
                .child(definition(
                    "approved-definition",
                    "Human-approved tool definition",
                    evidence.approved_definition.as_ref(),
                ))
                .child(definition(
                    "observed-definition",
                    "Evaluated tool definition",
                    evidence.definition.as_ref(),
                )),
        );
    }
    content.child(col().w_full().gap(10.0).padding(18.0).fill(t.card).radius(8.0)
        .child(heading(if matches!(&s.source, Source::Fixture(_)) { "Current version eligibility" } else { "Version eligibility at snapshot" }))
        .child(line(eligibility(&evidence.current_policy)))
        .child(line("Request rules, permissions, credentials and session checks apply to a new call.").color(t.text_secondary)))
        .child(line("A received response records a reply from the configured upstream.").color(t.text_secondary))
}
fn main() {
    rune::run(AppSpec::<State> {
        setup: Some(|state, waker| {
            if let Source::Loading(request) = &mut state.source {
                request.set_waker(waker);
            }
        }),
        poll: Some(|state, _, tx| {
            let Source::Loading(request) = &state.source else {
                return false;
            };
            let Some(snapshot) = request.take() else {
                return false;
            };
            state.source = Source::Workspace(snapshot);
            tx.instant();
            true
        }),
        scenes: &[
            ("allowed", |s| *s = State::scene("allowed")),
            ("denied", |s| *s = State::scene("denied")),
            ("unknown", |s| *s = State::scene("unknown")),
            ("legacy", |s| *s = State::scene("legacy")),
            ("large", |s| {
                *s = State::scene("large");
                s.expanded = true;
            }),
        ],
        ..AppSpec::new(
            "Sentinel evidence · Rune experiment",
            (1100.0, 900.0),
            State::from_environment,
            view,
        )
    });
}
#[cfg(test)]
mod tests;
