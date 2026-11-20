//! A fixture-only read-only viewer. No gateway, database, credentials or policy writes.
#![forbid(unsafe_code)]

use rune::tok::{self, type_};
use rune::{AppSpec, Cx, El, ScrollSpec, TextStyle, col, row, text};
use serde::Deserialize;
use serde_json::Value;
use std::collections::BTreeMap;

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
}
#[derive(Deserialize)]
struct Fixtures {
    cases: BTreeMap<String, Evidence>,
}
struct State {
    evidence: Evidence,
    expanded: bool,
}
impl State {
    fn scene(scene: &str) -> Self {
        let fixtures: Fixtures =
            serde_json::from_str(FIXTURE).expect("valid synthetic evidence fixture");
        Self {
            evidence: fixtures.cases[scene].clone(),
            expanded: false,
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
fn view(s: &State, cx: &mut Cx<State>) -> El {
    let t = tok::theme(true);
    cx.foreground(t.text);
    cx.web_focus();
    cx.focus_ring(2.0, 3.0, tok::accent(0, true));
    let evidence = &s.evidence;
    let mut content = col()
        .w_full()
        .gap(14.0)
        .padding(24.0)
        .child(
            text("Sentinel · Call evidence")
                .font(TextStyle::new(25.0, 600.0))
                .role("heading")
                .level(1),
        )
        .child(
            line("Synthetic fixture · independent read-only Rune experiment")
                .color(t.text_secondary),
        );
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
    content = content.child(
        col()
            .key("definitions-toggle")
            .role("button")
            .label("Compare retained tool definitions")
            .expanded(s.expanded)
            .focusable(true)
            .w_full()
            .padding(12.0)
            .radius(6.0)
            .fill(t.control_track)
            .on_press(|s: &mut State| s.expanded = !s.expanded)
            .child(line(if s.expanded {
                "Hide retained tool definitions"
            } else {
                "Compare retained tool definitions"
            })),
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
    content = content.child(col().w_full().gap(10.0).padding(18.0).fill(t.card).radius(8.0)
        .child(heading("Current version eligibility"))
        .child(line(eligibility(&evidence.current_policy)))
        .child(line("This checks the route and version now. Request rules, permissions, credentials and session checks apply to a new call.").color(t.text_secondary)))
        .child(line("A received response establishes observation at the configured upstream boundary; it does not establish external side effects.").color(t.text_secondary));
    col()
        .w_full()
        .h_full()
        .fill(t.bg)
        .scroll(ScrollSpec {
            stick_bottom: false,
        })
        .child(content)
}
fn main() {
    rune::run(AppSpec::<State> {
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
            || State::scene("allowed"),
            view,
        )
    });
}
#[cfg(test)]
mod tests;
