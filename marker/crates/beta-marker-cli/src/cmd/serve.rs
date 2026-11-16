//! Offline HTTP API and static web server. Network access is opt-in and authenticated.
// Pure adapters are shared with WASM so offline and HTTP editing use identical checks.
#[path = "../../../../../pattern/crates/beta-pattern-wasm/src/editor.rs"]
mod pattern_editor;
#[path = "../../../../../pattern/crates/beta-pattern-wasm/src/operations.rs"]
mod pattern_operations;
#[path = "../../../../../pattern/crates/beta-pattern-wasm/src/output.rs"]
mod pattern_output;
#[path = "../../../../../pattern/crates/beta-pattern-wasm/src/style.rs"]
mod pattern_style;
#[path = "static_delivery.rs"]
mod static_delivery;

use anyhow::Context;
use beta_marker_core::{Job, MarkerResult};
use beta_marker_dxf::{ImportOptions, Units};
use beta_marker_export::ExportOptions;
use http_body_util::{BodyExt, Full, LengthLimitError, Limited};
use hyper::{
    Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue},
    server::conn::http1,
    service::service_fn,
};
use hyper_util::rt::{TokioIo, TokioTimer};
use serde::Deserialize;
use serde_json::json;
use std::{
    convert::Infallible,
    future::Future,
    io,
    net::IpAddr,
    path::{Component, Path, PathBuf},
    pin::Pin,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    task::{Context as TaskContext, Poll},
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::{TcpListener, TcpStream},
    sync::Semaphore,
    time::{Sleep, timeout},
};

#[cfg(test)]
use std::io::Read;

const MAX_BODY: usize = 50 * 1024 * 1024;
const PHOTO_BODY: usize = 30 * 1024 * 1024;

/// Options for the local or self-hosted server.
#[derive(clap::Args)]
pub struct Args {
    /// HTTP port. Use a reverse proxy for HTTPS.
    #[arg(long, default_value_t = 7878)]
    pub port: u16,
    /// IP address to listen on. Other computers can connect only with per-person sign-in
    /// (BETA_JOB_USERS, with the shared job database BETA_JOB_FILE) or an access token.
    #[arg(long, default_value = "127.0.0.1")]
    pub bind: IpAddr,
    /// API bearer token (at least 32 visible ASCII characters). Prefer BETA_TOKEN.
    #[arg(long)]
    pub token: Option<String>,
    /// Built Vite app directory, relative to the current directory.
    #[arg(long, default_value = "apps/web/dist")]
    pub web_dir: PathBuf,
    /// Extra Host name (for example cutroom.example.com or 192.0.2.10:7878) the API answers for.
    /// Loopback names always work. Repeat for more names.
    #[arg(long = "allow-host", value_name = "HOST")]
    pub allow_host: Vec<String>,
    /// Web origin (for example https://factory.example) allowed to call the API from another
    /// site, with CORS headers. Off by default. Repeat for more origins.
    #[arg(long = "allow-origin", value_name = "ORIGIN")]
    pub allow_origin: Vec<String>,
    /// A reverse proxy on this computer (Caddy, nginx) forwards the requests: connections from
    /// 127.0.0.1 are the proxy, so the per-computer limits use its X-Forwarded-For address and
    /// X-Forwarded-Proto: https marks the sign-in cookie Secure.
    #[arg(long = "trust-proxy")]
    pub trust_proxy: bool,
}

fn access_token(args: &Args) -> anyhow::Result<Option<String>> {
    let token = match &args.token {
        Some(token) => Some(token.clone()),
        None => std::env::var("BETA_TOKEN")
            .map(Some)
            .or_else(|error| match error {
                std::env::VarError::NotPresent => Ok(None),
                _ => Err(anyhow::anyhow!("BETA_TOKEN must contain valid text")),
            })?,
    };
    // With per-user sign-in (BETA_JOB_USERS) every API route except health, sign-in and setup
    // needs a signed-in user, so the server may listen on the factory network without a
    // shared token.
    if token.is_none() && std::env::var_os("BETA_JOB_USERS").is_some() {
        return Ok(None);
    }
    validate_access(args.bind, token.as_deref())?;
    Ok(token)
}

// fix16c (C16-38): the help and the refusal name both ways onto the network.
#[cfg(test)]
#[path = "serve_access_text_tests.rs"]
mod access_text_tests;

fn validate_access(bind: IpAddr, token: Option<&str>) -> anyhow::Result<()> {
    // IPv4-mapped IPv6 loopback addresses are local too.
    let loopback = bind.is_loopback()
        || matches!(bind, IpAddr::V6(ip) if ip.to_ipv4_mapped().is_some_and(|ip| ip.is_loopback()));
    anyhow::ensure!(
        loopback || token.is_some(),
        "Other computers can connect only with per-person sign-in or a token: set BETA_JOB_USERS (with BETA_JOB_FILE, see SELF-HOSTING.md), or give --token or BETA_TOKEN (a random token of at least 32 characters). Put an HTTPS reverse proxy in front"
    );
    if let Some(token) = token {
        anyhow::ensure!(
            token.len() >= 32 && token.bytes().all(|b| b.is_ascii_graphic()),
            "The API token must contain at least 32 visible ASCII characters without spaces"
        );
        anyhow::ensure!(
            !weak_token(token),
            "The API token looks like an example or has too few different characters. Make one with: openssl rand -hex 32"
        );
    }
    Ok(())
}

/// A shared job file holds the factory's data, so writes to it always need a token (C11-87).
fn validate_job_file(job_file: bool, token: bool, users: bool) -> anyhow::Result<()> {
    anyhow::ensure!(
        !job_file || token || users,
        "BETA_JOB_FILE needs --token or BETA_TOKEN (or BETA_JOB_USERS for per-user tokens), so that no other program or web page can change the shared job file"
    );
    Ok(())
}

fn validate_origins(origins: &[String]) -> anyhow::Result<()> {
    for origin in origins {
        anyhow::ensure!(
            origin_parts(origin).is_some() && !origin.trim_end_matches('/').contains("://*"),
            "--allow-origin needs a full origin such as https://factory.example (no path, no wildcard)"
        );
    }
    Ok(())
}

/// The `Authorization: Bearer` value, if there is exactly one.
fn bearer(headers: &HeaderMap) -> Result<Option<String>, Reply> {
    let mut values = headers.get_all(AUTHORIZATION).iter();
    let supplied = values
        .next()
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split_once(' '))
        .filter(|(scheme, _)| scheme.eq_ignore_ascii_case("Bearer"))
        .map(|(_, s)| s.to_owned());
    if values.next().is_some() {
        return Err(Reply::error(401, "Use one user token"));
    }
    Ok(supplied)
}

/// The sign-in cookie of the app (`beta_session`), if the request has one.
fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all("cookie")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(';'))
        .find_map(|part| {
            part.trim()
                .strip_prefix(beta_marker_api::SESSION_COOKIE)
                .and_then(|rest| rest.strip_prefix('='))
                .map(|v| v.trim().to_owned())
        })
        .filter(|v| !v.is_empty() && v.len() <= 256)
}

/// Same bytes, compared in constant time. Do not log tokens.
fn same_token(expected: &str, supplied: &str) -> bool {
    let difference = expected.bytes().enumerate().fold(
        expected.len() ^ supplied.len(),
        |difference, (i, byte)| {
            difference | usize::from(byte ^ supplied.as_bytes().get(i).copied().unwrap_or(0))
        },
    );
    difference == 0
}

fn check_access(url: &str, headers: &HeaderMap, token: Option<&str>) -> Result<(), Reply> {
    let path = url.split('?').next().unwrap_or(url);
    // Per-user mode (BETA_JOB_USERS): every API route needs a signed-in user (or, outside the
    // job database, the shared token), except health, sign-in, setup and the session check.
    // So no route answers a DNS-rebinding page, even with any Host (C14-27).
    if std::env::var_os("BETA_JOB_USERS").is_some() && is_api(path) {
        if path == "/api/health" || beta_marker_api::OPEN_APP_ROUTES.contains(&path) {
            return Ok(());
        }
        // Scripts send the bearer header; the app in a browser has the HttpOnly cookie (C15-09).
        let supplied = bearer(headers)?
            .or_else(|| cookie_token(headers))
            .unwrap_or_default();
        if !path.starts_with("/api/jobdb/")
            && token.is_some_and(|expected| same_token(expected, &supplied))
        {
            return Ok(());
        }
        return beta_marker_api::jobdb_user(&supplied)
            .map(|_| ())
            .map_err(|_| {
                Reply::error(
                    401,
                    "Sign in first: your sign-in has ended or the token is not valid.",
                )
            });
    }
    let Some(expected) = token.filter(|_| path == "/api" || path.starts_with("/api/")) else {
        return Ok(());
    };
    let mut authorization = headers.get_all(AUTHORIZATION).iter();
    let header = authorization.next();
    let several = authorization.next().is_some();
    let supplied = header
        .and_then(|h| {
            let (scheme, value) = h.to_str().ok()?.split_once(' ')?;
            scheme
                .eq_ignore_ascii_case("Bearer")
                .then(|| value.to_owned())
        })
        // The app in a browser keeps the token in the HttpOnly sign-in cookie (C15-09).
        .or_else(|| header.is_none().then(|| cookie_token(headers)).flatten());
    let Some(supplied) = supplied.filter(|_| !several) else {
        return Err(Reply::error(
            401,
            "API access requires Authorization: Bearer <token>",
        ));
    };
    // Compare every expected byte, including after a mismatch. Do not log tokens.
    let difference = expected.bytes().enumerate().fold(
        expected.len() ^ supplied.len(),
        |difference, (i, byte)| {
            difference | usize::from(byte ^ supplied.as_bytes().get(i).copied().unwrap_or(0))
        },
    );
    if difference != 0 {
        return Err(Reply::error(401, "Invalid API access token"));
    }
    Ok(())
}

/// Browser-facing request rules (C11-87, C11-53). A web page on another site must not be able to
/// make this server act, even when no token is set: browsers send cross-site "simple" POSTs
/// (text/plain, forms) without a CORS preflight, and DNS rebinding can point a public name at
/// 127.0.0.1. The rules apply to `/api` only; static web files stay public.
#[derive(Clone, Debug, Default)]
struct OriginPolicy {
    /// A shared or per-user token is configured, so Host names other than loopback are allowed
    /// (reverse proxies) and only host names, not ports, are compared with the Origin.
    authenticated: bool,
    /// Extra Host names (with or without port) accepted in addition to loopback names.
    hosts: Vec<String>,
    /// Exact origins (`scheme://host[:port]`) allowed to call the API from another site.
    origins: Vec<String>,
}

fn is_api(url: &str) -> bool {
    let path = url.split('?').next().unwrap_or(url);
    path == "/api" || path.starts_with("/api/")
}

/// Split `host[:port]` or `[v6][:port]` into a lowercase host name and an optional port.
fn split_authority(authority: &str) -> Option<(String, Option<u16>)> {
    let authority = authority.trim().to_ascii_lowercase();
    if authority.is_empty() || authority.contains(['/', '@', ' ', '\\']) {
        return None;
    }
    let (host, port) = if let Some(rest) = authority.strip_prefix('[') {
        let (host, after) = rest.split_once(']')?;
        let port = match after {
            "" => None,
            p => Some(p.strip_prefix(':')?.parse().ok()?),
        };
        (format!("[{host}]"), port)
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) if !host.contains(':') => {
                (host.to_owned(), Some(port.parse().ok()?))
            }
            Some(_) => return None,
            None => (authority.clone(), None),
        }
    };
    (!host.is_empty()).then_some((host, port))
}

fn loopback_host(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".localhost") {
        return true;
    }
    let bare = host.trim_start_matches('[').trim_end_matches(']');
    bare.parse::<IpAddr>().is_ok_and(|ip| {
        ip.is_loopback()
            || matches!(ip, IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()))
    })
}

/// An IP address as the Host (`192.168.1.20`, `[fe80::1]`): a page on the internet cannot make a
/// browser send it for its own name, so it is safe from DNS rebinding.
fn ip_host(host: &str) -> bool {
    host.trim_start_matches('[')
        .trim_end_matches(']')
        .parse::<IpAddr>()
        .is_ok()
}

/// A name only the factory network can resolve: one word (`cutroom-pc`) or a local suffix. A
/// public DNS name (what a DNS-rebinding page uses) always has a public suffix.
fn local_name(host: &str) -> bool {
    let host = host.trim_end_matches('.');
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && (!host.contains('.')
            || [".local", ".lan", ".home.arpa", ".internal", ".localdomain"]
                .iter()
                .any(|suffix| host.ends_with(suffix)))
}

/// Scheme, host name and port of an Origin header, with the default port made explicit.
fn origin_parts(origin: &str) -> Option<(String, String, u16)> {
    let (scheme, authority) = origin.trim().split_once("://")?;
    let scheme = scheme.to_ascii_lowercase();
    let default = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        _ => return None,
    };
    let (host, port) = split_authority(authority)?;
    Some((scheme, host, port.unwrap_or(default)))
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Result<Option<&'a str>, Reply> {
    let mut values = headers.get_all(name).iter();
    let Some(value) = values.next() else {
        return Ok(None);
    };
    if values.next().is_some() {
        return Err(Reply::error(400, &format!("Send one {name} header")));
    }
    value
        .to_str()
        .map(Some)
        .map_err(|_| Reply::error(400, &format!("Invalid {name} header")))
}

impl OriginPolicy {
    fn allowed_origin(&self, origin: &str) -> bool {
        let Some(wanted) = origin_parts(origin) else {
            return false;
        };
        self.origins
            .iter()
            .any(|allowed| origin_parts(allowed).as_ref() == Some(&wanted))
    }

    /// The Origin header if it names a configured cross-site origin (for CORS response headers).
    fn cors_origin(&self, headers: &HeaderMap) -> Option<String> {
        let origin = header_text(headers, "origin").ok()??;
        self.allowed_origin(origin)
            .then(|| origin.trim().to_owned())
    }

    fn check(&self, method: &Method, url: &str, headers: &HeaderMap) -> Result<(), Reply> {
        if !is_api(url) {
            return Ok(());
        }
        // 1. Host: loopback names, or names the operator configured. Stops DNS rebinding, on
        //    every API route, also sign-in, setup and the session check (C15-09). With a token or
        //    users, an IP address (no page can rebind to it) and, without --allow-host, a local
        //    name (one word, or .local, .lan, .home.arpa, .internal, .localdomain) work too.
        let parsed_host = header_text(headers, "host")?.and_then(split_authority);
        let host_ok = match &parsed_host {
            Some((name, port)) => {
                loopback_host(name)
                    || self.hosts.iter().any(|allowed| {
                        split_authority(allowed).is_some_and(|(allowed_name, allowed_port)| {
                            allowed_name == *name
                                && (allowed_port.is_none() || allowed_port == *port)
                        })
                    })
                    || (self.authenticated
                        && (ip_host(name) || (self.hosts.is_empty() && local_name(name))))
            }
            None => false,
        };
        if !host_ok {
            return Err(Reply::error(
                403,
                "This server does not answer for this Host name. Open it by its IP address or computer name, or start serve with --allow-host <name> (for a name such as cutroom.example.com)",
            ));
        }
        // 2. Origin: same origin as the Host, or a configured origin. "null" is never allowed.
        let mut configured_cross_site = false;
        if let Some(origin) = header_text(headers, "origin")? {
            if self.allowed_origin(origin) {
                configured_cross_site = true;
            } else {
                let same = match (origin_parts(origin), &parsed_host) {
                    (Some((scheme, name, port)), Some((host_name, host_port))) => {
                        let host_port =
                            host_port.unwrap_or(if scheme == "https" { 443 } else { 80 });
                        name == *host_name && (self.authenticated || port == host_port)
                    }
                    _ => false,
                };
                if !same {
                    return Err(Reply::error(
                        403,
                        "Requests from other web sites are not allowed. Open the app from this server, or start serve with --allow-origin",
                    ));
                }
            }
        }
        // 3. Fetch metadata: browsers mark requests from other sites and from other ports.
        if let Some(site) = header_text(headers, "sec-fetch-site")? {
            let site = site.trim().to_ascii_lowercase();
            if !configured_cross_site && site != "same-origin" && site != "none" {
                return Err(Reply::error(
                    403,
                    "Requests from other web sites are not allowed",
                ));
            }
        }
        // 4. Bodies: JSON or binary uploads only. Browsers send text/plain and form bodies
        //    to other sites without a CORS preflight, so those types are refused.
        if !matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
            let kind = header_text(headers, "content-type")?
                .map(|v| {
                    v.split(';')
                        .next()
                        .unwrap_or("")
                        .trim()
                        .to_ascii_lowercase()
                })
                .unwrap_or_default();
            let ok = kind == "application/json"
                || kind == "application/octet-stream"
                || kind.starts_with("image/");
            if !ok {
                return Err(Reply::error(
                    415,
                    "Send Content-Type: application/json (or application/octet-stream for files)",
                ));
            }
        }
        Ok(())
    }

    /// Answer a CORS preflight. Only configured origins get CORS headers.
    fn preflight(&self, headers: &HeaderMap) -> Response<Full<Bytes>> {
        let Some(origin) = self.cors_origin(headers) else {
            return Reply::error(403, "Requests from other web sites are not allowed").response();
        };
        let mut response = Response::new(Full::new(Bytes::new()));
        *response.status_mut() = StatusCode::NO_CONTENT;
        let out = response.headers_mut();
        if let Ok(value) = HeaderValue::from_str(&origin) {
            out.insert("access-control-allow-origin", value);
        }
        out.insert(
            "access-control-allow-methods",
            HeaderValue::from_static("GET, POST"),
        );
        out.insert(
            "access-control-allow-headers",
            HeaderValue::from_static("authorization, content-type"),
        );
        out.insert("access-control-max-age", HeaderValue::from_static("600"));
        out.insert("vary", HeaderValue::from_static("Origin"));
        out.insert("connection", HeaderValue::from_static("close"));
        response
    }
}

/// Placeholder and low-variety tokens (C11-54): documentation examples must never work.
fn weak_token(token: &str) -> bool {
    let lower = token.to_ascii_lowercase();
    let distinct = token
        .bytes()
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    [
        "replace",
        "random-token",
        "your-token",
        "changeme",
        "change-me",
        "example",
        "placeholder",
    ]
    .iter()
    .any(|word| lower.contains(word))
        || distinct < 8
}

struct Reply {
    status: u16,
    mime: &'static str,
    extension: Option<&'static str>,
    body: Vec<u8>,
    /// Cache-Control; `no-store` when not set. Hashed app files are kept for a year.
    cache: Option<&'static str>,
    /// Set-Cookie (the sign-in cookie or its removal).
    cookie: Option<Box<str>>,
    /// Same body for every caller with this key: one compressed copy is kept.
    cache_key: Option<Box<str>>,
    /// More headers (fix16b: a backup's file name, revision and hash). Boxed: most replies have
    /// none, and a reply is also an error value.
    headers: Option<Box<Headers>>,
}
/// Extra response headers (name, value).
struct Headers(Vec<(&'static str, String)>, Option<PathBuf>);
impl Reply {
    fn bytes(mime: &'static str, body: Vec<u8>) -> Self {
        Self {
            status: 200,
            mime,
            extension: None,
            body,
            cache: None,
            cookie: None,
            cache_key: None,
            headers: None,
        }
    }
    fn json(value: impl serde::Serialize) -> Self {
        match serde_json::to_vec(&value) {
            Ok(body) => Self::bytes("application/json; charset=utf-8", body),
            Err(error) => Self::error(500, &error.to_string()),
        }
    }
    fn from_output(output: beta_marker_api::Output) -> Self {
        match output {
            beta_marker_api::Output::Json(body) => {
                Self::bytes("application/json; charset=utf-8", body)
            }
            beta_marker_api::Output::File {
                mime,
                extension,
                body,
            } => Self {
                extension,
                ..Self::bytes(mime, body)
            },
        }
    }
    fn error(status: u16, message: &str) -> Self {
        Self {
            status,
            body: json!({"error": message}).to_string().into_bytes(),
            ..Self::bytes("application/json; charset=utf-8", Vec::new())
        }
    }
    fn response(self) -> Response<Full<Bytes>> {
        self.response_with(None)
    }
    /// The HTTP response; `gzip` is the compressed body when the client accepts it (C15-04).
    fn response_with(self, gzip: Option<Bytes>) -> Response<Full<Bytes>> {
        let compressed = gzip.is_some();
        let body = gzip.unwrap_or_else(|| Bytes::from(self.body));
        let mut response = Response::new(Full::new(body));
        *response.status_mut() =
            StatusCode::from_u16(self.status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
        let headers = response.headers_mut();
        headers.insert("content-type", HeaderValue::from_static(self.mime));
        headers.insert(
            "x-content-type-options",
            HeaderValue::from_static("nosniff"),
        );
        headers.insert(
            "cache-control",
            HeaderValue::from_static(self.cache.unwrap_or("no-store")),
        );
        headers.insert("connection", HeaderValue::from_static("close"));
        if compressed {
            headers.insert("content-encoding", HeaderValue::from_static("gzip"));
            headers.insert("vary", HeaderValue::from_static("Accept-Encoding"));
        }
        if let Some(cookie) = self.cookie.and_then(|c| HeaderValue::from_str(&c).ok()) {
            headers.insert("set-cookie", cookie);
        }
        if self.status == 503 || self.status == 429 {
            headers.insert("retry-after", HeaderValue::from_static("2"));
        }
        if self.status == 401 {
            headers.insert(
                "www-authenticate",
                HeaderValue::from_static("Bearer realm=\"BETA Cutting Room\""),
            );
        }
        for (name, value) in self.headers.iter().flat_map(|h| h.0.iter()) {
            if let Ok(value) = HeaderValue::from_str(value) {
                headers.insert(*name, value);
            }
        }
        if let Some(extension) = self.extension {
            if let Ok(value) = HeaderValue::from_str(extension) {
                headers.insert("x-beta-extension", value);
            }
            if let Ok(value) =
                HeaderValue::from_str(&format!("attachment; filename=\"marker.{extension}\""))
            {
                headers.insert("content-disposition", value);
            }
        }
        response
    }
}

#[derive(Deserialize)]
struct MarkerRequest {
    job: Job,
    result: MarkerResult,
}
#[derive(Deserialize)]
struct NestRequest {
    job: Job,
    options: beta_marker_nest::production::ProductionOptions,
    #[serde(default)]
    adaptive: bool,
}
use beta_marker_api::PlanRequest;
#[derive(Default)]
struct SearchStatus {
    cancel: Arc<AtomicBool>,
    cancellable: bool,
    started: Option<Instant>,
    running: bool,
    length: Option<f64>,
    efficiency: Option<f64>,
    elapsed_s: f64,
    result: Option<MarkerResult>,
    last_layout: Option<Instant>,
}
impl SearchStatus {
    fn reply(&self) -> Reply {
        Reply::json(json!({"running":self.running,
            "elapsed_s": if self.running { self.started.map_or(0.0, |t| t.elapsed().as_secs_f64()) } else { self.elapsed_s },
            "cancelled":self.cancel.load(Ordering::Relaxed),"best_length_mm":self.length,"best_efficiency":self.efficiency,"result":self.result}))
    }
}
#[derive(Deserialize)]
struct ExportRequest {
    job: Job,
    result: MarkerResult,
    #[serde(default)]
    options: ExportOptions,
}
enum Route {
    Reply(Reply),
    Nest(Box<NestRequest>),
    Plan(Box<PlanRequest>),
    Status,
    Cancel,
}
impl From<Reply> for Route {
    fn from(reply: Reply) -> Self {
        Self::Reply(reply)
    }
}

/// Keep the busy flag set even if a worker unwinds.
struct NestPermit(Arc<AtomicBool>);
impl NestPermit {
    fn acquire(busy: &Arc<AtomicBool>) -> Option<Self> {
        busy.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .ok()
            .map(|_| Self(Arc::clone(busy)))
    }
}
impl Drop for NestPermit {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

fn decode_path(path: &str) -> Option<String> {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let h = char::from(*bytes.get(i + 1)?).to_digit(16)?;
            let l = char::from(*bytes.get(i + 2)?).to_digit(16)?;
            out.push((h * 16 + l) as u8);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// Reject Windows paths, encoded traversal, symlinks outside the root and NULs.
fn static_path(root: &Path, url: &str) -> Option<PathBuf> {
    let decoded = decode_path(url)?;
    if !decoded.starts_with('/') || decoded.contains(['\\', ':', '\0']) {
        return None;
    }
    let relative = decoded.strip_prefix('/')?;
    if relative.split('/').any(|part| part == ".." || part == ".") {
        return None;
    }
    if Path::new(relative)
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
        && !relative.is_empty()
    {
        return None;
    }
    let root = root.canonicalize().ok()?;
    let file = root
        .join(if relative.is_empty() {
            "index.html"
        } else {
            relative
        })
        .canonicalize()
        .ok()?;
    (file.starts_with(&root) && file.is_file()).then_some(file)
}

/// HTML pages served by `beta-marker serve` say so (C15-20): the app then asks this server for a
/// shared job database; on static hosts it never asks (no failed request in the console).
fn mark_server_page(file: &Path, bytes: Vec<u8>) -> Vec<u8> {
    const MARK: &[u8] = b"<meta name=\"beta-server\" content=\"1\">";
    if file.extension().and_then(|e| e.to_str()) != Some("html") {
        return bytes;
    }
    let Some(at) = bytes
        .windows(6)
        .position(|w| w.eq_ignore_ascii_case(b"<head>"))
        .map(|i| i + 6)
    else {
        return bytes;
    };
    let mut out = Vec::with_capacity(bytes.len() + MARK.len());
    out.extend_from_slice(&bytes[..at]);
    out.extend_from_slice(MARK);
    out.extend_from_slice(&bytes[at..]);
    out
}

fn mime(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "wasm" => "application/wasm",
        "json" | "map" => "application/json; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        _ => "application/octet-stream",
    }
}

fn parse<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, Reply> {
    serde_json::from_slice(body)
        .map_err(|error| Reply::error(400, &format!("Invalid JSON: {error}")))
}

fn ensure_counts(job: &Job) -> Result<(), Reply> {
    for piece in &job.pieces {
        let multiplier = beta_marker_core::rules::multiplier(job, piece);
        if piece.quantity.checked_mul(multiplier).is_none()
            || piece.mirror_quantity.checked_mul(multiplier).is_none()
        {
            return Err(Reply::error(400, "Required copy count exceeds u32"));
        }
    }
    Ok(())
}

// Open fabric has one cut outline per demanded copy. Folded layouts can use
// half pieces, so their progress efficiency stays unknown until a result exists.
#[cfg(test)]
fn progress_area(job: &Job) -> Option<f64> {
    if job.fabric.layout != beta_marker_core::Layout::Open {
        return None;
    }
    let effective = beta_marker_core::rules::effective_job(job);
    Some(
        beta_marker_core::demands(&effective)
            .iter()
            .map(|d| {
                let placement = beta_marker_core::Placement {
                    piece_id: d.piece_id.clone(),
                    mirrored: d.mirrored,
                    ..Default::default()
                };
                beta_marker_core::geometry::area(&beta_marker_core::rules::placed_outline(
                    &effective.pieces[d.piece_index],
                    &placement,
                )) * f64::from(d.count)
            })
            .sum(),
    )
}

#[derive(Deserialize)]
struct PatternRequest {
    document: beta_pattern_core::Document,
    #[serde(default)]
    sizes: Vec<String>,
    #[serde(default = "pattern_tolerance")]
    tolerance_mm: f64,
    #[serde(default)]
    fabric: beta_marker_core::Fabric,
    #[serde(default)]
    ratio: std::collections::BTreeMap<String, u32>,
}
fn pattern_tolerance() -> f64 {
    0.1
}
#[derive(Deserialize)]
struct SeamlyRequest {
    pattern: String,
    measurements: Option<String>,
    size: Option<String>,
}
fn cutting_route(path: &str, body: &[u8]) -> Option<anyhow::Result<Reply>> {
    // Roll, spreading and cutting-room routes are shared with desktop and WASM.
    if let Some(output) = beta_marker_api::cutroom(path, body) {
        return Some(output.map(Reply::from_output));
    }
    let known = [
        "/api/pattern/starter",
        "/api/pattern/style",
        "/api/pattern/catalog",
        "/api/pattern/inspect",
        "/api/pattern/formula",
        "/api/pattern/snap",
        "/api/pattern/image-scale",
        "/api/pattern/measurements-import",
        "/api/pattern/measurements-export",
        "/api/pattern/move-point",
        "/api/pattern/nest",
        "/api/pattern/tool",
        "/api/pattern/piece-action",
        "/api/pattern/export-pdf",
        "/api/pattern/export-plt",
        "/api/pattern/import",
        "/api/pattern/from-job",
        "/api/pattern/grade",
        "/api/pattern/export-dxf",
        "/api/pattern/to-job",
        "/api/digitize",
        "/api/digitize/target",
    ];
    if !known.contains(&path) {
        return None;
    }
    Some((|| -> anyhow::Result<Reply> {
        match path {
            "/api/pattern/style" => {
                let request: serde_json::Value = serde_json::from_slice(body)?;
                Ok(Reply::json(
                    pattern_style::dispatch(&request).map_err(anyhow::Error::msg)?,
                ))
            }
            "/api/pattern/catalog" => Ok(Reply::json(beta_pattern_core::tools::catalog())),
            "/api/pattern/inspect"
            | "/api/pattern/formula"
            | "/api/pattern/snap"
            | "/api/pattern/image-scale"
            | "/api/pattern/measurements-import"
            | "/api/pattern/measurements-export"
            | "/api/pattern/move-point"
            | "/api/pattern/nest"
            | "/api/pattern/tool"
            | "/api/pattern/piece-action"
            | "/api/pattern/export-pdf"
            | "/api/pattern/export-plt" => {
                let r: serde_json::Value = serde_json::from_slice(body)?;
                let document: beta_pattern_core::Document =
                    serde_json::from_value(r["document"].clone())?;
                let size = r["size"].as_str().unwrap_or(&document.base_size);
                let adapter_error = |s: String| anyhow::anyhow!(s);
                match path {
                    "/api/pattern/measurements-import" => Ok(Reply::json(
                        pattern_editor::measurements(
                            &document,
                            r["source"].as_str().context("Choose a measurement file")?,
                            r["format"].as_str().unwrap_or("xml"),
                            size,
                        )
                        .map_err(adapter_error)?,
                    )),
                    "/api/pattern/measurements-export" => Ok(Reply::bytes(
                        "text/csv",
                        pattern_editor::measurement_csv(&document)
                            .map_err(adapter_error)?
                            .into_bytes(),
                    )),
                    "/api/pattern/move-point" => {
                        Ok(Reply::json(beta_pattern_core::tools::move_point(
                            &document,
                            r["id"].as_str().context("Choose a point")?,
                            size,
                            serde_json::from_value(r["target"].clone())?,
                        )?))
                    }
                    "/api/pattern/nest" => Ok(Reply::json(beta_pattern_core::evaluate::nest(
                        &document,
                        &document.sizes,
                        r["reference"]
                            .as_str()
                            .context("Choose a reference point")?,
                        0.1,
                    )?)),
                    "/api/pattern/inspect" => Ok(Reply::json(
                        pattern_editor::inspect(&document, size).map_err(adapter_error)?,
                    )),
                    "/api/pattern/snap" => Ok(Reply::json(
                        pattern_editor::snap(
                            &document,
                            size,
                            pattern_editor::SnapSettings {
                                at: serde_json::from_value(r["at"].clone())?,
                                radius: r["radius"].as_f64().unwrap_or(8.),
                                grid: r["grid"].as_f64().unwrap_or(10.),
                                points: r["points"].as_bool().unwrap_or(true),
                                paths: r["paths"].as_bool().unwrap_or(true),
                                ignore: r["ignore"].as_str(),
                            },
                        )
                        .map_err(adapter_error)?,
                    )),
                    "/api/pattern/image-scale" => Ok(Reply::json(
                        json!({"scale":pattern_editor::image_scale(serde_json::from_value(r["a"].clone())?,serde_json::from_value(r["b"].clone())?,r["distance_mm"].as_f64().context("Enter a known distance")?).map_err(adapter_error)?}),
                    )),
                    "/api/pattern/formula" => Ok(Reply::json(
                        json!({"value":pattern_editor::check_formula(&document,size,r["expression"].as_str().context("Enter a formula")?).map_err(adapter_error)?}),
                    )),
                    "/api/pattern/tool" => {
                        let tool = r["tool"].as_str().context("Choose a tool")?;
                        let id = r["id"].as_str().context("Enter an object ID")?;
                        let mut params = r["parameters"]
                            .as_object()
                            .context("Enter tool parameters")?
                            .clone();
                        let next = if let Some(selection) = r["selection"].as_array() {
                            let selection: Vec<String> = selection
                                .iter()
                                .map(|s| {
                                    s.as_str()
                                        .map(str::to_owned)
                                        .context("Choose valid group objects")
                                })
                                .collect::<anyhow::Result<_>>()?;
                            params.remove("source");
                            beta_pattern_core::tools::transform_group(
                                &document, &selection, id, tool, params,
                            )?
                        } else {
                            beta_pattern_core::tools::apply(&document, tool, id, params)?
                        };
                        pattern_editor::inspect(&next, size).map_err(adapter_error)?;
                        Ok(Reply::json(json!({"document":next})))
                    }
                    "/api/pattern/piece-action" => Ok(Reply::json(
                        pattern_operations::apply(&document, &r).map_err(adapter_error)?,
                    )),
                    "/api/pattern/export-pdf" => Ok(Reply::bytes(
                        "application/pdf",
                        pattern_output::pdf(&document, r["paper"].as_str().unwrap_or("A4"))
                            .map_err(adapter_error)?,
                    )),
                    _ => Ok(Reply::bytes(
                        "application/vnd.hp-hpgl",
                        pattern_output::plt(&document)
                            .map_err(adapter_error)?
                            .into_bytes(),
                    )),
                }
            }
            "/api/pattern/starter" => Ok(Reply::json(beta_pattern_core::starters::bodice())),
            "/api/pattern/import" => {
                let input: SeamlyRequest = serde_json::from_slice(body)?;
                Ok(Reply::json(beta_pattern_core::seamly::import(
                    &input.pattern,
                    input.measurements.as_deref(),
                    input.size.as_deref().unwrap_or("M"),
                )?))
            }
            "/api/pattern/from-job" => {
                let job: Job = serde_json::from_slice(body)?;
                Ok(Reply::json(beta_pattern_core::starters::from_marker_job(
                    &job,
                )?))
            }
            "/api/pattern/grade" | "/api/pattern/export-dxf" | "/api/pattern/to-job" => {
                let input: PatternRequest = serde_json::from_slice(body)?;
                anyhow::ensure!(
                    input.tolerance_mm.is_finite() && (0.01..=2.0).contains(&input.tolerance_mm),
                    "Pattern tolerance must be 0.01 to 2 mm"
                );
                let sizes = if input.sizes.is_empty() {
                    &input.document.sizes
                } else {
                    &input.sizes
                };
                anyhow::ensure!(
                    !sizes.is_empty() && sizes.len() <= 100,
                    "Choose 1 to 100 sizes"
                );
                match path {
                    "/api/pattern/export-dxf" => Ok(Reply::bytes(
                        "application/dxf",
                        beta_pattern_core::exchange::export_dxf(
                            &input.document,
                            sizes,
                            input.tolerance_mm,
                        )?
                        .into_bytes(),
                    )),
                    "/api/pattern/to-job" => Ok(Reply::json(beta_pattern_core::exchange::to_job(
                        &input.document,
                        input.fabric,
                        input.ratio,
                        input.tolerance_mm,
                    )?)),
                    _ => {
                        let mut graded = std::collections::BTreeMap::new();
                        for size in sizes {
                            graded.insert(
                                size,
                                beta_pattern_core::evaluate::grade(
                                    &input.document,
                                    size,
                                    input.tolerance_mm,
                                )?,
                            );
                        }
                        Ok(Reply::json(json!({"sizes":graded})))
                    }
                }
            }
            "/api/digitize/target" => {
                let target = beta_pattern_digitize::target::Target::tiled(
                    beta_pattern_digitize::target::SheetSize::A3,
                    1,
                    1,
                    false,
                )?;
                Ok(Reply::bytes("application/pdf", target.pdf()?))
            }
            "/api/digitize" => {
                use base64::Engine as _;
                let mut reader =
                    image::ImageReader::new(std::io::Cursor::new(body)).with_guessed_format()?;
                let mut limits = image::Limits::default();
                limits.max_image_width = Some(16000);
                limits.max_image_height = Some(16000);
                limits.max_alloc = Some(256 * 1024 * 1024);
                reader.limits(limits);
                let image = reader.decode()?.to_luma8();
                let target = beta_pattern_digitize::target::Target::tiled(
                    beta_pattern_digitize::target::SheetSize::A3,
                    1,
                    1,
                    false,
                )?;
                let scan = beta_pattern_digitize::scan(&image, &target, &Default::default())?;
                let mut png = std::io::Cursor::new(Vec::new());
                scan.overlay.write_to(&mut png, image::ImageFormat::Png)?;
                let overlay = format!(
                    "data:image/png;base64,{}",
                    base64::engine::general_purpose::STANDARD.encode(png.into_inner())
                );
                Ok(Reply::json(
                    json!({"pieces":scan.pieces,"report":scan.report,"overlay_png":overlay}),
                ))
            }
            _ => anyhow::bail!("Unknown cutting-room route"),
        }
    })())
}

fn route(method: &Method, url: &str, body: &[u8], root: &Path) -> Route {
    if body.len() > MAX_BODY {
        return Reply::error(413, "Request body exceeds 50 MB").into();
    }
    let (path, query) = url.split_once('?').unwrap_or((url, ""));
    let mut params = std::collections::BTreeMap::new();
    // Page flags and asset cache-busters do not configure Rust operations.
    // Keep the existing strict syntax/duplicate checks for every API request.
    let static_get = method == Method::GET && path != "/api" && !path.starts_with("/api/");
    if !static_get {
        for pair in query.split('&').filter(|pair| !pair.is_empty()) {
            let Some((key, value)) = pair.split_once('=') else {
                return Reply::error(400, "Invalid query parameter").into();
            };
            if params.insert(key, value).is_some() {
                return Reply::error(400, "Duplicate query parameter").into();
            }
        }
    }
    if method == Method::GET && path == "/api/health" {
        return Reply::json(json!({"ok": true, "version": beta_marker_core::VERSION})).into();
    }
    if method == Method::GET && path == "/api/nest/status" {
        return Route::Status;
    }
    if method == Method::GET && path.starts_with("/api/jobdb/") {
        return match beta_marker_api::jobdb_read(&path[11..]) {
            Ok(output) => Reply::from_output(output),
            Err(e) => Reply::error(400, &format!("{e:#}")),
        }
        .into();
    }
    if path == "/api/nest/cancel" && *method == Method::POST {
        return Route::Cancel;
    }

    if path.starts_with("/api/") && method != Method::POST {
        return Reply::error(405, "Use POST for this API route").into();
    }
    if method == Method::POST && path == "/api/jobdb/request" {
        return match beta_marker_api::jobdb(body) {
            Ok(output) => {
                Reply::json(serde_json::from_slice::<serde_json::Value>(output.body()).unwrap())
            }
            Err(e) if beta_marker_api::is_conflict(&e) => Reply::error(409, &format!("{e:#}")),
            Err(e) => Reply::error(400, &format!("{e:#}")),
        }
        .into();
    }
    if method == Method::POST {
        if path == "/api/digitize" && body.len() > PHOTO_BODY {
            return Reply::error(413, "Photo exceeds 30 MB").into();
        }
        if let Some(reply) = cutting_route(path, body) {
            return reply
                .unwrap_or_else(|e| Reply::error(400, &format!("{e:#}")))
                .into();
        }
    }
    match (method.as_str(), path) {
        ("POST", "/api/import") => {
            match params.get("format").copied().unwrap_or("dxf") {
                "dxf" => {}
                "plt" => {
                    return match beta_marker_api::import_plt(body, params.get("width").copied()) {
                        Ok(output) => Reply::from_output(output).into(),
                        Err(error) => Reply::error(400, &error).into(),
                    };
                }
                _ => return Reply::error(400, "Import format must be dxf or plt").into(),
            }
            let units = match params.get("units").copied().unwrap_or("auto") {
                "auto" => Units::Auto,
                "mm" => Units::Mm,
                "cm" => Units::Cm,
                "inch" => Units::Inch,
                _ => return Reply::error(400, "Units must be auto, mm, cm or inch").into(),
            };
            // Matches ImportOptions::default and WASM: left/right pairs unless pairs=false.
            let pairs = match params.get("pairs").copied().unwrap_or("true") {
                "true" => true,
                "false" => false,
                _ => return Reply::error(400, "Pairs must be true or false").into(),
            };
            let rules = match beta_marker_dxf::rules_bytes(params.get("rules_bytes").copied()) {
                Ok(rules) => rules,
                Err(error) => return Reply::error(400, &error).into(),
            };
            // The importer splits an even Quantity N into N/2 normal + N/2 mirrored copies.
            // With rules_bytes=N the body is a .RUL file followed by the base-size DXF.
            match beta_marker_dxf::import_dxf_body(body, &ImportOptions { units, pairs }, rules) {
                Ok(report) => Reply::json(json!({"report":report})).into(),
                Err(error) => Reply {
                    status: 400,
                    ..Reply::json(json!({
                        "error": beta_marker_dxf::plain_error(&error, body.len()),
                        "detail": format!("{error:#}"),
                    }))
                }
                .into(),
            }
        }
        ("POST", "/api/nest") => match parse::<NestRequest>(body) {
            Ok(input) => {
                if let Err(error) = input.options.metadata() {
                    return Reply::error(400, &error.to_string()).into();
                }

                if let Err(error) = ensure_counts(&input.job) {
                    return error.into();
                }
                if !input.options.time_limit_s.is_finite() || input.options.time_limit_s <= 0.0 {
                    return Reply::error(400, "Time limit must be positive and finite").into();
                }
                if input.options.workers == Some(0) {
                    return Reply::error(400, "Workers must be greater than zero").into();
                }
                let issues = beta_marker_core::check_job(&input.job);
                if !issues.is_empty() {
                    return Reply::error(
                        400,
                        &issues
                            .iter()
                            .map(|issue| issue.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; "),
                    )
                    .into();
                }
                Route::Nest(Box::new(input))
            }
            Err(error) => error.into(),
        },
        ("POST", "/api/plan") => match parse::<PlanRequest>(body) {
            Ok(input) => {
                if let Err(error) = beta_marker_api::check_plan(&input) {
                    return Reply::error(400, &error).into();
                }
                Route::Plan(Box::new(input))
            }
            Err(error) => error.into(),
        },
        ("POST", "/api/validate") => match parse::<MarkerRequest>(body) {
            Ok(input) => match ensure_counts(&input.job) {
                Ok(()) => Reply::json(beta_marker_core::validate(&input.job, &input.result)).into(),
                Err(error) => error.into(),
            },
            Err(error) => error.into(),
        },
        ("POST", "/api/export") => {
            let input = match parse::<ExportRequest>(body) {
                Ok(input) => input,
                Err(error) => return error.into(),
            };
            if let Err(error) = ensure_counts(&input.job) {
                return error.into();
            }
            let format = params.get("format").copied().unwrap_or("svg");
            match beta_marker_export::export(format, &input.job, &input.result, &input.options) {
                Ok((bytes, mime, extension)) => {
                    let mut reply = Reply::bytes(mime, bytes);
                    reply.extension = Some(extension);
                    reply.into()
                }
                Err(error) => Reply::error(400, &format!("{error:#}")).into(),
            }
        }
        ("GET", _) if !path.starts_with("/api/") => match static_path(root, path) {
            Some(file) => match std::fs::read(&file) {
                Ok(bytes) => {
                    let bytes = mark_server_page(&file, bytes);
                    let stamp = std::fs::metadata(&file)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| d.as_nanos());
                    Reply {
                        // Vite names files under assets/ by their content: a browser may keep
                        // them. Every other file (index.html, sw.js) is checked each time.
                        headers: Some(Box::new(Headers(Vec::new(), Some(file.clone())))),
                        cache: Some(if static_delivery::immutable(path) {
                            "public, max-age=31536000, immutable"
                        } else {
                            "no-cache"
                        }),
                        cache_key: Some(
                            format!(
                                "static:{}:{}:{stamp}:{}",
                                file.display(),
                                bytes.len(),
                                static_delivery::etag(&bytes, "identity")
                            )
                            .into_boxed_str(),
                        ),
                        ..Reply::bytes(mime(&file), bytes)
                    }
                    .into()
                }
                Err(error) => Reply::error(500, &error.to_string()).into(),
            },
            None => Reply::error(404, "File not found or path is not allowed").into(),
        },
        _ => Reply::error(404, "Unknown route").into(),
    }
}

#[cfg(test)]
fn read_body(
    reader: &mut impl Read,
    length: Option<usize>,
    limit: usize,
) -> Result<Vec<u8>, Reply> {
    if length.is_some_and(|length| length > limit) {
        return Err(Reply::error(
            413,
            &format!("Request body exceeds {} MB", limit / 1024 / 1024),
        ));
    }
    let mut body = Vec::new();
    reader
        .take((limit + 1) as u64)
        .read_to_end(&mut body)
        .map_err(|error| Reply::error(400, &error.to_string()))?;
    if body.len() > limit {
        return Err(Reply::error(
            413,
            &format!("Request body exceeds {} MB", limit / 1024 / 1024),
        ));
    }
    Ok(body)
}

/// Requests that compute (nesting, plans, exports) at the same time. One request per connection
// avoids retaining or draining a rejected body.
const COMPUTE_SLOTS: usize = 8;
const MAX_HEADERS: usize = 64;
const MAX_HEADER_BYTES: usize = 16 * 1024;

/// Connection limits (C15-02): many people at once; idle and slow clients are closed in a few
/// seconds; no single computer can take every place.
#[derive(Clone, Copy, Debug)]
struct ConnLimits {
    /// Open connections in all, and from one computer (IP address).
    sockets: usize,
    sockets_per_address: usize,
    /// Requests read or answered at the same time, in all and from one computer. More wait
    /// their turn.
    active: usize,
    active_per_address: usize,
    /// A connection that sends nothing in this time is closed. It holds no request place.
    first_byte: Duration,
    /// How long a request waits for a place before "the server is busy" (503).
    queue_wait: Duration,
}
impl Default for ConnLimits {
    fn default() -> Self {
        Self {
            sockets: 4096,
            sockets_per_address: 256,
            active: 256,
            active_per_address: 32,
            first_byte: Duration::from_secs(3),
            queue_wait: Duration::from_secs(10),
        }
    }
}

struct AddressSlots {
    sockets: usize,
    active: Arc<Semaphore>,
}
/// Who may open a connection and who may be answered now.
struct Gate {
    limits: ConnLimits,
    /// `--trust-proxy`: connections from this computer are a reverse proxy that carries many
    /// people, so they have no per-address limit.
    trust_proxy: bool,
    active: Arc<Semaphore>,
    open: Mutex<(usize, std::collections::HashMap<IpAddr, AddressSlots>)>,
}
/// One open connection's place, given back when the connection closes.
struct Ticket {
    gate: Arc<Gate>,
    address: IpAddr,
    own: Option<Arc<Semaphore>>,
}
impl Drop for Ticket {
    fn drop(&mut self) {
        let mut open = self.gate.open.lock().unwrap_or_else(|e| e.into_inner());
        open.0 = open.0.saturating_sub(1);
        if let Some(slots) = open.1.get_mut(&self.address) {
            slots.sockets = slots.sockets.saturating_sub(1);
            if slots.sockets == 0 {
                open.1.remove(&self.address);
            }
        }
    }
}
#[derive(Debug, PartialEq)]
enum Refusal {
    Full,
    Address,
}
fn is_loopback_ip(ip: IpAddr) -> bool {
    ip.is_loopback()
        || matches!(ip, IpAddr::V6(v6) if v6.to_ipv4_mapped().is_some_and(|v4| v4.is_loopback()))
}
impl Gate {
    fn new(limits: ConnLimits, trust_proxy: bool) -> Arc<Self> {
        Arc::new(Self {
            limits,
            trust_proxy,
            active: Arc::new(Semaphore::new(limits.active)),
            open: Mutex::new((0, std::collections::HashMap::new())),
        })
    }
    fn admit(self: &Arc<Self>, address: IpAddr) -> Result<Ticket, Refusal> {
        let mut open = self.open.lock().unwrap_or_else(|e| e.into_inner());
        if open.0 >= self.limits.sockets {
            return Err(Refusal::Full);
        }
        let exempt = self.trust_proxy && is_loopback_ip(address);
        let per = self.limits.active_per_address;
        let slots = open.1.entry(address).or_insert_with(|| AddressSlots {
            sockets: 0,
            active: Arc::new(Semaphore::new(per)),
        });
        if !exempt && slots.sockets >= self.limits.sockets_per_address {
            return Err(Refusal::Address);
        }
        slots.sockets += 1;
        let own = (!exempt).then(|| Arc::clone(&slots.active));
        open.0 += 1;
        Ok(Ticket {
            gate: Arc::clone(self),
            address,
            own,
        })
    }
}
/// A whole 503 answer, written without waiting (the connection is refused at once).
fn refusal_bytes(message: &str) -> Vec<u8> {
    let body = json!({ "error": message }).to_string();
    format!(
        "HTTP/1.1 503 Service Unavailable\r\ncontent-type: application/json; charset=utf-8\r\nretry-after: 2\r\ncache-control: no-store\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
        body.len()
    )
    .into_bytes()
}

#[derive(Clone, Copy)]
struct HttpLimits {
    max_body: usize,
    max_photo: usize,
    header_time: Duration,
    body_time: Duration,
    write_idle: Duration,
}
impl Default for HttpLimits {
    fn default() -> Self {
        Self {
            max_body: MAX_BODY,
            max_photo: PHOTO_BODY,
            // After the first byte, the whole header must arrive in 5 s (slow senders).
            header_time: Duration::from_secs(5),
            body_time: Duration::from_secs(30),
            write_idle: Duration::from_secs(30),
        }
    }
}
/// Bound a stalled response writer without timing out a running nesting job.
struct WriteTimeoutIo<T> {
    inner: T,
    idle: Duration,
    deadline: Option<Pin<Box<Sleep>>>,
}
impl<T> WriteTimeoutIo<T> {
    fn new(inner: T, idle: Duration) -> Self {
        Self {
            inner,
            idle,
            deadline: None,
        }
    }
    fn check_write<U>(
        &mut self,
        cx: &mut TaskContext<'_>,
        result: Poll<io::Result<U>>,
    ) -> Poll<io::Result<U>> {
        match result {
            Poll::Ready(result) => {
                self.deadline = None;
                Poll::Ready(result)
            }
            Poll::Pending => {
                let deadline = self
                    .deadline
                    .get_or_insert_with(|| Box::pin(tokio::time::sleep(self.idle)));
                if deadline.as_mut().poll(cx).is_ready() {
                    Poll::Ready(Err(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "HTTP response write timed out",
                    )))
                } else {
                    Poll::Pending
                }
            }
        }
    }
}
impl<T: AsyncRead + Unpin> AsyncRead for WriteTimeoutIo<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for WriteTimeoutIo<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        let result = Pin::new(&mut self.inner).poll_write(cx, buf);
        self.check_write(cx, result)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.inner).poll_flush(cx);
        self.check_write(cx, result)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        let result = Pin::new(&mut self.inner).poll_shutdown(cx);
        self.check_write(cx, result)
    }
}

struct ServiceState {
    cancel_epoch: AtomicU64,
    root: PathBuf,
    token: Option<String>,
    busy: Arc<AtomicBool>,
    progress: Arc<Mutex<SearchStatus>>,
    compute_slots: Arc<Semaphore>,
    limits: HttpLimits,
    policy: OriginPolicy,
    /// `--trust-proxy` (see [`client_info`]).
    trust_proxy: bool,
    gz: GzCache,
    /// Sign-ins, setup and password changes in progress (each hashes a password). More wait
    /// here, without a worker thread, so they never hold up the other routes (C15-02).
    sign_ins: Arc<Semaphore>,
}
/// Password requests (sign-in, setup, own password, users) handled at the same time.
const SIGN_IN_SLOTS: usize = 4;
/// How long a sign-in waits for its turn before "many people are signing in".
const SIGN_IN_WAIT: Duration = Duration::from_secs(30);

fn body_limit(url: &str, limits: HttpLimits) -> usize {
    if url.split('?').next() == Some("/api/digitize") {
        limits.max_photo
    } else {
        limits.max_body
    }
}

async fn bounded_body(
    request: Request<Incoming>,
    token: Option<&str>,
    limits: HttpLimits,
) -> Result<Bytes, Reply> {
    let url = request
        .uri()
        .path_and_query()
        .map_or("/", |value| value.as_str());
    check_access(url, request.headers(), token)?;
    let limit = body_limit(request.uri().path(), limits);
    if let Some(length) = request.headers().get(hyper::header::CONTENT_LENGTH) {
        let length = length
            .to_str()
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or_else(|| Reply::error(400, "Invalid Content-Length"))?;
        if length > limit as u64 {
            return Err(Reply::error(
                413,
                &format!("Request body exceeds {} MB", limit / 1024 / 1024),
            ));
        }
    }
    // Limited also checks chunked/unknown-length DATA frames. No unbounded collect.
    match timeout(
        limits.body_time,
        Limited::new(request.into_body(), limit).collect(),
    )
    .await
    {
        Err(_) => Err(Reply::error(408, "Request body upload timed out")),
        Ok(Err(error)) if error.is::<LengthLimitError>() => Err(Reply::error(
            413,
            &format!("Request body exceeds {} MB", limit / 1024 / 1024),
        )),
        Ok(Err(_)) => Err(Reply::error(400, "Could not read request body")),
        Ok(Ok(body)) => Ok(body.to_bytes()),
    }
}

fn dispatch(method: Method, url: String, body: Bytes, state: &ServiceState) -> Reply {
    let epoch = state.cancel_epoch.load(Ordering::Acquire);
    dispatch_at(method, url, body, state, epoch)
}

fn dispatch_at(
    method: Method,
    url: String,
    body: Bytes,
    state: &ServiceState,
    epoch: u64,
) -> Reply {
    if method == Method::POST
        && url.split('?').next() == Some("/api/nest")
        && state.cancel_epoch.load(Ordering::Acquire) != epoch
    {
        return Reply::error(
            499,
            "Nesting cancelled before a complete marker was available.",
        );
    }
    let work = match route(&method, &url, &body, &state.root) {
        Route::Reply(reply) => return reply,
        Route::Cancel => {
            let status = state.progress.lock().unwrap_or_else(|e| e.into_inner());
            if status.running && !status.cancellable {
                return Reply::error(409, "No nesting search is running");
            }
            state.cancel_epoch.fetch_add(1, Ordering::AcqRel);
            if status.running {
                status.cancel.store(true, Ordering::Relaxed);
            }
            return status.reply();
        }
        Route::Status => {
            return state
                .progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reply();
        }
        work => work,
    };
    let Some(_permit) = NestPermit::acquire(&state.busy) else {
        return Reply::error(409, "A nesting or planning job is already running");
    };
    let mut initial_status = state.progress.lock().unwrap_or_else(|e| e.into_inner());
    if matches!(&work, Route::Nest(_)) && state.cancel_epoch.load(Ordering::Acquire) != epoch {
        return Reply::error(
            499,
            "Nesting cancelled before a complete marker was available.",
        );
    }
    *initial_status = SearchStatus {
        started: Some(Instant::now()),
        running: true,
        cancellable: matches!(&work, Route::Nest(_)),
        ..Default::default()
    };
    drop(initial_status);
    let reply = match std::panic::catch_unwind(|| match work {
        Route::Nest(input) => {
            let cancel = Arc::clone(
                &state
                    .progress
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .cancel,
            );
            let mut on_progress = |p: beta_marker_nest::NestProgress| {
                let mut status = state.progress.lock().unwrap_or_else(|e| e.into_inner());
                status.length = Some(p.length);
                status.efficiency = Some(p.result.efficiency);
                status.result = Some(p.result);
                status.last_layout = Some(Instant::now());
            };
            let result = beta_marker_nest::production::nest_with_engine(
                &input.job,
                &input.options,
                &cancel,
                &mut on_progress,
                |job, options, tuning, callback| {
                    if input.adaptive {
                        anyhow::ensure!(
                            !beta_marker_match::needs_rules(job),
                            "Strategy comparison does not support matching rules"
                        );
                        beta_marker_nest::nest_adaptive_with_progress(job, options, callback)
                    } else if beta_marker_match::needs_rules(job) {
                        beta_marker_match::nest_with_rules_and_progress(job, options, callback)
                    } else {
                        beta_marker_nest::production::tuned(job, options, tuning, callback)
                    }
                },
            )?;
            let mut status = state.progress.lock().unwrap_or_else(|e| e.into_inner());
            status.length = Some(result.length);
            status.efficiency = Some(result.efficiency);
            status.result = Some(result.clone());
            Ok::<Reply, anyhow::Error>(Reply::json(result))
        }
        Route::Plan(input) => {
            beta_marker_api::plan(&input, &mut beta_marker_plan::checked_nest, |_| Ok(()))
                .map(Reply::json)
        }
        _ => unreachable!("only work routes reach the worker"),
    }) {
        Ok(Ok(reply)) => reply,
        Ok(Err(error)) => {
            let stopped = state
                .progress
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .cancel
                .load(Ordering::Relaxed);
            Reply::error(if stopped { 499 } else { 500 }, &error.to_string())
        }
        Err(_) => Reply::error(500, "Nesting worker failed"),
    };
    let mut status = state.progress.lock().unwrap_or_else(|e| e.into_inner());
    status.elapsed_s = status.started.map_or(0.0, |t| t.elapsed().as_secs_f64());
    status.running = false;
    reply
}

/// Who sent a request: the computer for the sign-in limits, HTTPS through a trusted proxy, and
/// the app's own header.
struct Client {
    address: String,
    secure: bool,
    app_header: bool,
}
fn client_info(state: &ServiceState, peer: Option<IpAddr>, headers: &HeaderMap) -> Client {
    let mut address = peer.map(|p| p.to_string()).unwrap_or_default();
    let mut secure = false;
    if state.trust_proxy && peer.is_some_and(is_loopback_ip) {
        // The proxy appends the address it saw last; earlier entries can be typed by anyone.
        if let Some(ip) = header_text(headers, "x-forwarded-for")
            .ok()
            .flatten()
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
        {
            address = ip.to_string();
        }
        secure = header_text(headers, "x-forwarded-proto")
            .ok()
            .flatten()
            .is_some_and(|v| v.trim().eq_ignore_ascii_case("https"));
    }
    Client {
        address,
        secure,
        app_header: headers.contains_key("x-beta-request"),
    }
}

/// Compressed answers (C15-04): one copy per cache key (the project of one revision, an app file).
#[derive(Default)]
struct GzCache {
    entries: Mutex<std::collections::VecDeque<(String, Arc<std::sync::OnceLock<Bytes>>)>>,
}
const GZ_ENTRIES: usize = 48;
impl GzCache {
    fn slot(&self, key: &str) -> Arc<std::sync::OnceLock<Bytes>> {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, slot)) = entries.iter().find(|(k, _)| k == key) {
            return Arc::clone(slot);
        }
        let slot = Arc::new(std::sync::OnceLock::new());
        entries.push_back((key.to_owned(), Arc::clone(&slot)));
        while entries.len() > GZ_ENTRIES {
            entries.pop_front();
        }
        slot
    }
}
fn compressible(mime: &str) -> bool {
    mime.starts_with("text/")
        || mime.starts_with("application/json")
        || mime == "application/wasm"
        || mime.starts_with("image/svg")
}
fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get_all("accept-encoding")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|h| h.split(','))
        .any(|part| {
            let mut bits = part.split(';');
            bits.next()
                .is_some_and(|e| e.trim().eq_ignore_ascii_case("gzip"))
                && !bits.any(|q| q.trim().replace(' ', "") == "q=0")
        })
}
fn gzip(bytes: &[u8]) -> Bytes {
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write as _;
    // Big job databases compress fast; app files compress well (they are kept).
    let level = if bytes.len() > 4 * 1024 * 1024 { 1 } else { 6 };
    let mut encoder = GzEncoder::new(Vec::with_capacity(bytes.len() / 4), Compression::new(level));
    let _ = encoder.write_all(bytes);
    Bytes::from(encoder.finish().unwrap_or_default())
}
/// The response, gzip-compressed when the client accepts it and it is worth it.
async fn finish(reply: Reply, gzip_ok: bool, state: &Arc<ServiceState>) -> Response<Full<Bytes>> {
    if !gzip_ok || reply.status != 200 || reply.body.len() < 1024 || !compressible(reply.mime) {
        return reply.response();
    }
    let compressed = match reply.cache_key.clone() {
        Some(key) => {
            let slot = state.gz.slot(&key);
            if let Some(done) = slot.get() {
                done.clone()
            } else {
                let body = Bytes::from(reply.body.clone());
                tokio::task::spawn_blocking(move || slot.get_or_init(|| gzip(&body)).clone())
                    .await
                    .unwrap_or_default()
            }
        }
        None if reply.body.len() > 256 * 1024 => {
            let body = Bytes::from(reply.body.clone());
            tokio::task::spawn_blocking(move || gzip(&body))
                .await
                .unwrap_or_default()
        }
        None => gzip(&reply.body),
    };
    if compressed.is_empty() {
        return reply.response();
    }
    reply.response_with(Some(compressed))
}

/// The ERP route's answer for a user who is not an admin: without the audit log (C15-13).
fn without_audit(body: &[u8]) -> Option<Vec<u8>> {
    let mut v: serde_json::Value = serde_json::from_slice(body).ok()?;
    *v.get_mut("project")?.get_mut("audit")? = json!([]);
    serde_json::to_vec(&v).ok()
}

async fn finish_static(
    mut reply: Reply,
    gzip_ok: bool,
    preferences: static_delivery::Preferences,
    conditional: Option<&str>,
    state: &Arc<ServiceState>,
) -> Response<Full<Bytes>> {
    if let Some(file) = reply.headers.as_ref().and_then(|h| h.1.as_ref()) {
        let packed = preferences.select(file);
        let encoding = packed.as_ref().map_or(
            if preferences.gzip() && reply.body.len() >= 1024 && compressible(reply.mime) {
                "gzip"
            } else {
                "identity"
            },
            |x| x.1,
        );
        let tag = static_delivery::etag(&reply.body, encoding);
        let unchanged = static_delivery::unchanged(conditional, &tag);
        let mut headers = reply.headers.take().map_or_else(Vec::new, |h| h.0);
        headers.extend([("etag", tag), ("vary", "Accept-Encoding".into())]);
        reply.headers = Some(Box::new(Headers(headers, None)));
        if unchanged {
            reply.status = 304;
            reply.body.clear();
            return reply.response();
        }
        if let Some((body, encoding)) = packed {
            let mut response = reply.response_with(Some(body));
            response
                .headers_mut()
                .insert("content-encoding", HeaderValue::from_static(encoding));
            return response;
        }
        return finish(reply, preferences.gzip(), state).await;
    }
    finish(reply, gzip_ok, state).await
}

async fn handle(
    request: Request<Incoming>,
    state: Arc<ServiceState>,
    peer: Option<IpAddr>,
) -> Result<Response<Full<Bytes>>, Infallible> {
    let method = request.method().clone();
    let url = request
        .uri()
        .path_and_query()
        .map_or("/", |value| value.as_str())
        .to_owned();
    let epoch = state.cancel_epoch.load(Ordering::Acquire);
    if method == Method::OPTIONS && is_api(&url) {
        return Ok(state.policy.preflight(request.headers()));
    }
    if let Err(reply) = state.policy.check(&method, &url, request.headers()) {
        return Ok(reply.response());
    }
    let cors = state.policy.cors_origin(request.headers());
    let gzip_ok = accepts_gzip(request.headers());
    let static_preferences = static_delivery::Preferences::new(request.headers());
    let conditional = request
        .headers()
        .get("if-none-match")
        .and_then(|h| h.to_str().ok())
        .map(str::to_owned);
    let client = client_info(&state, peer, request.headers());
    let reply = handle_checked(request, method, url, epoch, Arc::clone(&state), client).await;
    let mut response = finish_static(
        reply,
        gzip_ok,
        static_preferences,
        conditional.as_deref(),
        &state,
    )
    .await;
    if let Some(origin) = cors.and_then(|origin| HeaderValue::from_str(&origin).ok()) {
        response
            .headers_mut()
            .insert("access-control-allow-origin", origin);
        response
            .headers_mut()
            .insert("vary", HeaderValue::from_static("Origin"));
    }
    Ok(response)
}

async fn handle_checked(
    request: Request<Incoming>,
    method: Method,
    url: String,
    epoch: u64,
    state: Arc<ServiceState>,
    client: Client,
) -> Reply {
    if let Err(reply) = check_access(&url, request.headers(), state.token.as_deref()) {
        return reply;
    }
    // The app's shared job database routes (C14-01): sign-in, session, project, changes,
    // commands, request status, own password, users.
    let path_only = url.split('?').next().unwrap_or("/").to_owned();
    if beta_marker_api::APP_ROUTES.contains(&path_only.as_str()) {
        let supplied = match bearer(request.headers()) {
            Ok(b) => b,
            Err(reply) => return reply,
        };
        let cookie = cookie_token(request.headers());
        let body = match bounded_body(request, state.token.as_deref(), state.limits).await {
            Ok(body) => body,
            Err(reply) => return reply,
        };
        let query = url
            .split_once('?')
            .map(|(_, q)| q.to_owned())
            .unwrap_or_default();
        let token = state.token.clone();
        let hashing = matches!(
            path_only.as_str(),
            "/api/jobdb/sign-in" | "/api/jobdb/setup" | "/api/jobdb/password"
        ) || (method == Method::POST && path_only == "/api/jobdb/users");
        let quick = method == Method::GET
            && matches!(
                path_only.as_str(),
                "/api/jobdb/revision" | "/api/jobdb/session"
            );
        let method = method.as_str().to_owned();
        let call = move || {
            beta_marker_api::jobdb_app_request(&beta_marker_api::AppRequest {
                method: &method,
                path: &path_only,
                query: &query,
                body: &body,
                bearer: supplied.as_deref(),
                cookie: cookie.as_deref(),
                app_header: client.app_header,
                shared_token: token.as_deref(),
                address: &client.address,
                secure: client.secure,
            })
            .map(|app| Reply {
                status: app.status,
                body: app.body,
                cookie: app.set_cookie.map(String::into_boxed_str),
                cache_key: app.cache_key.map(String::into_boxed_str),
                headers: (!app.headers.is_empty()).then(|| Box::new(Headers(app.headers, None))),
                ..Reply::bytes("application/json; charset=utf-8", Vec::new())
            })
            .unwrap_or_else(|| Reply::error(404, "Unknown job database route"))
        };
        // Polling (revision, session) answers at once from the cached project, also while every
        // worker thread is busy; the other routes run on a worker thread.
        if quick {
            return call();
        }
        let _turn = if hashing {
            match timeout(SIGN_IN_WAIT, Arc::clone(&state.sign_ins).acquire_owned()).await {
                Ok(Ok(permit)) => Some(permit),
                _ => {
                    return Reply::error(
                        503,
                        "Many people are signing in at the same moment. Try again in a few seconds.",
                    );
                }
            }
        } else {
            None
        };
        return tokio::task::spawn_blocking(call)
            .await
            .unwrap_or_else(|_| Reply::error(500, "Request worker failed"));
    }
    let job_user = if url.split('?').next() == Some("/api/jobdb/request") {
        let token = match bearer(request.headers()) {
            Ok(b) => b
                .or_else(|| cookie_token(request.headers()))
                .unwrap_or_default(),
            Err(reply) => return reply,
        };
        match beta_marker_api::jobdb_user(&token) {
            Ok(u) => u,
            Err(_) => return Reply::error(401, "Invalid user token"),
        }
    } else {
        None
    };
    if (method == Method::POST && url.split('?').next() == Some("/api/nest/cancel"))
        || (method == Method::GET && url.split('?').next() == Some("/api/nest/status"))
    {
        return match bounded_body(request, state.token.as_deref(), state.limits).await {
            Ok(body) => dispatch(method, url, body, &state),
            Err(reply) => reply,
        };
    }
    // App files and the health check read a file or answer at once: they never wait for, or
    // take, a compute slot (C15-02: with eight slots, thirty browsers loading the app at once got
    // "busy" for most files).
    let path = url.split('?').next().unwrap_or("/");
    if method == Method::GET && (!is_api(path) || path == "/api/health") {
        return match bounded_body(request, state.token.as_deref(), state.limits).await {
            Err(reply) => reply,
            Ok(body) => {
                tokio::task::spawn_blocking(move || dispatch_at(method, url, body, &state, epoch))
                    .await
                    .unwrap_or_else(|_| Reply::error(500, "Request worker failed"))
            }
        };
    }
    let Ok(permit) = Arc::clone(&state.compute_slots).try_acquire_owned() else {
        return Reply::error(503, "HTTP compute capacity is busy; try again later");
    };
    let strip_audit = job_user.as_ref().is_some_and(|u| u.role.label() != "Admin");
    match bounded_body(request, state.token.as_deref(), state.limits).await {
        Err(reply) => reply,
        Ok(body) => {
            let body = if let Some(user) = job_user {
                match beta_marker_api::jobdb_authorized(&body, &user) {
                    Ok(body) => Bytes::from(body),
                    Err(e) => return Reply::error(403, &format!("{e:#}")),
                }
            } else {
                body
            };
            let mut reply = match tokio::task::spawn_blocking(move || {
                // Keep capacity reserved even if the client disconnects during computation.
                let _permit = permit;
                dispatch_at(method, url, body, &state, epoch)
            })
            .await
            {
                Ok(reply) => reply,
                Err(_) => Reply::error(500, "Request worker failed"),
            };
            if strip_audit
                && reply.status == 200
                && let Some(body) = without_audit(&reply.body)
            {
                reply.body = body;
            }
            reply
        }
    }
}

/// Replay a bounded header prefix to Hyper after the length/authentication gate.
struct PrefixedIo<T> {
    inner: T,
    prefix: Bytes,
}
impl<T: AsyncRead + Unpin> AsyncRead for PrefixedIo<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        if !self.prefix.is_empty() {
            let count = buf.remaining().min(self.prefix.len());
            buf.put_slice(&self.prefix.split_to(count));
            return Poll::Ready(Ok(()));
        }
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}
impl<T: AsyncWrite + Unpin> AsyncWrite for PrefixedIo<T> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.inner).poll_write(cx, buf)
    }
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_flush(cx)
    }
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

fn check_header_prefix(bytes: &[u8], state: &ServiceState) -> Result<(), Reply> {
    let mut parsed_headers = [httparse::EMPTY_HEADER; MAX_HEADERS];
    let mut parsed = httparse::Request::new(&mut parsed_headers);
    match parsed.parse(bytes) {
        Ok(httparse::Status::Complete(_)) => {}
        Err(httparse::Error::TooManyHeaders) => {
            return Err(Reply::error(431, "Too many request headers"));
        }
        _ => return Err(Reply::error(400, "Invalid HTTP request headers")),
    }
    let uri: hyper::Uri = parsed
        .path
        .unwrap_or("/")
        .parse()
        .map_err(|_| Reply::error(400, "Invalid request URI"))?;
    let url = uri.path_and_query().map_or("/", |value| value.as_str());
    let method = Method::from_bytes(parsed.method.unwrap_or("GET").as_bytes())
        .map_err(|_| Reply::error(400, "Invalid request method"))?;
    let mut headers = HeaderMap::new();
    for header in parsed.headers.iter() {
        let name = HeaderName::from_bytes(header.name.as_bytes())
            .map_err(|_| Reply::error(400, "Invalid header name"))?;
        let value = HeaderValue::from_bytes(header.value)
            .map_err(|_| Reply::error(400, "Invalid header value"))?;
        headers.append(name, value);
    }
    // Preflights are answered by the handler; every other API request is checked before its body.
    if method != Method::OPTIONS {
        state.policy.check(&method, url, &headers)?;
        check_access(url, &headers, state.token.as_deref())?;
    }
    let mut lengths = headers.get_all(hyper::header::CONTENT_LENGTH).iter();
    if let Some(value) = lengths.next() {
        if lengths.next().is_some() || headers.contains_key(hyper::header::TRANSFER_ENCODING) {
            return Err(Reply::error(400, "Ambiguous request body framing"));
        }
        let text = value
            .to_str()
            .map_err(|_| Reply::error(400, "Invalid Content-Length"))?
            .trim();
        if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(Reply::error(400, "Invalid Content-Length"));
        }
        let length = text
            .parse::<u64>()
            .map_err(|_| Reply::error(400, "Unparseable Content-Length"))?;
        let limit = body_limit(url, state.limits);
        if length > limit as u64 {
            return Err(Reply::error(
                413,
                &format!("Request body exceeds {} MB", limit / 1024 / 1024),
            ));
        }
    }
    Ok(())
}

async fn header_prefix(
    stream: &mut (impl AsyncRead + Unpin),
    state: &ServiceState,
) -> Result<Bytes, Reply> {
    let read = async {
        let mut bytes = Vec::with_capacity(MAX_HEADER_BYTES);
        loop {
            if bytes.len() == MAX_HEADER_BYTES {
                return Err(Reply::error(431, "Request headers exceed 16 KiB"));
            }
            let mut chunk = [0; 1024];
            let available = chunk.len().min(MAX_HEADER_BYTES - bytes.len());
            let count = stream
                .read(&mut chunk[..available])
                .await
                .map_err(|_| Reply::error(400, "Could not read HTTP headers"))?;
            if count == 0 {
                return Err(Reply::error(400, "Incomplete HTTP headers"));
            }
            bytes.extend_from_slice(&chunk[..count]);
            if let Some(end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                check_header_prefix(&bytes[..end + 4], state)?;
                // Incidental bytes after the headers are bounded by this same 16 KiB buffer.
                return Ok(Bytes::from(bytes));
            }
        }
    };
    timeout(state.limits.header_time, read)
        .await
        .unwrap_or_else(|_| Err(Reply::error(408, "Request headers timed out")))
}

async fn early_reply(stream: &mut (impl AsyncWrite + Unpin), reply: Reply) -> io::Result<()> {
    let (parts, body) = reply.response().into_parts();
    let body = body
        .collect()
        .await
        .unwrap_or_else(|never| match never {})
        .to_bytes();
    let mut headers = format!(
        "HTTP/1.1 {} {}\r\n",
        parts.status.as_u16(),
        parts.status.canonical_reason().unwrap_or("Error")
    );
    for (name, value) in &parts.headers {
        if let Ok(value) = value.to_str() {
            headers.push_str(&format!("{name}: {value}\r\n"));
        }
    }
    headers.push_str(&format!("content-length: {}\r\n\r\n", body.len()));
    stream.write_all(headers.as_bytes()).await?;
    stream.write_all(&body).await?;
    stream.shutdown().await
}

async fn connection(stream: TcpStream, state: Arc<ServiceState>) -> anyhow::Result<()> {
    let peer = stream.peer_addr().ok().map(|a| a.ip());
    let mut stream = WriteTimeoutIo::new(stream, state.limits.write_idle);
    let prefix = match header_prefix(&mut stream, &state).await {
        Ok(prefix) => prefix,
        Err(reply) => {
            early_reply(&mut stream, reply).await?;
            return Ok(());
        }
    };
    let io = TokioIo::new(PrefixedIo {
        inner: stream,
        prefix,
    });
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .keep_alive(false)
        .max_headers(MAX_HEADERS)
        .max_header_size(MAX_HEADER_BYTES)
        .max_buf_size(MAX_HEADER_BYTES)
        .header_read_timeout(state.limits.header_time);
    http.serve_connection(
        io,
        service_fn(move |request| handle(request, Arc::clone(&state), peer)),
    )
    .await?;
    Ok(())
}

/// One accepted connection: wait for its first byte (an idle connection holds no request
/// place and is closed after `first_byte`), then for a place (per computer first, then in all,
/// in turn), then serve it.
async fn serve_socket(
    stream: TcpStream,
    ticket: Ticket,
    state: Arc<ServiceState>,
) -> anyhow::Result<()> {
    let limits = ticket.gate.limits;
    let mut probe = [0u8; 1];
    match timeout(limits.first_byte, stream.peek(&mut probe)).await {
        Ok(Ok(n)) if n > 0 => {}
        _ => return Ok(()),
    }
    let gate = Arc::clone(&ticket.gate);
    let own = ticket.own.clone();
    let places = timeout(limits.queue_wait, async move {
        let own = match own {
            Some(s) => Some(s.acquire_owned().await.ok()?),
            None => None,
        };
        let all = Arc::clone(&gate.active).acquire_owned().await.ok()?;
        Some((own, all))
    })
    .await;
    let Ok(Some(_places)) = places else {
        let mut stream = stream;
        let _ = timeout(
            Duration::from_secs(2),
            early_reply(
                &mut stream,
                Reply::error(503, "The server is busy. Try again in a few seconds."),
            ),
        )
        .await;
        return Ok(());
    };
    let result = connection(stream, state).await;
    drop(ticket);
    result
}

async fn accept_loop(
    listener: TcpListener,
    state: Arc<ServiceState>,
    gate: Arc<Gate>,
) -> anyhow::Result<()> {
    // Refused connections get a readable 503: a short task sends it and reads the request away,
    // so the client sees the answer, not a reset. At most this many at once; beyond that the 503
    // is written without waiting and the connection dropped.
    let refusing = Arc::new(Semaphore::new(256));
    loop {
        let (stream, peer) = match listener.accept().await {
            Ok(accepted) => accepted,
            // Too many open files and similar: wait a moment; the server keeps running.
            Err(_) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
                continue;
            }
        };
        let ticket = match gate.admit(peer.ip()) {
            Ok(ticket) => ticket,
            Err(refusal) => {
                // Answer at once without a task or a wait, then close.
                let text = match refusal {
                    Refusal::Full => {
                        "The server has too many connections. Try again in a few seconds."
                    }
                    Refusal::Address => {
                        "Too many connections from this computer. Close some BETA windows or wait a few seconds."
                    }
                };
                let bytes = refusal_bytes(text);
                match Arc::clone(&refusing).try_acquire_owned() {
                    Ok(permit) => {
                        tokio::spawn(async move {
                            let _permit = permit;
                            let mut stream = stream;
                            let _ = timeout(Duration::from_secs(2), async {
                                stream.write_all(&bytes).await?;
                                stream.shutdown().await?;
                                let mut sink = [0u8; 4096];
                                let mut total = 0;
                                while total < MAX_HEADER_BYTES {
                                    let n = stream.read(&mut sink).await?;
                                    if n == 0 {
                                        break;
                                    }
                                    total += n;
                                }
                                Ok::<(), io::Error>(())
                            })
                            .await;
                        });
                    }
                    Err(_) => {
                        let _ = stream.try_write(&bytes);
                    }
                }
                continue;
            }
        };
        let state = Arc::clone(&state);
        tokio::spawn(async move {
            // Malformed, idle and disconnected clients are closed without logging headers or tokens.
            let _ = serve_socket(stream, ticket, state).await;
        });
    }
}

/// Run until stopped, with bounded HTTP transport and background compute workers.
pub fn run(args: Args) -> anyhow::Result<()> {
    let token = access_token(&args)?;
    let users = std::env::var_os("BETA_JOB_USERS").is_some();
    validate_job_file(
        std::env::var_os("BETA_JOB_FILE").is_some(),
        token.is_some(),
        users,
    )?;
    // C14-18: a users file with a bad entry stops the server here, with the entry named.
    let user_lines = beta_marker_api::jobdb_start()?;
    validate_origins(&args.allow_origin)?;
    for host in &args.allow_host {
        anyhow::ensure!(
            split_authority(host).is_some(),
            "--allow-host needs a host name such as cutroom.example.com or 192.0.2.10:7878"
        );
    }
    let policy = OriginPolicy {
        authenticated: token.is_some() || users,
        hosts: args.allow_host.clone(),
        origins: args.allow_origin.clone(),
    };
    let loopback = args.bind.is_loopback()
        || matches!(args.bind, IpAddr::V6(ip) if ip.to_ipv4_mapped().is_some_and(|ip| ip.is_loopback()));
    if !loopback {
        eprintln!(
            "WARNING: BETA Cutting Room is listening beyond this computer. Every API call requires a sign-in or a bearer token. HTTP is not encrypted: put Caddy or nginx in front for HTTPS (see SELF-HOSTING.md) and restrict access with a firewall. Static web assets are public."
        );
    }
    let address = std::net::SocketAddr::new(args.bind, args.port);
    let workers = std::thread::available_parallelism().map_or(2, |n| n.get().clamp(2, 4));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(workers)
        // Job database requests, sign-ins and compression wait on locks or the disk; each has
        // its own limit (one writer, two password hashes, eight compute requests).
        .max_blocking_threads(16)
        .enable_all()
        .build()
        .context("Could not start HTTP runtime")?;
    runtime.block_on(async {
        let listener = TcpListener::bind(address)
            .await
            .context("Could not bind HTTP address")?;
        println!(
            "BETA Cutting Room: http://{} (web: {}; API token: {})",
            listener.local_addr()?,
            args.web_dir.display(),
            if token.is_some() {
                "required"
            } else if users {
                "per-user sign-in"
            } else {
                "not set (loopback only)"
            }
        );
        if args.trust_proxy {
            println!(
                "Behind a reverse proxy: requests from this computer are the proxy (X-Forwarded-For and X-Forwarded-Proto are used)."
            );
        }
        for line in &user_lines {
            println!("{line}");
        }
        let state = Arc::new(ServiceState {
            root: args.web_dir,
            token,
            busy: Arc::new(AtomicBool::new(false)),
            cancel_epoch: AtomicU64::new(0),
            progress: Arc::new(Mutex::new(SearchStatus::default())),
            compute_slots: Arc::new(Semaphore::new(COMPUTE_SLOTS)),
            limits: HttpLimits::default(),
            policy,
            trust_proxy: args.trust_proxy,
            gz: GzCache::default(),
            sign_ins: Arc::new(Semaphore::new(SIGN_IN_SLOTS)),
        });
        accept_loop(
            listener,
            state,
            Gate::new(ConnLimits::default(), args.trust_proxy),
        )
        .await
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn stop_cancels_an_accepted_request_before_dispatch_but_not_later_requests() {
        let state = test_state();
        let old_epoch = state.cancel_epoch.load(Ordering::Acquire);
        assert_eq!(
            dispatch(
                Method::POST,
                "/api/nest/cancel".into(),
                Bytes::new(),
                &state
            )
            .status,
            200
        );
        let stale = dispatch_at(
            Method::POST,
            "/api/nest".into(),
            Bytes::from_static(b"{}"),
            &state,
            old_epoch,
        );
        assert_eq!(stale.status, 499);
        let fresh = dispatch(
            Method::POST,
            "/api/nest".into(),
            Bytes::from_static(b"{}"),
            &state,
        );
        assert_eq!(fresh.status, 400); // It reaches request validation, not stale cancellation.
        assert!(!state.busy.load(Ordering::Acquire));
    }

    #[test]
    fn production_stop_is_available_while_busy_and_retains_status_result() {
        let state = test_state();
        state.busy.store(true, Ordering::Relaxed);
        let result: MarkerResult = serde_json::from_value(json!({
            "format": beta_marker_core::RESULT_FORMAT, "job_name":"stop fixture",
            "width":100,"length":10,"piece_area":100,"efficiency":0.1,"engine":"test",
            "placements":[{"piece_id":"panel","copy":0,"mirrored":false,"rotation_deg":0,"translate":[0,0],"locked":false}],
            "search":{"preset":"production","time_limit_s":120,"cores":2}
        })).unwrap();
        *state.progress.lock().unwrap() = SearchStatus {
            running: true,
            cancellable: true,
            result: Some(result),
            ..Default::default()
        };
        let reply = dispatch(
            Method::POST,
            "/api/nest/cancel".into(),
            Bytes::new(),
            &state,
        );
        assert_eq!(reply.status, 200);
        let body: serde_json::Value = serde_json::from_slice(&reply.body).unwrap();
        assert_eq!(body["cancelled"], true);
        assert_eq!(body["result"]["length"].as_f64(), Some(10.));
        assert_eq!(body["result"]["search"]["cores"], 2);
        assert!(
            state
                .progress
                .lock()
                .unwrap()
                .cancel
                .load(Ordering::Relaxed)
        );
    }

    use super::*;
    const TOKEN: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn serve_cli_defaults_to_loopback_and_parses_explicit_network_options() {
        use clap::Parser;
        #[derive(Parser)]
        struct Options {
            #[command(flatten)]
            serve: Args,
        }
        let defaults = Options::try_parse_from(["serve"]).unwrap().serve;
        assert_eq!(defaults.bind.to_string(), "127.0.0.1");
        assert_eq!(defaults.port, 7878);
        assert!(defaults.token.is_none());
        let explicit =
            Options::try_parse_from(["serve", "--bind", "::1", "--port", "7880", "--token", TOKEN])
                .unwrap()
                .serve;
        assert_eq!(explicit.bind.to_string(), "::1");
        assert_eq!(explicit.port, 7880);
        assert_eq!(explicit.token.as_deref(), Some(TOKEN));
        assert!(Options::try_parse_from(["serve", "--bind", "localhost"]).is_err());
    }

    #[test]
    fn network_binding_requires_a_strong_token_and_loopback_stays_optional() {
        for bind in ["127.0.0.1", "127.1.2.3", "::1", "::ffff:127.0.0.1"] {
            assert!(
                validate_access(bind.parse().unwrap(), None).is_ok(),
                "{bind}"
            );
        }
        for bind in ["0.0.0.0", "192.0.2.1", "::", "::ffff:192.0.2.1"] {
            assert!(
                validate_access(bind.parse().unwrap(), None).is_err(),
                "{bind}"
            );
            assert!(
                validate_access(bind.parse().unwrap(), Some(TOKEN)).is_ok(),
                "{bind}"
            );
        }
        for token in [
            "",
            "short",
            "0123456789abcdef 123456789abcdef0",
            "0123456789abcdef0123456789abcdef\n",
        ] {
            assert!(validate_access("127.0.0.1".parse().unwrap(), Some(token)).is_err());
        }
    }

    #[test]
    fn all_api_paths_require_the_exact_bearer_token() {
        let mut valid = HeaderMap::new();
        valid.insert(
            AUTHORIZATION,
            HeaderValue::from_str(&format!("Bearer {TOKEN}")).unwrap(),
        );
        let empty = HeaderMap::new();
        for url in [
            "/api",
            "/api/health",
            "/api/nest/status?poll=1",
            "/api/nest",
            "/api/unknown",
            "/api/export?format=pdf",
        ] {
            assert!(check_access(url, &empty, None).is_ok());
            assert_eq!(
                check_access(url, &empty, Some(TOKEN)).err().unwrap().status,
                401
            );
            assert!(check_access(url, &valid, Some(TOKEN)).is_ok());
            for value in [
                "Bearer wrong",
                "Basic abc",
                TOKEN,
                &format!("Bearer {TOKEN}extra"),
                &format!("Bearer {}", &TOKEN[..31]),
            ] {
                let mut invalid = HeaderMap::new();
                invalid.insert(AUTHORIZATION, HeaderValue::from_str(value).unwrap());
                assert!(
                    check_access(url, &invalid, Some(TOKEN)).is_err(),
                    "{url}: {value}"
                );
            }
            let mut duplicate = valid.clone();
            duplicate.append(AUTHORIZATION, valid[AUTHORIZATION].clone());
            assert!(check_access(url, &duplicate, Some(TOKEN)).is_err());
        }
        for url in ["/", "/index.html", "/wasm/engine.wasm", "/assets/app.js"] {
            assert!(check_access(url, &empty, Some(TOKEN)).is_ok());
        }
        assert!(
            check_access(
                "/api/health?token=0123456789abcdef0123456789abcdef",
                &empty,
                Some(TOKEN)
            )
            .is_err()
        );
    }

    fn test_state() -> Arc<ServiceState> {
        Arc::new(ServiceState {
            root: PathBuf::from("missing-web-root"),
            token: Some(TOKEN.into()),
            busy: Arc::new(AtomicBool::new(false)),
            cancel_epoch: AtomicU64::new(0),
            progress: Arc::new(Mutex::new(SearchStatus::default())),
            compute_slots: Arc::new(Semaphore::new(COMPUTE_SLOTS)),
            policy: OriginPolicy {
                authenticated: true,
                ..OriginPolicy::default()
            },
            limits: HttpLimits {
                header_time: Duration::from_millis(300),
                body_time: Duration::from_millis(300),
                write_idle: Duration::from_millis(300),
                ..HttpLimits::default()
            },
            trust_proxy: false,
            gz: GzCache::default(),
            sign_ins: Arc::new(Semaphore::new(SIGN_IN_SLOTS)),
        })
    }

    // Serve one real connection, with a hard harness deadline so a regression cannot hang tests.
    fn wire(request: &str) -> String {
        wire_with_state(request, test_state())
    }

    fn wire_with_state(request: &str, state: Arc<ServiceState>) -> String {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        listener.set_nonblocking(true).unwrap();
        let worker = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            runtime.block_on(async {
                timeout(Duration::from_secs(5), async {
                    let listener = TcpListener::from_std(listener).unwrap();
                    let (stream, _) = listener.accept().await.unwrap();
                    let _ = connection(stream, state).await;
                })
                .await
                .expect("bounded wire test");
            });
        });
        let mut client = std::net::TcpStream::connect(address).unwrap();
        client
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        client.write_all(request.as_bytes()).unwrap();
        let mut response = String::new();
        let result = client.read_to_string(&mut response);
        // Some platforms reset a connection after an early response with unread bytes.
        if let Err(error) = result {
            assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
        }
        drop(client);
        worker.join().unwrap();
        response
    }

    #[test]
    fn http_authentication_precedes_body_reads_and_preserves_upload_limits() {
        for (authorization, length, path, expected) in [
            (None, MAX_BODY as u64 + 1, "/api/import", 401),
            (Some(TOKEN), MAX_BODY as u64 + 1, "/api/import", 413),
            (
                Some(TOKEN),
                PHOTO_BODY as u64 + 1,
                "/api/digitize?mode=photo",
                413,
            ),
            (Some(TOKEN), u64::MAX, "/api/import", 413),
            (Some(TOKEN), 0, "/api/health", 200),
        ] {
            let authorization = authorization
                .map(|token| format!("Authorization: Bearer {token}\r\n"))
                .unwrap_or_default();
            // No body and an enormous declared length must get an immediate, closed response.
            let response = wire(&format!(
                "GET {path} HTTP/1.1\r\nHost: localhost\r\n{authorization}Content-Length: {length}\r\nConnection: close\r\n\r\n"
            ));
            assert!(
                response.starts_with(&format!("HTTP/1.1 {expected}")),
                "{response}"
            );
            if expected == 401 {
                assert!(
                    response
                        .to_ascii_lowercase()
                        .contains("www-authenticate: bearer")
                );
            }
        }
    }

    #[test]
    fn invalid_content_lengths_and_ambiguous_framing_return_400() {
        for length in ["not-a-number", "-1", "+1", "18446744073709551616"] {
            let response = wire(&format!(
                "POST /api/validate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: {length}\r\n\r\n"
            ));
            assert!(response.starts_with("HTTP/1.1 400"), "{length}: {response}");
        }
        for framing in [
            "Content-Length: 1\r\nContent-Length: 2",
            "Content-Length: 1\r\nTransfer-Encoding: chunked",
        ] {
            let response = wire(&format!(
                "POST /api/validate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAuthorization: Bearer {TOKEN}\r\n{framing}\r\n\r\n"
            ));
            assert!(response.starts_with("HTTP/1.1 400"), "{response}");
        }
    }

    #[test]
    fn chunked_upload_limit_is_enforced_on_the_wire() {
        let mut state = test_state();
        Arc::get_mut(&mut state).unwrap().limits.max_body = 4096;
        let chunk = "x".repeat(8192);
        let response = wire_with_state(
            &format!(
                "POST /api/validate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAuthorization: Bearer {TOKEN}\r\nTransfer-Encoding: chunked\r\n\r\n2000\r\n{chunk}\r\n0\r\n\r\n"
            ),
            state,
        );
        assert!(response.starts_with("HTTP/1.1 413"), "{response}");
    }

    #[test]
    fn occupied_compute_capacity_rejects_before_upload_and_still_requires_auth() {
        let state = test_state();
        let _permit = Arc::clone(&state.compute_slots)
            .try_acquire_many_owned(COMPUTE_SLOTS as u32)
            .unwrap();
        let response = wire_with_state(
            &format!(
                "POST /api/validate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: 1025\r\n\r\n"
            ),
            Arc::clone(&state),
        );
        assert!(response.starts_with("HTTP/1.1 503"), "{response}");
        let response =
            wire_with_state("GET /api/health HTTP/1.1\r\nHost: localhost\r\n\r\n", state);
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
    }

    #[test]
    fn stalled_upload_and_idle_headers_are_bounded() {
        let response = wire(&format!(
            "POST /api/validate HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nAuthorization: Bearer {TOKEN}\r\nContent-Length: 1025\r\n\r\n"
        ));
        assert!(response.starts_with("HTTP/1.1 408"), "{response}");
        let start = Instant::now();
        let response = wire("GET /api/health HTTP/1.1\r\nHost:");
        assert!(
            response.is_empty() || response.starts_with("HTTP/1.1 408"),
            "{response}"
        );
        assert!(start.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn oversized_headers_and_duplicate_authorization_are_rejected() {
        let response = wire(&format!(
            "GET /api/health HTTP/1.1\r\nHost: localhost\r\nX-Large: {}\r\n\r\n",
            "x".repeat(MAX_HEADER_BYTES * 2)
        ));
        assert!(response.starts_with("HTTP/1.1 431"), "{response}");
        let response = wire(&format!(
            "GET /api/health HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {TOKEN}\r\nAuthorization: Bearer {TOKEN}\r\n\r\n"
        ));
        assert!(response.starts_with("HTTP/1.1 401"), "{response}");
        let headers = (0..MAX_HEADERS + 1)
            .map(|i| format!("X-{i}: value\r\n"))
            .collect::<String>();
        let response = wire(&format!(
            "GET / HTTP/1.1\r\nHost: localhost\r\n{headers}\r\n"
        ));
        assert!(response.starts_with("HTTP/1.1 431"), "{response}");
    }

    #[test]
    fn streaming_limit_and_response_write_timeout_are_bounded() {
        use tokio::io::AsyncWriteExt;
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            let body = Full::new(Bytes::from_static(b"12345"));
            assert!(
                Limited::new(body, 4)
                    .collect()
                    .await
                    .unwrap_err()
                    .is::<LengthLimitError>()
            );
            let (sender, _receiver) = tokio::io::duplex(1);
            let mut sender = WriteTimeoutIo::new(sender, Duration::from_millis(30));
            let error = sender.write_all(b"12").await.unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        });
    }

    /// A small gate for tests: 2 connections per computer, 1 answered at a time per computer.
    fn small_limits() -> ConnLimits {
        ConnLimits {
            sockets: 6,
            sockets_per_address: 2,
            active: 4,
            active_per_address: 1,
            first_byte: Duration::from_millis(300),
            queue_wait: Duration::from_millis(400),
        }
    }

    #[test]
    fn c15_02_gate_limits_each_computer_and_frees_places() {
        let gate = Gate::new(small_limits(), false);
        let a: IpAddr = "192.0.2.1".parse().unwrap();
        let b: IpAddr = "192.0.2.2".parse().unwrap();
        let first = gate.admit(a).unwrap();
        let _second = gate.admit(a).unwrap();
        // One computer cannot take a third place, but another computer can.
        assert_eq!(gate.admit(a).err(), Some(Refusal::Address));
        let others: Vec<Ticket> = (0..4)
            .map(|_| gate.admit(b))
            .filter_map(Result::ok)
            .collect();
        assert_eq!(others.len(), 2);
        drop(first);
        let _again = gate.admit(a).expect("a closed connection frees its place");
        // In all: 6 places.
        let c: IpAddr = "192.0.2.3".parse().unwrap();
        let d: IpAddr = "192.0.2.4".parse().unwrap();
        let _c = gate.admit(c).unwrap();
        let _d = gate.admit(d).unwrap();
        assert_eq!(gate.admit(d).err(), Some(Refusal::Full));
        // Behind a trusted proxy, its connections from this computer have no per-computer limit.
        let proxied = Gate::new(small_limits(), true);
        let local: IpAddr = "127.0.0.1".parse().unwrap();
        let held: Vec<Ticket> = (0..5).map(|_| proxied.admit(local).unwrap()).collect();
        assert_eq!(held.len(), 5);
        assert!(refusal_bytes("x").starts_with(b"HTTP/1.1 503"));
    }

    #[test]
    fn c15_02_idle_connections_close_fast_and_never_lock_others_out() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            timeout(Duration::from_secs(10), async {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let address = listener.local_addr().unwrap();
                let limits = ConnLimits {
                    sockets: 128,
                    sockets_per_address: 64,
                    active_per_address: 8,
                    ..small_limits()
                };
                let task = tokio::spawn(accept_loop(
                    listener,
                    test_state(),
                    Gate::new(limits, false),
                ));
                // 40 idle connections (five times the old limit of 8) send nothing.
                let mut idle = Vec::new();
                for _ in 0..40 {
                    idle.push(TcpStream::connect(address).await.unwrap());
                }
                // A real request is still answered at once.
                let start = Instant::now();
                let mut user = TcpStream::connect(address).await.unwrap();
                user.write_all(
                    format!(
                        "GET /api/health HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {TOKEN}\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await
                .unwrap();
                let mut response = String::new();
                user.read_to_string(&mut response).await.unwrap();
                assert!(response.starts_with("HTTP/1.1 200"), "{response}");
                assert!(
                    start.elapsed() < Duration::from_millis(250),
                    "{:?}",
                    start.elapsed()
                );
                // The idle ones are closed after the first-byte time.
                tokio::time::sleep(Duration::from_millis(500)).await;
                for mut s in idle {
                    let mut byte = [0];
                    match timeout(Duration::from_millis(500), s.read(&mut byte)).await {
                        Ok(Ok(0)) | Ok(Err(_)) => {}
                        other => panic!("idle connection still open: {other:?}"),
                    }
                }
                task.abort();
            })
            .await
            .expect("bounded idle-connection test");
        });
    }

    #[test]
    fn c15_02_a_busy_computer_waits_its_turn_then_gets_a_plain_503() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            timeout(Duration::from_secs(10), async {
                let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
                let address = listener.local_addr().unwrap();
                let task = tokio::spawn(accept_loop(
                    listener,
                    test_state(),
                    Gate::new(small_limits(), false),
                ));
                // The first connection sends half a header and holds this computer's one place
                // until its header time (300 ms in tests) runs out.
                let mut slow = TcpStream::connect(address).await.unwrap();
                slow.write_all(b"GET /api/health HTTP/1.1\r\n").await.unwrap();
                tokio::time::sleep(Duration::from_millis(50)).await;
                // The second waits its turn and is then answered (or told the server is busy).
                let start = Instant::now();
                let mut waiting = TcpStream::connect(address).await.unwrap();
                waiting
                    .write_all(
                        format!(
                            "GET /api/health HTTP/1.1\r\nHost: localhost\r\nAuthorization: Bearer {TOKEN}\r\n\r\n"
                        )
                        .as_bytes(),
                    )
                    .await
                    .unwrap();
                let mut response = String::new();
                let _ = waiting.read_to_string(&mut response).await;
                assert!(
                    response.starts_with("HTTP/1.1 200") || response.starts_with("HTTP/1.1 503"),
                    "{response}"
                );
                assert!(start.elapsed() >= Duration::from_millis(150), "it waited its turn");
                // Two more connections from the same computer: the second is refused at once with
                // a plain answer (two places per computer in this test).
                let _third = TcpStream::connect(address).await.unwrap();
                let _fourth = TcpStream::connect(address).await.unwrap();
                let mut fifth = TcpStream::connect(address).await.unwrap();
                let mut text = String::new();
                let _ = timeout(Duration::from_secs(2), fifth.read_to_string(&mut text)).await;
                assert!(
                    text.is_empty() || text.starts_with("HTTP/1.1 503"),
                    "{text}"
                );
                drop(slow);
                task.abort();
            })
            .await
            .expect("bounded queue test");
        });
    }

    #[test]
    fn c15_04_answers_are_compressed_once_and_cached() {
        let mut headers = HeaderMap::new();
        headers.insert(
            "accept-encoding",
            HeaderValue::from_static("gzip, deflate, br"),
        );
        assert!(accepts_gzip(&headers));
        headers.insert("accept-encoding", HeaderValue::from_static("gzip;q=0, br"));
        assert!(!accepts_gzip(&headers));
        let text = serde_json::to_vec(&json!({"records": vec!["order PO-24117 Navy S 120"; 2000]}))
            .unwrap();
        let packed = gzip(&text);
        assert!(
            packed.len() * 10 < text.len(),
            "{} of {}",
            packed.len(),
            text.len()
        );
        let mut back = Vec::new();
        std::io::Read::read_to_end(&mut flate2::read::GzDecoder::new(&packed[..]), &mut back)
            .unwrap();
        assert_eq!(back, text);
        let cache = GzCache::default();
        let a = cache.slot("project:7:true");
        a.get_or_init(|| gzip(&text));
        assert!(cache.slot("project:7:true").get().is_some());
        assert!(cache.slot("project:8:true").get().is_none());
        assert!(compressible("application/wasm") && !compressible("image/png"));
    }

    #[test]
    fn c15_09_forwarded_address_only_from_a_trusted_proxy() {
        let mut state = Arc::try_unwrap(test_state()).ok().unwrap();
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            HeaderValue::from_static("10.9.9.9, 192.168.1.44"),
        );
        headers.insert("x-forwarded-proto", HeaderValue::from_static("https"));
        let local: Option<IpAddr> = Some("127.0.0.1".parse().unwrap());
        let lan: Option<IpAddr> = Some("192.168.1.50".parse().unwrap());
        let plain = client_info(&state, local, &headers);
        assert_eq!(plain.address, "127.0.0.1");
        assert!(!plain.secure);
        state.trust_proxy = true;
        let proxied = client_info(&state, local, &headers);
        assert_eq!(proxied.address, "192.168.1.44");
        assert!(proxied.secure);
        // A computer on the network cannot claim another address.
        assert_eq!(client_info(&state, lan, &headers).address, "192.168.1.50");
        let mut cookies = HeaderMap::new();
        cookies.insert(
            "cookie",
            HeaderValue::from_static("theme=dark; beta_session=abc123; x=1"),
        );
        assert_eq!(cookie_token(&cookies).as_deref(), Some("abc123"));
        // A server with one shared token: the app's HttpOnly cookie carries it; a wrong one is
        // refused, and a bearer header wins over the cookie.
        let mut jar = HeaderMap::new();
        jar.insert(
            "cookie",
            HeaderValue::from_str(&format!("beta_session={TOKEN}")).unwrap(),
        );
        assert!(check_access("/api/nest", &jar, Some(TOKEN)).is_ok());
        let mut wrong = HeaderMap::new();
        wrong.insert("cookie", HeaderValue::from_static("beta_session=nope"));
        assert_eq!(
            check_access("/api/nest", &wrong, Some(TOKEN))
                .unwrap_err()
                .status,
            401
        );
        jar.insert(AUTHORIZATION, HeaderValue::from_static("Bearer nope"));
        assert!(check_access("/api/nest", &jar, Some(TOKEN)).is_err());
    }

    fn assert_wire(expected: &serde_json::Value, actual: &serde_json::Value) {
        match (expected, actual) {
            (serde_json::Value::Number(a), serde_json::Value::Number(b)) => {
                assert_eq!(a.as_f64(), b.as_f64())
            }
            (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                assert_eq!(a.len(), b.len());
                for (a, b) in a.iter().zip(b) {
                    assert_wire(a, b);
                }
            }
            (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                assert_eq!(a.keys().collect::<Vec<_>>(), b.keys().collect::<Vec<_>>());
                for (k, a) in a {
                    assert_wire(a, &b[k]);
                }
            }
            _ => assert_eq!(expected, actual),
        }
    }
    fn reply(method: Method, url: &str, body: &[u8]) -> Reply {
        match route(&method, url, body, Path::new("missing-web-root")) {
            Route::Reply(reply) => reply,
            Route::Nest(_) => panic!("unexpected nest"),
            Route::Plan(_) => panic!("unexpected plan"),
            Route::Status | Route::Cancel => SearchStatus::default().reply(),
        }
    }
    #[test]
    fn bounds_both_declared_and_chunked_bodies() {
        let mut data = std::io::Cursor::new(b"123456789");
        assert_eq!(read_body(&mut data, Some(9), 4).err().unwrap().status, 413);
        assert_eq!(data.position(), 0);
        assert_eq!(read_body(&mut data, None, 4).err().unwrap().status, 413);
        assert_eq!(data.position(), 5);
        assert_eq!(read_body(&mut &b"1234"[..], None, 4).ok().unwrap(), b"1234");
    }
    #[test]
    fn jobdb_routes_without_opening_socket() {
        let body=json!({"project":{"schema_version":1,"revision":0,"name":"Test","records":{}},"command":{"op":"validate"},"user":"local","now":0}).to_string();
        let response = reply(Method::POST, "/api/jobdb/request", body.as_bytes());
        assert_eq!(response.status, 200);
        let v: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
        assert_eq!(v["data"]["valid"], true);
    }
    #[test]
    fn routes_shared_contract_without_opening_a_socket() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../packages/marker-wasm/test/fixtures/contract.json"
        ))
        .unwrap();
        let body = fixture.to_string();
        let validation = reply(Method::POST, "/api/validate", body.as_bytes());
        assert_eq!(validation.status, 200);
        let report: beta_marker_core::ValidationReport =
            serde_json::from_slice(&validation.body).unwrap();
        assert_eq!(report.length, 21.0);
        let exported = reply(Method::POST, "/api/export?format=report", body.as_bytes());
        assert_eq!(exported.status, 200);
        assert_eq!(exported.mime, "text/plain; charset=utf-8");
        assert_eq!(exported.extension, Some("txt"));
        assert!(String::from_utf8_lossy(&exported.body).contains("Marker:"));
        assert_eq!(
            reply(Method::POST, "/api/export?format=unknown", body.as_bytes()).status,
            400
        );
        let body = json!({"job":fixture["job"],"options":{"time_limit_s":1}}).to_string();
        assert!(matches!(
            route(&Method::POST, "/api/nest", body.as_bytes(), Path::new(".")),
            Route::Nest(_)
        ));
        let mut overflow = fixture;
        overflow["job"]["pieces"][0]["quantity"] = json!(u32::MAX);
        assert_eq!(
            reply(
                Method::POST,
                "/api/validate",
                overflow.to_string().as_bytes()
            )
            .status,
            400
        );
    }
    #[test]
    fn static_query_flags_are_ignored_while_api_queries_stay_strict() -> anyhow::Result<()> {
        let root = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join(format!("beta-static-query-{}", std::process::id()));
        std::fs::create_dir_all(&root)?;
        std::fs::write(
            root.join("index.html"),
            b"<!doctype html><title>Original query test</title>",
        )?;
        std::fs::write(root.join("app.js"), b"// Original static query test")?;
        let get = |url: &str| match route(&Method::GET, url, b"", &root) {
            Route::Reply(reply) => reply,
            _ => panic!("Expected static reply for {url}"),
        };
        for url in [
            "/?welcome",
            "/?feedback-ask&unknown",
            "/?x=1&x=2",
            "/index.html?welcome",
        ] {
            let reply = get(url);
            assert_eq!(reply.status, 200, "{url}");
            assert!(reply.body.starts_with(b"<!doctype html>"));
        }
        assert_eq!(get("/app.js?cache-bust&x=1&x=2").status, 200);
        assert_eq!(get("/%2e%2e/Cargo.toml?welcome").status, 404);
        for url in ["/api?welcome", "/api/health?welcome", "/api/health?x=1&x=2"] {
            assert_eq!(get(url).status, 400, "{url}");
        }
        assert_eq!(get("/api/health").status, 200);
        assert_eq!(
            reply(Method::POST, "/api/export?format=pdf&welcome", b"{}").status,
            400
        );
        std::fs::remove_file(root.join("index.html"))?;
        std::fs::remove_file(root.join("app.js"))?;
        std::fs::remove_dir(root)?;
        Ok(())
    }
    #[test]
    fn health_bad_input_and_missing_static() {
        let health = reply(Method::GET, "/api/health", b"");
        assert_eq!(health.status, 200);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&health.body).unwrap()["ok"],
            true
        );
        assert_eq!(reply(Method::POST, "/api/validate", b"{}").status, 400);
        assert_eq!(reply(Method::POST, "/api/nest", b"oops").status, 400);
        assert_eq!(reply(Method::GET, "/missing.js", b"").status, 404);
        assert_eq!(reply(Method::GET, "/api/nest", b"").status, 405);
        assert_eq!(
            reply(Method::POST, "/api/import?units=feet", b"").status,
            400
        );
        assert_eq!(
            reply(Method::POST, "/api/import?pairs=yes", b"").status,
            400
        );
        assert_eq!(
            reply(Method::POST, "/api/import?pairs=true&pairs=false", b"").status,
            400
        );
        assert_eq!(mime(Path::new("app.wasm")), "application/wasm");
    }
    #[test]
    fn v02_routes_preserve_options_and_plan_contract() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../packages/marker-wasm/test/fixtures/contract.json"
        ))
        .unwrap();
        let v = &fixture["v02"];
        let body = json!({"job":v["job"],"options":v["options"]}).to_string();
        let Route::Nest(input) = route(&Method::POST, "/api/nest", body.as_bytes(), Path::new("."))
        else {
            panic!("expected nesting work")
        };
        assert_eq!(input.options.runs, 3);
        assert!(input.options.cores.is_none());
        assert_eq!(
            serde_json::to_value(input.options.preset).unwrap(),
            json!("quick")
        );
        assert_eq!(input.options.fixed[0].bundle, Some(0));
        assert!(input.options.fixed[0].on_fold);
        assert!(input.options.warm_start.is_some());
        assert_wire(
            &v["options"],
            &serde_json::to_value(&input.options.nest).unwrap(),
        );
        let body = json!({"order":v["order"],"options":v["plan_options"]}).to_string();
        let Route::Plan(input) = route(&Method::POST, "/api/plan", body.as_bytes(), Path::new("."))
        else {
            panic!("expected planning work")
        };
        assert_eq!(input.order.quantities["M"], 20);
        assert_eq!(input.options.end_allowance_mm, 10.0);
        assert_wire(&v["order"], &serde_json::to_value(&input.order).unwrap());
        assert_wire(
            &v["plan_options"],
            &serde_json::to_value(&input.options).unwrap(),
        );
        let plan: beta_marker_plan::CutPlan = serde_json::from_value(v["plan"].clone()).unwrap();
        assert_wire(&v["plan"], &serde_json::to_value(&plan).unwrap());
        assert_eq!(
            plan.lays[0].result.as_ref().unwrap().placements[0].bundle,
            Some(0)
        );
        let mut invalid: serde_json::Value = serde_json::from_str(&body).unwrap();
        invalid["order"]["max_plies"] = json!(0);
        assert_eq!(
            reply(Method::POST, "/api/plan", invalid.to_string().as_bytes()).status,
            400
        );
        assert_eq!(reply(Method::POST, "/api/plan", b"{}").status, 400);
        let square = b"IN;SP1;PU0,0;PD4000,0,4000,4000,0,4000,0,0;PU;SP0;";
        let plt = reply(Method::POST, "/api/import?format=plt&width=1500", square);
        assert_eq!(plt.status, 200);
        let plt: serde_json::Value = serde_json::from_slice(&plt.body).unwrap();
        assert_eq!(plt["job"]["pieces"].as_array().map(Vec::len), Some(1));
        assert_eq!(
            plt["result"]["placements"].as_array().map(Vec::len),
            Some(1)
        );
        assert_eq!(
            reply(Method::POST, "/api/import?format=plt&width=0", b"IN;").status,
            400
        );
        assert_eq!(
            reply(Method::POST, "/api/import?format=unknown", b"").status,
            400
        );
        let status = reply(Method::GET, "/api/nest/status", b"");
        let status: serde_json::Value = serde_json::from_slice(&status.body).unwrap();
        assert_eq!(status["running"], false);
        assert!(status["best_length_mm"].is_null());
        assert_eq!(status["elapsed_s"], 0.0);
        let imported = reply(
            Method::POST,
            "/api/import?format=dxf&width=1500",
            include_bytes!("../../../../testdata/dxf/shirt-aama-mm.dxf"),
        );
        assert_eq!(imported.status, 200);
        let imported: serde_json::Value = serde_json::from_slice(&imported.body).unwrap();
        assert!(imported["report"]["pieces"].as_array().unwrap().len() > 1);
        assert_eq!(
            progress_area(&serde_json::from_value::<Job>(fixture["job"].clone()).unwrap()),
            Some(800.0)
        );
    }

    fn floor_fixture() -> serde_json::Value {
        serde_json::from_str(include_str!(
            "../../../../packages/marker-wasm/test/fixtures/cutting-room.json"
        ))
        .unwrap()
    }
    fn post(path: &str, body: serde_json::Value) -> Reply {
        reply(Method::POST, path, body.to_string().as_bytes())
    }
    #[test]
    fn style_route_uses_the_shared_dispatcher_and_rejects_bad_edits() {
        let created = post(
            "/api/pattern/style",
            json!({"action":"create","request":{"block":"t_shirt"}}),
        );
        assert_eq!(created.status, 200);
        let doc: serde_json::Value = serde_json::from_slice(&created.body).unwrap();
        assert_eq!(doc["pieces"].as_array().unwrap().len(), 4);
        let graded = post(
            "/api/pattern/style",
            json!({"action":"grade","document":doc}),
        );
        assert_eq!(graded.status, 200);
        let bad = post(
            "/api/pattern/style",
            json!({"action":"edit","document":doc,"operations":[{"op":"delete_object","id":"front.A"}]}),
        );
        assert_eq!(bad.status, 400);
        assert_eq!(
            post("/api/pattern/style", json!({"action":"unknown"})).status,
            400
        );
    }
    #[test]
    fn pattern_editor_routes_validate_catalog_forms_and_physical_exports() {
        let doc = beta_pattern_core::starters::bodice();
        let catalog = post("/api/pattern/catalog", json!({}));
        assert_eq!(catalog.status, 200);
        assert!(
            serde_json::from_slice::<serde_json::Value>(&catalog.body)
                .unwrap()
                .as_array()
                .unwrap()
                .len()
                >= 35
        );
        let inspected = post("/api/pattern/inspect", json!({"document":doc,"size":"M"}));
        assert_eq!(inspected.status, 200);
        assert!(
            serde_json::from_slice::<serde_json::Value>(&inspected.body).unwrap()["objects"]
                .as_object()
                .unwrap()
                .len()
                > 20
        );
        assert_eq!(
            post(
                "/api/pattern/formula",
                json!({"document":doc,"size":"M","expression":"m.chest/4"})
            )
            .status,
            200
        );
        assert_eq!(
            post(
                "/api/pattern/formula",
                json!({"document":doc,"size":"M","expression":"m.missing"})
            )
            .status,
            400
        );
        let added = post(
            "/api/pattern/tool",
            json!({"document":doc,"tool":"absolute","id":"user_origin","parameters":{"x":0,"y":0}}),
        );
        assert_eq!(added.status, 200);
        let changed: serde_json::Value = serde_json::from_slice(&added.body).unwrap();
        assert!(changed["document"]["drawing"]["user_origin"].is_object());
        let pdf = post(
            "/api/pattern/export-pdf",
            json!({"document":doc,"paper":"A4"}),
        );
        assert_eq!(pdf.status, 200);
        assert_eq!(pdf.mime, "application/pdf");
        assert!(pdf.body.starts_with(b"%PDF"));
        let plt = post("/api/pattern/export-plt", json!({"document":doc}));
        assert_eq!(plt.status, 200);
        assert!(plt.body.starts_with(b"IN;"));
        let csv = post("/api/pattern/measurements-export", json!({"document":doc}));
        assert_eq!(csv.status, 200);
        assert_eq!(
            post(
                "/api/pattern/measurements-import",
                json!({"document":doc,"format":"csv","source":String::from_utf8(csv.body).unwrap()})
            )
            .status,
            200
        );
        assert_eq!(
            post(
                "/api/pattern/export-pdf",
                json!({"document":doc,"paper":"invalid"})
            )
            .status,
            400
        );
    }
    #[test]
    fn pattern_routes_grade_edit_import_and_export() {
        let document: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../packages/marker-wasm/test/fixtures/pattern.doc.json"
        ))
        .unwrap();
        let graded = post("/api/pattern/grade", json!({"document":document}));
        assert_eq!(graded.status, 200);
        let graded: serde_json::Value = serde_json::from_slice(&graded.body).unwrap();
        assert_eq!(graded["sizes"].as_object().unwrap().len(), 4);
        let mut edited = document.clone();
        edited["measurements"]["M"]["chest"] = json!(1000);
        let after = post("/api/pattern/grade", json!({"document":edited}));
        assert_eq!(after.status, 200);
        assert_ne!(
            graded,
            serde_json::from_slice::<serde_json::Value>(&after.body).unwrap()
        );
        let exported = post("/api/pattern/export-dxf", json!({"document":document}));
        assert_eq!(exported.status, 200);
        assert!(String::from_utf8_lossy(&exported.body).contains("BETA_PATTERN_RULES_BEGIN"));
        let job = post(
            "/api/pattern/to-job",
            json!({"document":document,"fabric":{"width":1500},"ratio":{"M":1}}),
        );
        assert_eq!(job.status, 200);
        let job: Job = serde_json::from_slice(&job.body).unwrap();
        assert!(!job.pieces.is_empty());
        assert_eq!(
            post("/api/pattern/to-job", json!({"document":document})).status,
            400
        );
        assert_eq!(
            post(
                "/api/pattern/grade",
                json!({"document":document,"tolerance_mm":0})
            )
            .status,
            400
        );
        let imported = post(
            "/api/pattern/import",
            json!({"pattern":include_str!("../../../../../pattern/crates/beta-pattern-core/tests/fixtures/basic.sm2d"),"measurements":include_str!("../../../../../pattern/crates/beta-pattern-core/tests/fixtures/basic.smis")}),
        );
        assert_eq!(imported.status, 200);
        assert_eq!(
            post("/api/pattern/import", json!({"pattern":"bad XML"})).status,
            400
        );
    }
    #[test]
    fn cutting_room_shared_fixture_routes_and_pdf_bytes() {
        let f = floor_fixture();
        let inspected = post("/api/roll/inspect", json!({"register":f["register"]}));
        assert_eq!(inspected.status, 200);
        let inspected: serde_json::Value = serde_json::from_slice(&inspected.body).unwrap();
        assert_eq!(inspected["inspection"]["rolls"][0]["score"]["passed"], true);
        assert_eq!(inspected["groups"][0]["roll_ids"][0], "R1");
        let allocated = post(
            "/api/roll/spread",
            json!({"register":f["register"],"lays":f["lays"]}),
        );
        assert_eq!(allocated.status, 200);
        let spread: beta_marker_roll::SpreadingPlan =
            serde_json::from_slice(&allocated.body).unwrap();
        assert!(spread.complete);
        assert_eq!(spread.total_used_m, 12.0);
        let from_spread = post(
            "/api/cutroom/from-spread",
            json!({"job":f["job"],"result":f["result"],"register":f["register"],"spread":spread,"lay_id":"LAY-01","order":"ORDER-01","colour":"Blue"}),
        );
        assert_eq!(
            from_spread.status,
            200,
            "{}",
            String::from_utf8_lossy(&from_spread.body)
        );
        let from_spread: serde_json::Value = serde_json::from_slice(&from_spread.body).unwrap();
        assert_eq!(
            from_spread["plies"][0]["shade_group"],
            r#"["LOT1","DYE1","A"]"#
        );

        let physical = post(
            "/api/cutroom/lay",
            json!({"job":f["job"],"result":f["result"],"id":"LAY-01","order":"ORDER-01","colour":"Blue","plies":f["lay"]["plies"]}),
        );
        assert_eq!(physical.status, 200);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&physical.body).unwrap(),
            f["lay"]
        );
        let bundled = post("/api/cutroom/bundles", json!({"lay":f["lay"]}));
        assert_eq!(bundled.status, 200);
        let bundles: serde_json::Value = serde_json::from_slice(&bundled.body).unwrap();
        assert_eq!(bundles[0]["stickers"].as_array().unwrap().len(), 2);
        for path in ["/api/cutroom/tickets", "/api/cutroom/stickers"] {
            for paper in ["a4", "label100x50"] {
                let pdf = post(path, json!({"bundles":bundles,"paper":paper}));
                assert_eq!(pdf.status, 200);
                assert!(pdf.body.starts_with(b"%PDF-1.4"));
            }
        }
        let damage = post(
            "/api/cutroom/recut",
            json!({"id":"DAMAGE1","bundle":bundles[0],"piece":bundles[0]["stickers"][0]["piece"],"reason":"Knife damage"}),
        );
        assert_eq!(damage.status, 200);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&damage.body).unwrap()["status"],
            "open"
        );
        let report = post("/api/cutroom/report", f["actuals"].clone());
        assert_eq!(report.status, 200);
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&report.body).unwrap()["variance_mm"],
            0.0
        );
        let cost = post(
            "/api/cutroom/cost",
            json!({"job":f["job"],"garments":1,"price_per_m":100}),
        );
        assert_eq!(cost.status, 200);
        let mut bad = f["register"].clone();
        bad["rolls"][0]["measured_length_m"] = json!(-1);
        assert_eq!(
            post("/api/roll/inspect", json!({"register":bad})).status,
            400
        );
        for path in [
            "/api/roll/inspect",
            "/api/roll/spread",
            "/api/cutroom/bundles",
            "/api/cutroom/cost",
            "/api/cutroom/tickets",
            "/api/cutroom/recut",
            "/api/cutroom/report",
            "/api/cutroom/report-marker",
        ] {
            assert_eq!(post(path, json!({})).status, 400, "{path}");
        }
    }
    #[test]
    fn physical_lay_keeps_explicit_layer_garments_and_omits_surplus() {
        let mut f = floor_fixture();
        f["job"]["fabric"]["layout"] = json!("folded");
        f["job"]["order"]["sizes"]["M"] = json!(3);
        f["job"]["pieces"][0]["fold_line"] = json!([[0, 10], [20, 10]]);
        let mut first = f["result"]["placements"][0].clone();
        first["layer_allocations"] = json!([
            {"bundle":0,"mirrored":false}, {"bundle":1,"mirrored":false}
        ]);
        let mut last = first.clone();
        last["copy"] = json!(1);
        last["bundle"] = json!(2);
        last["translate"] = json!([21, 1]);
        last["layer_allocations"] = json!([{"bundle":2,"mirrored":false}, null]);
        f["result"]["placements"] = json!([first, last]);
        let response = post(
            "/api/cutroom/lay",
            json!({
                "job": f["job"], "result": f["result"], "id":"LAY-01",
                "order":"ORDER-01", "colour":"Blue", "plies":f["lay"]["plies"]
            }),
        );
        assert_eq!(
            response.status,
            200,
            "{}",
            String::from_utf8_lossy(&response.body)
        );
        let lay: beta_marker_cutroom::bundles::Lay =
            serde_json::from_slice(&response.body).unwrap();
        assert_eq!(
            lay.parts.iter().map(|p| p.garment).collect::<Vec<_>>(),
            vec![0, 1, 2]
        );
        assert!(lay.parts.iter().all(|p| p.slot == 0 && !p.mirrored));
    }

    #[test]
    fn marker_pipeline_recomputes_end_allowance_and_physical_report() {
        let f = floor_fixture();
        let spread = post(
            "/api/roll/spread",
            json!({"register":f["register"],"markers":[{"id":"L1","job":f["job"],"result":f["result"],"plies":2,"end_allowance_mm":10}]}),
        );
        assert_eq!(
            spread.status,
            200,
            "{}",
            String::from_utf8_lossy(&spread.body)
        );
        let spread: beta_marker_roll::SpreadingPlan = serde_json::from_slice(&spread.body).unwrap();
        assert!((spread.total_used_m - 0.082).abs() < 1e-10);
        let source = json!({"job":f["job"],"result":f["result"],"id":"LAY-01","order":"ORDER-01","colour":"Blue","plies":f["lay"]["plies"]});
        let actuals = json!({"source":source,"issued_mm":50,"end_bits_mm":8,"actual_piece_area_mm2":800,"actual_pieces":2,"recut_count":0,"end_allowance_per_ply_mm":0});
        let report = post("/api/cutroom/report-marker", actuals.clone());
        assert_eq!(
            report.status,
            200,
            "{}",
            String::from_utf8_lossy(&report.body)
        );
        let report: serde_json::Value = serde_json::from_slice(&report.body).unwrap();
        assert_eq!(report["planned_pieces"], 2);
        assert_eq!(report["variance_mm"], 0.0);
        let mut folded = actuals;
        folded["source"]["job"]["fabric"]["layout"] = json!("folded");
        folded["actual_pieces"] = json!(4);
        folded["actual_piece_area_mm2"] = json!(1600);
        let report = post("/api/cutroom/report-marker", folded);
        assert_eq!(
            report.status,
            200,
            "{}",
            String::from_utf8_lossy(&report.body)
        );
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&report.body).unwrap()["planned_pieces"],
            4
        );
    }
    #[test]
    fn all_marker_exports_return_real_bytes() {
        let f = floor_fixture();
        for format in [
            "svg", "plt", "pdf", "iso", "dxf", "xlsx", "labels", "mini", "report",
        ] {
            let output = post(&format!("/api/export?format={format}"), f.clone());
            assert_eq!(
                output.status,
                200,
                "{format}: {}",
                String::from_utf8_lossy(&output.body)
            );
            assert!(!output.body.is_empty());
            assert!(output.extension.is_some());
            if ["pdf", "labels", "mini"].contains(&format) {
                assert!(output.body.starts_with(b"%PDF"));
            }
            if format == "xlsx" {
                assert!(output.body.starts_with(b"PK"));
            }
        }
    }

    #[test]
    fn digitize_photo_returns_pieces_and_a_real_overlay_png() {
        let fixture = floor_fixture();
        let job: Job = serde_json::from_value(fixture["job"].clone()).unwrap();
        let target = beta_pattern_digitize::target::Target::tiled(
            beta_pattern_digitize::target::SheetSize::A3,
            1,
            1,
            false,
        )
        .unwrap();
        let options = beta_pattern_digitize::synthetic::PhotoOptions {
            dimensions: [1600, 1200],
            perspective: false,
            blur_px: 0.3,
            noise: 0.0,
            lighting: 0.0,
            k1: 0.0,
            ..Default::default()
        };
        let mut source = job.pieces[0].clone();
        source.outline = vec![[0.0, 0.0], [300.0, 0.0], [300.0, 160.0], [0.0, 160.0]];
        let photo =
            beta_pattern_digitize::synthetic::photograph(&target, &source, &options).unwrap();
        let mut bytes = std::io::Cursor::new(Vec::new());
        photo
            .image
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let response = reply(Method::POST, "/api/digitize", bytes.get_ref());
        assert_eq!(
            response.status,
            200,
            "{}",
            String::from_utf8_lossy(&response.body)
        );
        let output: serde_json::Value = serde_json::from_slice(&response.body).unwrap();
        assert!(!output["pieces"].as_array().unwrap().is_empty());
        assert!(
            output["overlay_png"]
                .as_str()
                .unwrap()
                .starts_with("data:image/png;base64,iVBOR")
        );
        if let Ok(dir) = std::env::var("BETA_UI_SMOKE_DIR") {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                Path::new(&dir).join("synthetic-a3-photo.png"),
                bytes.into_inner(),
            )
            .unwrap();
        }
    }
    #[test]
    fn digitize_target_and_upload_errors_are_bounded() {
        let target = post("/api/digitize/target", json!({}));
        assert_eq!(target.status, 200);
        assert!(target.body.starts_with(b"%PDF"));
        let invalid = reply(Method::POST, "/api/digitize", b"not an image");
        assert_eq!(invalid.status, 400);
        let oversized = reply(Method::POST, "/api/digitize", &vec![0; PHOTO_BODY + 1]);
        assert_eq!(oversized.status, 413);
        let f = floor_fixture();
        let mut invalid = f["result"].clone();
        invalid["placements"][0]["bundle"] = json!(null);
        assert_eq!(post("/api/cutroom/lay",json!({"job":f["job"],"result":invalid,"id":"L1","order":"O1","colour":"Blue","plies":f["lay"]["plies"]})).status,400);
    }
    #[test]
    fn encoded_and_windows_traversal_is_blocked() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        assert!(static_path(&root, "/main.rs").is_some());
        for path in [
            "/../Cargo.toml",
            "/%2e%2e/Cargo.toml",
            "/%2e%2e%5cCargo.toml",
            "/C:/Windows/win.ini",
            "//server/file",
            "/main.rs%00",
            "/%FF",
            "/%2",
        ] {
            assert!(static_path(&root, path).is_none(), "{path}");
        }
    }
    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.append(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    fn local_policy() -> OriginPolicy {
        OriginPolicy::default()
    }

    #[test]
    fn cross_site_and_simple_requests_are_refused_without_a_token() {
        let policy = local_policy();
        let post = Method::POST;
        let url = "/api/jobdb/request";
        // The C11-87 attack: another origin (here another port on 127.0.0.1) posts text/plain.
        for case in [
            vec![
                ("host", "127.0.0.1:7979"),
                ("origin", "http://127.0.0.1:9322"),
                ("content-type", "text/plain"),
            ],
            vec![
                ("host", "127.0.0.1:7979"),
                ("origin", "http://127.0.0.1:9322"),
                ("content-type", "application/json"),
            ],
            vec![
                ("host", "127.0.0.1:7979"),
                ("origin", "https://evil.example"),
                ("content-type", "text/plain"),
                ("sec-fetch-site", "cross-site"),
            ],
            vec![
                ("host", "127.0.0.1:7979"),
                ("origin", "null"),
                ("content-type", "application/json"),
            ],
            vec![
                ("host", "127.0.0.1:7979"),
                ("content-type", "application/json"),
                ("sec-fetch-site", "same-site"),
            ],
            vec![
                ("host", "127.0.0.1:7979"),
                ("content-type", "application/json"),
                ("sec-fetch-site", "cross-site"),
            ],
        ] {
            let error = policy.check(&post, url, &headers(&case)).unwrap_err();
            assert_eq!(error.status, 403, "{case:?}");
        }
        // Simple (no-preflight) body types and a missing type are refused even with no Origin.
        for kind in [
            None,
            Some("text/plain"),
            Some("text/plain;charset=UTF-8"),
            Some("application/x-www-form-urlencoded"),
            Some("multipart/form-data; boundary=x"),
        ] {
            let mut case = vec![("host", "127.0.0.1:7979")];
            if let Some(kind) = kind {
                case.push(("content-type", kind));
            }
            let error = policy.check(&post, url, &headers(&case)).unwrap_err();
            assert_eq!(error.status, 415, "{kind:?}");
        }
        // DNS rebinding: a public name that resolves to 127.0.0.1 is not a loopback Host.
        for host in [
            "evil.example",
            "evil.example:7979",
            "",
            "127.0.0.1.evil.example",
        ] {
            let case = [("host", host), ("content-type", "application/json")];
            assert_eq!(
                policy
                    .check(&post, url, &headers(&case))
                    .unwrap_err()
                    .status,
                403,
                "{host}"
            );
            assert_eq!(
                policy
                    .check(&Method::GET, "/api/nest/status", &headers(&case[..1]))
                    .unwrap_err()
                    .status,
                403
            );
        }
        assert_eq!(
            policy
                .check(&post, url, &HeaderMap::new())
                .unwrap_err()
                .status,
            403
        );
        // The app served by this server, scripts and the desktop shell keep working.
        for case in [
            vec![
                ("host", "127.0.0.1:7979"),
                ("origin", "http://127.0.0.1:7979"),
                ("content-type", "application/json"),
                ("sec-fetch-site", "same-origin"),
            ],
            vec![
                ("host", "localhost:7979"),
                ("origin", "http://LOCALHOST:7979"),
                ("content-type", "application/json; charset=utf-8"),
            ],
            vec![
                ("host", "[::1]:7878"),
                ("origin", "http://[::1]:7878"),
                ("content-type", "application/octet-stream"),
            ],
            vec![
                ("host", "localhost"),
                ("origin", "http://localhost:80"),
                ("content-type", "image/jpeg"),
            ],
            vec![
                ("host", "127.0.0.1:7878"),
                ("content-type", "application/json"),
            ],
            vec![
                ("host", "127.0.0.1:7878"),
                ("content-type", "application/json"),
                ("sec-fetch-site", "none"),
            ],
        ] {
            assert!(
                policy.check(&post, url, &headers(&case)).is_ok(),
                "{case:?}"
            );
        }
        // Static files stay public and GET reads need no body type.
        assert!(
            policy
                .check(
                    &Method::GET,
                    "/index.html",
                    &headers(&[("host", "evil.example")])
                )
                .is_ok()
        );
        assert!(
            policy
                .check(
                    &Method::GET,
                    "/api/health",
                    &headers(&[("host", "127.0.0.1:7878")])
                )
                .is_ok()
        );
        // Duplicate security headers are ambiguous.
        let duplicate = headers(&[
            ("host", "127.0.0.1"),
            ("origin", "http://127.0.0.1"),
            ("origin", "https://evil.example"),
            ("content-type", "application/json"),
        ]);
        assert_eq!(
            policy.check(&post, url, &duplicate).unwrap_err().status,
            400
        );
    }

    #[test]
    fn configured_hosts_and_origins_are_exact() {
        let policy = OriginPolicy {
            authenticated: false,
            hosts: vec!["cutroom.example".into(), "192.0.2.10:7878".into()],
            origins: vec!["https://factory.example".into()],
        };
        let post = Method::POST;
        let json = ("content-type", "application/json");
        assert!(
            policy
                .check(
                    &post,
                    "/api/nest",
                    &headers(&[("host", "cutroom.example:7878"), json])
                )
                .is_ok()
        );
        assert!(
            policy
                .check(
                    &post,
                    "/api/nest",
                    &headers(&[("host", "192.0.2.10:7878"), json])
                )
                .is_ok()
        );
        assert_eq!(
            policy
                .check(
                    &post,
                    "/api/nest",
                    &headers(&[("host", "192.0.2.10:9999"), json])
                )
                .unwrap_err()
                .status,
            403
        );
        let allowed = headers(&[
            ("host", "cutroom.example"),
            ("origin", "https://factory.example"),
            ("sec-fetch-site", "cross-site"),
            json,
        ]);
        assert!(policy.check(&post, "/api/nest", &allowed).is_ok());
        assert_eq!(
            policy.cors_origin(&allowed).as_deref(),
            Some("https://factory.example")
        );
        let preflight = policy.preflight(&allowed);
        assert_eq!(preflight.status(), 204);
        assert_eq!(
            preflight.headers()["access-control-allow-origin"],
            "https://factory.example"
        );
        for other in [
            "http://factory.example",
            "https://factory.example:8443",
            "https://evil.example",
        ] {
            let case = headers(&[("host", "cutroom.example"), ("origin", other), json]);
            assert_eq!(
                policy.check(&post, "/api/nest", &case).unwrap_err().status,
                403,
                "{other}"
            );
            assert!(policy.cors_origin(&case).is_none());
            assert_eq!(policy.preflight(&case).status(), 403);
            assert!(
                policy
                    .preflight(&case)
                    .headers()
                    .get("access-control-allow-origin")
                    .is_none()
            );
        }
        // C15-09: with a token or users, an IP address and a local name work without
        // --allow-host; a public name (what a DNS-rebinding page uses) does not, on any route.
        let lan = OriginPolicy {
            authenticated: true,
            ..OriginPolicy::default()
        };
        for host in [
            "192.168.1.20:7878",
            "[fe80::1]:7878",
            "cutroom-pc:7878",
            "cutroom.local",
        ] {
            assert!(
                lan.check(
                    &Method::GET,
                    "/api/jobdb/session",
                    &headers(&[("host", host)])
                )
                .is_ok(),
                "{host}"
            );
        }
        for path in [
            "/api/jobdb/session",
            "/api/jobdb/sign-in",
            "/api/jobdb/setup",
        ] {
            let attacker = headers(&[
                ("host", "attacker.example:7878"),
                ("origin", "http://attacker.example:7878"),
                json,
            ]);
            assert_eq!(lan.check(&post, path, &attacker).unwrap_err().status, 403);
        }
        // Behind a reverse proxy, the public name is given with --allow-host; ports may differ
        // (the token protects the API), but other web sites are still refused.
        let proxied = OriginPolicy {
            authenticated: true,
            hosts: vec!["cutroom.example".into()],
            ..OriginPolicy::default()
        };
        assert!(
            proxied
                .check(
                    &post,
                    "/api/nest",
                    &headers(&[
                        ("host", "cutroom.example"),
                        ("origin", "https://cutroom.example:8443"),
                        json
                    ])
                )
                .is_ok()
        );
        assert_eq!(
            proxied
                .check(
                    &post,
                    "/api/nest",
                    &headers(&[
                        ("host", "cutroom.example"),
                        ("origin", "https://evil.example"),
                        json
                    ])
                )
                .unwrap_err()
                .status,
            403
        );
        assert!(
            validate_origins(&[
                "https://factory.example".into(),
                "http://127.0.0.1:5173".into()
            ])
            .is_ok()
        );
        for bad in [
            "*",
            "https://*.example",
            "factory.example",
            "https://factory.example/app",
            "ftp://factory.example",
        ] {
            assert!(validate_origins(&[bad.into()]).is_err(), "{bad}");
        }
    }

    #[test]
    fn shared_job_file_needs_a_token_and_example_tokens_are_refused() {
        assert!(validate_job_file(false, false, false).is_ok());
        assert!(validate_job_file(true, false, false).is_err());
        assert!(validate_job_file(true, true, false).is_ok());
        assert!(validate_job_file(true, false, true).is_ok());
        let loopback: IpAddr = "127.0.0.1".parse().unwrap();
        for token in [
            "replace-with-a-random-token-of-at-least-32-characters",
            "REPLACE_WITH_A_LONG_RANDOM_SECRET_VALUE_0123456789",
            "changeme-changeme-changeme-changeme",
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
            "abababababababababababababababababab",
            "0101010101010101010101010101010101010101",
        ] {
            assert!(validate_access(loopback, Some(token)).is_err(), "{token}");
        }
        assert!(validate_access(loopback, Some(TOKEN)).is_ok());
        assert!(
            validate_access(
                loopback,
                Some("9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08")
            )
            .is_ok()
        );
    }

    fn open_state() -> Arc<ServiceState> {
        let state = test_state();
        let mut state = Arc::try_unwrap(state).ok().unwrap();
        state.token = None;
        state.policy = OriginPolicy::default();
        Arc::new(state)
    }

    #[test]
    fn wire_refuses_cross_site_text_plain_posts_before_reading_the_body() {
        let body = r#"{"project":{"schema_version":1,"revision":0,"name":"WIPED","records":{}},"command":{"op":"validate"},"user":"evil-page","now":0}"#;
        for extra in [
            "Origin: http://127.0.0.1:9322\r\nSec-Fetch-Site: same-site\r\nContent-Type: text/plain\r\n",
            "Origin: https://evil.example\r\nSec-Fetch-Site: cross-site\r\nContent-Type: text/plain\r\n",
            "Content-Type: text/plain\r\n",
        ] {
            let response = wire_with_state(
                &format!(
                    "POST /api/jobdb/request HTTP/1.1\r\nHost: 127.0.0.1:7979\r\n{extra}Content-Length: {}\r\n\r\n{body}",
                    body.len()
                ),
                open_state(),
            );
            assert!(
                response.starts_with("HTTP/1.1 403") || response.starts_with("HTTP/1.1 415"),
                "{response}"
            );
            assert!(!response.contains("\"valid\""), "{response}");
        }
        let preflight = wire_with_state(
            "OPTIONS /api/jobdb/request HTTP/1.1\r\nHost: 127.0.0.1:7979\r\nOrigin: https://evil.example\r\nAccess-Control-Request-Method: POST\r\n\r\n",
            open_state(),
        );
        assert!(preflight.starts_with("HTTP/1.1 403"), "{preflight}");
        assert!(
            !preflight
                .to_ascii_lowercase()
                .contains("access-control-allow-origin")
        );
        let same_origin = wire_with_state(
            &format!(
                "POST /api/jobdb/request HTTP/1.1\r\nHost: 127.0.0.1:7979\r\nOrigin: http://127.0.0.1:7979\r\nSec-Fetch-Site: same-origin\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            ),
            open_state(),
        );
        assert!(same_origin.starts_with("HTTP/1.1 200"), "{same_origin}");
        assert!(same_origin.contains("\"valid\""), "{same_origin}");
    }

    #[test]
    fn only_one_nest_and_unwind_releases_permit() {
        let busy = Arc::new(AtomicBool::new(false));
        let permit = NestPermit::acquire(&busy).unwrap();
        assert!(NestPermit::acquire(&busy).is_none());
        drop(permit);
        let _ = std::panic::catch_unwind(|| {
            let _permit = NestPermit::acquire(&busy).unwrap();
            panic!("worker failure");
        });
        assert!(NestPermit::acquire(&busy).is_some());
    }
}
