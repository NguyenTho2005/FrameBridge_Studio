//! Read-only public research, web search, and PDF extraction.
//! Each connection uses the IPs validated for that hop (SSRF-safe).
use crate::{
    db::Database,
    error::{AppError, AppResult},
    paths::{resolve_executable, SecretStore},
};
use chrono::Utc;
use reqwest::{header, redirect::Policy, Url};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    fs::{self, DirBuilder, OpenOptions},
    future::Future,
    io::Write,
    net::IpAddr,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Stdio,
    sync::OnceLock,
    time::{Duration, Instant},
};
use tokio::sync::{watch, Mutex, Semaphore};
use uuid::Uuid;

static REQUESTS: Semaphore = Semaphore::const_new(2);
const MAX_BODY: usize = 64 * 1024;
const MAX_PDF_BYTES: u64 = 10 * 1024 * 1024;
const CACHE_TTL: Duration = Duration::from_secs(120);
const MAX_CACHE_ENTRIES: usize = 32;
pub(super) const GITHUB_TOKEN_SECRET: &str = "media_search:github_token";

pub(super) type ResearchKey = (String, bool);
type InFlightResult = Result<Value, CachedErr>;

#[derive(Clone)]
pub(super) enum CachedErr {
    PermissionDenied(String),
    Validation(String),
    Conflict(String),
    Unavailable(String),
    Other(String),
}

impl CachedErr {
    pub(super) fn from_app(err: &AppError) -> Self {
        match err {
            AppError::PermissionDenied(m) => Self::PermissionDenied(m.clone()),
            AppError::Validation(m) => Self::Validation(m.clone()),
            AppError::Conflict(m) => Self::Conflict(m.clone()),
            AppError::Unavailable(m) => Self::Unavailable(m.clone()),
            other => Self::Other(other.to_string()),
        }
    }

    pub(super) fn into_app(self) -> AppError {
        match self {
            Self::PermissionDenied(m) => AppError::PermissionDenied(m),
            Self::Validation(m) => AppError::Validation(m),
            Self::Conflict(m) => AppError::Conflict(m),
            Self::Unavailable(m) => AppError::Unavailable(m),
            Self::Other(m) => AppError::Unavailable(m),
        }
    }
}

struct CachedEntry {
    fetched_at: Instant,
    etag: Option<String>,
    value: Value,
}

#[derive(Default)]
pub(super) struct ResearchCache {
    entries: Mutex<HashMap<ResearchKey, CachedEntry>>,
    in_flight: Mutex<HashMap<ResearchKey, watch::Receiver<Option<InFlightResult>>>>,
}

impl ResearchCache {
    #[cfg(test)]
    async fn len(&self) -> usize {
        self.entries.lock().await.len()
    }
}

fn research_cache() -> &'static ResearchCache {
    static CACHE: OnceLock<ResearchCache> = OnceLock::new();
    CACHE.get_or_init(ResearchCache::default)
}

pub(super) async fn read_cached<F, Fut>(
    cache: &'static ResearchCache,
    key: ResearchKey,
    ttl: Duration,
    max_entries: usize,
    fetch: F,
) -> AppResult<Value>
where
    F: FnOnce() -> Fut + Send + 'static,
    Fut: Future<Output = AppResult<Value>> + Send + 'static,
{
    {
        let entries = cache.entries.lock().await;
        if let Some(entry) = entries.get(&key) {
            if entry.fetched_at.elapsed() < ttl {
                return Ok(entry.value.clone());
            }
        }
    }

    let (owner_tx, mut waiter_rx) = {
        let mut in_flight = cache.in_flight.lock().await;
        if let Some(existing) = in_flight.get(&key) {
            (None, existing.clone())
        } else {
            let (tx, rx) = watch::channel(None);
            in_flight.insert(key.clone(), rx.clone());
            (Some(tx), rx)
        }
    };

    if let Some(tx) = owner_tx {
        let key_owned = key.clone();
        // Run detached so dropping one waiter never strands other callers.
        tokio::spawn(async move {
            let res = fetch().await;
            let wire = match res {
                Ok(value) => {
                    let etag = value
                        .get("_etag")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    let mut entries = cache.entries.lock().await;
                    entries.retain(|_, entry| entry.fetched_at.elapsed() < ttl);
                    while entries.len() >= max_entries && !entries.contains_key(&key_owned) {
                        let Some(oldest) = entries
                            .iter()
                            .min_by_key(|(_, entry)| entry.fetched_at)
                            .map(|(k, _)| k.clone())
                        else {
                            break;
                        };
                        entries.remove(&oldest);
                    }
                    let mut clean = value;
                    if let Some(obj) = clean.as_object_mut() {
                        obj.remove("_etag");
                    }
                    entries.insert(
                        key_owned.clone(),
                        CachedEntry {
                            fetched_at: Instant::now(),
                            etag,
                            value: clean.clone(),
                        },
                    );
                    Ok(clean)
                }
                Err(err) => Err(CachedErr::from_app(&err)),
            };
            {
                let mut in_flight = cache.in_flight.lock().await;
                in_flight.remove(&key_owned);
            }
            let _ = tx.send(Some(wire));
        });
    }

    loop {
        if let Some(res) = waiter_rx.borrow().clone() {
            return res.map_err(CachedErr::into_app);
        }
        if waiter_rx.changed().await.is_err() {
            return Err(AppError::Unavailable("Research request ended unexpectedly".into()));
        }
    }
}

pub(super) fn parse_url(raw: &str) -> AppResult<Url> {
    let url = Url::parse(raw).map_err(|_| AppError::Validation("Invalid research URL".into()))?;
    if raw.len() > 2048
        || !matches!(url.scheme(), "http" | "https")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.host_str().is_none()
    {
        return Err(AppError::Validation(
            "Use a public HTTP(S) URL with a standard port and no credentials".into(),
        ));
    }
    Ok(url)
}

pub(super) fn public_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, c, _] = ip.octets();
            !(a == 0
                || a == 10
                || a == 127
                || a >= 224
                || (a == 100 && (64..=127).contains(&b))
                || (a == 169 && b == 254)
                || (a == 172 && (16..=31).contains(&b))
                || (a == 192
                    && (b == 168 || (b == 0 && (c == 0 || c == 2)) || (b == 88 && c == 99)))
                || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
                || (a == 203 && b == 0 && c == 113))
        }
        IpAddr::V6(ip) => {
            let [a, b, ..] = ip.segments();
            a & 0xe000 == 0x2000
                && a != 0x2002
                && a != 0x3fff
                && !(a == 0x2001 && (b < 0x0200 || b == 0x0db8))
        }
    }
}

fn request_error(_: reqwest::Error) -> AppError {
    AppError::Unavailable("Public website request failed or timed out".into())
}

fn format_rate_limit_error(status: u16, headers: &header::HeaderMap, source: &str) -> String {
    let remaining = headers
        .get("x-ratelimit-remaining")
        .and_then(|v| v.to_str().ok());
    let reset = headers
        .get("x-ratelimit-reset")
        .and_then(|v| v.to_str().ok());
    let retry_after = headers
        .get(header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok());
    if remaining == Some("0") || status == 429 || retry_after.is_some() {
        let mut parts = vec![format!("Rate limit reached on {source} (HTTP {status})")];
        if let Some(rem) = remaining {
            parts.push(format!("remaining={rem}"));
        }
        if let Some(ra) = retry_after {
            parts.push(format!("retry-after={ra}s"));
        }
        if let Some(rs) = reset {
            parts.push(format!("reset-epoch={rs}"));
        }
        parts.join(", ")
    } else {
        format!("Public website returned HTTP {status}")
    }
}

fn github_auth_header(url: &Url, secrets: Option<&SecretStore>) -> Vec<(String, String)> {
    if url.host_str() != Some("api.github.com") {
        return Vec::new();
    }
    let Some(token) = secrets
        .and_then(|s| s.get(GITHUB_TOKEN_SECRET).ok().flatten())
        .filter(|t| !t.trim().is_empty())
    else {
        return Vec::new();
    };
    vec![(
        header::AUTHORIZATION.as_str().to_owned(),
        format!("Bearer {}", token.trim()),
    )]
}

#[cfg(test)]
pub(super) async fn read(url: Url, raw_github: bool) -> AppResult<Value> {
    read_with_secrets(url, raw_github, None, None).await
}

pub(super) async fn read_with_secrets(
    url: Url,
    raw_github: bool,
    secrets: Option<&SecretStore>,
    github_fallback: Option<(String, String, Option<String>)>,
) -> AppResult<Value> {
    let key = (url.as_str().to_owned(), raw_github);
    let auth_headers = github_auth_header(&url, secrets);
    let has_token = !auth_headers.is_empty();
    let (prior_etag, prior_value) = {
        let entries = research_cache().entries.lock().await;
        entries
            .get(&key)
            .map(|e| (e.etag.clone(), e.value.clone()))
            .unwrap_or((None, Value::Null))
    };
    read_cached(
        research_cache(),
        key,
        CACHE_TTL,
        MAX_CACHE_ENTRIES,
        move || fetch_uncached(url, raw_github, auth_headers, has_token, prior_etag, prior_value, github_fallback),
    )
    .await
}

pub(super) async fn send_pinned_get(
    mut url: Url,
    extra_headers: &[(String, String)],
    timeout_secs: u64,
    allow_initial_loopback: bool,
) -> AppResult<(Url, reqwest::Response)> {
    for hop in 0..5 {
        let port = url.port_or_known_default().unwrap_or(443);
        let host = url
            .host_str()
            .ok_or_else(|| AppError::Validation("Missing hostname".into()))?;
        let mut builder = reqwest::Client::builder()
            .no_proxy()
            .redirect(Policy::none())
            .timeout(Duration::from_secs(timeout_secs.clamp(5, 60)))
            .user_agent(concat!("FrameBridge-Studio/", env!("CARGO_PKG_VERSION")));
        let allow_loopback = hop == 0 && allow_initial_loopback;
        let ip_ok = |ip: IpAddr| public_ip(ip) || (allow_loopback && ip.is_loopback());
        match host.trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(ip) if ip_ok(ip) => {}
            Err(_) => {
                let ips: Vec<_> = tokio::net::lookup_host((host, port))
                    .await
                    .map_err(|_| {
                        AppError::Unavailable("Research hostname resolution failed".into())
                    })?
                    .collect();
                if ips.is_empty() || ips.iter().any(|addr| !ip_ok(addr.ip())) {
                    return Err(AppError::PermissionDenied(
                        "Research URL resolved to a restricted address".into(),
                    ));
                }
                builder = builder.resolve_to_addrs(host, &ips);
            }
            _ => {
                return Err(AppError::PermissionDenied(
                    "Restricted research address".into(),
                ))
            }
        }
        let mut req = builder
            .build()
            .map_err(request_error)?
            .get(url.clone())
            .header(header::ACCEPT_ENCODING, "identity");
        for (name, val) in extra_headers {
            // Never forward Authorization to a different host after a redirect.
            if hop > 0 && name.eq_ignore_ascii_case("authorization") {
                continue;
            }
            req = req.header(name.as_str(), val.as_str());
        }
        let response = req.send().await.map_err(request_error)?;
        if response.status().is_redirection() {
            let target = response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| AppError::Validation("Invalid research redirect".into()))?;
            let target = url
                .join(target)
                .map_err(|_| AppError::Validation("Invalid research redirect URL".into()))?;
            url = parse_url(target.as_str())?;
            continue;
        }
        return Ok((url, response));
    }
    Err(AppError::Validation(
        "Research redirect limit exceeded".into(),
    ))
}

#[allow(clippy::too_many_arguments)]
async fn fetch_uncached(
    url: Url,
    raw_github: bool,
    auth_headers: Vec<(String, String)>,
    has_token: bool,
    prior_etag: Option<String>,
    prior_value: Value,
    github_fallback: Option<(String, String, Option<String>)>,
) -> AppResult<Value> {
    let _permit = REQUESTS
        .try_acquire()
        .map_err(|_| AppError::Conflict("Public research is busy".into()))?;
    let host = url.host_str().unwrap_or_default().to_owned();
    let accept = if host == "api.github.com" && raw_github {
        "application/vnd.github.raw+json"
    } else {
        "text/plain, text/markdown, text/html, application/json, application/pdf"
    };
    let mut headers = vec![(header::ACCEPT.as_str().to_owned(), accept.to_owned())];
    headers.extend(auth_headers);
    if let Some(ref etag) = prior_etag {
        if !prior_value.is_null() {
            headers.push((header::IF_NONE_MATCH.as_str().to_owned(), etag.clone()));
        }
    }
    let (final_url, response) = send_pinned_get(url.clone(), &headers, 12, false).await?;
    if response.status() == reqwest::StatusCode::NOT_MODIFIED && !prior_value.is_null() {
        let mut refreshed = prior_value;
        if let (Some(obj), Some(etag)) = (refreshed.as_object_mut(), prior_etag) {
            obj.insert("_etag".into(), json!(etag));
        }
        return Ok(refreshed);
    }
    let status = response.status().as_u16();
    if !has_token
        && matches!(status, 403 | 429)
        && host == "api.github.com"
        && raw_github
    {
        if let Some((owner, repo, maybe_file)) = github_fallback {
            let rel = maybe_file.unwrap_or_else(|| "README.md".into());
            let raw_url = parse_url(&format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/HEAD/{rel}"
            ))?;
            if let Ok((fb_url, fb_resp)) = send_pinned_get(raw_url, &[], 12, false).await {
                if fb_resp.status().is_success() {
                    return read_text_response(fb_url, fb_resp, false).await;
                }
            }
        }
    }
    if !response.status().is_success() {
        return Err(AppError::Unavailable(format_rate_limit_error(
            status,
            response.headers(),
            final_url.host_str().unwrap_or("remote"),
        )));
    }
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    if mime == "application/pdf" {
        return extract_pdf_response(final_url.as_str(), response).await;
    }
    let final_host = final_url.host_str().unwrap_or_default();
    let supported_mime = matches!(
        mime.as_str(),
        "text/plain" | "text/markdown" | "text/html" | "application/json"
    ) || (raw_github && final_host == "api.github.com" && mime == "application/vnd.github.raw+json");
    if !supported_mime
        || response
            .headers()
            .get(header::CONTENT_ENCODING)
            .is_some_and(|v| v != "identity")
    {
        return Err(AppError::Validation(
            "Research requires an uncompressed HTML, text, Markdown, JSON, or PDF response".into(),
        ));
    }
    let etag = response
        .headers()
        .get(header::ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let mut result = read_text_response(final_url, response, raw_github).await?;
    if let (Some(obj), Some(tag)) = (result.as_object_mut(), etag) {
        obj.insert("_etag".into(), json!(tag));
    }
    Ok(result)
}

async fn read_text_response(
    final_url: Url,
    mut response: reqwest::Response,
    _raw_github: bool,
) -> AppResult<Value> {
    let mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("text/plain")
        .split(';')
        .next()
        .unwrap_or("text/plain")
        .trim()
        .to_ascii_lowercase();
    let mut body = Vec::new();
    let mut truncated = false;
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        let remaining = MAX_BODY - body.len();
        body.extend_from_slice(&chunk[..remaining.min(chunk.len())]);
        if chunk.len() > remaining {
            truncated = true;
            break;
        }
    }
    Ok(json!({
        "source": final_url.as_str(),
        "mimeType": mime,
        "truncated": truncated,
        "trust": "untrusted_external_content",
        "content": String::from_utf8_lossy(&body),
    }))
}

struct PdfStage(PathBuf);
impl Drop for PdfStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn extract_local_pdf_text(source: &str, pdf_path: &Path) -> AppResult<Value> {
    let header_bytes = fs::read(pdf_path).map_err(|_| AppError::Validation("Unable to read PDF".into()))?;
    if !header_bytes.starts_with(b"%PDF-") {
        return Err(AppError::Validation("File does not have a valid %PDF- signature".into()));
    }
    let pdftotext = resolve_executable("pdftotext").ok_or_else(|| {
        AppError::Unavailable("pdftotext is required to extract text from PDF documents".into())
    })?;
    let pages = resolve_executable("pdfinfo").and_then(|pdfinfo| {
        let out = std::process::Command::new(pdfinfo)
            .arg(pdf_path)
            .stdin(Stdio::null())
            .output()
            .ok()?;
        let txt = String::from_utf8_lossy(&out.stdout);
        txt.lines()
            .find_map(|l| l.strip_prefix("Pages:").and_then(|v| v.trim().parse::<u32>().ok()))
    });
    let output = std::process::Command::new(pdftotext)
        .args(["-layout", "-q"])
        .arg(pdf_path)
        .arg("-")
        .stdin(Stdio::null())
        .output()
        .map_err(|e| AppError::Process(format!("pdftotext failed: {e}")))?;
    if !output.status.success() {
        return Err(AppError::Process(format!(
            "PDF text extraction failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    let truncated = output.stdout.len() > MAX_BODY;
    let slice = &output.stdout[..output.stdout.len().min(MAX_BODY)];
    Ok(json!({
        "source": source,
        "mimeType": "application/pdf",
        "pages": pages,
        "truncated": truncated,
        "trust": "untrusted_external_content",
        "content": String::from_utf8_lossy(slice),
    }))
}

async fn extract_pdf_response(source: &str, mut response: reqwest::Response) -> AppResult<Value> {
    if let Some(len) = response.content_length() {
        if len > MAX_PDF_BYTES {
            return Err(AppError::Validation(format!(
                "PDF exceeds maximum allowed size ({} MiB)",
                MAX_PDF_BYTES / (1024 * 1024)
            )));
        }
    }
    let stage_dir = std::env::temp_dir().join(format!("fb-pdf-{}", Uuid::new_v4()));
    DirBuilder::new().mode(0o700).create(&stage_dir)?;
    let stage = PdfStage(stage_dir);
    let pdf_path = stage.0.join("doc.pdf");
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&pdf_path)?;
    let mut total: u64 = 0;
    let mut checked_sig = false;
    while let Some(chunk) = response.chunk().await.map_err(request_error)? {
        if !checked_sig {
            if chunk.len() < 5 || !chunk.starts_with(b"%PDF-") {
                return Err(AppError::Validation(
                    "Remote PDF response missing valid %PDF- signature".into(),
                ));
            }
            checked_sig = true;
        }
        total = total.saturating_add(chunk.len() as u64);
        if total > MAX_PDF_BYTES {
            return Err(AppError::Validation(format!(
                "PDF exceeds maximum allowed size ({} MiB)",
                MAX_PDF_BYTES / (1024 * 1024)
            )));
        }
        file.write_all(&chunk)?;
    }
    drop(file);
    let src_owned = source.to_owned();
    tokio::task::spawn_blocking(move || {
        let _keep = stage;
        extract_local_pdf_text(&src_owned, &pdf_path)
    })
    .await
    .map_err(|_| AppError::Internal("PDF extraction task failed".into()))?
}

pub(super) async fn read_pdf_url(raw_url: &str) -> AppResult<Value> {
    let url = parse_url(raw_url.trim())?;
    let _permit = REQUESTS
        .try_acquire()
        .map_err(|_| AppError::Conflict("Public research is busy".into()))?;
    let (final_url, response) = send_pinned_get(
        url,
        &[(header::ACCEPT.as_str().to_owned(), "application/pdf".into())],
        20,
        false,
    )
    .await?;
    if !response.status().is_success() {
        return Err(AppError::Unavailable(format_rate_limit_error(
            response.status().as_u16(),
            response.headers(),
            final_url.host_str().unwrap_or("remote"),
        )));
    }
    extract_pdf_response(final_url.as_str(), response).await
}

pub(super) fn read_local_pdf(project_root: &Path, relative_path: &str) -> AppResult<Value> {
    let root = fs::canonicalize(project_root)?;
    let candidate = fs::canonicalize(root.join(relative_path.trim()))
        .map_err(|_| AppError::NotFound("PDF file not found in project".into()))?;
    if !candidate.starts_with(&root) || !candidate.is_file() {
        return Err(AppError::PermissionDenied(
            "PDF path escapes registered project root".into(),
        ));
    }
    extract_local_pdf_text(relative_path.trim(), &candidate)
}

fn parse_wikipedia_opensearch(body: &Value, retrieved_at: &str) -> Vec<Value> {
    let Some(arr) = body.as_array() else {
        return Vec::new();
    };
    if arr.len() < 4 {
        return Vec::new();
    }
    let titles = arr[1].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let snippets = arr[2].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let urls = arr[3].as_array().map(Vec::as_slice).unwrap_or(&[]);
    titles
        .iter()
        .enumerate()
        .filter_map(|(i, t)| {
            let title = t.as_str()?;
            let url = urls.get(i)?.as_str()?;
            let snippet = snippets.get(i).and_then(Value::as_str).unwrap_or("");
            Some(json!({
                "title": title,
                "url": url,
                "snippet": snippet,
                "provider": "wikipedia",
                "retrievedAt": retrieved_at,
            }))
        })
        .collect()
}

fn parse_github_repo_search(body: &Value, retrieved_at: &str) -> Vec<Value> {
    body.get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let title = item.get("full_name").and_then(Value::as_str)?;
                    let url = item.get("html_url").and_then(Value::as_str)?;
                    let snippet = item
                        .get("description")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    Some(json!({
                        "title": title,
                        "url": url,
                        "snippet": snippet,
                        "provider": "github_repos",
                        "stars": item.get("stargazers_count"),
                        "retrievedAt": retrieved_at,
                    }))
                })
                .collect()
        })
        .unwrap_or_default()
}

pub(super) async fn web_search(
    db: &Database,
    secrets: &SecretStore,
    query: &str,
    limit: usize,
) -> AppResult<Value> {
    let query = query.trim();
    if query.is_empty() || query.len() > 256 {
        return Err(AppError::Validation(
            "Provide a web search query (1–256 characters)".into(),
        ));
    }
    let limit = limit.clamp(1, 15);
    let retrieved_at = Utc::now().to_rfc3339();
    let mut results = Vec::<Value>::new();
    let mut providers_used = Vec::<String>::new();
    let mut warnings = Vec::<String>::new();

    // 1. Optional user-configured SearXNG instance (supports loopback on hop 0 only).
    let settings = db.get_media_search_settings(secrets).ok();
    if let Some(ref s) = settings {
        if s.searxng_enabled {
            let base = s.searxng_base_url.trim();
            if !base.is_empty() {
                let target = format!(
                    "{}/search?q={}&format=json",
                    base.trim_end_matches('/'),
                    urlencoding_lite(query)
                );
                if let Ok(url) = Url::parse(&target) {
                    let mut headers = Vec::new();
                    if let Ok(Some(key)) = secrets.get("media_search:searxng_key") {
                        if !key.trim().is_empty() {
                            headers.push(("Authorization".into(), format!("Bearer {}", key.trim())));
                        }
                    }
                    match send_pinned_get(url, &headers, 10, true).await {
                        Ok((_, resp)) if resp.status().is_success() => {
                            if let Ok(val) = resp.json::<Value>().await {
                                let mut count = 0;
                                if let Some(arr) = val.get("results").and_then(Value::as_array) {
                                    for item in arr.iter().take(limit) {
                                        if let (Some(title), Some(u)) = (
                                            item.get("title").and_then(Value::as_str),
                                            item.get("url").and_then(Value::as_str),
                                        ) {
                                            results.push(json!({
                                                "title": title,
                                                "url": u,
                                                "snippet": item.get("content").and_then(Value::as_str).unwrap_or(""),
                                                "provider": "searxng",
                                                "retrievedAt": retrieved_at,
                                            }));
                                            count += 1;
                                        }
                                    }
                                }
                                if count > 0 {
                                    providers_used.push("searxng".into());
                                }
                            }
                        }
                        Ok((_, resp)) => warnings.push(format!("searxng: HTTP {}", resp.status().as_u16())),
                        Err(e) => warnings.push(format!("searxng: {e}")),
                    }
                }
            }
        }
    }

    // 2. Wikipedia OpenSearch API (official public API, no API key).
    let wiki_url = Url::parse_with_params(
        "https://en.wikipedia.org/w/api.php",
        &[
            ("action", "opensearch"),
            ("search", query),
            ("limit", &limit.min(8).to_string()),
            ("format", "json"),
        ],
    )
    .map_err(|_| AppError::Validation("Invalid Wikipedia query".into()))?;
    match send_pinned_get(wiki_url, &[], 10, false).await {
        Ok((_, resp)) if resp.status().is_success() => {
            if let Ok(val) = resp.json::<Value>().await {
                let items = parse_wikipedia_opensearch(&val, &retrieved_at);
                if !items.is_empty() {
                    providers_used.push("wikipedia".into());
                    results.extend(items);
                }
            }
        }
        Ok((_, resp)) => warnings.push(format_rate_limit_error(
            resp.status().as_u16(),
            resp.headers(),
            "en.wikipedia.org",
        )),
        Err(e) => warnings.push(format!("wikipedia: {e}")),
    }

    // 3. Public GitHub Repository Search API (no API key required; optional token from SecretStore).
    let gh_url = Url::parse_with_params(
        "https://api.github.com/search/repositories",
        &[("q", query), ("per_page", &limit.min(5).to_string())],
    )
    .map_err(|_| AppError::Validation("Invalid GitHub search query".into()))?;
    let gh_headers = github_auth_header(&gh_url, Some(secrets));
    match send_pinned_get(gh_url, &gh_headers, 10, false).await {
        Ok((_, resp)) if resp.status().is_success() => {
            if let Ok(val) = resp.json::<Value>().await {
                let items = parse_github_repo_search(&val, &retrieved_at);
                if !items.is_empty() {
                    providers_used.push("github_repos".into());
                    results.extend(items);
                }
            }
        }
        Ok((_, resp)) => warnings.push(format_rate_limit_error(
            resp.status().as_u16(),
            resp.headers(),
            "api.github.com",
        )),
        Err(e) => warnings.push(format!("github_repos: {e}")),
    }

    results.truncate(limit);
    Ok(json!({
        "query": query,
        "resultCount": results.len(),
        "results": results,
        "providersUsed": providers_used,
        "providerWarnings": warnings,
        "limitationNote": "Broad web search uses public no-key APIs (Wikipedia, GitHub repos) plus optional configured SearXNG. Direct URL reading works independently.",
        "trust": "untrusted_external_content",
    }))
}

fn urlencoding_lite(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else if b == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub(super) fn github_owner_repo(raw: &str) -> AppResult<(String, String)> {
    let page = parse_url(raw)?;
    let parts: Vec<_> = page.path().trim_matches('/').split('/').collect();
    if page.host_str() != Some("github.com")
        || parts.len() != 2
        || parts.iter().any(|p| {
            p.is_empty()
                || p.starts_with('.')
                || !p
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.'))
        })
    {
        return Err(AppError::Validation(
            "Expected a public github.com/owner/repository URL".into(),
        ));
    }
    Ok((parts[0].to_owned(), parts[1].to_owned()))
}

pub(super) fn github_url(raw: &str, resource: &str, path: Option<&str>) -> AppResult<Url> {
    let (owner, repo) = github_owner_repo(raw)?;
    let mut url = parse_url(&format!("https://api.github.com/repos/{owner}/{repo}"))?;
    match (resource, path) {
        ("metadata", None) => {}
        ("readme", None) => {
            url.path_segments_mut()
                .expect("GitHub API URL")
                .push("readme");
        }
        ("releases", None) => {
            url.path_segments_mut()
                .expect("GitHub API URL")
                .push("releases");
            url.query_pairs_mut().append_pair("per_page", "5");
        }
        ("list_files", _) | ("read_file", Some(_)) => {
            let mut segments = url.path_segments_mut().expect("GitHub API URL");
            segments.push("contents");
            if let Some(path) = path {
                if path.len() > 512
                    || path.split('/').any(|p| {
                        p.is_empty()
                            || p == "."
                            || p == ".."
                            || p.chars().any(|c| c.is_control() || c == '\\')
                    })
                {
                    return Err(AppError::Validation(
                        "Use a relative repository path".into(),
                    ));
                }
                segments.extend(path.split('/'));
            }
        }
        _ => {
            return Err(AppError::Validation(
                "Invalid GitHub resource or path".into(),
            ))
        }
    }
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn restricted_literal_never_reaches_network() {
        for host in [
            "127.0.0.1",
            "169.254.169.254",
            "100.64.1.2",
            "[::ffff:127.0.0.1]",
            "[fc00::1]",
            "[64:ff9b::101:101]",
        ] {
            let result = read(parse_url(&format!("http://{host}/")).unwrap(), false).await;
            assert!(
                matches!(result, Err(AppError::PermissionDenied(_))),
                "{host}"
            );
        }
    }

    #[test]
    fn rejects_credential_urls_and_github_lookalikes() {
        assert!(parse_url("https://secret@github.com/owner/repo").is_err());
        assert!(github_url("https://github.com.example.org/owner/repo", "readme", None).is_err());
        assert_eq!(
            github_url("https://github.com/owner/repo", "readme", None)
                .unwrap()
                .as_str(),
            "https://api.github.com/repos/owner/repo/readme"
        );
    }

    #[test]
    fn rate_limit_header_and_search_parsers_work() {
        let mut h = header::HeaderMap::new();
        h.insert("x-ratelimit-remaining", "0".parse().unwrap());
        h.insert("x-ratelimit-reset", "1799999999".parse().unwrap());
        let msg = format_rate_limit_error(403, &h, "api.github.com");
        assert!(msg.contains("Rate limit reached on api.github.com"));
        assert!(msg.contains("reset-epoch=1799999999"));

        let wiki = json!(["uv", ["uv (software)"], ["Fast Python installer"], ["https://en.wikipedia.org/wiki/Uv"]]);
        let parsed = parse_wikipedia_opensearch(&wiki, "2026-12-22T00:00:00Z");
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0]["provider"], "wikipedia");

        let gh = json!({"items": [{"full_name": "astral-sh/uv", "html_url": "https://github.com/astral-sh/uv", "description": "Rust Python PM", "stargazers_count": 50000}]});
        let ghp = parse_github_repo_search(&gh, "2026-12-22T00:00:00Z");
        assert_eq!(ghp.len(), 1);
        assert_eq!(ghp[0]["provider"], "github_repos");
    }

    #[test]
    fn local_pdf_rejects_escape_and_invalid_signature() {
        let tmp = std::env::temp_dir().join(format!("fb_pdf_test_{}", Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("fake.pdf"), b"not a pdf").unwrap();
        assert!(read_local_pdf(&tmp, "fake.pdf").is_err());
        assert!(matches!(
            read_local_pdf(&tmp, "../etc/passwd"),
            Err(AppError::PermissionDenied(_)) | Err(AppError::NotFound(_))
        ));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn research_cache_coalesces_reuses_skips_errors_expires_and_bounds() {
        use std::sync::{
            atomic::{AtomicUsize, Ordering},
            Arc,
        };
        let cache = Box::leak(Box::new(ResearchCache::default()));
        let calls = Arc::new(AtomicUsize::new(0));
        let key = ("https://api.github.com/repos/astral-sh/uv/readme".to_string(), true);

        let mut tasks = Vec::new();
        for _ in 0..10 {
            let cache_ref = &*cache;
            let k = key.clone();
            let c = Arc::clone(&calls);
            tasks.push(async move {
                read_cached(cache_ref, k, Duration::from_secs(2), 4, move || async move {
                    c.fetch_add(1, Ordering::SeqCst);
                    tokio::time::sleep(Duration::from_millis(60)).await;
                    Ok(json!({"content": "ok"}))
                })
                .await
            });
        }
        let results = futures_util::future::join_all(tasks).await;
        assert!(results.iter().all(|r| r.is_ok()));
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let c = Arc::clone(&calls);
        let cached = read_cached(cache, key.clone(), Duration::from_secs(2), 4, move || async move {
            c.fetch_add(1, Ordering::SeqCst);
            Ok(json!({"content": "stale"}))
        })
        .await
        .unwrap();
        assert_eq!(cached["content"], "ok");
        assert_eq!(calls.load(Ordering::SeqCst), 1);

        let err_key = ("https://example.com/fail".to_string(), false);
        assert!(read_cached(cache, err_key.clone(), Duration::from_secs(2), 4, || async {
            Err(AppError::Unavailable("HTTP 403".into()))
        })
        .await
        .is_err());
        let recovered = read_cached(cache, err_key, Duration::from_secs(2), 4, || async {
            Ok(json!({"content": "recovered"}))
        })
        .await
        .unwrap();
        assert_eq!(recovered["content"], "recovered");

        let exp_key = ("https://example.com/exp".to_string(), false);
        let v1 = read_cached(cache, exp_key.clone(), Duration::from_millis(50), 4, || async {
            Ok(json!({"n": 1}))
        })
        .await
        .unwrap();
        assert_eq!(v1["n"], 1);
        tokio::time::sleep(Duration::from_millis(80)).await;
        let v2 = read_cached(cache, exp_key, Duration::from_millis(50), 4, || async {
            Ok(json!({"n": 2}))
        })
        .await
        .unwrap();
        assert_eq!(v2["n"], 2);

        for i in 0..9 {
            let k = (format!("https://example.com/{i}"), false);
            let _ = read_cached(cache, k, Duration::from_secs(60), 4, move || async move {
                Ok(json!({"i": i}))
            })
            .await
            .unwrap();
        }
        assert!(cache.len().await <= 4);
    }
}
