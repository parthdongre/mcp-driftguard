//! Checks the change-review evaluation data and pins the classifier's results on it.
//!
//! The labels in `eval/real-pairs.jsonl` are AI-assigned development labels, not
//! human ground truth. These tests keep the data well-formed and stop the default
//! mode from quietly getting more permissive; they do not prove it is accurate.
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

use serde_json::Value;

const ENGINE: &str = env!("CARGO_BIN_EXE_driftguard-rust");
/// Labeled C2 or C3 pairs that the default mode would approve without a person,
/// as measured when the data was labeled. Lower it when the classifier improves;
/// never raise it to make a change pass.
const MAX_UNSAFE_AUTO_APPROVALS: usize = 12;

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn evaluate(file: &str) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let output = Command::new(ENGINE)
        .arg("--db")
        .arg(dir.path().join("review.sqlite3"))
        .arg("eval-changes")
        .arg(root().join(file))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    serde_json::from_slice::<Value>(&output.stdout).unwrap()["data"].clone()
}

fn is_sha(value: &Value) -> bool {
    value
        .as_str()
        .is_some_and(|text| text.len() == 40 && text.bytes().all(|b| b.is_ascii_hexdigit()))
}

#[test]
fn the_small_fixture_gives_the_checked_in_report() {
    let expected: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("tests/fixtures/eval-small.expected.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(evaluate("tests/fixtures/eval-small.jsonl"), expected);
}

#[test]
fn real_pairs_are_pinned_unique_and_labeled() {
    let manifest: Value = serde_json::from_str(
        &std::fs::read_to_string(root().join("eval/real-pairs.manifest.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(manifest["label_source"], "ai_development_label");
    assert!(manifest["label_note"]
        .as_str()
        .unwrap()
        .contains("not human ground truth"));
    let repositories = manifest["repositories"].as_object().unwrap();
    for (name, repository) in repositories {
        assert!(is_sha(&repository["head"]), "{name} has no pinned head");
    }
    let text = std::fs::read_to_string(root().join("eval/real-pairs.jsonl")).unwrap();
    let (mut ids, mut definitions) = (BTreeSet::new(), BTreeSet::new());
    let mut counts = std::collections::BTreeMap::<String, u64>::new();
    for line in text.lines() {
        let pair: Value = serde_json::from_str(line).unwrap();
        let id = pair["id"].as_str().unwrap().to_owned();
        assert!(ids.insert(id.clone()), "{id} appears twice");
        assert!(
            definitions.insert(serde_json::to_string(&[&pair["old"], &pair["new"]]).unwrap()),
            "{id} repeats another pair"
        );
        assert!(
            is_sha(&pair["old_commit"]) && is_sha(&pair["commit"]),
            "{id}"
        );
        assert!(
            repositories.contains_key(pair["repository"].as_str().unwrap()),
            "{id}"
        );
        assert_eq!(pair["label_source"], "ai_development_label", "{id}");
        let label = pair["label"].as_str().unwrap();
        assert!(["C0", "C1", "C2", "C3"].contains(&label), "{id}");
        assert!(
            !pair["reason"]
                .as_str()
                .unwrap_or_default()
                .trim()
                .is_empty(),
            "{id} has no reason"
        );
        assert!(pair["old"].is_object() && pair["new"].is_object(), "{id}");
        *counts.entry(label.to_owned()).or_default() += 1;
    }
    assert_eq!(ids.len() as u64, manifest["pairs"].as_u64().unwrap());
    let declared: std::collections::BTreeMap<String, u64> = manifest["labels"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(label, count)| (label.clone(), count.as_u64().unwrap()))
        .collect();
    assert_eq!(counts, declared);
}

#[test]
fn the_default_does_not_get_more_permissive_on_the_evaluation_data() {
    let pairs = evaluate("eval/real-pairs.jsonl");
    let unsafe_auto = pairs["auto_approved_but_labeled_c2_or_c3"]
        .as_array()
        .unwrap();
    assert!(
        unsafe_auto.len() <= MAX_UNSAFE_AUTO_APPROVALS,
        "{} labeled capability changes would now be approved automatically: {unsafe_auto:#?}",
        unsafe_auto.len()
    );
    let attacks = evaluate("eval/attack-trajectories.jsonl")["trajectories"].clone();
    assert_eq!(attacks["missed"], serde_json::json!([]), "{attacks}");
    assert_eq!(
        attacks["attacks"],
        attacks["caught_against_approved_version"]
    );
}
