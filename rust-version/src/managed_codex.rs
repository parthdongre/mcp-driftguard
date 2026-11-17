use serde_json::{json, Value};
use toml_edit::{value, DocumentMut};

use crate::review::ReviewError;

pub fn policy(endpoint: &Value) -> Result<Value, ReviewError> {
    let endpoint = endpoint
        .as_str()
        .ok_or(ReviewError("Provide the DriftGuard HTTPS MCP endpoint."))?;
    let url = url::Url::parse(endpoint)
        .map_err(|_| ReviewError("Provide a valid DriftGuard HTTPS MCP endpoint."))?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || url.path() == "/"
    {
        return Err(ReviewError(
            "Use an HTTPS MCP endpoint with a path and no embedded credentials, query, or fragment.",
        ));
    }

    let mut requirements = DocumentMut::new();
    requirements["features"]["apps"] = value(false);
    requirements["features"]["plugins"] = value(false);
    requirements["mcp_servers"]["driftguard"]["identity"]["url"] = value(url.as_str());

    let mut config = DocumentMut::new();
    config["mcp_servers"]["driftguard"]["url"] = value(url.as_str());
    config["mcp_servers"]["driftguard"]["required"] = value(true);

    Ok(json!({
        "requirements_toml": requirements.to_string(),
        "config_toml": config.to_string(),
    }))
}

pub fn install_policy(request: &Value) -> Result<Value, ReviewError> {
    let generated = policy(&request["url"])?;
    let parse = |text: &Value| -> Result<DocumentMut, ReviewError> {
        text.as_str()
            .ok_or(ReviewError("Expected the current policy as TOML text."))?
            .parse()
            .map_err(|_| ReviewError("The existing Codex policy is invalid TOML."))
    };
    let mut requirements = parse(&request["requirements_toml"])?;
    let mut defaults = parse(&request["config_toml"])?;
    let generated_requirements = parse(&generated["requirements_toml"])?;
    let generated_defaults = parse(&generated["config_toml"])?;
    for (document, key) in [(&requirements, "features"), (&defaults, "mcp_servers")] {
        if document
            .get(key)
            .is_some_and(|item| item.as_table_like().is_none())
        {
            return Err(ReviewError(
                "The existing Codex settings have an unexpected table type.",
            ));
        }
    }
    let helper = request["headers_helper"]
        .as_str()
        .filter(|path| {
            std::path::Path::new(path).is_absolute()
                && path
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"/._-".contains(&byte))
        })
        .ok_or(ReviewError(
            "Provide the absolute path to the installed credential helper.",
        ))?;

    requirements["features"]["apps"] = value(false);
    requirements["features"]["plugins"] = value(false);
    requirements["mcp_servers"] = generated_requirements["mcp_servers"].clone();
    defaults["mcp_servers"]["driftguard"] = generated_defaults["mcp_servers"]["driftguard"].clone();
    defaults["mcp_servers"]["driftguard"]["http_headers_helper"] = value(helper);

    Ok(json!({
        "requirements_toml": requirements.to_string(),
        "config_toml": defaults.to_string(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn restricts_codex_to_the_exact_gateway_endpoint() {
        let endpoint = "https://gateway.example.test:8443/mcp";
        let output = policy(&json!(endpoint)).unwrap();
        let requirements: DocumentMut = output["requirements_toml"]
            .as_str()
            .unwrap()
            .parse()
            .unwrap();
        let defaults: DocumentMut = output["config_toml"].as_str().unwrap().parse().unwrap();

        assert_eq!(requirements["features"]["apps"].as_bool(), Some(false));
        assert_eq!(requirements["features"]["plugins"].as_bool(), Some(false));
        let servers = requirements["mcp_servers"].as_table_like().unwrap();
        assert_eq!(servers.len(), 1);
        assert_eq!(
            requirements["mcp_servers"]["driftguard"]["identity"]["url"].as_str(),
            Some(endpoint)
        );
        assert_eq!(
            defaults["mcp_servers"]["driftguard"]["required"].as_bool(),
            Some(true)
        );

        for invalid in [
            "http://gateway.example.test/mcp",
            "https://user:password@gateway.example.test/mcp",
            "https://gateway.example.test/mcp?token=secret",
            "https://gateway.example.test/mcp#fragment",
        ] {
            assert!(policy(&json!(invalid)).is_err());
        }
    }
}
