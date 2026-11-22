mod events;
use serde_json::Value;
use std::path::PathBuf;
use std::process::{ExitStatus, Stdio};
use std::sync::Arc;
use std::time::Duration;
use tauri::Manager;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::process::{ChildStdin, Command};
use tokio::sync::Mutex;
use tokio::time::{timeout_at, Instant};

const MAX_REQUEST: usize = 2_100_000;
const MAX_RESPONSE: u64 = 16 * 1024 * 1024;
const MAX_STDERR: u64 = 65_536;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
const DISCOVERY_TIMEOUT: Duration = Duration::from_secs(105);
const TIMEOUT_ERROR: &str =
    "The local engine timed out. No decision was assumed; refresh the workspace before retrying.";
const ACTIONS: &[&str] = &[
    "store_http_credential",
    "remove_http_credential",
    "runtime_info",
    "gateway_servers",
    "register_codex_hosted",
    "launch_gateway_only_codex",
    "save_gateway_server",
    "remove_gateway_server",
    "link_gateway_server_codex",
    "link_gateway_server",
    "check_gateway_server",
    "gateway_policy_preview",
    "codex_mcp_sign_in",
    "overview",
    "connection_graph",
    "mcp_activity",
    "monitoring_settings",
    "approval_mode",
    "set_approval_mode",
    "adaptive_quarantine",
    "enforcement_status",
    "set_adaptive_quarantine",
    "route_codex_mcps",
    "restore_codex_mcps",
    "set_monitoring_settings",
    "sentinel_calls",
    "native_sentinel_status",
    "open_native_sentinel",
    "sentinel_evidence",
    "sentinel_stop",
    "sentinel_resume",
    "sentinel_clear",
    "sync_harness_catalogs",
    "harness_helpers",
    "tool_activity",
    "list_tools",
    "review",
    "history",
    "activity",
    "definition_alerts",
    "dismiss_definition_alerts",
    "import_definitions",
    "approve",
    "deny",
    "quarantine",
    "release_quarantine",
    "block_tool",
    "unblock_tool",
    "block_tool_all",
    "unblock_tool_all",
    "harness_scan",
    "harness_fetch",
    "host_catalog_import",
    "host_catalog_list",
    "live_connect",
    "live_status",
    "live_verify",
    "live_disconnect",
    "live_run_codex",
    "live_cancel_codex",
    "argument_rules",
    "set_argument_rule",
    "remove_argument_rule",
    "verify_audit",
    "output_mode",
    "set_output_mode",
    "ask_settings",
    "set_ask_settings",
    "pending_asks",
    "answer_ask",
];

#[derive(Clone)]
struct BridgeRuntime {
    python: Option<PathBuf>,
    rust: Option<PathBuf>,
    frozen: bool,
    db: PathBuf,
    lock: Arc<Mutex<()>>,
    discovery_lock: Arc<Mutex<()>>,
}

fn select_engine(
    packaged: PathBuf,
    development_python: Option<PathBuf>,
    debug: bool,
) -> (Option<PathBuf>, bool) {
    if debug {
        if let Some(python) = development_python {
            return (Some(python), false);
        }
    }
    if packaged.is_file() {
        (Some(packaged), true)
    } else {
        (None, false)
    }
}

fn validate_request(request: &Value) -> Result<Vec<u8>, String> {
    let object = request.as_object().ok_or("Expected a structured request")?;
    let action = object
        .get("action")
        .and_then(Value::as_str)
        .ok_or("A bridge action is required")?;
    if !ACTIONS.contains(&action) {
        return Err("This desktop action is not available".into());
    }
    // Deny unexpected arguments at the native boundary, including executable/DB/path overrides.
    let allowed: &[&str] = match action {
        "overview"
        | "gateway_servers"
        | "register_codex_hosted"
        | "connection_graph"
        | "monitoring_settings"
        | "approval_mode"
        | "adaptive_quarantine"
        | "enforcement_status"
        | "route_codex_mcps"
        | "restore_codex_mcps"
        | "sentinel_clear"
        | "native_sentinel_status"
        | "open_native_sentinel"
        | "sync_harness_catalogs"
        | "harness_helpers"
        | "activity"
        | "definition_alerts"
        | "runtime_info"
        | "host_catalog_list" => &["action"],
        "dismiss_definition_alerts" => &["action", "through_id"],
        "argument_rules" | "output_mode" | "ask_settings" | "pending_asks" => &["action"],
        "set_argument_rule" => &["action", "server_id", "tool_name", "arg", "kind", "config"],
        "remove_argument_rule" => &["action", "id"],
        "verify_audit" => &["action", "expected_head", "expected_count"],
        "set_output_mode" => &["action", "mode"],
        "set_ask_settings" => &["action", "mode", "timeout_seconds"],
        "answer_ask" => &["action", "id", "decision", "scope"],
        "save_gateway_server" => &[
            "action",
            "server_id",
            "transport",
            "url",
            "use_os_vault",
            "argv",
            "cwd",
            "pass_env",
        ],
        "remove_gateway_server"
        | "link_gateway_server_codex"
        | "gateway_policy_preview"
        | "check_gateway_server"
        | "codex_mcp_sign_in" => &["action", "server_id"],
        "link_gateway_server" => &["action", "server_id", "harness"],
        "launch_gateway_only_codex" => &["action", "open_terminal", "import_codex"],
        "set_approval_mode" => &["action", "mode"],
        "set_adaptive_quarantine" => &["action", "enabled", "block_across_harnesses"],
        "set_monitoring_settings" => &["action", "settings"],
        "mcp_activity" => &["action", "before_id", "include_checks", "category"],
        "sentinel_calls" => &["action", "before_id"],
        "sentinel_evidence" => &["action", "call_id"],
        "sentinel_stop" | "sentinel_resume" => &["action", "server_id"],
        "live_connect" | "live_disconnect" => &["action", "harness"],
        "live_status" | "live_run_codex" | "live_cancel_codex" => &["action"],
        "live_verify" => &["action", "expected_sha256", "expected_revision"],
        "host_catalog_import" => &["action", "source"],
        "list_tools" => &["action", "server_id", "summary"],
        "review" | "history" | "tool_activity" | "block_tool" | "unblock_tool"
        | "block_tool_all" | "unblock_tool_all" => &["action", "server_id", "tool_name"],
        "import_definitions" => &["action", "server_id", "identity", "tools"],
        "store_http_credential" => &["action", "server_id", "url", "secret"],
        "remove_http_credential" => &["action", "server_id", "url"],
        "harness_scan" => &["action", "project_dir"],
        "harness_fetch" => &["action", "project_dir", "source_id", "config_digest"],
        _ => &[
            "action",
            "server_id",
            "tool_name",
            "expected_sha256",
            "expected_revision",
        ],
    };
    if object.keys().any(|key| !allowed.contains(&key.as_str())) {
        return Err("Unexpected desktop request fields".into());
    }
    let bytes = serde_json::to_vec(request).map_err(|_| "Unable to encode request")?;
    if bytes.len() > MAX_REQUEST {
        return Err("Desktop request exceeds its size limit".into());
    }
    Ok(bytes)
}

async fn bounded_read<R: AsyncRead + Unpin>(reader: R, maximum: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    reader
        .take(maximum + 1)
        .read_to_end(&mut bytes)
        .await
        .map_err(|_| "Unable to read local bridge output")?;
    if bytes.len() as u64 > maximum {
        return Err("Local bridge output exceeds its size limit".into());
    }
    Ok(bytes)
}

async fn discard_stderr<R: AsyncRead + Unpin>(reader: R, maximum: u64) -> Result<(), String> {
    // Count but never retain or expose diagnostic output from the child.
    let length = tokio::io::copy(&mut reader.take(maximum + 1), &mut tokio::io::sink())
        .await
        .map_err(|_| "Unable to read local bridge diagnostics")?;
    if length > maximum {
        return Err("Local bridge diagnostics exceed their size limit".into());
    }
    Ok(())
}

async fn write_request(mut stdin: ChildStdin, bytes: Vec<u8>) -> Result<(), String> {
    stdin
        .write_all(&bytes)
        .await
        .map_err(|_| "Unable to deliver the local review request")?;
    stdin
        .shutdown()
        .await
        .map_err(|_| "Unable to finish the local review request")?;
    // Dropping stdin supplies EOF to the one-request Python bridge.
    Ok(())
}

fn parse_response(bytes: &[u8], status: ExitStatus) -> Result<Value, String> {
    let response: Value = serde_json::from_slice(bytes)
        .map_err(|_| "The local engine returned an invalid response; no decision was assumed")?;
    let object = response
        .as_object()
        .ok_or("The local engine returned an unexpected response")?;
    match object.get("ok").and_then(Value::as_bool) {
        Some(true) if object.len() == 2 && object.contains_key("data") => {
            if !status.success() {
                return Err("The local engine exited unsuccessfully; refresh the workspace".into());
            }
        }
        Some(false) if object.len() == 2 => {
            if !status.success() && status.code() != Some(1) {
                return Err("The local engine exited unsuccessfully; refresh the workspace".into());
            }
            let error = object
                .get("error")
                .and_then(Value::as_object)
                .ok_or("The local engine returned an unexpected error response")?;
            if error.len() != 2
                || !error.get("code").is_some_and(Value::is_string)
                || !error.get("message").is_some_and(Value::is_string)
            {
                return Err("The local engine returned an unexpected error response".into());
            }
            // The fixed Python module deliberately exits 1 for safe error envelopes.
        }
        _ => return Err("The local engine returned an unexpected response".into()),
    }
    Ok(response)
}

/// Run a trusted command with one deadline for stdin, both output pipes, and exit.
///
/// Only `run_bridge_before` constructs production commands. Arbitrary commands are
/// used exclusively by the hostile-child tests below, never by renderer input.
/// Timeout drops I/O futures and requests direct-child termination, without
/// blocking writes, joins, or waits outside the request deadline. This is not a
/// hard real-time guarantee for OS filesystem/process calls or runtime scheduling.
/// Tokio implements Windows process-pipe I/O with blocking workers; an underlying
/// worker/handle can outlive cancellation if a descendant retains a pipe. There is
/// no guarantee about worker lifetime or native-runtime shutdown in that case.
/// Descendants are not killed or sandboxed; dropped children are reaped on a
/// best-effort basis. A timeout may follow a committed mutation, so callers must
/// refresh rather than automatically repeat the request.
async fn communicate(
    mut command: Command,
    bytes: Vec<u8>,
    deadline: Instant,
    max_response: u64,
    max_stderr: u64,
) -> Result<Value, String> {
    if Instant::now() >= deadline {
        return Err(TIMEOUT_ERROR.into());
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command
        .spawn()
        .map_err(|_| "Unable to start the configured local Python engine")?;
    let stdin = child.stdin.take().ok_or("Local bridge input unavailable")?;
    let stdout = child
        .stdout
        .take()
        .ok_or("Local bridge output unavailable")?;
    let stderr = child
        .stderr
        .take()
        .ok_or("Local bridge error stream unavailable")?;
    // All awaited I/O and exit share this deadline. We never join a reader after
    // timeout, including when descendants retain handles after direct-child exit.
    let result = timeout_at(deadline, async {
        tokio::try_join!(
            write_request(stdin, bytes),
            bounded_read(stdout, max_response),
            discard_stderr(stderr, max_stderr),
            async {
                child
                    .wait()
                    .await
                    .map_err(|_| "Unable to observe local bridge exit".to_string())
            },
        )
    })
    .await;
    match result {
        Ok(Ok(((), output, (), status))) => parse_response(&output, status),
        Ok(Err(error)) => {
            let _ = child.start_kill();
            Err(error)
        }
        Err(_) => {
            let _ = child.start_kill();
            Err(TIMEOUT_ERROR.into())
        }
    }
}

async fn run_bridge_before(
    runtime: BridgeRuntime,
    bytes: Vec<u8>,
    deadline: Instant,
) -> Result<Value, String> {
    // Queueing behind another request consumes this request's deadline too.
    let _lock = timeout_at(deadline, runtime.lock.lock())
        .await
        .map_err(|_| TIMEOUT_ERROR)?;
    let engine = runtime.rust.as_ref().or(runtime.python.as_ref()).ok_or(
        "Local engine unavailable. Reinstall the packaged app. For debug builds, set DRIFTGUARD_PYTHON to a trusted absolute virtual-environment executable.",
    )?;
    if !engine.is_absolute() || !engine.is_file() {
        return Err("The local engine must be an existing absolute executable".into());
    }
    let mut command = Command::new(engine);
    if runtime.rust.is_some() {
        command.arg("--db");
    } else if runtime.frozen {
        command.args(["bridge", "--db"]);
    } else {
        command.args(["-I", "-m", "driftguard.desktop_bridge", "--db"]);
    }
    command
        .arg(&runtime.db)
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME");
    #[cfg(windows)]
    {
        command.creation_flags(0x08000000);
    }
    communicate(command, bytes, deadline, MAX_RESPONSE, MAX_STDERR).await
}

async fn run_bridge(runtime: BridgeRuntime, bytes: Vec<u8>) -> Result<Value, String> {
    let operation_timeout = serde_json::from_slice::<Value>(&bytes)
        .ok()
        .and_then(|request| match request["action"].as_str() {
            Some("harness_fetch" | "sync_harness_catalogs") => Some(DISCOVERY_TIMEOUT),
            Some(
                "check_gateway_server" | "launch_gateway_only_codex" | "register_codex_hosted",
            ) => Some(DISCOVERY_TIMEOUT),
            Some("codex_mcp_sign_in") => Some(Duration::from_secs(300)),
            Some("live_connect") if runtime.rust.is_none() => Some(Duration::from_secs(180)),
            Some("live_verify") => Some(Duration::from_secs(45)),
            _ => None,
        });
    if let Some(duration) = operation_timeout {
        let discovery_lock = runtime.discovery_lock.clone();
        let _guard = discovery_lock.try_lock().map_err(|_| {
            "Another connection or definition operation is running. Wait for it to finish."
        })?;
        let mut independent = runtime;
        independent.lock = Arc::new(Mutex::new(()));
        return run_bridge_before(independent, bytes, Instant::now() + duration).await;
    }
    run_bridge_before(runtime, bytes, Instant::now() + REQUEST_TIMEOUT).await
}

struct NativeSentinel {
    executable: Option<PathBuf>,
    running: Arc<Mutex<()>>,
}

impl NativeSentinel {
    fn bundled() -> Self {
        let executable = if cfg!(target_os = "macos") {
            std::env::current_exe().ok().and_then(|path| {
                let directory = path.parent()?;
                let contents = directory.parent()?;
                if directory.file_name()? != "MacOS" || contents.file_name()? != "Contents" {
                    return None;
                }
                let binary = directory.join("sentinel-rune");
                binary.is_file().then_some(binary)
            })
        } else {
            None
        };
        Self {
            executable,
            running: Arc::new(Mutex::new(())),
        }
    }

    fn open(&self, runtime: &BridgeRuntime) -> Result<Value, String> {
        let (Some(executable), Some(engine)) = (&self.executable, &runtime.rust) else {
            return Err("The native Sentinel preview is unavailable in this package.".into());
        };
        let running = self
            .running
            .clone()
            .try_lock_owned()
            .map_err(|_| "The native Sentinel preview is already open.")?;
        let mut child = Command::new(executable)
            .env("DRIFTGUARD_RUNE_ENGINE", engine)
            .env("DRIFTGUARD_RUNE_DB", &runtime.db)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not open the bundled native Sentinel preview.")?;
        tauri::async_runtime::spawn(async move {
            let _running = running;
            let _ = child.wait().await;
        });
        Ok(serde_json::json!({"ok": true, "data": {"opened": true}}))
    }
}

#[tauri::command]
async fn driftguard_request(
    window: tauri::WebviewWindow,
    runtime: tauri::State<'_, BridgeRuntime>,
    sentinel: tauri::State<'_, NativeSentinel>,
    request: Value,
) -> Result<Value, String> {
    if window.label() != "main" {
        return Err("This window cannot access the review engine".into());
    }
    let bytes = validate_request(&request)?;
    match request["action"].as_str() {
        Some("native_sentinel_status") => {
            return Ok(serde_json::json!({
                "ok": true, "data": {"available": sentinel.executable.is_some() && runtime.rust.is_some()},
            }))
        }
        Some("open_native_sentinel") => return sentinel.open(&runtime),
        _ => {}
    }
    let owned = runtime.inner().clone();
    if request["action"] == "runtime_info" && owned.rust.is_none() {
        let executable = owned
            .python
            .as_ref()
            .map(|path| path.to_string_lossy().to_string());
        let argv = executable.map(|path| {
            if owned.frozen {
                vec![path, "gateway".to_string()]
            } else {
                vec![
                    path,
                    "-I".to_string(),
                    "-m".to_string(),
                    "driftguard.gateway_cli".to_string(),
                ]
            }
        });
        return Ok(serde_json::json!({
            "ok": true,
            "data": {
                "gateway_argv": argv,
                "state_path": owned.db,
                "packaged": owned.frozen,
                "engine_available": owned.python.as_ref().is_some_and(|path| path.is_file()),
            },
        }));
    }
    run_bridge(owned, bytes)
        .await
        .inspect_err(|error| eprintln!("DriftGuard local engine: {error}"))
}

fn build_tray(app: &tauri::App) -> tauri::Result<()> {
    use tauri::menu::{Menu, MenuItem};
    use tauri::tray::TrayIconBuilder;
    let open = MenuItem::with_id(app, "open", "Open DriftGuard", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    let mut tray = TrayIconBuilder::with_id("main")
        .menu(&menu)
        .tooltip(events::tooltip(0))
        .on_menu_event(|app, event| match event.id.as_ref() {
            "open" => {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            "quit" => app.exit(0),
            _ => {}
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let directory = app.path().app_data_dir()?;
            std::fs::create_dir_all(&directory)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))?;
            }
            let engine_name = if cfg!(windows) {
                "driftguard-engine.exe"
            } else {
                "driftguard-engine"
            };
            let packaged = app.path().resource_dir()?.join("engine").join(engine_name);
            let rust_name = if cfg!(windows) {
                "driftguard-rust.exe"
            } else {
                "driftguard-rust"
            };
            let bundled_rust = app
                .path()
                .resource_dir()?
                .join("rust-engine")
                .join(rust_name);
            let rust = if bundled_rust.is_file() {
                Some(bundled_rust)
            } else if cfg!(debug_assertions) {
                std::env::var_os("DRIFTGUARD_RUST_ENGINE").map(PathBuf::from)
            } else {
                None
            };
            let (python, frozen) = select_engine(
                packaged,
                std::env::var_os("DRIFTGUARD_PYTHON").map(PathBuf::from),
                cfg!(debug_assertions),
            );
            let db = directory.join(if rust.is_some() {
                "guard-rust.sqlite3"
            } else {
                "guard.sqlite3"
            });
            if let Some(engine) = rust.clone() {
                events::start(app.handle().clone(), engine, db.clone());
            }
            app.manage(BridgeRuntime {
                python,
                frozen,
                db,
                rust,
                lock: Arc::new(Mutex::new(())),
                discovery_lock: Arc::new(Mutex::new(())),
            });
            app.manage(NativeSentinel::bundled());
            build_tray(app)?;
            Ok(())
        })
        .plugin(tauri_plugin_notification::init())
        .invoke_handler(tauri::generate_handler![driftguard_request])
        .run(tauri::generate_context!())
        .expect("Unable to start DriftGuard desktop");
}

#[cfg(test)]
mod tests {
    use super::{
        communicate, run_bridge, run_bridge_before, select_engine, validate_request, BridgeRuntime,
    };
    use super::{MAX_REQUEST, TIMEOUT_ERROR};
    use serde_json::{json, Value};
    use std::future::Future;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::time::{Duration, Instant as WallClock, SystemTime, UNIX_EPOCH};
    use tokio::process::Command;
    use tokio::sync::Mutex;
    use tokio::time::Instant;

    #[test]
    fn native_sentinel_actions_accept_no_workspace_or_executable_override() {
        for action in ["native_sentinel_status", "open_native_sentinel"] {
            assert!(validate_request(&json!({"action": action})).is_ok());
            for field in ["argv", "engine", "db"] {
                let mut request = json!({"action": action});
                request[field] = json!("override");
                assert!(validate_request(&request).is_err());
            }
        }
    }

    fn on_runtime<F: Future>(future: F) -> F::Output {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Unable to create native bridge test runtime");
        let result = runtime.block_on(future);
        // A Windows pipe worker can outlive a descendant-held pipe. Do not let
        // test-runtime destruction introduce the unbounded wait under test.
        runtime.shutdown_timeout(Duration::from_millis(100));
        result
    }

    fn trusted_python() -> Option<PathBuf> {
        let Some(path) = std::env::var_os("DRIFTGUARD_TEST_PYTHON") else {
            eprintln!(
                "SKIP: DRIFTGUARD_TEST_PYTHON is absent; this test requires an installed trusted Python environment"
            );
            return None;
        };
        let path = PathBuf::from(path);
        assert!(
            path.is_absolute() && path.is_file(),
            "DRIFTGUARD_TEST_PYTHON must identify an existing absolute Python executable"
        );
        Some(path)
    }

    struct TestStore(PathBuf);

    impl TestStore {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("Test system time is invalid")
                .as_nanos();
            let directory = std::env::temp_dir().join(format!(
                "driftguard native revisión 测试 {} {}",
                std::process::id(),
                nonce
            ));
            std::fs::create_dir_all(&directory)
                .expect("Unable to create isolated native test store");
            Self(directory)
        }

        fn runtime(&self, python: PathBuf) -> BridgeRuntime {
            BridgeRuntime {
                python: Some(python),
                rust: None,
                frozen: false,
                db: self.0.join("review store.sqlite3"),
                lock: Arc::new(Mutex::new(())),
                discovery_lock: Arc::new(Mutex::new(())),
            }
        }
    }

    impl Drop for TestStore {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    async fn fixed_request(runtime: &BridgeRuntime, request: Value) -> Value {
        run_bridge(
            runtime.clone(),
            validate_request(&request).expect("The native test request must be allowlisted"),
        )
        .await
        .expect("The fixed -I module must execute successfully in DRIFTGUARD_TEST_PYTHON")
    }

    async fn python_child(
        python: &PathBuf,
        source: &str,
        input: Vec<u8>,
        timeout: Duration,
        max_stdout: u64,
        max_stderr: u64,
    ) -> Result<Value, String> {
        // Arbitrary Python source is a test fixture only. The renderer cannot reach
        // this constructor or alter run_bridge_before's fixed -I -m command.
        let mut command = Command::new(python);
        command.args(["-I", "-c", source]);
        communicate(
            command,
            input,
            Instant::now() + timeout,
            max_stdout,
            max_stderr,
        )
        .await
    }

    #[test]
    fn rejects_unknown_actions_and_host_overrides() {
        assert!(validate_request(&json!({"action": "shell", "command": "whoami"})).is_err());
        assert!(validate_request(&json!({"action": "overview", "db": "/tmp/other.db"})).is_err());
        assert!(validate_request(&json!({"action": "overview", "python": "/tmp/python"})).is_err());
        assert!(validate_request(&json!({"action": "approve", "command": "whoami"})).is_err());
        assert!(validate_request(&json!({"action": "overview", "args": []})).is_err());
        assert!(validate_request(&json!({"action": "overview"})).is_ok());
        assert!(validate_request(&json!({"action": "connection_graph"})).is_ok());
        assert!(
            validate_request(&json!({"action": "connection_graph", "path": "/tmp/file"})).is_err()
        );
        assert!(validate_request(&json!({"action": "list_tools", "summary": true})).is_ok());
        for action in [
            "live_connect",
            "live_status",
            "live_disconnect",
            "live_run_codex",
            "live_cancel_codex",
        ] {
            assert!(validate_request(&json!({"action": action})).is_ok());
            assert!(validate_request(&json!({"action": action, "command": "whoami"})).is_err());
            assert!(validate_request(&json!({"action": action, "path": "/tmp/file"})).is_err());
            assert!(validate_request(&json!({"action": action, "prompt": "anything"})).is_err());
        }
        assert!(validate_request(&json!({"action": "live_connect", "harness": "cursor"})).is_ok());
        assert!(validate_request(
            &json!({"action": "live_connect", "harness": "cursor", "args": []})
        )
        .is_err());
        let verify = json!({
            "action": "live_verify", "expected_sha256": "abc", "expected_revision": 1,
        });
        assert!(validate_request(&verify).is_ok());
        let scan = json!({"action": "harness_scan", "project_dir": "/tmp/project"});
        assert!(validate_request(&scan).is_ok());
        let fetch = json!({
            "action": "harness_fetch", "source_id": "id", "config_digest": "digest",
        });
        assert!(validate_request(&fetch).is_ok());
        let command = json!({"action": "harness_fetch", "command": "whoami"});
        assert!(validate_request(&command).is_err());
        let file = json!({"action": "harness_scan", "config_path": "/etc/passwd"});
        assert!(validate_request(&file).is_err());
    }

    #[test]
    fn new_policy_ask_and_audit_actions_accept_only_their_own_fields() {
        let accepted = [
            json!({"action":"argument_rules"}),
            json!({"action":"set_argument_rule","server_id":"files","tool_name":"read_file",
                "arg":"path","kind":"path_prefix","config":{"allow":["/work"]}}),
            json!({"action":"remove_argument_rule","id":3}),
            json!({"action":"verify_audit","expected_head":"abc","expected_count":4}),
            json!({"action":"output_mode"}),
            json!({"action":"set_output_mode","mode":"block"}),
            json!({"action":"ask_settings"}),
            json!({"action":"set_ask_settings","mode":"risky","timeout_seconds":45}),
            json!({"action":"pending_asks"}),
            json!({"action":"answer_ask","id":1,"decision":"allow","scope":"once"}),
        ];
        for request in accepted {
            assert!(validate_request(&request).is_ok(), "{request}");
        }
        // Extra fields, including host overrides, are refused for each one.
        for action in [
            "argument_rules",
            "set_argument_rule",
            "remove_argument_rule",
            "verify_audit",
            "output_mode",
            "set_output_mode",
            "ask_settings",
            "set_ask_settings",
            "pending_asks",
            "answer_ask",
        ] {
            for extra in ["db", "argv", "executable", "path"] {
                let mut request = json!({"action":action});
                request[extra] = json!("/tmp/x");
                assert!(validate_request(&request).is_err(), "{action} + {extra}");
            }
        }
        assert!(
            validate_request(&json!({"action":"answer_ask","id":1,"state":"allowed"})).is_err()
        );
    }

    #[test]
    fn rejects_oversized_renderer_request() {
        let request = json!({
            "action": "import_definitions", "server_id": "fixture", "identity": "fixture",
            "tools": [{"name": "sample", "description": "x".repeat(MAX_REQUEST)}],
        });
        assert!(validate_request(&request)
            .unwrap_err()
            .contains("size limit"));
    }

    #[test]
    fn fixed_module_reviews_unicode_store_and_enforces_exact_revision() {
        let Some(python) = trusted_python() else {
            return;
        };
        let store = TestStore::new();
        let runtime = store.runtime(python);
        on_runtime(async {
            let overview = fixed_request(&runtime, json!({"action": "overview"})).await;
            assert_eq!(overview["ok"], true);
            assert_eq!(overview["data"]["tools"], 0);
            let imported = fixed_request(
                &runtime,
                json!({
                    "action": "import_definitions", "server_id": "native-fixture",
                    "identity": "native-test-identity-v1",
                    "tools": [{
                        "name": "search_repo", "description": "Read résumé notes — 测试 🌙",
                        "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]},
                        "annotations": {"readOnlyHint": true},
                    }],
                }),
            )
            .await;
            assert_eq!(imported["ok"], true);
            let tool = &imported["data"][0];
            assert_eq!(tool["server_id"], "import:native-fixture");
            assert_eq!(tool["status"], "pending");
            let review_request = json!({
                "action": "review", "server_id": "import:native-fixture", "tool_name": "search_repo",
            });
            let review = fixed_request(&runtime, review_request.clone()).await;
            assert_eq!(review["data"]["new_tool"]["name"], "search_repo");
            assert_eq!(
                review["data"]["new_tool"]["description"],
                "Read résumé notes — 测试 🌙"
            );
            assert!(review["data"]["old_tool"].is_null());
            let approve_request = json!({
                "action": "approve", "server_id": "import:native-fixture", "tool_name": "search_repo",
                "expected_sha256": tool["sha256"], "expected_revision": tool["revision"],
            });
            let approved = fixed_request(&runtime, approve_request.clone()).await;
            assert_eq!(approved["ok"], true);
            assert_eq!(approved["data"]["status"], "approved");
            assert!(
                approved["data"]["revision"]
                    .as_u64()
                    .expect("Approved revision is required")
                    > tool["revision"]
                        .as_u64()
                        .expect("Observed revision is required")
            );
            // Python's exit-1 structured rejection must survive the native boundary.
            let stale = fixed_request(&runtime, approve_request).await;
            assert_eq!(stale["ok"], false);
            assert_eq!(stale["error"]["code"], "review_rejected");
            let quarantined = fixed_request(
                &runtime,
                json!({
                    "action": "quarantine", "server_id": "import:native-fixture", "tool_name": "search_repo",
                    "expected_sha256": approved["data"]["sha256"], "expected_revision": approved["data"]["revision"],
                }),
            )
            .await;
            assert_eq!(quarantined["data"]["status"], "quarantined");
            let denied = fixed_request(
                &runtime,
                json!({
                    "action": "deny", "server_id": "import:native-fixture", "tool_name": "search_repo",
                    "expected_sha256": quarantined["data"]["sha256"], "expected_revision": quarantined["data"]["revision"],
                }),
            )
            .await;
            assert_eq!(denied["data"]["status"], "denied");
            let latched = fixed_request(
                &runtime,
                json!({
                    "action": "approve", "server_id": "import:native-fixture", "tool_name": "search_repo",
                    "expected_sha256": denied["data"]["sha256"], "expected_revision": denied["data"]["revision"],
                }),
            )
            .await;
            assert_eq!(latched["ok"], false);
            let persisted = fixed_request(&runtime, review_request).await;
            assert_eq!(persisted["data"]["status"], "denied");
            assert_eq!(persisted["data"]["revision"], denied["data"]["revision"]);
            let activity = fixed_request(&runtime, json!({"action": "activity"})).await;
            assert!(activity["data"]
                .as_array()
                .is_some_and(|events| !events.is_empty()));
        });
        assert!(runtime.db.is_file());
    }

    #[test]
    fn shared_deadline_includes_waiting_for_the_bridge_lock() {
        on_runtime(async {
            let lock = Arc::new(Mutex::new(()));
            let _guard = lock.lock().await;
            let runtime = BridgeRuntime {
                python: None,
                rust: None,
                frozen: false,
                db: PathBuf::new(),
                lock: lock.clone(),
                discovery_lock: Arc::new(Mutex::new(())),
            };
            let started = WallClock::now();
            let error = run_bridge_before(
                runtime,
                Vec::new(),
                Instant::now() + Duration::from_millis(30),
            )
            .await
            .unwrap_err();
            assert_eq!(error, TIMEOUT_ERROR);
            assert!(started.elapsed() < Duration::from_secs(2));
        });
    }

    #[test]
    fn definition_fetch_is_independent_of_review_lock() {
        on_runtime(async {
            let store = TestStore::new();
            let runtime = store.runtime(PathBuf::from("/missing-test-python"));
            let _review = runtime.lock.lock().await;
            let started = WallClock::now();
            let error = run_bridge(runtime.clone(), br#"{"action":"harness_fetch"}"#.to_vec())
                .await
                .unwrap_err();
            assert!(error.contains("existing absolute executable"));
            assert!(started.elapsed() < Duration::from_secs(2));
        });
    }

    #[test]
    fn development_uses_explicit_source_engine_and_release_ignores_override() {
        let store = TestStore::new();
        let packaged = store.0.join("packaged-engine");
        let development = store.0.join("source-python");
        std::fs::write(&packaged, b"fixture").unwrap();
        assert_eq!(
            select_engine(packaged.clone(), Some(development.clone()), true),
            (Some(development.clone()), false)
        );
        assert_eq!(
            select_engine(packaged.clone(), Some(development), false),
            (Some(packaged), true)
        );
    }

    #[test]
    fn concurrent_fetch_rejects_immediately_and_reviews_stay_available() {
        on_runtime(async {
            let store = TestStore::new();
            let runtime = store.runtime(PathBuf::from("/missing-test-python"));
            let _fetch = runtime.discovery_lock.lock().await;
            let started = WallClock::now();
            let error = run_bridge(runtime.clone(), br#"{"action":"harness_fetch"}"#.to_vec())
                .await
                .unwrap_err();
            assert!(error.contains("Another connection or definition operation"));
            let review = run_bridge(runtime.clone(), br#"{"action":"overview"}"#.to_vec())
                .await
                .unwrap_err();
            assert!(review.contains("existing absolute executable"));
            assert!(started.elapsed() < Duration::from_secs(2));
        });
    }

    #[test]
    fn deadline_covers_a_child_that_never_reads_full_stdin_pipe() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let started = WallClock::now();
            let error = python_child(
                &python,
                "import time; time.sleep(30)",
                vec![b'x'; MAX_REQUEST],
                Duration::from_millis(500),
                4096,
                4096,
            )
            .await
            .unwrap_err();
            assert_eq!(error, TIMEOUT_ERROR);
            assert!(started.elapsed() < Duration::from_secs(5));
        });
    }

    #[test]
    fn deadline_includes_exit_after_complete_output() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let started = WallClock::now();
            let error = python_child(
                &python,
                "import sys,time; sys.stdin.buffer.read(); print('{\"ok\":true,\"data\":{}}',flush=True); time.sleep(30)",
                b"{}".to_vec(), Duration::from_millis(500), 4096, 4096,
            ).await.unwrap_err();
            assert_eq!(error, TIMEOUT_ERROR);
            assert!(started.elapsed() < Duration::from_secs(5));
        });
    }

    #[test]
    fn descendant_held_output_pipes_cannot_force_an_unbounded_join() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let started = WallClock::now();
            let error = python_child(
                &python,
                "import subprocess,sys; sys.stdin.buffer.read(); subprocess.Popen([sys.executable,'-I','-c','import time; time.sleep(2)'],stdin=subprocess.DEVNULL,stdout=sys.stdout,stderr=sys.stderr); print('{\"ok\":true,\"data\":{}}',flush=True)",
                b"{}".to_vec(), Duration::from_millis(500), 4096, 4096,
            ).await.unwrap_err();
            assert_eq!(error, TIMEOUT_ERROR);
            assert!(started.elapsed() < Duration::from_secs(5));
            // The short-lived descendant is deliberately not claimed to be killed.
        });
    }

    #[test]
    fn oversized_stdout_fails_before_a_child_finishes() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let started = WallClock::now();
            let error = python_child(
                &python,
                "import sys,time; sys.stdin.buffer.read(); sys.stdout.buffer.write(b'x'*4097); sys.stdout.flush(); time.sleep(30)",
                b"{}".to_vec(), Duration::from_secs(5), 4096, 4096,
            ).await.unwrap_err();
            assert_eq!(error, "Local bridge output exceeds its size limit");
            assert!(started.elapsed() < Duration::from_secs(5));
        });
    }

    #[test]
    fn oversized_stderr_fails_without_exposing_diagnostics() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let error = python_child(
                &python,
                "import sys,time; sys.stdin.buffer.read(); sys.stderr.write('SECRET_DIAGNOSTIC'*300); sys.stderr.flush(); time.sleep(30)",
                b"{}".to_vec(), Duration::from_secs(5), 4096, 4096,
            ).await.unwrap_err();
            assert_eq!(error, "Local bridge diagnostics exceed their size limit");
            assert!(!error.contains("SECRET_DIAGNOSTIC"));
        });
    }

    #[test]
    fn rejects_success_looking_output_from_nonzero_exit() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let error = python_child(
                &python,
                "import sys; sys.stdin.buffer.read(); print('{\"ok\":true,\"data\":{}}'); sys.exit(7)",
                b"{}".to_vec(), Duration::from_secs(5), 4096, 4096,
            ).await.unwrap_err();
            assert_eq!(
                error,
                "The local engine exited unsuccessfully; refresh the workspace"
            );
        });
    }

    #[test]
    fn accepts_only_well_formed_bridge_error_envelopes() {
        let Some(python) = trusted_python() else {
            return;
        };
        on_runtime(async {
            let response = python_child(
                &python,
                "import sys; sys.stdin.buffer.read(); print('{\"ok\":false,\"error\":{\"code\":\"invalid_request\",\"message\":\"Safe rejection\"}}'); sys.exit(1)",
                b"{}".to_vec(), Duration::from_secs(5), 4096, 4096,
            ).await.unwrap();
            assert_eq!(response["ok"], false);
            assert_eq!(response["error"]["message"], "Safe rejection");
            for output in [
                "not-json",
                "[]",
                "{\"ok\":true}",
                "{\"ok\":\"true\",\"data\":{}}",
                "{\"ok\":false,\"error\":\"invalid\"}",
                "{\"ok\":false,\"error\":{\"code\":\"bad\",\"message\":42}}",
                "{\"ok\":true,\"data\":{}}\n{\"ok\":true,\"data\":{}}",
            ] {
                let source = format!("import sys; sys.stdin.buffer.read(); print({output:?})");
                let error = python_child(
                    &python,
                    &source,
                    b"{}".to_vec(),
                    Duration::from_secs(5),
                    4096,
                    4096,
                )
                .await
                .unwrap_err();
                assert!(error.starts_with("The local engine returned an "));
                assert!(!error.contains(output));
            }
        });
    }
}
