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

/// Whether the system policy that puts Codex and Claude Code behind the managed gateway is
/// installed. Reads only the two policy files, which any user can already read, and
/// never the gateway's own database. Reports what the files say, not that the gateway
/// is running or that a client honors them.
pub fn enforcement_status() -> Result<Value, ReviewError> {
    let (home, isolated) = crate::harness::home()
        .map_err(|_| ReviewError("Could not locate the user home directory."))?;
    // Tests point DRIFTGUARD_HARNESS_HOME at a folder, and the "system" files live inside it.
    let root = |path: &str| {
        if isolated {
            home.join("system").join(path.trim_start_matches('/'))
        } else {
            std::path::PathBuf::from(path)
        }
    };
    Ok(json!({
        "codex": codex_status(&root("/etc/codex/requirements.toml")),
        "claude_code": claude_status(&root("/Library/Application Support/ClaudeCode/managed-mcp.json")),
        "approvals": "Approvals for the managed gateway are kept by its service. This app's approvals do not change them.",
    }))
}

fn read_policy(path: &std::path::Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > 512 * 1024 {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn codex_status(path: &std::path::Path) -> Value {
    let url = read_policy(path)
        .and_then(|text| text.parse::<DocumentMut>().ok())
        .and_then(|document| {
            let features = document.get("features")?;
            if features.get("apps")?.as_bool() != Some(false)
                || features.get("plugins")?.as_bool() != Some(false)
            {
                return None;
            }
            let servers = document.get("mcp_servers")?.as_table_like()?;
            if servers.len() != 1 {
                return None;
            }
            servers
                .get("driftguard")?
                .get("identity")?
                .get("url")?
                .as_str()
                .map(str::to_owned)
        })
        .filter(|url| policy(&json!(url)).is_ok());
    json!({"installed": url.is_some(), "url": url})
}

fn claude_status(path: &std::path::Path) -> Value {
    let url = read_policy(path)
        .and_then(|text| crate::input::parse(text.as_bytes()).ok())
        .and_then(|value| {
            let servers = value.get("mcpServers")?.as_object()?;
            if servers.len() != 1 {
                return None;
            }
            let gateway = servers.get("driftguard")?;
            if gateway.get("type")?.as_str()? != "http" {
                return None;
            }
            gateway.get("url")?.as_str().map(str::to_owned)
        })
        .filter(|url| policy(&json!(url)).is_ok());
    json!({"installed": url.is_some(), "url": url})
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
    #[test]
    fn enforcement_status_requires_an_exclusive_valid_gateway_policy() {
        let dir = tempfile::tempdir().unwrap();
        let codex = dir.path().join("requirements.toml");
        let claude = dir.path().join("managed-mcp.json");
        let url = "https://127.0.0.1:8443/mcp";
        let generated = policy(&json!(url)).unwrap()["requirements_toml"]
            .as_str()
            .unwrap()
            .to_owned();
        for text in [
            format!(
                "{generated}\n[mcp_servers.other.identity]\nurl = \"https://other.test/mcp\"\n"
            ),
            generated.replace("apps = false", "apps = true"),
            generated.replace(url, "https://user:secret@127.0.0.1/mcp"),
        ] {
            std::fs::write(&codex, text).unwrap();
            assert_eq!(codex_status(&codex)["installed"], false);
        }
        for servers in [
            json!({"driftguard":{"type":"http","url":url},"other":{"type":"http","url":"https://other.test/mcp"}}),
            json!({"driftguard":{"type":"stdio","url":url}}),
            json!({"driftguard":{"type":"http","url":"https://x.test/mcp?token=secret"}}),
        ] {
            std::fs::write(&claude, json!({"mcpServers":servers}).to_string()).unwrap();
            let status = claude_status(&claude);
            assert_eq!(status["installed"], false);
            assert_eq!(status["url"], Value::Null);
        }
    }

    #[test]
    fn enforcement_status_reads_only_what_the_policy_files_say() {
        let dir = tempfile::tempdir().unwrap();
        let codex = dir.path().join("requirements.toml");
        let claude = dir.path().join("managed-mcp.json");
        assert_eq!(codex_status(&codex), json!({"installed":false,"url":null}));
        assert_eq!(
            claude_status(&claude),
            json!({"installed":false,"url":null})
        );
        let url = "https://127.0.0.1:8443/mcp";
        let generated = policy(&json!(url)).unwrap();
        std::fs::write(&codex, generated["requirements_toml"].as_str().unwrap()).unwrap();
        std::fs::write(
            &claude,
            json!({"mcpServers":{"driftguard":{"type":"http","url":url}}}).to_string(),
        )
        .unwrap();
        assert_eq!(codex_status(&codex), json!({"installed":true,"url":url}));
        assert_eq!(claude_status(&claude), json!({"installed":true,"url":url}));
        // Someone else's policy is not DriftGuard's, and unreadable files are "not installed".
        std::fs::write(
            &codex,
            "[mcp_servers.other.identity]\nurl = \"https://x.test/mcp\"\n",
        )
        .unwrap();
        std::fs::write(
            &claude,
            r#"{"mcpServers":{"other":{"url":"https://x.test/mcp"}}}"#,
        )
        .unwrap();
        assert_eq!(codex_status(&codex)["installed"], false);
        assert_eq!(claude_status(&claude)["installed"], false);
        std::fs::write(&claude, "not json").unwrap();
        assert_eq!(claude_status(&claude)["installed"], false);
        std::fs::write(&codex, vec![b'#'; 600 * 1024]).unwrap();
        assert_eq!(codex_status(&codex)["installed"], false);
        let link = dir.path().join("link.toml");
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&codex, &link).unwrap();
            assert!(read_policy(&link).is_none());
        }
    }
}
