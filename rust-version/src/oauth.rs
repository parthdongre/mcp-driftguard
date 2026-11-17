use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use url::Url;
use uuid::Uuid;

use crate::review::ReviewError;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MISSING: ReviewError = ReviewError("The gateway requires OAuth sign-in for this route.");
const NETWORK: ReviewError = ReviewError("Could not complete the provider's OAuth request.");
const INVALID: ReviewError =
    ReviewError("The provider returned invalid OAuth metadata or credentials.");
const CALLBACK: &str = "/oauth/callback";
const DOCUMENT_LIMIT: u64 = 128 * 1024;
const NETWORK_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone)]
pub(crate) struct GrantStore(PathBuf);

#[derive(Serialize, Deserialize)]
struct Grant {
    id: String,
    resource: String,
    token_endpoint: String,
    client_id: String,
    access_token: String,
    refresh_token: Option<String>,
    expires_at: Option<u64>,
}

pub(crate) struct Access {
    pub(crate) grant_id: Uuid,
    pub(crate) token: String,
}

impl GrantStore {
    pub(crate) fn new(db: &Path, server_id: &str, endpoint: &str) -> Self {
        let key = format!("{:x}", Sha256::digest(format!("{server_id}\0{endpoint}")));
        let mut directory = db.as_os_str().to_owned();
        directory.push(".oauth");
        Self(PathBuf::from(directory).join(key))
    }

    fn prepare(&self) -> Result<()> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::{DirBuilderExt, MetadataExt};

            let parent = self.0.parent().ok_or(INVALID)?;
            match fs::DirBuilder::new().mode(0o700).create(parent) {
                Ok(()) => (),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => return Err(error.into()),
            }
            let metadata = fs::symlink_metadata(parent)?;
            // SAFETY: geteuid has no arguments or memory side effects.
            if !metadata.is_dir()
                || metadata.mode() & 0o077 != 0
                || metadata.uid() != unsafe { libc::geteuid() }
            {
                return Err(ReviewError(
                    "The OAuth credential directory must be private to the gateway user.",
                )
                .into());
            }
            Ok(())
        }
        #[cfg(not(unix))]
        Err(
            ReviewError("Gateway OAuth credential storage currently requires macOS or Linux.")
                .into(),
        )
    }

    fn write_lock(&self) -> Result<File> {
        self.prepare()?;
        let mut options = OpenOptions::new();
        options.create(true).truncate(false).read(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        }
        let lock = options.open(self.0.with_extension("lock"))?;
        lock.lock()?;
        Ok(lock)
    }

    fn load(&self) -> Result<Grant> {
        if !self.0.exists() {
            return Err(MISSING.into());
        }
        self.prepare()?;
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let file = options.open(&self.0)?;
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > DOCUMENT_LIMIT {
            return Err(INVALID.into());
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.mode() & 0o077 != 0 || metadata.uid() != unsafe { libc::geteuid() } {
                return Err(INVALID.into());
            }
        }
        let grant: Grant = serde_json::from_reader(file.take(DOCUMENT_LIMIT + 1))?;
        Ok(grant)
    }

    fn save(&self, grant: &Grant) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(self.0.parent().ok_or(INVALID)?)?;
        serde_json::to_writer(&mut file, grant)?;
        file.as_file().sync_all()?;
        file.persist(&self.0)?;
        Ok(())
    }

    pub(crate) fn verify(&self, id: Uuid) -> Result<()> {
        if self.load()?.id != id.to_string() {
            return Err(MISSING.into());
        }
        Ok(())
    }

    pub(crate) fn access(&self) -> Result<Access> {
        let needs_refresh =
            |grant: &Grant| grant.expires_at.is_some_and(|expiry| expiry <= now() + 30);
        let mut grant = self.load()?;
        if needs_refresh(&grant) {
            let _lock = self.write_lock()?;
            grant = self.load()?;
            if needs_refresh(&grant) {
                let refresh = grant.refresh_token.as_deref().ok_or(MISSING)?;
                let document = token_request(
                    &remote_url(&grant.token_endpoint)?,
                    &[
                        ("grant_type", "refresh_token"),
                        ("refresh_token", refresh),
                        ("client_id", &grant.client_id),
                        ("resource", &grant.resource),
                    ],
                )?;
                update_tokens(&mut grant, &document)?;
                self.save(&grant)?;
            }
        }
        Ok(Access {
            grant_id: Uuid::parse_str(&grant.id).map_err(|_| INVALID)?,
            token: grant.access_token,
        })
    }

    pub(crate) fn remove(&self) -> Result<()> {
        let _lock = self.write_lock()?;
        match fs::remove_file(&self.0) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn random_urlsafe() -> String {
    // UUID v4 uses the platform CSPRNG. Two UUIDs provide 244 random bits.
    let mut bytes = [0; 32];
    bytes[..16].copy_from_slice(Uuid::new_v4().as_bytes());
    bytes[16..].copy_from_slice(Uuid::new_v4().as_bytes());
    URL_SAFE_NO_PAD.encode(bytes)
}

pub(crate) fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(ip.is_private()
                || ip.is_loopback()
                || ip.is_link_local()
                || ip.is_documentation()
                || a == 0
                || a >= 224
                || (a == 100 && (64..128).contains(&b))
                || (a == 192 && b == 0 && c == 0)
                || (a == 198 && matches!(b, 18 | 19)))
        }
        IpAddr::V6(ip) => {
            if let Some(mapped) = ip.to_ipv4_mapped() {
                return public_address(mapped.into());
            }
            let [first, second, ..] = ip.segments();
            first & 0xe000 == 0x2000
                && first != 0x2002
                && !(first == 0x2001 && (second <= 0x1ff || second == 0xdb8))
                && first != 0x3fff
        }
    }
}

pub(crate) fn resolve_public(host: &str) -> std::io::Result<Vec<SocketAddr>> {
    let addresses: Vec<_> = host
        .to_socket_addrs()?
        .filter(|address| allowed_address(address.ip()))
        .collect();
    if addresses.is_empty() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    Ok(addresses)
}

fn allowed_address(ip: IpAddr) -> bool {
    public_address(ip) || (cfg!(test) && ip == IpAddr::V4(Ipv4Addr::LOCALHOST))
}

fn remote_url(value: &str) -> Result<Url> {
    // OAuth metadata and token endpoints must use HTTPS. URL parameters are
    // allowed on provider endpoints and are retained when building a request.
    if value.len() > 4096
        || value
            .bytes()
            .any(|byte| byte <= 32 || byte == 127 || byte == b'\\')
    {
        return Err(INVALID.into());
    }
    let url = Url::parse(value).map_err(|_| INVALID)?;
    let fixture = cfg!(test) && url.scheme() == "http" && url.host_str() == Some("127.0.0.1");
    if (url.scheme() != "https" && !fixture)
        || url.host().is_none()
        || url.fragment().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port() == Some(0)
        || value.split_once("://").is_some_and(|(_, rest)| {
            rest.split(['/', '?'])
                .next()
                .is_some_and(|s| s.contains('@'))
        })
    {
        return Err(INVALID.into());
    }
    Ok(url)
}

fn network() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .redirects(0)
        .try_proxy_from_env(false)
        .max_idle_connections(0)
        .timeout(NETWORK_TIMEOUT)
        .resolver(resolve_public)
        .build()
}

fn json_response(response: ureq::Response) -> Result<Value> {
    if !(200..300).contains(&response.status()) {
        return Err(NETWORK.into());
    }
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(DOCUMENT_LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| NETWORK)?;
    if bytes.len() as u64 > DOCUMENT_LIMIT {
        return Err(INVALID.into());
    }
    crate::input::parse(&bytes).map_err(|_| INVALID.into())
}

fn get_json(agent: &ureq::Agent, url: &Url) -> Result<Option<Value>> {
    match agent
        .get(url.as_str())
        .set("Accept", "application/json")
        .call()
    {
        Ok(response) => Ok(Some(json_response(response)?)),
        Err(ureq::Error::Status(404 | 405, _)) => Ok(None),
        _ => Err(NETWORK.into()),
    }
}

fn token_request(endpoint: &Url, form: &[(&str, &str)]) -> Result<Value> {
    match network()
        .post(endpoint.as_str())
        .set("Accept", "application/json")
        .send_form(form)
    {
        Ok(response) => json_response(response),
        Err(ureq::Error::Status(400 | 401, _)) => Err(MISSING.into()),
        _ => Err(NETWORK.into()),
    }
}

fn update_tokens(grant: &mut Grant, document: &Value) -> Result<()> {
    let token = |key: &str| {
        document[key]
            .as_str()
            .filter(|value| {
                (8..=8192).contains(&value.len())
                    && value.bytes().all(|byte| (33..=126).contains(&byte))
            })
            .map(str::to_owned)
            .ok_or(INVALID)
    };
    if !document["token_type"]
        .as_str()
        .is_some_and(|value| value.eq_ignore_ascii_case("bearer"))
    {
        return Err(INVALID.into());
    }
    grant.access_token = token("access_token")?;
    if document.get("refresh_token").is_some() {
        grant.refresh_token = Some(token("refresh_token")?);
    }
    grant.expires_at = document
        .get("expires_in")
        .map(|value| {
            value
                .as_u64()
                .filter(|seconds| *seconds > 0)
                .map(|seconds| now().saturating_add(seconds))
                .ok_or(INVALID)
        })
        .transpose()?;
    Ok(())
}

// Parse only Bearer authentication parameters. Commas in quoted strings are
// preserved, and a new auth scheme ends the current Bearer challenge.
fn bearer_challenge(headers: &[&str]) -> BTreeMap<String, String> {
    for header in headers {
        let mut quoted = false;
        let mut escaped = false;
        let mut start = 0;
        let mut fields = Vec::new();
        for (offset, char) in header.char_indices() {
            match char {
                _ if escaped => escaped = false,
                '\\' if quoted => escaped = true,
                '"' => quoted = !quoted,
                ',' if !quoted => {
                    fields.push(&header[start..offset]);
                    start = offset + 1;
                }
                _ => (),
            }
        }
        if quoted || escaped {
            continue;
        }
        fields.push(&header[start..]);
        let mut bearer = false;
        let mut parameters = BTreeMap::new();
        for field in fields {
            let field = field.trim();
            let separator = field.find([' ', '\t', '=']);
            let parameter = match separator {
                Some(index) if !field[index..].trim_start().starts_with('=') => {
                    if bearer {
                        break;
                    }
                    bearer = field[..index].eq_ignore_ascii_case("bearer");
                    field[index..].trim()
                }
                _ => field,
            };
            if bearer {
                if let Some((key, raw)) = parameter.split_once('=') {
                    let raw = raw.trim();
                    let value = raw
                        .strip_prefix('"')
                        .and_then(|value| value.strip_suffix('"'))
                        .unwrap_or(raw);
                    if !value.contains(['"', '\\']) {
                        parameters.insert(key.trim().to_ascii_lowercase(), value.to_owned());
                    }
                }
            }
        }
        if bearer {
            return parameters;
        }
    }
    BTreeMap::new()
}

fn well_known(base: &Url, prefix: &str, path: &str) -> Url {
    let mut url = base.clone();
    url.set_path(&format!("/.well-known/{prefix}{path}"));
    url.set_query(None);
    url
}

struct Provider {
    issuer: String,
    document: Value,
    scope: Option<String>,
}

fn discover(agent: &ureq::Agent, resource: &Url) -> Result<Provider> {
    let challenge = match agent.post(resource.as_str())
        .set("Accept", "application/json, text/event-stream")
        .set("Content-Type", "application/json")
        .set("MCP-Protocol-Version", "2025-11-25")
        .send_bytes(br#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"DriftGuard","version":"0.1"}}}"#)
    {
        Err(ureq::Error::Status(401, response)) => bearer_challenge(&response.all("WWW-Authenticate")),
        Ok(response) if response.status() < 300 => {
            return Err(ReviewError("This provider did not request OAuth authentication.").into())
        }
        _ => return Err(NETWORK.into()),
    };

    let mut candidates = Vec::new();
    if let Some(url) = challenge.get("resource_metadata") {
        candidates.push(remote_url(url)?);
    }
    let path = resource.path().trim_end_matches('/');
    candidates.push(well_known(resource, "oauth-protected-resource", path));
    if !path.is_empty() {
        candidates.push(well_known(resource, "oauth-protected-resource", ""));
    }
    let mut protected = None;
    for url in candidates {
        if let Some(document) = get_json(agent, &url)? {
            protected = Some(document);
            break;
        }
    }
    let protected = protected.ok_or(ReviewError(
        "The provider did not publish MCP protected resource metadata.",
    ))?;
    let canonical = remote_url(protected["resource"].as_str().ok_or(INVALID)?)?;
    if &canonical != resource {
        return Err(ReviewError(
            "OAuth protected resource metadata identifies a different MCP endpoint.",
        )
        .into());
    }
    let issuer = protected["authorization_servers"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(Value::as_str)
        .ok_or(ReviewError(
            "The provider did not advertise an authorization server.",
        ))?
        .to_owned();
    let issuer_url = remote_url(&issuer)?;
    if issuer_url.query().is_some() {
        return Err(INVALID.into());
    }
    let path = issuer_url.path().trim_end_matches('/');
    let mut oidc = issuer_url.clone();
    oidc.set_path(&format!("{path}/.well-known/openid-configuration"));
    let mut document = None;
    for url in [
        well_known(&issuer_url, "oauth-authorization-server", path),
        well_known(&issuer_url, "openid-configuration", path),
        oidc,
    ] {
        if let Some(candidate) = get_json(agent, &url)? {
            document = Some(candidate);
            break;
        }
    }
    let document = document.ok_or(ReviewError(
        "The provider did not publish OAuth authorization server metadata.",
    ))?;
    if document["issuer"].as_str() != Some(&issuer)
        || !has(&document, "code_challenge_methods_supported", "S256")
    {
        return Err(
            ReviewError("OAuth issuer validation or required PKCE S256 support failed.").into(),
        );
    }
    let scope = challenge.get("scope").cloned().or_else(|| {
        protected["scopes_supported"].as_array().and_then(|items| {
            items
                .iter()
                .map(Value::as_str)
                .collect::<Option<Vec<_>>>()
                .map(|items| items.join(" "))
        })
    });
    Ok(Provider {
        issuer,
        document,
        scope,
    })
}

fn has(document: &Value, key: &str, expected: &str) -> bool {
    document[key]
        .as_array()
        .is_some_and(|items| items.iter().any(|value| value == expected))
}

fn register_client(
    agent: &ureq::Agent,
    provider: &Value,
    redirect: &str,
    client_id: Option<&str>,
) -> Result<String> {
    if let Some(id) = client_id {
        if id.is_empty() || id.len() > 4096 || id.bytes().any(|byte| !(33..=126).contains(&byte)) {
            return Err(INVALID.into());
        }
        if id.contains("://") {
            let url = remote_url(id)?;
            if provider["client_id_metadata_document_supported"] != true {
                return Err(ReviewError(
                    "The provider does not advertise OAuth Client ID Metadata Document support.",
                )
                .into());
            }
            let doc = get_json(agent, &url)?.ok_or(INVALID)?;
            if url.path() == "/"
                || url.query().is_some()
                || doc["client_id"] != id
                || !doc["client_name"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty())
                || doc["token_endpoint_auth_method"] != "none"
                || !has(&doc, "redirect_uris", redirect)
            {
                return Err(ReviewError("The client metadata must publish this client ID, public client auth, and the exact loopback callback.").into());
            }
        }
        return Ok(id.to_owned());
    }
    let endpoint = remote_url(provider["registration_endpoint"].as_str().ok_or(ReviewError(
        "This provider needs a registered public client ID or a hosted Client ID Metadata Document. Supply --client-id.",
    ))?)?;
    let body = json!({
        "client_name":"DriftGuard","application_type":"native","redirect_uris":[redirect],
        "grant_types":["authorization_code","refresh_token"],"response_types":["code"],
        "token_endpoint_auth_method":"none"
    });
    let response = agent
        .post(endpoint.as_str())
        .set("Content-Type", "application/json")
        .set("Accept", "application/json")
        .send_bytes(&serde_json::to_vec(&body)?)
        .map_err(|_| NETWORK)?;
    let registered = json_response(response)?;
    if registered["token_endpoint_auth_method"] != "none"
        || registered.get("client_secret").is_some()
        || !has(&registered, "redirect_uris", redirect)
    {
        return Err(ReviewError(
            "The provider did not register a public client with the requested callback.",
        )
        .into());
    }
    Ok(registered["client_id"]
        .as_str()
        .filter(|id| !id.is_empty() && id.len() <= 4096)
        .ok_or(INVALID)?
        .to_owned())
}

fn callback_fields(
    target: &str,
    redirect: &Url,
    state: &str,
    issuer: &str,
    require_issuer: bool,
) -> Result<Option<String>> {
    if !target.starts_with("/oauth/callback?") || target.len() > 8192 {
        return Ok(None);
    }
    let url = redirect.join(target).map_err(|_| INVALID)?;
    let mut fields = BTreeMap::new();
    for (key, value) in url.query_pairs() {
        if fields
            .insert(key.into_owned(), value.into_owned())
            .is_some()
        {
            return Ok(None);
        }
    }
    if !fields
        .get("state")
        .is_some_and(|value| bool::from(value.as_bytes().ct_eq(state.as_bytes())))
    {
        return Ok(None);
    }
    if fields
        .get("iss")
        .map(String::as_str)
        .is_some_and(|value| value != issuer)
        || (require_issuer && !fields.contains_key("iss"))
    {
        return Err(ReviewError("OAuth callback issuer validation failed.").into());
    }
    if fields.contains_key("error") {
        return Err(ReviewError("The provider did not authorize DriftGuard.").into());
    }
    Ok(Some(
        fields
            .remove("code")
            .filter(|code| !code.is_empty() && code.len() <= 4096)
            .ok_or(INVALID)?,
    ))
}

fn await_callback(
    listener: TcpListener,
    redirect: &Url,
    state: &str,
    issuer: &str,
    require_issuer: bool,
) -> Result<String> {
    listener.set_nonblocking(true)?;
    let deadline = Instant::now() + Duration::from_secs(180);
    while Instant::now() < deadline {
        let (mut stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(30));
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        stream.set_write_timeout(Some(Duration::from_secs(2)))?;
        let mut line = String::new();
        let read = BufReader::new((&stream).take(8193)).read_line(&mut line);
        let mut request = line.split_whitespace();
        let mut callback = Ok(None);
        if read.is_ok() && line.ends_with('\n') && request.next() == Some("GET") {
            if let Some(target) = request.next() {
                callback = callback_fields(target, redirect, state, issuer, require_issuer);
            }
        }
        let (status, body) = match &callback {
            Ok(Some(_)) => (
                "200 OK",
                "DriftGuard received the authorization response. Return to the terminal.",
            ),
            _ => (
                "400 Bad Request",
                "DriftGuard could not accept this authorization response.",
            ),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nCache-Control: no-store\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        if let Some(code) = callback? {
            return Ok(code);
        }
    }
    Err(ReviewError("OAuth sign-in timed out. Start sign-in again.").into())
}

pub(crate) fn login(
    store: &GrantStore,
    endpoint: &str,
    client_id: Option<&str>,
    scope: Option<&str>,
    port: u16,
    show_url: impl FnOnce(&Url) -> Result<()>,
) -> Result<()> {
    let resource = crate::http::endpoint(endpoint, cfg!(test))?;
    let agent = network();
    let provider = discover(&agent, &resource)?;
    let mut authorization = remote_url(
        provider.document["authorization_endpoint"]
            .as_str()
            .ok_or(INVALID)?,
    )?;
    let token_endpoint = remote_url(
        provider.document["token_endpoint"]
            .as_str()
            .ok_or(INVALID)?,
    )?;
    // Reject a provider-supplied browser address on the local network as well.
    let addresses = authorization
        .socket_addrs(|| Some(443))
        .map_err(|_| NETWORK)?;
    if !addresses
        .iter()
        .any(|address| allowed_address(address.ip()))
    {
        return Err(INVALID.into());
    }
    if provider
        .document
        .get("token_endpoint_auth_methods_supported")
        .is_some()
        && !has(
            &provider.document,
            "token_endpoint_auth_methods_supported",
            "none",
        )
    {
        return Err(
            ReviewError("The authorization server does not accept public OAuth clients.").into(),
        );
    }
    if authorization.query_pairs().any(|(key, _)| {
        matches!(
            key.as_ref(),
            "response_type"
                | "client_id"
                | "redirect_uri"
                | "resource"
                | "scope"
                | "state"
                | "code_challenge"
                | "code_challenge_method"
        )
    }) {
        return Err(INVALID.into());
    }
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|_| ReviewError("Could not bind the DriftGuard OAuth callback port."))?;
    let redirect = Url::parse(&format!(
        "http://127.0.0.1:{}{CALLBACK}",
        listener.local_addr()?.port()
    ))?;
    let client_id = register_client(&agent, &provider.document, redirect.as_str(), client_id)?;
    let verifier = random_urlsafe();
    let state = random_urlsafe();
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    authorization
        .query_pairs_mut()
        .append_pair("response_type", "code")
        .append_pair("client_id", &client_id)
        .append_pair("redirect_uri", redirect.as_str())
        .append_pair("resource", resource.as_str())
        .append_pair("state", &state)
        .append_pair("code_challenge", &challenge)
        .append_pair("code_challenge_method", "S256");
    if let Some(scope) = scope
        .or(provider.scope.as_deref())
        .filter(|scope| !scope.is_empty())
    {
        if scope.len() > 4096 || scope.bytes().any(|byte| byte < 32 || byte == 127) {
            return Err(INVALID.into());
        }
        authorization.query_pairs_mut().append_pair("scope", scope);
    }
    store.prepare()?;
    show_url(&authorization)?;
    let code = await_callback(
        listener,
        &redirect,
        &state,
        &provider.issuer,
        provider.document["authorization_response_iss_parameter_supported"] == true,
    )?;
    let document = token_request(
        &token_endpoint,
        &[
            ("grant_type", "authorization_code"),
            ("code", &code),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", &verifier),
            ("client_id", &client_id),
            ("resource", resource.as_str()),
        ],
    )?;
    let mut grant = Grant {
        id: Uuid::new_v4().to_string(),
        resource: resource.into(),
        token_endpoint: token_endpoint.into(),
        client_id,
        access_token: String::new(),
        refresh_token: None,
        expires_at: None,
    };
    update_tokens(&mut grant, &document)?;
    let _lock = store.write_lock()?;
    store.save(&grant)
}

pub(crate) fn command(
    db: &Path,
    action: &str,
    mut args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<Value> {
    let name = args.next().and_then(|arg| arg.into_string().ok());
    let value = json!(name);
    let name = crate::servers::name(&value)?;
    let profile = crate::servers::profile(db, name)?;
    if profile["transport"] != "http" || profile["use_os_vault"] == true {
        return Err(
            ReviewError("Choose a registered HTTPS route without an OS vault credential.").into(),
        );
    }
    let endpoint = profile["url"].as_str().ok_or(INVALID)?;
    let store = GrantStore::new(db, name, endpoint);
    let usage = || {
        ReviewError(
            "Use oauth-login SERVER [--client-id ID] [--callback-port PORT] [--scope SCOPE].",
        )
    };
    if action != "oauth-login" {
        if args.next().is_some() {
            return Err(ReviewError("Choose exactly one gateway route.").into());
        }
        if action == "oauth-logout" {
            store.remove()?;
            crate::servers::check(db, name)?;
            return Ok(json!({"server_id": name, "signed_in": false}));
        }
        let resource = crate::http::endpoint(endpoint, false)?;
        let provider = discover(&network(), &resource)?;
        return Ok(json!({
            "server_id": name,
            "issuer": provider.issuer,
            "client_metadata_document": provider.document["client_id_metadata_document_supported"] == true,
            "dynamic_registration": provider.document["registration_endpoint"].is_string(),
            "scope": provider.scope,
        }));
    }

    let mut options = BTreeMap::new();
    while let Some(flag) = args.next() {
        let flag = flag.into_string().map_err(|_| usage())?;
        if !matches!(flag.as_str(), "--client-id" | "--scope" | "--callback-port") {
            return Err(usage().into());
        }
        let value = args
            .next()
            .and_then(|arg| arg.into_string().ok())
            .ok_or_else(usage)?;
        if options.insert(flag, value).is_some() {
            return Err(usage().into());
        }
    }
    let port = options
        .get("--callback-port")
        .map(|port| port.parse::<u16>())
        .transpose()
        .map_err(|_| usage())?
        .unwrap_or(0);
    login(
        &store,
        endpoint,
        options.get("--client-id").map(String::as_str),
        options.get("--scope").map(String::as_str),
        port,
        |url| {
            let mut output = std::io::stdout().lock();
            writeln!(output, "{}", json!({"authorize_url": url.as_str()}))?;
            output.flush()?;
            Ok(())
        },
    )?;
    let current = crate::servers::profile(db, name)?;
    if current != profile {
        store.remove()?;
        return Err(ReviewError("The MCP route changed during sign-in. Try again.").into());
    }
    if profile["use_oauth"] != true {
        crate::servers::save(
            db,
            &json!({
                "server_id":name, "transport":"http", "url":endpoint, "use_oauth":true,
            }),
        )?;
    }
    let checked = crate::servers::check(db, name)?;
    let state = checked
        .as_array()
        .and_then(|rows| rows.iter().find(|row| row["server_id"] == name))
        .ok_or(INVALID)?["state"]
        .clone();
    Ok(json!({"server_id":name, "signed_in":true, "state":state}))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::net::TcpStream;
    use std::sync::mpsc;

    #[test]
    fn limits_metadata_hosts_and_validates_callback_state_and_issuer() {
        for ip in [
            "0.0.0.0",
            "127.0.0.1",
            "10.0.0.2",
            "169.254.169.254",
            "100.64.0.1",
            "::1",
            "::ffff:127.0.0.1",
            "fc00::1",
            "2001:db8::1",
        ] {
            assert!(!public_address(ip.parse().unwrap()), "{ip}");
        }
        assert!(public_address("1.1.1.1".parse().unwrap()));
        assert!(remote_url("https://user@example.test/token").is_err());
        let redirect = Url::parse("http://127.0.0.1:47670/oauth/callback").unwrap();
        let wrong = "/oauth/callback?state=wrong&code=unused";
        assert!(
            callback_fields(wrong, &redirect, "right", "https://issuer.example", true)
                .unwrap()
                .is_none()
        );
        let duplicate = "/oauth/callback?state=right&state=right&code=unused";
        assert!(callback_fields(
            duplicate,
            &redirect,
            "right",
            "https://issuer.example",
            true
        )
        .unwrap()
        .is_none());
        let wrong_issuer =
            "/oauth/callback?state=right&code=unused&iss=https%3A%2F%2Fother.example";
        assert!(callback_fields(
            wrong_issuer,
            &redirect,
            "right",
            "https://issuer.example",
            true
        )
        .is_err());
        let challenge = bearer_challenge(&[
            r#"Basic realm="alpha,beta", Bearer resource_metadata="https://provider.example/oauth", scope="docs read", Basic realm="later""#,
        ]);
        assert_eq!(challenge["scope"], "docs read");
        assert_eq!(
            challenge["resource_metadata"],
            "https://provider.example/oauth"
        );
    }

    fn mock_request(stream: &TcpStream) -> (String, BTreeMap<String, String>, Vec<u8>) {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        let target = line.split_whitespace().nth(1).unwrap().to_owned();
        let mut headers = BTreeMap::new();
        loop {
            line.clear();
            reader.read_line(&mut line).unwrap();
            if line.trim().is_empty() {
                break;
            }
            let (key, value) = line.trim().split_once(':').unwrap();
            headers.insert(key.to_ascii_lowercase(), value.trim().to_owned());
        }
        let length = headers
            .get("content-length")
            .map_or(0, |length| length.parse().unwrap());
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        (target, headers, body)
    }

    fn reply(mut stream: TcpStream, status: &str, extra: &str, payload: Value) {
        let body = payload.to_string();
        write!(stream, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{extra}\r\n{body}", body.len()).unwrap();
    }

    #[test]
    fn signs_in_proxies_and_refreshes_a_cimd_provider() {
        let fixture = TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", fixture.local_addr().unwrap());
        let endpoint = format!("{origin}/mcp");
        let client_id = format!("{origin}/client.json");
        let callback_port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let redirect = format!("http://127.0.0.1:{callback_port}{CALLBACK}");
        let (send_url, receive_url) = mpsc::channel::<Url>();
        let (fixture_origin, fixture_endpoint, fixture_client, fixture_redirect) = (
            origin.clone(),
            endpoint.clone(),
            client_id.clone(),
            redirect.clone(),
        );
        let issuer = std::thread::spawn(move || {
            let (stream, _) = fixture.accept().unwrap();
            let (target, headers, _) = mock_request(&stream);
            assert_eq!(target, "/mcp");
            assert!(!headers.contains_key("authorization"));
            reply(stream, "401 Unauthorized",
                &format!("WWW-Authenticate: Bearer resource_metadata=\"{fixture_origin}/protected\", scope=\"docs.read\"\r\n"), json!({}));

            for (path, document) in [
                (
                    "/protected",
                    json!({"resource":fixture_endpoint, "authorization_servers":[fixture_origin]}),
                ),
                (
                    "/.well-known/oauth-authorization-server",
                    json!({
                        "issuer":fixture_origin, "authorization_endpoint":format!("{fixture_origin}/authorize"),
                        "token_endpoint":format!("{fixture_origin}/token"), "code_challenge_methods_supported":["S256"],
                        "token_endpoint_auth_methods_supported":["none"], "client_id_metadata_document_supported":true,
                        "authorization_response_iss_parameter_supported":true,
                    }),
                ),
                (
                    "/client.json",
                    json!({"client_id":fixture_client,"client_name":"DriftGuard Test","token_endpoint_auth_method":"none","redirect_uris":[fixture_redirect]}),
                ),
            ] {
                let (stream, _) = fixture.accept().unwrap();
                assert_eq!(mock_request(&stream).0, path);
                reply(stream, "200 OK", "", document);
            }
            let url = receive_url.recv_timeout(Duration::from_secs(5)).unwrap();
            let parameters: BTreeMap<_, _> = url.query_pairs().into_owned().collect();
            assert_eq!(url.path(), "/authorize");
            assert_eq!(parameters["code_challenge_method"], "S256");
            assert_eq!(parameters["client_id"], fixture_client);
            assert_eq!(parameters["scope"], "docs.read");
            assert_eq!(parameters["resource"], fixture_endpoint);
            let mut callback = Url::parse(&fixture_redirect).unwrap();
            callback
                .query_pairs_mut()
                .append_pair("state", &parameters["state"])
                .append_pair("code", "fixture-code")
                .append_pair("iss", &fixture_origin);
            let mut browser = TcpStream::connect(("127.0.0.1", callback_port)).unwrap();
            write!(
                browser,
                "GET {}?{} HTTP/1.1\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n",
                callback.path(),
                callback.query().unwrap(),
                callback_port
            )
            .unwrap();
            let mut response = String::new();
            browser
                .read_to_string(&mut response)
                .expect("read browser response");
            assert!(response.starts_with("HTTP/1.1 200"));

            for refresh in [false, true] {
                let (stream, _) = fixture.accept().unwrap();
                let (target, headers, body) = mock_request(&stream);
                assert_eq!(target, "/token");
                assert!(!headers.contains_key("authorization"));
                let data: BTreeMap<_, _> =
                    url::form_urlencoded::parse(&body).into_owned().collect();
                assert_eq!(data["resource"], fixture_endpoint);
                if refresh {
                    assert_eq!(data["grant_type"], "refresh_token");
                    assert_eq!(data["refresh_token"], "first-refresh-token");
                } else {
                    assert_eq!(data["code"], "fixture-code");
                    assert_eq!(data["redirect_uri"], fixture_redirect);
                    assert_eq!(
                        URL_SAFE_NO_PAD.encode(Sha256::digest(data["code_verifier"].as_bytes())),
                        parameters["code_challenge"]
                    );
                }
                reply(
                    stream,
                    "200 OK",
                    "",
                    json!({"token_type":"Bearer",
                        "access_token":if refresh {"refreshed-access-token"} else {"first-access-token"},
                        "refresh_token":if refresh {"new-refresh-token"} else {"first-refresh-token"},
                        "expires_in":3600,
                    }),
                );

                let (stream, _) = fixture.accept().unwrap();
                let (target, headers, body) = mock_request(&stream);
                assert_eq!(target, "/mcp");
                assert_eq!(
                    headers["authorization"],
                    if refresh {
                        "Bearer refreshed-access-token"
                    } else {
                        "Bearer first-access-token"
                    }
                );
                let request: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(request["method"], "tools/call");
                reply(
                    stream,
                    "200 OK",
                    "",
                    json!({"jsonrpc":"2.0","id":request["id"],
                    "result":{"content":[{"type":"text","text":"public docs result"}]}}),
                );
            }
        });

        let temp = tempfile::tempdir().unwrap();
        let db = temp.path().join("guard.sqlite");
        let store = GrantStore::new(&db, "docs", &endpoint);
        login(
            &store,
            &endpoint,
            Some(&client_id),
            None,
            callback_port,
            |url| {
                send_url.send(url.clone()).unwrap();
                Ok(())
            },
        )
        .unwrap();
        let mut grant = store.load().unwrap();
        let profile = json!({"transport":"http","server_id":"docs","url":endpoint,
            "use_oauth":true,"allow_insecure_loopback":true});
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let mut peer = crate::http::HttpPeer::open_for_gateway(&profile, Some(&db)).unwrap();
        let identity = peer.identity().to_owned();
        let call = || json!({"name":"read_docs","arguments":{}});
        assert_eq!(
            runtime
                .block_on(peer.request("tools/call", call()))
                .unwrap()["content"][0]["text"],
            "public docs result"
        );
        grant.expires_at = Some(now() - 1);
        store.save(&grant).unwrap();
        assert!(runtime.block_on(peer.request("tools/call", call())).is_ok());
        assert_eq!(peer.identity(), identity);
        assert_eq!(
            store.load().unwrap().refresh_token.as_deref(),
            Some("new-refresh-token")
        );
        let unbound = GrantStore::new(&db, "other", &endpoint);
        assert!(unbound.access().is_err());
        store.remove().unwrap();
        assert!(peer.verify().is_err());
        issuer.join().unwrap();
    }
}
