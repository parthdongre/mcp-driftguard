//! Bounded evidence that a matching upstream RPC error was received.
use serde_json::Value;
use std::{error::Error, fmt};

#[derive(Debug)]
pub(crate) struct ResponseReceived;
impl fmt::Display for ResponseReceived {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The upstream response failed validation.")
    }
}
impl Error for ResponseReceived {}

pub(crate) fn matching_error(message: &Value, id: u64) -> bool {
    message["id"].as_u64() == Some(id)
        && message.get("method").is_none()
        && message.get("result").is_none()
        && message["error"]["code"].as_i64().is_some()
        && message["error"]["message"].is_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_a_well_formed_matching_error_establishes_receipt() {
        assert!(matching_error(
            &json!({"id":2,"error":{"code":-1,"message":"x"}}),
            2
        ));
        assert!(!matching_error(
            &json!({"id":1,"error":{"code":-1,"message":"x"}}),
            2
        ));
        assert!(!matching_error(&json!({"id":2,"error":"x"}), 2));
        assert!(!matching_error(
            &json!({"id":2,"result":{},"error":{"code":-1,"message":"x"}}),
            2
        ));
    }
}
