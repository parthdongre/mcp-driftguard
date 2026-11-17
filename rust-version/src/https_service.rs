//! Loopback Streamable HTTP transport for the aggregate MCP gateway.

use std::io::Read;
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use axum::body::to_bytes;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{routing::any, Json, Router};
use serde_json::Value;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};
use tokio::time::{self, Instant};
use uuid::Uuid;

use crate::discovery::LEGACY;
use crate::review::{ReviewError, ReviewStore};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_MESSAGE: usize = 1024 * 1024;
const IDLE_TIMEOUT: Duration = Duration::from_secs(15 * 60);
const RPC_TIMEOUT: Duration = Duration::from_secs(90);
const BODY_TIMEOUT: Duration = Duration::from_secs(10);
const SESSION_ID: &str = "mcp-session-id";
const PROTOCOL_VERSION: &str = "mcp-protocol-version";

struct Service {
    db: PathBuf,
    token_digest: [u8; 32],
    sessions: Mutex<std::collections::HashMap<Uuid, Arc<Mutex<Session>>>>,
    permits: Arc<Semaphore>,
}

struct Session {
    worker: Worker,
    version: String,
    last_request: Instant,
    _permit: OwnedSemaphorePermit,
}

struct Worker {
    process: Option<Child>,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    usable: bool,
}

impl Worker {
    fn start(db: &std::path::Path) -> std::io::Result<Self> {
        let mut process = Command::new(std::env::current_exe()?)
            .arg("--db")
            .arg(db)
            .args(["serve", "--aggregate"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()?;
        let input = process.stdin.take().unwrap();
        let output = BufReader::new(process.stdout.take().unwrap());
        Ok(Self {
            process: Some(process),
            input: Some(input),
            output,
            usable: true,
        })
    }

    async fn exchange(&mut self, message: &Value) -> std::result::Result<Option<Value>, ()> {
        // An interrupted HTTP request can leave a reply in the pipe. Retire the
        // worker instead of interpreting that reply as part of a later call.
        if !self.usable {
            return Err(());
        }
        self.usable = false;
        let mut encoded = serde_json::to_vec(message).map_err(|_| ())?;
        if encoded.len() >= MAX_MESSAGE {
            return Err(());
        }
        encoded.push(b'\n');
        let result = time::timeout(RPC_TIMEOUT, async {
            let input = self.input.as_mut().ok_or(())?;
            input.write_all(&encoded).await.map_err(|_| ())?;
            input.flush().await.map_err(|_| ())?;
            let Some(id) = message.get("id") else {
                return Ok(None);
            };
            let mut line = Vec::new();
            (&mut self.output)
                .take(MAX_MESSAGE as u64 + 1)
                .read_until(b'\n', &mut line)
                .await
                .map_err(|_| ())?;
            if line.len() > MAX_MESSAGE || line.last() != Some(&b'\n') {
                return Err(());
            }
            let response = crate::input::parse(&line).map_err(|_| ())?;
            if response["jsonrpc"] != "2.0" || &response["id"] != id {
                return Err(());
            }
            Ok(Some(response))
        })
        .await
        .map_err(|_| ())?;
        self.usable = result.is_ok();
        result
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        drop(self.input.take());
        let Some(mut process) = self.process.take() else {
            return;
        };
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                if time::timeout(Duration::from_secs(3), process.wait())
                    .await
                    .is_err()
                {
                    let _ = process.kill().await;
                }
            });
        }
    }
}

fn single_header<'a>(
    headers: &'a HeaderMap,
    name: &str,
) -> std::result::Result<Option<&'a str>, ()> {
    let values = headers.get_all(name);
    let mut iter = values.iter();
    let result = iter
        .next()
        .map(|value| value.to_str().map_err(|_| ()))
        .transpose()?;
    if iter.next().is_some() {
        return Err(());
    }
    Ok(result)
}

fn authenticated(headers: &HeaderMap, expected: &[u8; 32]) -> bool {
    let Ok(Some(value)) = single_header(headers, header::AUTHORIZATION.as_str()) else {
        return false;
    };
    let Some((scheme, token)) = value.split_once(' ') else {
        return false;
    };
    if !scheme.eq_ignore_ascii_case("Bearer") || token.len() > 256 {
        return false;
    }
    let presented = Sha256::digest(token.as_bytes());
    bool::from(expected.ct_eq(presented.as_slice()))
}

fn loopback_host(request: &Request) -> bool {
    let is_loopback = |authority: &axum::http::uri::Authority| {
        let hostname = authority
            .host()
            .trim_start_matches('[')
            .trim_end_matches(']');
        hostname.eq_ignore_ascii_case("localhost")
            || hostname
                .parse::<IpAddr>()
                .is_ok_and(|address| address.is_loopback())
    };
    let header = match single_header(request.headers(), header::HOST.as_str()) {
        Ok(Some(value)) => match value.parse::<axum::http::uri::Authority>() {
            Ok(host) => Some(host),
            Err(_) => return false,
        },
        Ok(None) => None,
        Err(_) => return false,
    };
    let authority = request.uri().authority();
    (header.is_some() || authority.is_some())
        && header.as_ref().is_none_or(is_loopback)
        && authority.is_none_or(is_loopback)
}

fn valid_message(message: &Value) -> bool {
    message["jsonrpc"] == "2.0"
        && message["method"].is_string()
        && message.get("result").is_none()
        && message.get("error").is_none()
        && message
            .get("id")
            .is_none_or(|id| id.is_i64() || id.as_str().is_some_and(|text| text.len() <= 128))
}

async fn mcp(State(service): State<Arc<Service>>, request: Request) -> Response {
    let headers = request.headers();
    // This service has no browser clients. Reject all browser origins and nonlocal authorities.
    if headers.contains_key(header::ORIGIN) || !loopback_host(&request) {
        return StatusCode::FORBIDDEN.into_response();
    }
    if !authenticated(headers, &service.token_digest) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::WWW_AUTHENTICATE, "Bearer")],
        )
            .into_response();
    }

    let method = request.method().clone();
    if method != Method::POST && method != Method::DELETE {
        return (
            StatusCode::METHOD_NOT_ALLOWED,
            [(header::ALLOW, "POST, DELETE")],
        )
            .into_response();
    }
    let session_id = match single_header(headers, SESSION_ID) {
        Ok(Some(value)) => match Uuid::parse_str(value) {
            Ok(id) => Some(id),
            Err(_) => return StatusCode::NOT_FOUND.into_response(),
        },
        Ok(None) => None,
        Err(_) => return StatusCode::BAD_REQUEST.into_response(),
    };
    let version = match single_header(headers, PROTOCOL_VERSION) {
        Ok(Some(value)) if LEGACY.contains(&value) => Some(value.to_owned()),
        Ok(None) => None,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };

    if method == Method::DELETE {
        let Some(id) = session_id else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let mut sessions = service.sessions.lock().await;
        let Some(state) = sessions.get(&id) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        let Ok(session) = state.try_lock() else {
            return StatusCode::CONFLICT.into_response();
        };
        if version
            .as_deref()
            .is_some_and(|version| version != session.version)
        {
            return StatusCode::BAD_REQUEST.into_response();
        }
        drop(session);
        sessions.remove(&id);
        return StatusCode::NO_CONTENT.into_response();
    }

    if !single_header(headers, header::CONTENT_TYPE.as_str())
        .ok()
        .flatten()
        .is_some_and(|value| {
            value
                .split(';')
                .next()
                .is_some_and(|mime| mime.trim().eq_ignore_ascii_case("application/json"))
        })
    {
        return StatusCode::UNSUPPORTED_MEDIA_TYPE.into_response();
    }

    let bytes =
        match time::timeout(BODY_TIMEOUT, to_bytes(request.into_body(), MAX_MESSAGE - 1)).await {
            Ok(Ok(bytes)) => bytes,
            Ok(Err(_)) => return StatusCode::PAYLOAD_TOO_LARGE.into_response(),
            Err(_) => return StatusCode::REQUEST_TIMEOUT.into_response(),
        };
    let message = match crate::input::parse(&bytes) {
        Ok(message) if valid_message(&message) => message,
        _ => return StatusCode::BAD_REQUEST.into_response(),
    };

    if message["method"] == "initialize" {
        if session_id.is_some() || message.get("id").is_none() {
            return StatusCode::BAD_REQUEST.into_response();
        }
        let Some(protocol) = message["params"]["protocolVersion"]
            .as_str()
            .filter(|value| LEGACY.contains(value))
        else {
            return StatusCode::BAD_REQUEST.into_response();
        };
        let Ok(permit) = service.permits.clone().try_acquire_owned() else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let Ok(mut worker) = Worker::start(&service.db) else {
            return StatusCode::SERVICE_UNAVAILABLE.into_response();
        };
        let Ok(Some(reply)) = worker.exchange(&message).await else {
            return StatusCode::BAD_GATEWAY.into_response();
        };
        if reply["result"]["protocolVersion"] != protocol {
            return Json(reply).into_response();
        }
        let id = Uuid::new_v4();
        service.sessions.lock().await.insert(
            id,
            Arc::new(Mutex::new(Session {
                worker,
                version: protocol.to_owned(),
                last_request: Instant::now(),
                _permit: permit,
            })),
        );
        return ([(SESSION_ID, id.to_string())], Json(reply)).into_response();
    }

    let Some(id) = session_id else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    let mut sessions = service.sessions.lock().await;
    let Some(state) = sessions.get(&id).cloned() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let Ok(mut session) = state.try_lock_owned() else {
        return StatusCode::CONFLICT.into_response();
    };
    if !session.worker.usable || session.last_request.elapsed() >= IDLE_TIMEOUT {
        sessions.remove(&id);
        return StatusCode::NOT_FOUND.into_response();
    }
    if version
        .as_deref()
        .is_some_and(|version| version != session.version)
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    drop(sessions);
    match session.worker.exchange(&message).await {
        Ok(response) => {
            session.last_request = Instant::now();
            match response {
                Some(reply) => Json(reply).into_response(),
                None => StatusCode::ACCEPTED.into_response(),
            }
        }
        Err(_) => StatusCode::BAD_GATEWAY.into_response(),
    }
}

pub async fn serve(
    db: PathBuf,
    bind: SocketAddr,
    certificate: PathBuf,
    private_key: PathBuf,
    token_file: PathBuf,
) -> Result<()> {
    if !bind.ip().is_loopback() || bind.port() == 0 {
        return Err(ReviewError("Choose an explicit port on a loopback address.").into());
    }
    let mut secret = String::new();
    std::fs::File::open(token_file)?
        .take(260)
        .read_to_string(&mut secret)?;
    let token = secret
        .strip_suffix("\r\n")
        .or_else(|| secret.strip_suffix('\n'))
        .unwrap_or(&secret);
    if !(32..=256).contains(&token.len())
        || !token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
    {
        return Err(ReviewError(
            "Provide a file containing a random 32–256 character URL-safe bearer token.",
        )
        .into());
    }
    let token_digest = Sha256::digest(token.as_bytes()).into();
    drop(secret);
    let _ = rustls::crypto::ring::default_provider().install_default();
    let tls =
        axum_server::tls_rustls::RustlsConfig::from_pem_file(certificate, private_key).await?;
    let state = Arc::new(Service {
        db,
        token_digest,
        sessions: Mutex::new(Default::default()),
        permits: Arc::new(Semaphore::new(32)),
    });
    let maintenance = state.clone();
    tokio::spawn(async move {
        let mut tick = time::interval(Duration::from_secs(30));
        loop {
            tick.tick().await;
            maintenance.sessions.lock().await.retain(|_, entry| {
                entry.try_lock().map_or(true, |session| {
                    session.worker.usable && session.last_request.elapsed() < IDLE_TIMEOUT
                })
            });
        }
    });
    let monitor_db = state.db.clone();
    let monitor = tokio::spawn(async move {
        loop {
            let settings = ReviewStore::open(&monitor_db)
                .and_then(|store| store.monitoring_settings())
                .unwrap_or_default();
            time::sleep(Duration::from_secs(settings.discovery_seconds)).await;
            let db = monitor_db.clone();
            let _ = tokio::task::spawn_blocking(move || {
                if let Err(error) = refresh_registered_catalogs(&db) {
                    let reason = error
                        .downcast_ref::<ReviewError>()
                        .map_or("Could not read the managed catalog registry.", |error| {
                            error.0
                        });
                    eprintln!("{reason}");
                }
            })
            .await;
        }
    });
    let app = Router::new()
        .route("/mcp", any(mcp))
        .with_state(state)
        .layer(axum::middleware::map_response(
            |mut response: Response| async move {
                response.headers_mut().insert(
                    header::CACHE_CONTROL,
                    header::HeaderValue::from_static("no-store"),
                );
                response
            },
        ));
    let result = axum_server::bind_rustls(bind, tls)
        .serve(app.into_make_service())
        .await;
    monitor.abort();
    result?;
    Ok(())
}

fn refresh_registered_catalogs(db: &Path) -> Result<()> {
    if !ReviewStore::open(db)?
        .monitoring_settings()?
        .discovery_enabled
    {
        return Ok(());
    }
    let servers = crate::servers::list(db)?;
    for row in servers.as_array().into_iter().flatten() {
        if let Some(name) = row["server_id"].as_str() {
            let _ = crate::servers::check(db, name);
        }
    }
    Ok(())
}
