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
    assert!(visible_text(&rt).contains("Fetch a note by ID."));
    assert_eq!(
        rt.state.evidence.receipt.as_ref().unwrap().decision,
        "allowed"
    );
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
