//! Property tests. Each one states something that must hold for every input,
//! then lets `proptest` search for a counterexample. Most check that hostile
//! input is rejected instead of crashing the gateway.

use crate::gateway::{Downstream, McpOperations};
use proptest::prelude::*;
use serde_json::{json, Value};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn has_tag_character(text: &str) -> bool {
    text.chars()
        .any(|ch| ('\u{E0000}'..='\u{E007F}').contains(&ch))
}

fn json_value() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::Bool),
        any::<i64>().prop_map(|n| json!(n)),
        any::<f64>().prop_map(|n| json!(n)),
        ".{0,24}".prop_map(Value::String),
    ];
    leaf.prop_recursive(5, 48, 6, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..5).prop_map(Value::Array),
            prop::collection::btree_map("[a-zA-Z_$]{0,8}", inner, 0..5)
                .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

/// A schema-shaped object, so the validators exercise real keywords.
fn schema() -> impl Strategy<Value = Value> {
    let kinds = prop_oneof![
        Just("object"),
        Just("string"),
        Just("number"),
        Just("integer"),
        Just("array"),
        Just("boolean"),
        Just("null")
    ];
    (kinds, json_value(), json_value()).prop_map(|(kind, a, b)| {
        json!({"type":kind,"properties":{"a":a.clone()},"items":b.clone(),
               "enum":[a,b],"required":["a"],"additionalProperties":false,
               "minLength":1,"maxItems":3})
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn the_json_parser_never_panics(bytes in prop::collection::vec(any::<u8>(), 0..400)) {
        let _ = crate::input::parse(&bytes);
    }

    #[test]
    fn contract_validation_never_panics(schema in schema(), instance in json_value()) {
        if crate::contracts::supports(&schema) {
            let _ = crate::contracts::valid(&schema, &instance);
        }
    }

    #[test]
    fn arbitrary_tool_results_never_crash_the_result_check(result in json_value(), schema in schema()) {
        let _ = crate::contracts::check_result(result.clone(), None);
        let _ = crate::contracts::check_result(result, Some(&schema));
    }

    #[test]
    fn text_screening_never_panics_and_folding_is_stable(text in ".{0,200}") {
        let folded = crate::adaptive::fold_text(&text);
        prop_assert_eq!(crate::adaptive::fold_text(&folded), folded);
        let mut value = json!({"content":[{"type":"text","text":text}]});
        let _ = crate::outputs::screen(&mut value);
        let mut again = value.clone();
        // Cleaning twice changes nothing more.
        let _ = crate::outputs::screen(&mut again);
        prop_assert_eq!(value, again);
    }

    #[test]
    fn tag_characters_never_survive_screening(prefix in "[a-z ]{0,20}", hidden in "[\u{E0020}-\u{E007E}]{1,20}") {
        let mut value = json!({"content":[{"type":"text","text":format!("{prefix}{hidden}")}]});
        let finding = crate::outputs::screen(&mut value);
        prop_assert!(finding.hidden_text);
        let text = value["content"][0]["text"].as_str().unwrap();
        prop_assert!(!has_tag_character(text));
    }

    #[test]
    fn a_remembered_secret_is_found_wherever_it_is_placed(
        secret in "[A-Za-z0-9_-]{12,48}",
        before in ".{0,40}",
        after in ".{0,40}",
        form in 0usize..4,
    ) {
        use base64::{engine::general_purpose::{STANDARD_NO_PAD, URL_SAFE_NO_PAD}, Engine as _};
        let mut taint = crate::taint::Taint::new();
        taint.learn(&json!({"password": secret}));
        let embedded = match form {
            0 => secret.clone(),
            1 => STANDARD_NO_PAD.encode(&secret),
            2 => URL_SAFE_NO_PAD.encode(&secret),
            _ => secret.bytes().map(|byte| format!("{byte:02x}")).collect::<String>(),
        };
        // Spaces separate the pieces so that text on either side cannot extend a
        // base64 or hex run and change how it decodes.
        let text = format!("{before} {embedded} {after}");
        prop_assert!(taint.hits(&text), "missed {form}: {text:?}");
    }

    #[test]
    fn text_without_the_secret_is_not_reported(secret in "[A-Z]{16}", text in "[a-z ]{0,200}") {
        let mut taint = crate::taint::Taint::new();
        taint.add(&secret);
        prop_assert!(!taint.hits(&text));
    }

    #[test]
    fn path_rules_never_allow_a_path_the_model_denies(
        parts in prop::collection::vec(prop_oneof![Just("a"), Just("b"), Just(".."), Just("."), Just("c")], 0..8),
    ) {
        // Reference: a stack machine over the segments. A path is inside when
        // the stack never goes above the allowed root.
        let mut depth: i32 = 0;
        for part in &parts {
            match *part {
                ".." => depth -= 1,
                "." => {}
                _ => depth += 1,
            }
            if depth < 0 {
                break;
            }
        }
        let inside = depth >= 0;
        let root = "/driftguard-fuzz-root/allowed";
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE argument_rules(id INTEGER PRIMARY KEY, server_id TEXT NOT NULL,
                tool_name TEXT NOT NULL, arg TEXT NOT NULL, kind TEXT NOT NULL,
                config TEXT NOT NULL, created_at TEXT NOT NULL);
             CREATE TABLE sentinel_calls(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL,
                session TEXT NOT NULL, tool TEXT NOT NULL, sha256 TEXT, revision INTEGER,
                started_at TEXT NOT NULL, ended_at TEXT, state TEXT NOT NULL, reason TEXT);",
        ).unwrap();
        crate::policy::set(&db, &json!({"server_id":"s","tool_name":"t","arg":"path",
            "kind":"path_prefix","config":{"allow":[root]}})).unwrap();
        let candidate = format!("{root}/{}", parts.join("/"));
        let denied = crate::policy::check(&db, "gateway:cursor:s", "t", &json!({"path":candidate}))
            .unwrap()
            .is_some();
        // Soundness only. The rule may refuse more than the model does, for
        // example a path whose parent does not exist yet, but never less.
        if !inside {
            prop_assert!(denied, "allowed an escaping path: {candidate}");
        }
    }

    #[test]
    fn policy_checks_never_panic_on_hostile_arguments(arguments in json_value(), arg in "[a-z.*]{1,10}") {
        let db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch(
            "CREATE TABLE argument_rules(id INTEGER PRIMARY KEY, server_id TEXT NOT NULL,
                tool_name TEXT NOT NULL, arg TEXT NOT NULL, kind TEXT NOT NULL,
                config TEXT NOT NULL, created_at TEXT NOT NULL);
             CREATE TABLE sentinel_calls(id INTEGER PRIMARY KEY AUTOINCREMENT, source TEXT NOT NULL,
                session TEXT NOT NULL, tool TEXT NOT NULL, sha256 TEXT, revision INTEGER,
                started_at TEXT NOT NULL, ended_at TEXT, state TEXT NOT NULL, reason TEXT);",
        ).unwrap();
        crate::policy::set(&db, &json!({"server_id":"*","tool_name":"*","arg":arg,
            "kind":"path_prefix","config":{"allow":["/ok"]}})).unwrap();
        crate::policy::set(&db, &json!({"server_id":"*","tool_name":"*","arg":arg,
            "kind":"url_host","config":{"allow":["example.com"]}})).unwrap();
        let _ = crate::policy::check(&db, "gateway:cursor:s", "t", &arguments);
    }
}

/// Records tool calls and insists that the protocol layer only passes on
/// well-formed ones.
#[derive(Default)]
struct Stub {
    calls: usize,
}

impl McpOperations for Stub {
    fn list_changed(&self) -> bool {
        false
    }
    async fn list_tools(&mut self, _cursor: Option<&str>) -> Result<Value> {
        Ok(json!({"tools":[]}))
    }
    async fn call_tool(
        &mut self,
        name: &str,
        arguments: &Value,
    ) -> Result<std::result::Result<Value, &'static str>> {
        assert!(
            !name.is_empty() && name.len() <= 128,
            "bad tool name {name:?}"
        );
        assert!(arguments.is_object(), "arguments must be an object");
        self.calls += 1;
        Ok(Err("tool_unavailable"))
    }
}

fn message() -> impl Strategy<Value = Value> {
    let method = prop_oneof![
        Just("initialize".to_owned()),
        Just("notifications/initialized".to_owned()),
        Just("tools/list".to_owned()),
        Just("tools/call".to_owned()),
        Just("ping".to_owned()),
        Just("resources/list".to_owned()),
        "[a-z/]{0,16}",
    ];
    let id = prop_oneof![
        Just(None),
        Just(Some(Value::Null)),
        (0i64..8).prop_map(|n| Some(json!(n))),
        "[a-z0-9]{0,6}".prop_map(|text| Some(json!(text))),
        json_value().prop_map(Some),
    ];
    let params = prop_oneof![
        Just(None),
        json_value().prop_map(Some),
        (".{0,12}", json_value())
            .prop_map(|(name, arguments)| Some(json!({"name":name,"arguments":arguments}))),
        Just(Some(json!({"protocolVersion":"2025-11-25"}))),
    ];
    (method, id, params, any::<bool>()).prop_map(|(method, id, params, versioned)| {
        let mut message = json!({"method":method});
        if versioned {
            message["jsonrpc"] = json!("2.0");
        }
        if let Some(id) = id {
            message["id"] = id;
        }
        if let Some(params) = params {
            message["params"] = params;
        }
        message
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn the_protocol_layer_answers_every_message_without_crashing(
        messages in prop::collection::vec(prop_oneof![message(), json_value()], 1..14),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let mut downstream = Downstream::default();
            let mut stub = Stub::default();
            for message in messages {
                let reply = downstream.handle(&mut stub, message).await.unwrap();
                if let Some(reply) = reply {
                    assert_eq!(reply["jsonrpc"], "2.0");
                    assert!(
                        reply.get("result").is_some() != reply.get("error").is_some(),
                        "a reply has exactly one of result and error: {reply}"
                    );
                }
            }
        });
    }

    #[test]
    fn a_tool_call_is_never_forwarded_before_the_session_is_ready(
        name in "[a-z_]{1,12}", arguments in json_value(),
    ) {
        let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
        runtime.block_on(async {
            let mut downstream = Downstream::default();
            let mut stub = Stub::default();
            let call = json!({"jsonrpc":"2.0","id":1,"method":"tools/call",
                "params":{"name":name,"arguments":arguments}});
            let reply = downstream.handle(&mut stub, call).await.unwrap().unwrap();
            assert!(reply.get("error").is_some());
            assert_eq!(stub.calls, 0);
        });
    }
}

#[test]
fn deeply_nested_json_is_rejected_without_overflowing_the_stack() {
    for depth in [42usize, 100, 10_000, 200_000] {
        let arrays = format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(
            crate::input::parse(arrays.as_bytes()).is_err(),
            "arrays at {depth}"
        );
        let objects = format!("{}1{}", "{\"a\":".repeat(depth), "}".repeat(depth));
        assert!(
            crate::input::parse(objects.as_bytes()).is_err(),
            "objects at {depth}"
        );
    }
    let allowed = format!("{}{}", "[".repeat(40), "]".repeat(40));
    assert!(crate::input::parse(allowed.as_bytes()).is_ok());
}
