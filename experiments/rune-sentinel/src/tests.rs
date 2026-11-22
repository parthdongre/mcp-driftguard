use super::*;
use rune::{Env, Key, KeyEvent, Mods, Runtime};

fn runtime(scene: &str, width: f32) -> Runtime<State> {
    let mut rt = Runtime::new(
        State::scene(scene),
        view,
        (width, 900.0),
        Env::new(true, 1.0),
    );
    rt.set_full_keyboard_access(true);
    rt.frame(0.0);
    rt
}
fn visible_text(rt: &Runtime<State>) -> String {
    rt.elements()
        .into_iter()
        .filter_map(|e| e.text)
        .collect::<Vec<_>>()
        .join("\n")
}
#[test]
fn history_and_live_eligibility_are_separate() {
    let rt = runtime("allowed", 1100.0);
    let text = visible_text(&rt);
    for fact in [
        "Allowed",
        "Response received",
        "same_capabilities",
        "Human-approved version",
        "Version evaluated",
        "Current version eligibility",
        "Blocked",
    ] {
        assert!(text.contains(fact), "missing {fact}: {text}");
    }
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Decision at the time")
    );
}
#[test]
fn ambiguous_delivery_and_legacy_evidence_stay_explicit() {
    assert!(visible_text(&runtime("unknown", 1100.0)).contains("Delivery unknown"));
    assert!(
        visible_text(&runtime("legacy", 1100.0)).contains("Detailed decision evidence unavailable")
    );
    assert!(visible_text(&runtime("denied", 1100.0)).contains("Withheld before dispatch"));
}
#[test]
fn keyboard_discloses_definitions_without_changing_evidence() {
    let mut rt = runtime("allowed", 1100.0);
    rt.key(KeyEvent {
        key: Key::Tab,
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("definitions-toggle") && e.focused)
    );
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(rt.state.expanded);
    let tree = rt.accessibility_json().to_string();
    assert!(tree.contains("Hide retained tool definitions"));
    assert!(!tree.contains("Compare retained tool definitions"));
    assert!(rt.elements().iter().any(|element| {
        element.key.as_deref() == Some("definitions-toggle") && element.focused
    }));
    assert!(visible_text(&rt).contains("Fetch a note by ID."));
    assert_eq!(
        rt.state
            .evidence()
            .unwrap()
            .receipt
            .as_ref()
            .unwrap()
            .decision,
        "allowed"
    );
    rt.key(KeyEvent {
        key: Key::Text(" ".into()),
        mods: Mods::default(),
    });
    rt.frame(0.0);
    assert!(!rt.state.expanded);
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Compare retained tool definitions")
    );
    assert!(rt.elements().iter().any(|element| {
        element.key.as_deref() == Some("definitions-toggle") && element.focused
    }));
}
#[test]
fn narrow_diff_stacks_and_large_preview_is_bounded() {
    let mut rt = runtime("large", 420.0);
    rt.update(|s, _| s.expanded = true);
    rt.frame(0.0);
    let approved = rt.presented("approved-definition").unwrap().0;
    let observed = rt.presented("observed-definition").unwrap().0;
    assert!(observed[1] > approved[1], "definitions should stack");
    assert!(visible_text(&rt).contains("Preview truncated"));
}

#[test]
fn workspace_call_selection_updates_the_evidence_using_the_keyboard() {
    let mut first = State::scene("allowed").evidence().unwrap().clone();
    first.evidence_links.push(EvidenceLink {
        relation: "call_decision".into(),
        event_id: 41,
    });
    let second = State::scene("denied").evidence().unwrap().clone();
    let entry = |id, evidence| CallEntry {
        call: CallSummary {
            id,
            source: "gateway:codex:notes".into(),
            tool: "read_note".into(),
            state: "completed".into(),
        },
        evidence,
    };
    let state = State {
        source: Source::Workspace(Ok(vec![entry(2, first), entry(1, second)])),
        selected: 0,
        expanded: true,
    };
    let mut rt = Runtime::new(state, view, (1100.0, 900.0), Env::new(true, 1.0));
    rt.set_full_keyboard_access(true);
    rt.frame(0.0);
    assert!(visible_text(&rt).contains("Call decision · Event 41"));
    for key in [Key::Tab, Key::Tab, Key::Text(" ".into())] {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rt.frame(0.0);
    }
    assert_eq!(rt.state.selected, 1);
    assert!(!rt.state.expanded);
    assert!(visible_text(&rt).contains("Withheld before dispatch"));
    assert!(
        rt.accessibility_json()
            .to_string()
            .contains("Selected · Call 1")
    );
}
