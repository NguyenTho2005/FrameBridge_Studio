//! Universal image search, media asset discovery, license tracking, streaming download,
//! content-hash deduplication, and safe local image optimization shared across the
//! Native Tool Broker, MCP server, and legacy CLI bridge.
use super::broker_research::{github_url, parse_url, read_cached, send_pinned_get, ResearchCache};
use crate::{
    audio_studio::{agent_bridge::AudioToolContext, storage::available_disk_bytes},
    db::{
        models::{CustomMediaSearchProvider, ProjectMediaAssetRecord},
        Database,
    },
    error::{AppError, AppResult},
    paths::{ensure_within_root, resolve_executable, AppPaths, SecretStore},
};
use chrono::Utc;
use percent_encoding::{utf8_percent_encode, NON_ALPHANUMERIC};
use regex::Regex;
use reqwest::{header, Url};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, DirBuilder, File, OpenOptions},
    io::Write,
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, OnceLock},
    time::Duration,
};
use tokio::sync::{watch, Semaphore};
use uuid::Uuid;

static DOWNLOAD_JOBS: Semaphore = Semaphore::const_new(2);
const SEARCH_CACHE_TTL: Duration = Duration::from_secs(120);
const SEARCH_CACHE_MAX: usize = 32;
const MAX_JSON_BYTES: usize = 512 * 1024;
const MIN_FREE_DISK_BYTES: u64 = 128 * 1024 * 1024;

fn search_cache() -> &'static ResearchCache {
    static CACHE: OnceLock<ResearchCache> = OnceLock::new();
    CACHE.get_or_init(ResearchCache::default)
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaSearchRequest {
    pub query: Option<String>,
    pub kind: Option<String>,
    pub repo_url: Option<String>,
    pub provider: Option<String>,
    #[serde(default)]
    pub commercial_only: bool,
    pub limit: Option<usize>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaDownloadRequest {
    pub url: String,
    pub provider_id: Option<String>,
    pub author: Option<String>,
    pub license: Option<String>,
    pub license_url: Option<String>,
    pub attribution: Option<String>,
    #[serde(default)]
    pub license_verified: bool,
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    #[serde(default = "default_true")]
    pub preserve_original: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MediaTransformRequest {
    pub relative_path: String,
    pub operation: String, // "resize" | "convert" | "optimize"
    pub max_width: Option<u32>,
    pub max_height: Option<u32>,
    pub format: Option<String>,
    pub quality: Option<u8>,
}

fn default_true() -> bool {
    true
}

/// Classifies a license string conservatively. Never infers commercial permission
/// when missing or unrecognized, and never upgrades an unverified source to verified.
pub fn classify_license(
    raw: Option<&str>,
    verified_source: bool,
) -> (Option<String>, bool, &'static str) {
    let Some(clean) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return (None, false, "unknown");
    };
    let low = clean.to_ascii_lowercase();
    if low.contains("-nc")
        || low.contains("noncommercial")
        || low.contains("non-commercial")
        || low.contains("nc-")
        || low == "nc"
    {
        return (Some(clean.into()), verified_source, "non_commercial");
    }
    // A provider hint, repository SPDX label or agent claim is not file-level evidence.
    if !verified_source {
        return (Some(clean.into()), false, "unknown");
    }
    let normalized = low.split_whitespace().collect::<Vec<_>>().join("-");
    if matches!(normalized.as_str(), "cc0" | "cc0-1.0" | "pdm" | "public-domain" | "unlicense") {
        return (Some(clean.into()), true, "allowed");
    }
    let name = normalized.strip_prefix("cc-").unwrap_or(&normalized);
    let family = name.rsplit_once('-').filter(|(_, v)| matches!(*v, "1.0" | "2.0" | "2.5" | "3.0" | "4.0"))
        .map_or(name, |(family, _)| family);
    if matches!(family, "by" | "by-sa")
        || matches!(normalized.as_str(), "mit" | "isc" | "apache-2.0" | "bsd-2-clause" | "bsd-3-clause")
    {
        return (Some(clean.into()), true, "attribution_required");
    }
    (Some(clean.into()), false, "unknown")
}

fn strip_html(raw: &str) -> String {
    static TAG_RE: OnceLock<Regex> = OnceLock::new();
    let re = TAG_RE.get_or_init(|| Regex::new(r"<[^>]+>").expect("valid tag regex"));
    re.replace_all(raw, "")
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn encode_query(raw: &str) -> String {
    utf8_percent_encode(raw.trim(), NON_ALPHANUMERIC).to_string()
}

fn build_openverse_url(query: &str, kind: &str, commercial_only: bool, limit: usize) -> String {
    let endpoint = if kind == "audio" {
        "https://api.openverse.org/v1/audio/"
    } else {
        "https://api.openverse.org/v1/images/"
    };
    let mut url = format!("{endpoint}?q={}&page_size={limit}", encode_query(query));
    if kind == "illustration" {
        url.push_str("&category=illustration");
    } else if kind == "svg" {
        url.push_str("&extension=svg");
    } else if kind == "transparent_png" {
        url.push_str("&extension=png");
    }
    if commercial_only {
        url.push_str("&license_type=commercial");
    }
    url
}

pub fn parse_openverse_results(body: &Value, kind: &str, commercial_only: bool) -> Vec<Value> {
    let mut out = Vec::new();
    let Some(items) = body.get("results").and_then(Value::as_array) else {
        return out;
    };
    for item in items {
        let Some(url) = item.get("url").and_then(Value::as_str) else {
            continue;
        };
        let license_code = item.get("license").and_then(Value::as_str);
        let version = item.get("license_version").and_then(Value::as_str);
        let raw_license = license_code.map(|c| match version {
            Some(v) if !v.is_empty() && !c.contains(v) => format!("{c}-{v}"),
            _ => c.to_owned(),
        });
        let (license, verified, commercial_use) = classify_license(raw_license.as_deref(), true);
        if commercial_only && !matches!(commercial_use, "allowed" | "attribution_required") {
            continue;
        }
        out.push(json!({
            "providerId": "openverse",
            "sourceProvider": item.get("provider").and_then(Value::as_str),
            "kind": kind,
            "title": item.get("title").and_then(Value::as_str).unwrap_or(""),
            "url": url,
            "thumbnailUrl": item.get("thumbnail").and_then(Value::as_str),
            "landingUrl": item.get("foreign_landing_url").and_then(Value::as_str),
            "author": item.get("creator").and_then(Value::as_str),
            "license": license,
            "licenseUrl": item.get("license_url").and_then(Value::as_str),
            "attribution": item.get("attribution").and_then(Value::as_str),
            "licenseVerified": verified,
            "commercialUse": commercial_use,
            "width": item.get("width").and_then(Value::as_u64),
            "height": item.get("height").and_then(Value::as_u64),
            "fileType": item.get("filetype").and_then(Value::as_str),
            "fileSize": item.get("filesize").and_then(Value::as_u64),
        }));
    }
    out
}

pub fn parse_wikimedia_results(
    body: &Value,
    commercial_only: bool,
) -> (Vec<Value>, Option<String>) {
    if let Some(err) = body.get("error") {
        let code = err.get("code").and_then(Value::as_str).unwrap_or("wikimedia_error");
        let info = err.get("info").and_then(Value::as_str).unwrap_or("Wikimedia search unavailable");
        return (vec![], Some(format!("{code}: {info}")));
    }
    let mut out = Vec::new();
    let Some(pages) = body
        .pointer("/query/pages")
        .and_then(Value::as_object)
    else {
        return (out, None);
    };
    for page in pages.values() {
        let Some(info) = page
            .get("imageinfo")
            .and_then(Value::as_array)
            .and_then(|arr| arr.first())
        else {
            continue;
        };
        let Some(url) = info.get("url").and_then(Value::as_str) else {
            continue;
        };
        let meta = info.get("extmetadata").and_then(Value::as_object);
        let meta_str = |key: &str| {
            meta.and_then(|m| m.get(key))
                .and_then(|v| v.get("value"))
                .and_then(Value::as_str)
                .map(strip_html)
                .filter(|s| !s.is_empty())
        };
        let raw_license = meta_str("LicenseShortName");
        let (license, verified, commercial_use) = classify_license(raw_license.as_deref(), true);
        if commercial_only && !matches!(commercial_use, "allowed" | "attribution_required") {
            continue;
        }
        let author = meta_str("Artist").or_else(|| meta_str("Credit"));
        let license_url = meta_str("LicenseUrl");
        let title = page
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("")
            .strip_prefix("File:")
            .unwrap_or_else(|| page.get("title").and_then(Value::as_str).unwrap_or(""));
        let attribution = match (&author, &license) {
            (Some(a), Some(l)) => Some(format!("{title} by {a} ({l})")),
            (None, Some(l)) => Some(format!("{title} ({l})")),
            _ => None,
        };
        out.push(json!({
            "providerId": "wikimedia",
            "kind": if info.get("mime").and_then(Value::as_str) == Some("image/svg+xml") { "svg" } else { "image" },
            "title": title,
            "url": url,
            "thumbnailUrl": info.get("thumburl").and_then(Value::as_str),
            "landingUrl": info.get("descriptionurl").and_then(Value::as_str),
            "author": author,
            "license": license,
            "licenseUrl": license_url,
            "attribution": attribution,
            "licenseVerified": verified,
            "commercialUse": commercial_use,
            "width": info.get("width").and_then(Value::as_u64),
            "height": info.get("height").and_then(Value::as_u64),
            "mimeType": info.get("mime").and_then(Value::as_str),
            "fileSize": info.get("size").and_then(Value::as_u64),
        }));
    }
    (out, None)
}

fn is_badge_host(url: &str) -> bool {
    let Ok(parsed) = Url::parse(url) else {
        return false;
    };
    matches!(
        parsed.host_str().unwrap_or_default().to_ascii_lowercase().as_str(),
        "img.shields.io" | "shields.io" | "codecov.io" | "badge.fury.io" | "coveralls.io"
    )
}

pub fn extract_github_readme_assets(
    readme: &str,
    owner: &str,
    repo: &str,
    branch: &str,
    spdx_license: Option<&str>,
) -> Vec<Value> {
    static MD_RE: OnceLock<Regex> = OnceLock::new();
    static IMG_RE: OnceLock<Regex> = OnceLock::new();
    let md_re = MD_RE.get_or_init(|| Regex::new(r"!\[([^\]]*)\]\(([^)\s]+)").expect("md regex"));
    let img_re = IMG_RE.get_or_init(|| {
        Regex::new(r#"(?i)<img[^>]+src=["']([^"']+)["'](?:[^>]*alt=["']([^"']*)["'])?"#)
            .expect("img regex")
    });
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let mut push_asset = |raw_url: &str, alt: &str| {
        let trimmed = raw_url.trim().trim_matches(['<', '>']);
        if trimmed.is_empty() || trimmed.starts_with("data:") {
            return;
        }
        let lower = trimmed.to_ascii_lowercase();
        let (resolved, same_repo) = if lower.starts_with("http://") || lower.starts_with("https://") {
            let repo_raw = format!("https://raw.githubusercontent.com/{owner}/{repo}/").to_ascii_lowercase();
            let repo_blob = format!("https://github.com/{owner}/{repo}/raw/").to_ascii_lowercase();
            let is_same = lower.starts_with(&repo_raw) || lower.starts_with(&repo_blob);
            (trimmed.to_owned(), is_same)
        } else {
            let rel = trimmed.trim_start_matches("./").trim_start_matches('/');
            if rel.split('/').any(|s| s == ".." || s.is_empty()) {
                return;
            }
            (
                format!("https://raw.githubusercontent.com/{owner}/{repo}/{branch}/{rel}"),
                true,
            )
        };
        if is_badge_host(&resolved) {
            return;
        }
        let path_part = resolved.split('?').next().unwrap_or(&resolved).to_ascii_lowercase();
        let is_media = [".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"]
            .iter()
            .any(|ext| path_part.ends_with(ext));
        if !is_media || !seen.insert(resolved.clone()) {
            return;
        }
        let (license, verified, commercial_use) = if same_repo {
            classify_license(spdx_license, false)
        } else {
            (None, false, "unknown")
        };
        let title = if alt.trim().is_empty() {
            path_part.rsplit('/').next().unwrap_or("asset").to_owned()
        } else {
            alt.trim().to_owned()
        };
        let kind = if path_part.ends_with(".svg") { "svg" } else { "image" };
        out.push(json!({
            "providerId": "github_assets",
            "kind": kind,
            "title": title,
            "url": resolved,
            "landingUrl": format!("https://github.com/{owner}/{repo}"),
            "author": owner,
            "license": license,
            "licenseUrl": None::<String>,
            "attribution": if same_repo {
                license.as_ref().map(|l| format!("{owner}/{repo} ({l})"))
            } else {
                None
            },
            "licenseVerified": verified,
            "commercialUse": commercial_use,
            "sameRepository": same_repo,
        }));
    };
    for cap in md_re.captures_iter(readme) {
        push_asset(&cap[2], &cap[1]);
    }
    for cap in img_re.captures_iter(readme) {
        push_asset(&cap[1], cap.get(2).map_or("", |m| m.as_str()));
    }
    out
}

async fn read_bounded_bytes(mut resp: reqwest::Response, max_bytes: usize) -> AppResult<Vec<u8>> {
    let mut buf = Vec::new();
    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|_| AppError::Unavailable("Media provider response interrupted".into()))?
    {
        if buf.len().saturating_add(chunk.len()) > max_bytes {
            return Err(AppError::Validation(
                "Media provider JSON response exceeded size limit".into(),
            ));
        }
        buf.extend_from_slice(&chunk);
    }
    Ok(buf)
}

async fn fetch_json_cached(
    raw_url: String,
    headers: Vec<(String, String)>,
    allow_loopback: bool,
) -> AppResult<Value> {
    let key = (raw_url.clone(), allow_loopback);
    read_cached(search_cache(), key, SEARCH_CACHE_TTL, SEARCH_CACHE_MAX, move || async move {
        let url = if allow_loopback {
            Url::parse(&raw_url)
                .map_err(|_| AppError::Validation("Invalid configured search URL".into()))?
        } else {
            parse_url(&raw_url)?
        };
        let (_, resp) = send_pinned_get(url, &headers, 12, allow_loopback).await?;
        if !resp.status().is_success() {
            return Err(AppError::Unavailable(format!(
                "Media provider returned HTTP {}",
                resp.status().as_u16()
            )));
        }
        let bytes = read_bounded_bytes(resp, MAX_JSON_BYTES).await?;
        serde_json::from_slice(&bytes)
            .map_err(|_| AppError::Unavailable("Media provider returned invalid JSON".into()))
    })
    .await
}

fn validate_configured_base_url(raw: &str) -> AppResult<(Url, bool)> {
    let parsed = Url::parse(raw.trim())
        .map_err(|_| AppError::Validation("Invalid configured search URL".into()))?;
    if !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.host_str().is_none()
    {
        return Err(AppError::Validation(
            "Configured search endpoint must be HTTP(S) without embedded credentials".into(),
        ));
    }
    let is_loopback = matches!(
        parsed.host_str().map(|h| h.trim_matches(['[', ']'])),
        Some("127.0.0.1" | "::1" | "localhost")
    );
    Ok((parsed, is_loopback))
}

fn parse_custom_provider_results(
    provider: &CustomMediaSearchProvider,
    body: &Value,
    kind: &str,
) -> Vec<Value> {
    let ptr = format!(
        "/{}",
        provider
            .results_path
            .trim_matches('/')
            .replace('.', "/")
    );
    let Some(items) = body.pointer(&ptr).and_then(Value::as_array) else {
        return vec![];
    };
    let get_str = |obj: &Value, field: &str| {
        obj.get(field).and_then(Value::as_str).map(str::to_owned)
    };
    let mut out = Vec::new();
    for item in items {
        let Some(url) = get_str(item, &provider.url_field) else {
            continue;
        };
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            continue;
        }
        let raw_license = provider
            .license_field
            .as_deref()
            .and_then(|f| get_str(item, f));
        let (license, verified, commercial_use) =
            classify_license(raw_license.as_deref(), false);
        out.push(json!({
            "providerId": format!("custom:{}", provider.id),
            "kind": kind,
            "title": get_str(item, &provider.title_field).unwrap_or_default(),
            "url": url,
            "author": provider.author_field.as_deref().and_then(|f| get_str(item, f)),
            "license": license,
            "licenseVerified": verified,
            "commercialUse": commercial_use,
            "width": provider.width_field.as_deref().and_then(|f| item.get(f)).and_then(Value::as_u64),
            "height": provider.height_field.as_deref().and_then(|f| item.get(f)).and_then(Value::as_u64),
            "mimeType": provider.mime_field.as_deref().and_then(|f| get_str(item, f)),
        }));
    }
    out
}

pub async fn search_media(
    db: &Database,
    secrets: &SecretStore,
    req: &MediaSearchRequest,
) -> AppResult<Value> {
    let settings = db.get_media_search_settings(secrets)?;
    let kind = req
        .kind
        .as_deref()
        .unwrap_or("image")
        .trim()
        .to_ascii_lowercase();
    let limit = req.limit.unwrap_or(8).clamp(1, 20);
    let query = req.query.as_deref().unwrap_or("").trim();
    let want_provider = req.provider.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if query.is_empty() && req.repo_url.as_deref().unwrap_or("").trim().is_empty() {
        return Err(AppError::Validation(
            "Provide a search query or a public GitHub repoUrl".into(),
        ));
    }

    let mut results = Vec::<Value>::new();
    let mut providers_used = Vec::<String>::new();
    let mut warnings = Vec::<String>::new();

    // 1. GitHub repository assets (no API key required; optional token via Settings).
    if let Some(repo_url) = req.repo_url.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        if settings.github_assets_enabled
            && want_provider.is_none_or(|p| p == "github_assets" || p == "all")
        {
            let page = parse_url(repo_url)?;
            let parts: Vec<_> = page.path().trim_matches('/').split('/').collect();
            if page.host_str() == Some("github.com") && parts.len() == 2 {
                let (owner, repo) = (parts[0], parts[1]);
                let mut gh_headers = vec![("accept".to_owned(), "application/vnd.github+json".to_owned())];
                if let Some(tok) = secrets.get("media_search:github")? {
                    gh_headers.push(("authorization".to_owned(), format!("Bearer {tok}")));
                }
                let meta_url = github_url(repo_url, "metadata", None)?.to_string();
                match fetch_json_cached(meta_url, gh_headers.clone(), false).await {
                    Ok(meta) => {
                        let branch = meta
                            .get("default_branch")
                            .and_then(Value::as_str)
                            .unwrap_or("main");
                        let spdx = meta
                            .pointer("/license/spdx_id")
                            .and_then(Value::as_str)
                            .filter(|s| *s != "NOASSERTION");
                        let readme_api = github_url(repo_url, "readme", None)?;
                        let mut raw_headers = vec![(
                            "accept".to_owned(),
                            "application/vnd.github.raw+json".to_owned(),
                        )];
                        if let Some(tok) = secrets.get("media_search:github")? {
                            raw_headers.push(("authorization".to_owned(), format!("Bearer {tok}")));
                        }
                        if let Ok((_, resp)) = send_pinned_get(readme_api, &raw_headers, 12, false).await {
                            if resp.status().is_success() {
                                if let Ok(bytes) = read_bounded_bytes(resp, MAX_JSON_BYTES).await {
                                    let text = String::from_utf8_lossy(&bytes);
                                    let found = extract_github_readme_assets(&text, owner, repo, branch, spdx);
                                    results.extend(found.into_iter().take(limit));
                                }
                            } else {
                                warnings.push(format!("github_assets readme HTTP {}", resp.status().as_u16()));
                            }
                        }
                        // Also check common asset folders (shallow, single level).
                        for folder in ["assets", "images", "screenshots", "docs/images"] {
                            if results.len() >= limit {
                                break;
                            }
                            if let Ok(list_url) = github_url(repo_url, "list_files", Some(folder)) {
                                if let Ok(entries) = fetch_json_cached(list_url.to_string(), gh_headers.clone(), false).await {
                                    if let Some(items) = entries.as_array() {
                                        for item in items {
                                            if results.len() >= limit {
                                                break;
                                            }
                                            let Some(dl) = item.get("download_url").and_then(Value::as_str) else {
                                                continue;
                                            };
                                            let name = item.get("name").and_then(Value::as_str).unwrap_or("asset");
                                            let low = name.to_ascii_lowercase();
                                            if ![".png", ".jpg", ".jpeg", ".webp", ".gif", ".svg"].iter().any(|e| low.ends_with(e)) {
                                                continue;
                                            }
                                            if results.iter().any(|r| r["url"].as_str() == Some(dl)) {
                                                continue;
                                            }
                                            let (license, verified, commercial_use) = classify_license(spdx, false);
                                            results.push(json!({
                                                "providerId": "github_assets",
                                                "kind": if low.ends_with(".svg") { "svg" } else { "image" },
                                                "title": name,
                                                "url": dl,
                                                "landingUrl": item.get("html_url").and_then(Value::as_str),
                                                "author": owner,
                                                "license": license,
                                                "attribution": license.as_ref().map(|l| format!("{owner}/{repo} ({l})")),
                                                "licenseVerified": verified,
                                                "commercialUse": commercial_use,
                                                "fileSize": item.get("size").and_then(Value::as_u64),
                                            }));
                                        }
                                    }
                                }
                            }
                        }
                        providers_used.push("github_assets".into());
                    }
                    Err(e) => warnings.push(format!("github_assets: {e}")),
                }
            } else {
                warnings.push("github_assets: repoUrl must be https://github.com/owner/repo".into());
            }
        }
    }

    if !query.is_empty() && kind == "stock_video" && want_provider.is_none_or(|p| p == "all") {
        warnings.push("No built-in no-key stock video provider is enabled; configure SearXNG or a custom provider in Settings -> Media Search.".into());
    }

    // 2. Openverse (no API key required; optional OAuth token via Settings).
    if !query.is_empty()
        && settings.openverse_enabled
        && kind != "stock_video"
        && want_provider.is_none_or(|p| p == "openverse" || p == "all")
    {
        let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
        if let Some(tok) = secrets.get("media_search:openverse")? {
            headers.push(("authorization".to_owned(), format!("Bearer {tok}")));
        }
        let ov_url = build_openverse_url(query, &kind, req.commercial_only, limit);
        match fetch_json_cached(ov_url, headers, false).await {
            Ok(body) => {
                results.extend(parse_openverse_results(&body, &kind, req.commercial_only));
                providers_used.push("openverse".into());
            }
            Err(e) => warnings.push(format!("openverse: {e}")),
        }
    }

    // 3. Wikimedia Commons (no API key required).
    if !query.is_empty()
        && settings.wikimedia_enabled
        && matches!(kind.as_str(), "image" | "illustration" | "icon" | "svg" | "transparent_png" | "background" | "texture" | "screenshot")
        && want_provider.is_none_or(|p| p == "wikimedia" || p == "all")
    {
        let wm_query = if kind == "svg" || kind == "icon" {
            format!("{query} filetype:svg")
        } else {
            query.to_owned()
        };
        let wm_url = format!(
            "https://commons.wikimedia.org/w/api.php?action=query&generator=search&gsrnamespace=6&gsrsearch={}&gsrlimit={limit}&prop=imageinfo&iiprop=url|mime|size|extmetadata&iiurlwidth=480&format=json",
            encode_query(&wm_query)
        );
        match fetch_json_cached(wm_url, vec![("accept".to_owned(), "application/json".to_owned())], false).await {
            Ok(body) => {
                let (items, warn) = parse_wikimedia_results(&body, req.commercial_only);
                if let Some(w) = warn {
                    warnings.push(format!("wikimedia: {w}"));
                } else {
                    results.extend(items);
                    providers_used.push("wikimedia".into());
                }
            }
            Err(e) => warnings.push(format!("wikimedia: {e}")),
        }
    }

    // 4. Optional SearXNG (user-configured).
    if !query.is_empty()
        && settings.searxng_enabled
        && !settings.searxng_base_url.trim().is_empty()
        && want_provider.is_none_or(|p| p == "searxng" || p == "all")
    {
        match validate_configured_base_url(&settings.searxng_base_url) {
            Ok((base, allow_loopback)) => {
                let url = format!(
                    "{}/search?q={}&categories=images&format=json",
                    base.as_str().trim_end_matches('/'),
                    encode_query(query)
                );
                let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
                if let (Some(h), Some(tok)) = (
                    settings.searxng_auth_header.as_deref().filter(|s| !s.trim().is_empty()),
                    secrets.get("media_search:searxng")?,
                ) {
                    headers.push((h.to_owned(), tok));
                }
                match fetch_json_cached(url, headers, allow_loopback).await {
                    Ok(body) => {
                        if let Some(items) = body.get("results").and_then(Value::as_array) {
                            for item in items.iter().take(limit) {
                                let Some(img_url) = item
                                    .get("img_src")
                                    .or_else(|| item.get("url"))
                                    .and_then(Value::as_str)
                                else {
                                    continue;
                                };
                                results.push(json!({
                                    "providerId": "searxng",
                                    "kind": kind,
                                    "title": item.get("title").and_then(Value::as_str).unwrap_or(""),
                                    "url": img_url,
                                    "thumbnailUrl": item.get("thumbnail_src").and_then(Value::as_str),
                                    "landingUrl": item.get("url").and_then(Value::as_str),
                                    "license": None::<String>,
                                    "licenseVerified": false,
                                    "commercialUse": "unknown",
                                }));
                            }
                            providers_used.push("searxng".into());
                        }
                    }
                    Err(e) => warnings.push(format!("searxng: {e}")),
                }
            }
            Err(e) => warnings.push(format!("searxng: {e}")),
        }
    }

    // 5. Optional custom user-configured search providers.
    if !query.is_empty() {
        for provider in &settings.custom_providers {
            let tag = format!("custom:{}", provider.id);
            if !provider.enabled
                || !want_provider.is_none_or(|p| p == provider.id || p == tag || p == "all")
            {
                continue;
            }
            let rendered = provider
                .endpoint_url
                .replace("{query}", &encode_query(query))
                .replace("{limit}", &limit.to_string())
                .replace("{kind}", &encode_query(&kind));
            match validate_configured_base_url(&rendered) {
                Ok((_, allow_loopback)) => {
                    let mut headers = vec![("accept".to_owned(), "application/json".to_owned())];
                    let sref = provider
                        .secret_ref
                        .clone()
                        .unwrap_or_else(|| format!("media_search:custom:{}", provider.id));
                    if let (Some(h), Some(tok)) = (
                        provider.auth_header.as_deref().filter(|s| !s.trim().is_empty()),
                        secrets.get(&sref)?,
                    ) {
                        headers.push((h.to_owned(), tok));
                    }
                    match fetch_json_cached(rendered, headers, allow_loopback).await {
                        Ok(body) => {
                            let parsed = parse_custom_provider_results(provider, &body, &kind);
                            results.extend(parsed.into_iter().take(limit));
                            providers_used.push(tag);
                        }
                        Err(e) => warnings.push(format!("{tag}: {e}")),
                    }
                }
                Err(e) => warnings.push(format!("{tag}: {e}")),
            }
        }
    }

    // Apply the same policy to every adapter, including custom search and GitHub.
    if req.commercial_only {
        results.retain(|row| row["licenseVerified"] == true
            && matches!(row["commercialUse"].as_str(), Some("allowed" | "attribution_required")));
    }
    results.truncate(limit);
    Ok(json!({
        "query": query,
        "kind": kind,
        "providersUsed": providers_used,
        "providerWarnings": warnings,
        "resultCount": results.len(),
        "results": results,
        "trust": "untrusted_external_content",
    }))
}

fn extension_for_mime_or_url(mime: &str, url: &str) -> Option<&'static str> {
    Some(match mime {
        "image/png" => "png",
        "image/jpeg" => "jpg",
        "image/webp" => "webp",
        "image/gif" => "gif",
        "image/svg+xml" => "svg",
        "video/mp4" => "mp4",
        "video/webm" => "webm",
        "video/quicktime" => "mov",
        "audio/mpeg" => "mp3",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/ogg" => "ogg",
        "audio/flac" => "flac",
        "audio/mp4" => "m4a",
        _ => {
            let p = url.split('?').next().unwrap_or(url).to_ascii_lowercase();
            if p.ends_with(".png") {
                "png"
            } else if p.ends_with(".jpg") || p.ends_with(".jpeg") {
                "jpg"
            } else if p.ends_with(".webp") {
                "webp"
            } else if p.ends_with(".gif") {
                "gif"
            } else if p.ends_with(".svg") {
                "svg"
            } else if p.ends_with(".mp4") {
                "mp4"
            } else if p.ends_with(".webm") {
                "webm"
            } else if p.ends_with(".mov") {
                "mov"
            } else if p.ends_with(".mp3") {
                "mp3"
            } else if p.ends_with(".wav") {
                "wav"
            } else if p.ends_with(".ogg") {
                "ogg"
            } else if p.ends_with(".flac") {
                "flac"
            } else {
                return None;
            }
        }
    })
}

fn validate_media_header(ext: &str, bytes: &[u8]) -> AppResult<&'static str> {
    let ok_mime = match ext {
        "png" if bytes.starts_with(b"\x89PNG\r\n\x1a\n") => "image/png",
        "jpg" if bytes.starts_with(b"\xff\xd8\xff") => "image/jpeg",
        "webp" if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") => "image/webp",
        "gif" if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => "image/gif",
        "svg" => {
            let text = std::str::from_utf8(bytes)
                .map_err(|_| AppError::Validation("SVG asset must be valid UTF-8".into()))?;
            let low = text.to_ascii_lowercase();
            if !low.contains("<svg") {
                return Err(AppError::Validation("File content is not valid SVG".into()));
            }
            if low.contains("<script") || low.contains("javascript:") {
                return Err(AppError::PermissionDenied(
                    "Rejected SVG containing executable script content".into(),
                ));
            }
            "image/svg+xml"
        }
        "mp4" | "mov" | "m4a"
            if matches!(
                bytes.get(4..8),
                Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free")
            ) =>
        {
            match ext {
                "mov" => "video/quicktime",
                "m4a" => "audio/mp4",
                _ => "video/mp4",
            }
        }
        "webm" if bytes.starts_with(b"\x1a\x45\xdf\xa3") => "video/webm",
        "mp3"
            if bytes.starts_with(b"ID3")
                || (bytes.first() == Some(&0xff)
                    && bytes.get(1).is_some_and(|b| b & 0xe0 == 0xe0)) =>
        {
            "audio/mpeg"
        }
        "wav" if (bytes.starts_with(b"RIFF") || bytes.starts_with(b"RF64"))
            && bytes.get(8..12) == Some(b"WAVE") =>
        {
            "audio/wav"
        }
        "ogg" if bytes.starts_with(b"OggS") => "audio/ogg",
        "flac" if bytes.starts_with(b"fLaC") => "audio/flac",
        _ => {
            return Err(AppError::Validation(format!(
                "Downloaded file header does not match expected media type '{ext}'"
            )))
        }
    };
    Ok(ok_mime)
}

fn probe_local_media(path: &Path) -> (Option<u32>, Option<u32>, Option<f64>) {
    let Some(ffprobe) = resolve_executable("ffprobe") else {
        return (None, None, None);
    };
    let Ok(out) = std::process::Command::new(ffprobe)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file",
            "-probesize",
            "4000000",
            "-show_entries",
            "format=duration:stream=codec_type,width,height",
            "-of",
            "json",
        ])
        .arg(path)
        .stdin(Stdio::null())
        .output()
    else {
        return (None, None, None);
    };
    if !out.status.success() {
        return (None, None, None);
    }
    let Ok(v) = serde_json::from_slice::<Value>(&out.stdout) else {
        return (None, None, None);
    };
    let dur = v
        .pointer("/format/duration")
        .and_then(Value::as_str)
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0);
    let mut w = None;
    let mut h = None;
    if let Some(streams) = v.get("streams").and_then(Value::as_array) {
        for s in streams {
            if s["width"].is_number() && s["height"].is_number() && w.is_none() {
                w = s["width"].as_u64().and_then(|x| u32::try_from(x).ok());
                h = s["height"].as_u64().and_then(|x| u32::try_from(x).ok());
            }
        }
    }
    (w, h, dur)
}

fn sanitize_stem(name: &str) -> String {
    let raw = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("asset");
    let cleaned: String = raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .take(48)
        .collect();
    let trimmed = cleaned.trim_matches('-');
    if trimmed.is_empty() {
        "asset".into()
    } else {
        trimmed.to_owned()
    }
}

struct MediaStage(PathBuf);
impl Drop for MediaStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn open_dir_nofollow(path: &Path) -> AppResult<File> {
    Ok(OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?)
}

fn verify_same_dir(dir: &File, path: &Path) -> AppResult<()> {
    let a = dir.metadata()?;
    let b = fs::symlink_metadata(path)?;
    if (a.dev(), a.ino()) != (b.dev(), b.ino()) {
        return Err(AppError::Conflict(
            "Target project media directory changed during operation".into(),
        ));
    }
    Ok(())
}

fn publish_into_project_media(
    project_root: &Path,
    staged_file: &Path,
    file_name: &str,
) -> AppResult<(PathBuf, String)> {
    let root_fd = open_dir_nofollow(project_root)?;
    let assets_dir = project_root.join("assets");
    let media_dir = assets_dir.join("media");
    fs::create_dir_all(&media_dir)?;
    verify_same_dir(&root_fd, project_root)?;
    let media_fd = open_dir_nofollow(&media_dir)?;
    let rel = format!("assets/media/{file_name}");
    let visible = media_dir.join(file_name);
    let anchored = PathBuf::from(format!("/proc/self/fd/{}", media_fd.as_raw_fd())).join(file_name);
    if visible.exists() {
        return Ok((visible, rel));
    }
    let mut src = File::open(staged_file)?;
    let mut dst = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&anchored)?;
    if let Err(err) = std::io::copy(&mut src, &mut dst) {
        let _ = fs::remove_file(&anchored);
        return Err(err.into());
    }
    verify_same_dir(&media_fd, &media_dir)?;
    Ok((visible, rel))
}

async fn stream_response_to_file(
    mut response: reqwest::Response,
    target: &Path,
    max_bytes: u64,
    cancel_rx: &watch::Receiver<bool>,
) -> AppResult<(u64, String, Vec<u8>)> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(target)?;
    let mut hasher = Sha256::new();
    let mut total: u64 = 0;
    let mut prefix = Vec::with_capacity(4096);
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| AppError::Unavailable("Media download stream interrupted".into()))?
    {
        if *cancel_rx.borrow() {
            return Err(AppError::Process("Media download cancelled".into()));
        }
        total = total.saturating_add(chunk.len() as u64);
        if total > max_bytes {
            return Err(AppError::Validation(format!(
                "Media file exceeds maximum allowed download size ({} MiB)",
                max_bytes / (1024 * 1024)
            )));
        }
        if prefix.len() < 4096 {
            let take = (4096 - prefix.len()).min(chunk.len());
            prefix.extend_from_slice(&chunk[..take]);
        }
        hasher.update(&chunk);
        file.write_all(&chunk)?;
    }
    if total == 0 {
        return Err(AppError::Validation("Downloaded media file is empty".into()));
    }
    file.flush()?;
    Ok((total, hex::encode(hasher.finalize()), prefix))
}

fn run_ffmpeg_image_op(
    src: &Path,
    dst: &Path,
    operation: &str,
    max_width: Option<u32>,
    max_height: Option<u32>,
    quality: Option<u8>,
) -> AppResult<()> {
    let ffmpeg = resolve_executable("ffmpeg")
        .ok_or_else(|| AppError::Unavailable("ffmpeg is required to resize/convert images".into()))?;
    let mut cmd = std::process::Command::new(ffmpeg);
    cmd.args(["-v", "error", "-y", "-protocol_whitelist", "file", "-i"])
        .arg(src);
    if operation == "resize" || max_width.is_some() || max_height.is_some() {
        let mw = max_width.unwrap_or(1920).clamp(16, 4096);
        let mh = max_height.unwrap_or(1920).clamp(16, 4096);
        cmd.args([
            "-vf",
            &format!("scale='min({mw},iw)':'min({mh},ih)':force_original_aspect_ratio=decrease"),
        ]);
    }
    let ext = dst
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let q = quality.unwrap_or(82).clamp(10, 100);
    match ext.as_str() {
        "jpg" | "jpeg" => {
            let qscale = ((100 - q) as f32 / 3.0).round().clamp(2.0, 31.0) as u32;
            cmd.args(["-q:v", &qscale.to_string()]);
        }
        "webp" => {
            cmd.args(["-quality", &q.to_string()]);
        }
        "png" => {
            cmd.args(["-compression_level", "9"]);
        }
        _ => {}
    }
    let out = cmd.args(["-frames:v", "1"]).arg(dst).stdin(Stdio::null()).output()?;
    if !out.status.success() {
        return Err(AppError::Process(format!(
            "FFmpeg image transform failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )));
    }
    Ok(())
}

pub async fn download_and_register_media(
    db: &Database,
    paths: &AppPaths,
    secrets: &SecretStore,
    project_id: &str,
    project_root: &Path,
    req: &MediaDownloadRequest,
    cancel_rx: &watch::Receiver<bool>,
) -> AppResult<Value> {
    let url = parse_url(req.url.trim())?;
    let settings = db.get_media_search_settings(secrets)?;
    let max_bytes = settings.max_download_mb.clamp(1, 200) * 1024 * 1024;

    let _permit = DOWNLOAD_JOBS
        .try_acquire()
        .map_err(|_| AppError::Conflict("Media downloads are busy (max 2 concurrent)".into()))?;

    let (final_url, response) = send_pinned_get(url.clone(), &[], 30, false).await?;
    if !response.status().is_success() {
        return Err(AppError::Unavailable(format!(
            "Media download returned HTTP {}",
            response.status().as_u16()
        )));
    }
    if let Some(len) = response.content_length() {
        if len > max_bytes {
            return Err(AppError::Validation(format!(
                "Remote media file ({len} B) exceeds limit ({max_bytes} B)"
            )));
        }
        let free = available_disk_bytes(project_root);
        if free > 0 && free < len.saturating_add(MIN_FREE_DISK_BYTES) {
            return Err(AppError::Validation(
                "Insufficient free disk space for media download (requires 128 MiB reserve)".into(),
            ));
        }
    } else {
        let free = available_disk_bytes(project_root);
        if free > 0 && free < max_bytes.saturating_add(MIN_FREE_DISK_BYTES) {
            return Err(AppError::Validation(
                "Insufficient free disk space for media download (requires 128 MiB reserve)".into(),
            ));
        }
    }

    let raw_mime = response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .split(';')
        .next()
        .unwrap_or("")
        .trim()
        .to_ascii_lowercase();
    let ext = extension_for_mime_or_url(&raw_mime, final_url.as_str()).ok_or_else(|| {
        AppError::Validation(format!("Unsupported media content type '{raw_mime}'"))
    })?;

    let id = Uuid::new_v4().to_string();
    fs::create_dir_all(&paths.previews_dir)?;
    let stage_dir = paths.previews_dir.join(format!("media-{id}"));
    DirBuilder::new().mode(0o700).create(&stage_dir)?;
    let stage = MediaStage(stage_dir);
    let staged_file = stage.0.join(format!("download.{ext}"));

    let (file_size, content_hash, prefix) =
        stream_response_to_file(response, &staged_file, max_bytes, cancel_rx).await?;
    let verified_bytes = if ext == "svg" {
        fs::read(&staged_file)?
    } else {
        prefix
    };
    let mime_type = validate_media_header(ext, &verified_bytes)?;

    // Content-hash deduplication: reuse existing file in this project if still present.
    if let Some(existing) = db.get_project_media_asset_by_hash(project_id, &content_hash)? {
        if Path::new(&existing.local_path).is_file() {
            return Ok(json!({
                "asset": existing,
                "deduplicated": true,
            }));
        }
    }

    let probe_path = staged_file.clone();
    let (width, height, duration_secs) = if ext == "svg" {
        (None, None, None)
    } else {
        tokio::task::spawn_blocking(move || probe_local_media(&probe_path))
            .await
            .map_err(|_| AppError::Internal("Media probe failed".into()))?
    };
    if !matches!(ext, "svg") && width.is_none() && duration_secs.is_none() {
        return Err(AppError::Validation(
            "Downloaded file failed FFprobe media integrity validation".into(),
        ));
    }

    let orig_name = final_url
        .path_segments()
        .and_then(|mut s| s.next_back())
        .filter(|s| !s.is_empty())
        .unwrap_or("asset")
        .to_owned();
    let file_name = format!("{}-{}.{ext}", sanitize_stem(&orig_name), &content_hash[..12]);
    let (final_path, relative_path) =
        publish_into_project_media(project_root, &staged_file, &file_name)?;

    let (license, license_verified, commercial_use) =
        classify_license(req.license.as_deref(), false);
    let record = ProjectMediaAssetRecord {
        id,
        project_id: project_id.to_owned(),
        source_url: final_url.to_string(),
        provider_id: req.provider_id.clone().unwrap_or_else(|| "direct_url".into()),
        original_filename: orig_name,
        local_path: final_path.to_string_lossy().into_owned(),
        relative_path,
        mime_type: mime_type.into(),
        file_size,
        width,
        height,
        duration_secs,
        content_hash,
        author: req.author.clone(),
        license,
        license_url: req.license_url.clone(),
        attribution: req.attribution.clone(),
        license_verified,
        commercial_use: commercial_use.into(),
        downloaded_at: Utc::now().to_rfc3339(),
    };
    db.upsert_project_media_asset(&record)?;

    let mut result = json!({
        "asset": record,
        "deduplicated": false,
    });

    if matches!(ext, "png" | "jpg" | "webp")
        && (req.max_width.is_some() || req.max_height.is_some())
        && !req.preserve_original
    {
        let transformed = transform_project_image(
            db,
            paths,
            project_id,
            project_root,
            &MediaTransformRequest {
                relative_path: record.relative_path.clone(),
                operation: "resize".into(),
                max_width: req.max_width,
                max_height: req.max_height,
                format: None,
                quality: Some(82),
            },
        )?;
        result["optimizedAsset"] = transformed;
    }

    Ok(result)
}

pub fn transform_project_image(
    db: &Database,
    paths: &AppPaths,
    project_id: &str,
    project_root: &Path,
    req: &MediaTransformRequest,
) -> AppResult<Value> {
    let op = req.operation.trim().to_ascii_lowercase();
    if !matches!(op.as_str(), "resize" | "convert" | "optimize") {
        return Err(AppError::Validation(
            "operation must be resize, convert, or optimize".into(),
        ));
    }
    let src = ensure_within_root(project_root, &project_root.join(req.relative_path.trim()))?;
    if !src.is_file() {
        return Err(AppError::NotFound("Source image not found in project".into()));
    }
    let src_ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if !matches!(src_ext.as_str(), "png" | "jpg" | "jpeg" | "webp") {
        return Err(AppError::Validation(
            "Only PNG, JPEG, and WebP images can be transformed".into(),
        ));
    }
    let out_ext = match req.format.as_deref().map(|s| s.trim().to_ascii_lowercase()).as_deref() {
        Some("png") => "png",
        Some("jpg" | "jpeg") => "jpg",
        Some("webp") => "webp",
        None => if src_ext == "jpeg" { "jpg" } else { src_ext.as_str() },
        Some(other) => {
            return Err(AppError::Validation(format!(
                "Unsupported output format '{other}' (use png, jpg, or webp)"
            )))
        }
    };

    let id = Uuid::new_v4().to_string();
    fs::create_dir_all(&paths.previews_dir)?;
    let stage_dir = paths.previews_dir.join(format!("media-xform-{id}"));
    DirBuilder::new().mode(0o700).create(&stage_dir)?;
    let stage = MediaStage(stage_dir);
    let staged_out = stage.0.join(format!("out.{out_ext}"));
    run_ffmpeg_image_op(
        &src,
        &staged_out,
        &op,
        req.max_width,
        req.max_height,
        req.quality,
    )?;

    let bytes = fs::read(&staged_out)?;
    let content_hash = hex::encode(Sha256::digest(&bytes));
    let mime_type = validate_media_header(out_ext, &bytes)?;
    let (width, height, duration_secs) = probe_local_media(&staged_out);
    let stem = sanitize_stem(src.file_name().and_then(|n| n.to_str()).unwrap_or("image"));
    let file_name = format!("{stem}-{op}-{}.{out_ext}", &content_hash[..12]);
    let (final_path, relative_path) =
        publish_into_project_media(project_root, &staged_out, &file_name)?;

    let parent = db.get_project_media_asset_by_rel(project_id, req.relative_path.trim())?;
    let record = ProjectMediaAssetRecord {
        id,
        project_id: project_id.to_owned(),
        source_url: parent.as_ref().map_or_else(String::new, |p| p.source_url.clone()),
        provider_id: parent.as_ref().map_or_else(|| "local_transform".into(), |p| p.provider_id.clone()),
        original_filename: file_name,
        local_path: final_path.to_string_lossy().into_owned(),
        relative_path,
        mime_type: mime_type.into(),
        file_size: bytes.len() as u64,
        width,
        height,
        duration_secs,
        content_hash,
        author: parent.as_ref().and_then(|p| p.author.clone()),
        license: parent.as_ref().and_then(|p| p.license.clone()),
        license_url: parent.as_ref().and_then(|p| p.license_url.clone()),
        attribution: parent.as_ref().and_then(|p| p.attribution.clone()),
        license_verified: parent.as_ref().is_some_and(|p| p.license_verified),
        commercial_use: parent
            .as_ref()
            .map_or_else(|| "unknown".into(), |p| p.commercial_use.clone()),
        downloaded_at: Utc::now().to_rfc3339(),
    };
    db.upsert_project_media_asset(&record)?;
    Ok(json!({ "asset": record, "originalPreserved": true }))
}

pub async fn inspect_remote_url(raw_url: &str) -> AppResult<Value> {
    let url = parse_url(raw_url.trim())?;
    let (final_url, resp) = send_pinned_get(url, &[], 10, false).await?;
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .to_owned();
    let content_length = resp.content_length();
    let inferred_ext = extension_for_mime_or_url(
        content_type.split(';').next().unwrap_or("").trim(),
        final_url.as_str(),
    );
    Ok(json!({
        "url": final_url.as_str(),
        "httpStatus": status,
        "mimeType": content_type,
        "contentLength": content_length,
        "inferredExtension": inferred_ext,
        "supported": inferred_ext.is_some(),
        "trust": "untrusted_external_content",
    }))
}

pub fn inspect_local_asset(
    db: &Database,
    project_id: &str,
    project_root: &Path,
    asset_id: Option<&str>,
    relative_path: Option<&str>,
) -> AppResult<Value> {
    let record = match (asset_id, relative_path) {
        (Some(id), _) => db.get_project_media_asset_by_id(project_id, id)?,
        (None, Some(rel)) => db.get_project_media_asset_by_rel(project_id, rel)?,
        _ => None,
    };
    if let Some(rec) = record {
        return Ok(json!({ "registered": true, "asset": rec }));
    }
    if let Some(rel) = relative_path {
        let abs = ensure_within_root(project_root, &project_root.join(rel))?;
        if abs.is_file() {
            let (width, height, duration_secs) = probe_local_media(&abs);
            let meta = fs::metadata(&abs)?;
            return Ok(json!({
                "registered": false,
                "relativePath": rel,
                "fileSize": meta.len(),
                "width": width,
                "height": height,
                "durationSecs": duration_secs,
                "license": Value::Null,
                "licenseVerified": false,
                "commercialUse": "unknown",
            }));
        }
    }
    Err(AppError::NotFound("Media asset not found in project".into()))
}

// ---------- Shared `media.*` MCP & Legacy CLI Contracts ----------

pub fn media_tool_definitions() -> Vec<Value> {
    let def = |name: &str, permission: &str, desc: &str, props: Value| {
        json!({
            "name": name,
            "permission": permission,
            "description": desc,
            "inputSchema": { "type": "object", "properties": props }
        })
    };
    vec![
        def("media.search_images", "read", "Search public images across configured no-key/optional providers.", json!({"query":{"type":"string"},"repoUrl":{"type":"string"},"provider":{"type":"string"},"commercialOnly":{"type":"boolean"},"limit":{"type":"integer"}})),
        def("media.search_icons", "read", "Search SVG/icon assets across configured providers.", json!({"query":{"type":"string"},"commercialOnly":{"type":"boolean"},"limit":{"type":"integer"}})),
        def("media.search_illustrations", "read", "Search illustrations across configured providers.", json!({"query":{"type":"string"},"commercialOnly":{"type":"boolean"},"limit":{"type":"integer"}})),
        def("media.search_stock_video", "read", "Search stock video via configured optional providers (SearXNG/custom).", json!({"query":{"type":"string"},"limit":{"type":"integer"}})),
        def("media.search_audio", "read", "Search openly licensed audio/SFX via Openverse.", json!({"query":{"type":"string"},"commercialOnly":{"type":"boolean"},"limit":{"type":"integer"}})),
        def("media.inspect_url", "read", "Inspect MIME type and size of a public media URL (SSRF-safe).", json!({"url":{"type":"string"}})),
        def("media.download", "write", "Stream, verify, deduplicate, and register a remote media asset into a project.", json!({"projectId":{"type":"string"},"url":{"type":"string"},"license":{"type":"string"},"author":{"type":"string"},"providerId":{"type":"string"},"licenseVerified":{"type":"boolean"},"approved":{"type":"boolean"}})),
        def("media.import_asset", "write", "Import a local regular media file into project assets/media with SHA-256 deduplication.", json!({"projectId":{"type":"string"},"sourcePath":{"type":"string"},"license":{"type":"string"},"author":{"type":"string"},"approved":{"type":"boolean"}})),
        def("media.get_metadata", "read", "Return resolution, duration, MIME, hash, and path for a project media asset.", json!({"projectId":{"type":"string"},"assetId":{"type":"string"},"relativePath":{"type":"string"}})),
        def("media.get_license", "read", "Return source URL, author, license, verification flag, and commercial-use status.", json!({"projectId":{"type":"string"},"assetId":{"type":"string"},"relativePath":{"type":"string"}})),
        def("media.resize_image", "write", "Resize a project raster image while preserving the original.", json!({"projectId":{"type":"string"},"relativePath":{"type":"string"},"maxWidth":{"type":"integer"},"maxHeight":{"type":"integer"},"approved":{"type":"boolean"}})),
        def("media.convert_image", "write", "Convert a project raster image format (png/jpg/webp) while preserving the original.", json!({"projectId":{"type":"string"},"relativePath":{"type":"string"},"format":{"type":"string"},"quality":{"type":"integer"},"approved":{"type":"boolean"}})),
        def("media.optimize_image", "write", "Optimize a project raster image while preserving the original.", json!({"projectId":{"type":"string"},"relativePath":{"type":"string"},"maxWidth":{"type":"integer"},"quality":{"type":"integer"},"approved":{"type":"boolean"}})),
        def("media.insert_into_composition", "read", "Return verified HTML/RAEA snippet referencing a local project media asset.", json!({"projectId":{"type":"string"},"assetId":{"type":"string"},"relativePath":{"type":"string"},"engine":{"type":"string"}})),
        def("media.insert_into_timeline", "write", "Link a project media asset into an NLE Video Editor project and append it to the timeline.", json!({"nleProjectId":{"type":"string"},"sourcePath":{"type":"string"},"startUs":{"type":"integer"},"durationUs":{"type":"integer"},"name":{"type":"string"},"approved":{"type":"boolean"}})),
        def("media.list_assets", "read", "List project media assets with reference counts, missing flags, and disk usage.", json!({"projectId":{"type":"string"}})),
        def("media.find_unused_assets", "read", "Identify safely unused media assets and reclaimable bytes in a project.", json!({"projectId":{"type":"string"}})),
        def("media.find_duplicates", "read", "Identify duplicate media files by SHA-256 hash in a project.", json!({"projectId":{"type":"string"}})),
        def("media.replace_asset", "write", "Replace a project-scoped media asset atomically while updating metadata.", json!({"projectId":{"type":"string"},"relativePath":{"type":"string"},"sourcePath":{"type":"string"},"approved":{"type":"boolean"}})),
        def("media.remove_asset", "write", "Remove an unreferenced library entry or move an unreferenced project-local media file to Trash (never permanent delete, never external/shared/referenced/model files).", json!({"projectId":{"type":"string"},"relativePath":{"type":"string"},"mode":{"type":"string","enum":["remove_library","move_to_trash"]},"approved":{"type":"boolean"}})),
        def("web.search", "read", "Search public no-key sources (Wikipedia, GitHub repos) and optional SearXNG.", json!({"query":{"type":"string"},"limit":{"type":"integer"}})),
        def("web.read_page", "read", "Read a public HTTP(S) page, Markdown, JSON, or PDF safely.", json!({"url":{"type":"string"}})),
        def("web.read_pdf", "read", "Extract bounded text from a public PDF URL or local project PDF.", json!({"url":{"type":"string"},"projectId":{"type":"string"},"relativePath":{"type":"string"}})),
    ]
}

fn require_approved(args: &Value, action: &str) -> AppResult<()> {
    if args.get("approved").and_then(Value::as_bool) != Some(true) {
        return Err(AppError::PermissionDenied(format!(
            "Explicit user approval required for {action} (pass approved=true)"
        )));
    }
    Ok(())
}

fn block_on_media<F: std::future::Future>(fut: F) -> F::Output {
    if let Ok(handle) = tokio::runtime::Handle::try_current() {
        tokio::task::block_in_place(|| handle.block_on(fut))
    } else {
        tokio::runtime::Runtime::new()
            .expect("media tokio runtime")
            .block_on(fut)
    }
}

fn composition_snippet(engine: &str, root: &Path, rel: &str) -> String {
    if engine == "raea" {
        let prefix = if root.join("compositions").is_dir() {
            "../"
        } else {
            "./"
        };
        format!("<Img src=\"{prefix}{rel}\" style={{{{ width: '100%', objectFit: 'contain' }}}} />")
    } else {
        format!("<img src=\"{rel}\" alt=\"asset\" />")
    }
}

pub fn invoke_media_tool(
    ctx: &AudioToolContext,
    nle_db: Option<&crate::video_editor::storage::NleDatabase>,
    tool_name: &str,
    args: &Value,
) -> AppResult<Value> {
    let project_info = |args: &Value| -> AppResult<(String, PathBuf)> {
        let pid = args
            .get("projectId")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::Validation("projectId is required".into()))?;
        let proj = ctx
            .db
            .get_project(pid)?
            .ok_or_else(|| AppError::NotFound(format!("Project '{pid}' not found")))?;
        Ok((pid.to_owned(), PathBuf::from(proj.root_path)))
    };

    match tool_name {
        "media.search_images"
        | "media.search_icons"
        | "media.search_illustrations"
        | "media.search_stock_video"
        | "media.search_audio" => {
            let mut req: MediaSearchRequest = serde_json::from_value(args.clone())
                .map_err(|_| AppError::Validation("Invalid media search arguments".into()))?;
            req.kind = Some(match tool_name {
                "media.search_icons" => "icon",
                "media.search_illustrations" => "illustration",
                "media.search_stock_video" => "stock_video",
                "media.search_audio" => "audio",
                _ => req.kind.as_deref().unwrap_or("image"),
            }.into());
            block_on_media(search_media(&ctx.db, &ctx.secrets, &req))
        }
        "media.inspect_url" => {
            let url = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("url is required".into()))?;
            block_on_media(inspect_remote_url(url))
        }
        "media.download" => {
            require_approved(args, "media.download")?;
            let (pid, root) = project_info(args)?;
            let req = MediaDownloadRequest {
                url: args
                    .get("url")
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::Validation("url is required".into()))?
                    .into(),
                provider_id: args.get("providerId").and_then(Value::as_str).map(String::from),
                author: args.get("author").and_then(Value::as_str).map(String::from),
                license: args.get("license").and_then(Value::as_str).map(String::from),
                license_url: args.get("licenseUrl").and_then(Value::as_str).map(String::from),
                attribution: args.get("attribution").and_then(Value::as_str).map(String::from),
                license_verified: args.get("licenseVerified").and_then(Value::as_bool).unwrap_or(false),
                max_width: args.get("maxWidth").and_then(Value::as_u64).map(|v| v as u32),
                max_height: args.get("maxHeight").and_then(Value::as_u64).map(|v| v as u32),
                preserve_original: args.get("preserveOriginal").and_then(Value::as_bool).unwrap_or(true),
            };
            let (_tx, rx) = watch::channel(false);
            block_on_media(download_and_register_media(
                &ctx.db,
                &ctx.paths,
                &ctx.secrets,
                &pid,
                &root,
                &req,
                &rx,
            ))
        }
        "media.import_asset" => {
            require_approved(args, "media.import_asset")?;
            let (pid, root) = project_info(args)?;
            let src = PathBuf::from(
                args.get("sourcePath")
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::Validation("sourcePath is required".into()))?,
            );
            if !src.is_file() {
                return Err(AppError::NotFound("sourcePath does not exist".into()));
            }
            let bytes = fs::read(&src)?;
            let hash = hex::encode(Sha256::digest(&bytes));
            if let Some(existing) = ctx.db.get_project_media_asset_by_hash(&pid, &hash)? {
                if Path::new(&existing.local_path).is_file() {
                    return Ok(json!({ "asset": existing, "deduplicated": true }));
                }
            }
            let ext = src
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let mime = validate_media_header(&ext, &bytes)?;
            let orig = src
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("asset")
                .to_owned();
            let fname = format!("{}-{}.{ext}", sanitize_stem(&orig), &hash[..12]);
            let (dst, rel) = publish_into_project_media(&root, &src, &fname)?;
            let (width, height, duration_secs) = if ext == "svg" {
                (None, None, None)
            } else {
                probe_local_media(&dst)
            };
            let (license, license_verified, commercial_use) =
                classify_license(args.get("license").and_then(Value::as_str), false);
            let record = ProjectMediaAssetRecord {
                id: Uuid::new_v4().to_string(),
                project_id: pid,
                source_url: String::new(),
                provider_id: "local_import".into(),
                original_filename: orig,
                local_path: dst.to_string_lossy().into_owned(),
                relative_path: rel,
                mime_type: mime.into(),
                file_size: bytes.len() as u64,
                width,
                height,
                duration_secs,
                content_hash: hash,
                author: args.get("author").and_then(Value::as_str).map(String::from),
                license,
                license_url: None,
                attribution: args.get("attribution").and_then(Value::as_str).map(String::from),
                license_verified,
                commercial_use: commercial_use.into(),
                downloaded_at: Utc::now().to_rfc3339(),
            };
            ctx.db.upsert_project_media_asset(&record)?;
            Ok(json!({ "asset": record, "deduplicated": false }))
        }
        "media.get_metadata" | "media.get_license" => {
            let (pid, root) = project_info(args)?;
            let info = inspect_local_asset(
                &ctx.db,
                &pid,
                &root,
                args.get("assetId").and_then(Value::as_str),
                args.get("relativePath").and_then(Value::as_str),
            )?;
            if tool_name == "media.get_license" {
                let a = &info["asset"];
                Ok(json!({
                    "sourceUrl": a["sourceUrl"],
                    "author": a["author"],
                    "license": a["license"],
                    "licenseUrl": a["licenseUrl"],
                    "attribution": a["attribution"],
                    "licenseVerified": a["licenseVerified"],
                    "commercialUse": a["commercialUse"],
                }))
            } else {
                Ok(info)
            }
        }
        "media.resize_image" | "media.convert_image" | "media.optimize_image" => {
            require_approved(args, tool_name)?;
            let (pid, root) = project_info(args)?;
            let op = match tool_name {
                "media.resize_image" => "resize",
                "media.convert_image" => "convert",
                _ => "optimize",
            };
            transform_project_image(
                &ctx.db,
                &ctx.paths,
                &pid,
                &root,
                &MediaTransformRequest {
                    relative_path: args
                        .get("relativePath")
                        .and_then(Value::as_str)
                        .ok_or_else(|| AppError::Validation("relativePath is required".into()))?
                        .into(),
                    operation: op.into(),
                    max_width: args.get("maxWidth").and_then(Value::as_u64).map(|v| v as u32),
                    max_height: args.get("maxHeight").and_then(Value::as_u64).map(|v| v as u32),
                    format: args.get("format").and_then(Value::as_str).map(String::from),
                    quality: args.get("quality").and_then(Value::as_u64).map(|v| v as u8),
                },
            )
        }
        "media.insert_into_composition" => {
            let (pid, root) = project_info(args)?;
            let info = inspect_local_asset(
                &ctx.db,
                &pid,
                &root,
                args.get("assetId").and_then(Value::as_str),
                args.get("relativePath").and_then(Value::as_str),
            )?;
            let rel = info
                .pointer("/asset/relativePath")
                .or_else(|| info.get("relativePath"))
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::NotFound("Missing relative path".into()))?;
            let engine = args.get("engine").and_then(Value::as_str).unwrap_or("hyperframes");
            let snippet = composition_snippet(engine, &root, rel);
            Ok(json!({ "relativePath": rel, "engine": engine, "snippet": snippet }))
        }
        "media.list_assets" => {
            let (pid, root) = project_info(args)?;
            let active = ctx.db.has_active_render_job(&pid).unwrap_or(false);
            let report = crate::commands::media::scan_project_media_lifecycle(
                &ctx.db,
                &ctx.paths.data_dir,
                &pid,
                &root,
                active,
            )?;
            let assets = ctx.db.list_project_media_assets(&pid)?;
            Ok(json!({ "assets": assets, "lifecycle": report }))
        }
        "media.find_unused_assets" => {
            let (pid, root) = project_info(args)?;
            let active = ctx.db.has_active_render_job(&pid).unwrap_or(false);
            let report = crate::commands::media::scan_project_media_lifecycle(
                &ctx.db,
                &ctx.paths.data_dir,
                &pid,
                &root,
                active,
            )?;
            Ok(json!({
                "unusedRelPaths": report.unused_rel_paths,
                "reclaimableUnusedBytes": report.reclaimable_unused_bytes,
                "missingCount": report.missing_assets.len(),
            }))
        }
        "media.find_duplicates" => {
            let (pid, root) = project_info(args)?;
            let active = ctx.db.has_active_render_job(&pid).unwrap_or(false);
            let report = crate::commands::media::scan_project_media_lifecycle(
                &ctx.db,
                &ctx.paths.data_dir,
                &pid,
                &root,
                active,
            )?;
            Ok(json!({
                "duplicateGroups": report.duplicate_groups,
                "reclaimableDuplicateBytes": report.reclaimable_duplicate_bytes,
            }))
        }
        "media.replace_asset" => {
            require_approved(args, "media.replace_asset")?;
            let (_pid, root) = project_info(args)?;
            let rel = args
                .get("relativePath")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("relativePath is required".into()))?;
            let src = args
                .get("sourcePath")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("sourcePath is required".into()))?;
            let clean = crate::paths::validate_clean_subpath(rel)?;
            let candidate = root.join(&clean);
            let link_meta = fs::symlink_metadata(&candidate)?;
            if link_meta.file_type().is_symlink() || !link_meta.is_file() {
                return Err(AppError::PermissionDenied("Cannot replace symlink or non-file".into()));
            }
            let target = crate::paths::ensure_within_root(&root, &candidate)?;
            let src_path = Path::new(src.trim());
            let src_meta = fs::symlink_metadata(src_path)?;
            if src_meta.file_type().is_symlink() || !src_meta.is_file() {
                return Err(AppError::PermissionDenied("Replacement source must be a regular file".into()));
            }
            // Source must be inside the same project directory (no arbitrary external reads via broker)
            let _ = crate::paths::ensure_within_root(&root, src_path)?;
            let tmp = target.with_extension(format!("replace-{}.tmp", uuid::Uuid::new_v4()));
            fs::copy(src_path, &tmp)?;
            fs::rename(&tmp, &target)?;
            Ok(json!({ "replaced": clean.to_string_lossy(), "bytes": src_meta.len() }))
        }
        "media.remove_asset" => {
            require_approved(args, "media.remove_asset")?;
            let (pid, root) = project_info(args)?;
            let rel = args
                .get("relativePath")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("relativePath is required".into()))?;
            let mode = args
                .get("mode")
                .and_then(Value::as_str)
                .unwrap_or("remove_library");
            if mode != "remove_library" && mode != "move_to_trash" {
                return Err(AppError::PermissionDenied(
                    "Agents may only use 'remove_library' or 'move_to_trash' (never permanent deletion).".into(),
                ));
            }
            let clean = crate::paths::validate_clean_subpath(rel)?;
            let rel_str = clean.to_string_lossy().into_owned();
            // Idempotent if already absent
            if mode == "move_to_trash" && !root.join(&clean).exists() && fs::symlink_metadata(root.join(&clean)).is_err() {
                let _ = ctx.db.delete_project_media_asset_by_rel(&pid, &rel_str)?;
                return Ok(json!({ "deleted": false, "alreadyAbsent": true, "relativePath": rel_str }));
            }
            let active = ctx.db.has_active_render_job(&pid).unwrap_or(false);
            let res = crate::commands::media::delete_project_media_impl(
                &ctx.db,
                &ctx.paths,
                &pid,
                &[rel_str.clone()],
                mode,
                false,
                active,
                false,
            )?;
            Ok(json!({
                "deleted": true,
                "mode": mode,
                "deletedRelPaths": res.deleted_rel_paths,
                "freedBytes": res.freed_bytes,
            }))
        }
        "web.search" => {
            let query = args
                .get("query")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("query is required".into()))?;
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;
            block_on_media(super::broker_research::web_search(
                &ctx.db,
                &ctx.secrets,
                query,
                limit,
            ))
        }
        "web.read_page" => {
            let raw = args
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("url is required".into()))?;
            let url = super::broker_research::parse_url(raw)?;
            block_on_media(super::broker_research::read_with_secrets(
                url,
                false,
                Some(&ctx.secrets),
                None,
            ))
        }
        "web.read_pdf" => {
            if let Some(raw) = args.get("url").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                block_on_media(super::broker_research::read_pdf_url(raw))
            } else {
                let (_pid, root) = project_info(args)?;
                let rel = args
                    .get("relativePath")
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::Validation("url or relativePath is required".into()))?;
                super::broker_research::read_local_pdf(&root, rel)
            }
        }
        "media.insert_into_timeline" => {
            require_approved(args, "media.insert_into_timeline")?;
            let owned_db;
            let db = match nle_db {
                Some(d) => d,
                None => {
                    let nle_paths =
                        crate::video_editor::security::NlePaths::resolve(&ctx.paths.data_dir)?;
                    owned_db = Arc::new(crate::video_editor::storage::NleDatabase::open(nle_paths)?);
                    owned_db.as_ref()
                }
            };
            let nle_pid = args
                .get("nleProjectId")
                .and_then(Value::as_str)
                .ok_or_else(|| AppError::Validation("nleProjectId is required".into()))?;
            let src = PathBuf::from(
                args.get("sourcePath")
                    .and_then(Value::as_str)
                    .ok_or_else(|| AppError::Validation("sourcePath is required".into()))?,
            );
            let proj = db
                .get_project(nle_pid)?
                .ok_or_else(|| AppError::NotFound(format!("NLE project '{nle_pid}' not found")))?;
            let asset = crate::video_editor::media::probe_and_build_asset(
                nle_pid,
                &src,
                false,
                "discovered-media",
                &db.paths,
            )?;
            db.upsert_asset(&asset)?;
            let start_us = args.get("startUs").and_then(Value::as_i64).unwrap_or(0).max(0);
            let duration_us = args
                .get("durationUs")
                .and_then(Value::as_i64)
                .unwrap_or_else(|| if asset.duration_us > 0 { asset.duration_us } else { 3_000_000 })
                .max(100_000);
            let name = args
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&asset.name)
                .to_owned();
            let tx = crate::video_editor::transactions::EditorTransaction {
                schema_version: "1.0".into(),
                project_id: nle_pid.to_owned(),
                base_revision: proj.revision,
                description: format!("Insert media asset '{name}'"),
                idempotency_key: None,
                operations: vec![json!({
                    "type": "add_clip",
                    "asset_id": asset.id,
                    "start_us": start_us,
                    "duration_us": duration_us,
                    "name": name,
                })],
            };
            let res = crate::video_editor::transactions::commit_transaction(
                db,
                &tx,
                crate::video_editor::types::NlePermissionPolicy::AllowRoutine,
                true,
            )?;
            Ok(json!({
                "asset": asset,
                "revision": res.project.revision,
                "appliedCount": res.applied_count,
            }))
        }
        _ => Err(AppError::Validation(format!("Unknown media tool: {tool_name}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn license_classifier_is_conservative_and_accurate() {
        assert_eq!(classify_license(Some("cc0-1.0"), true).2, "allowed");
        assert_eq!(classify_license(Some("by-sa-4.0"), true).2, "attribution_required");
        assert_eq!(classify_license(Some("MIT"), true).2, "attribution_required");
        assert_eq!(classify_license(Some("by-nc-nd-2.0"), true).2, "non_commercial");
        assert_eq!(classify_license(Some("Custom Unknown"), true), (Some("Custom Unknown".into()), false, "unknown"));
        for label in ["Limited license", "CC BY-ND 4.0", "cc0-except-commercial", "not public domain"] {
            assert_eq!(classify_license(Some(label), true).2, "unknown");
        }
        assert_eq!(classify_license(Some("MIT"), false).2, "unknown");
        assert_eq!(classify_license(None, true), (None, false, "unknown"));
    }

    #[test]
    fn openverse_and_wikimedia_parsers_handle_metadata_and_busy_errors() {
        let ov = json!({
            "results": [
                {"title": "OK", "url": "https://example.org/a.png", "creator": "Bob", "license": "cc0", "license_version": "1.0", "width": 512, "height": 512},
                {"title": "NC", "url": "https://example.org/b.jpg", "creator": "Eve", "license": "by-nc", "license_version": "2.0"}
            ]
        });
        let filtered = parse_openverse_results(&ov, "image", true);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0]["commercialUse"], "allowed");

        let busy = json!({"error": {"code": "cirrussearch-too-busy-error", "info": "Search is currently too busy."}});
        let (items, warn) = parse_wikimedia_results(&busy, false);
        assert!(items.is_empty());
        assert!(warn.unwrap().contains("cirrussearch-too-busy-error"));

        let wm = json!({
            "query": {"pages": {"1": {
                "title": "File:Test_Icon.svg",
                "imageinfo": [{"url": "https://upload.wikimedia.org/a.svg", "mime": "image/svg+xml", "width": 128, "height": 128, "size": 500,
                    "extmetadata": {"Artist": {"value": "<a href=\"x\">Waldir</a>"}, "LicenseShortName": {"value": "CC BY-SA 4.0"}}}]
            }}}
        });
        let (items, warn) = parse_wikimedia_results(&wm, true);
        assert!(warn.is_none());
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["author"], "Waldir");
        assert_eq!(items[0]["commercialUse"], "attribution_required");
    }

    #[test]
    fn github_readme_extractor_skips_badges_and_resolves_relative_assets() {
        let md = "![badge](https://img.shields.io/pypi/v/uv.svg)\n![Logo](./assets/logo.png)\n<img src=\"https://raw.githubusercontent.com/astral-sh/uv/main/docs/shot.png\" alt=\"Shot\" />\n![Ext](https://other.example/hero.webp)";
        let assets = extract_github_readme_assets(md, "astral-sh", "uv", "main", Some("Apache-2.0"));
        assert_eq!(assets.len(), 3);
        let by_url = |needle: &str| assets.iter().find(|a| a["url"].as_str().is_some_and(|u| u.contains(needle))).unwrap();
        assert_eq!(by_url("raw.githubusercontent.com/astral-sh/uv/main/assets/logo.png")["licenseVerified"], false);
        assert_eq!(by_url("raw.githubusercontent.com/astral-sh/uv/main/docs/shot.png")["licenseVerified"], false);
        assert_eq!(by_url("other.example/hero.webp")["licenseVerified"], false);
        assert_eq!(by_url("other.example/hero.webp")["commercialUse"], "unknown");
    }

    #[test]
    fn svg_sanitizer_rejects_scripts_and_javascript_uris() {
        assert!(validate_media_header("svg", b"<svg xmlns='http://www.w3.org/2000/svg'></svg>").is_ok());
        assert!(matches!(
            validate_media_header("svg", b"<svg><script>alert(1)</script></svg>"),
            Err(AppError::PermissionDenied(_))
        ));
        assert!(matches!(
            validate_media_header("svg", b"<svg><a href='javascript:alert(1)'>x</a></svg>"),
            Err(AppError::PermissionDenied(_))
        ));
    }

    #[tokio::test]
    async fn download_rejects_restricted_ssrf_urls() {
        let base = std::env::temp_dir().join(format!("fb_media_ssrf_{}", Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let secrets = SecretStore::new(paths.secrets_path.clone());
        let db = Database::open(&paths).unwrap();
        let root = base.join("proj");
        fs::create_dir_all(&root).unwrap();
        let (_tx, rx) = watch::channel(false);
        for url in ["http://127.0.0.1/a.png", "http://169.254.169.254/latest/meta-data"] {
            let err = download_and_register_media(
                &db,
                &paths,
                &secrets,
                "p1",
                &root,
                &MediaDownloadRequest {
                    url: url.into(),
                    provider_id: None,
                    author: None,
                    license: None,
                    license_url: None,
                    attribution: None,
                    license_verified: false,
                    max_width: None,
                    max_height: None,
                    preserve_original: true,
                },
                &rx,
            )
            .await;
            assert!(matches!(err, Err(AppError::PermissionDenied(_))), "{url}");
        }
        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn streaming_download_enforces_size_limit_and_cleans_stage() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let srv = tokio::spawn(async move {
            if let Ok((mut sock, _)) = listener.accept().await {
                let mut buf = [0u8; 512];
                let _ = sock.read(&mut buf).await;
                let payload = vec![b'A'; 4096];
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    payload.len()
                );
                let _ = sock.write_all(head.as_bytes()).await;
                let _ = sock.write_all(&payload).await;
            }
        });
        let resp = reqwest::Client::builder()
            .no_proxy()
            .build()
            .unwrap()
            .get(format!("http://127.0.0.1:{port}/big.png"))
            .send()
            .await
            .unwrap();
        let dir = std::env::temp_dir().join(format!("fb_stream_cap_{}", Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let stage_path = dir.join("stage");
        fs::create_dir_all(&stage_path).unwrap();
        let target = stage_path.join("download.png");
        let (_tx, rx) = watch::channel(false);
        let stage = MediaStage(stage_path.clone());
        let res = stream_response_to_file(resp, &target, 1024, &rx).await;
        assert!(matches!(res, Err(AppError::Validation(_))));
        drop(stage);
        assert!(!stage_path.exists());
        let _ = srv.await;
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transform_image_resizes_and_preserves_original_and_license() {
        let Some(ffmpeg) = resolve_executable("ffmpeg") else {
            return;
        };
        let base = std::env::temp_dir().join(format!("fb_media_xform_{}", Uuid::new_v4()));
        let paths = AppPaths::from_roots(base.join("data"), base.join("config")).unwrap();
        let db = Database::open(&paths).unwrap();
        let root = base.join("proj");
        fs::create_dir_all(root.join("assets/media")).unwrap();
        db.insert_project(&crate::db::models::Project {
            id: "p1".into(),
            name: "Xform".into(),
            root_path: root.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: Utc::now().to_rfc3339(),
            updated_at: Utc::now().to_rfc3339(),
            last_opened_at: Utc::now().to_rfc3339(),
        })
        .unwrap();
        let orig = root.join("assets/media/src.png");
        let st = std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", "color=lime:s=640x360", "-frames:v", "1"])
            .arg(&orig)
            .status()
            .unwrap();
        assert!(st.success());
        db.upsert_project_media_asset(&ProjectMediaAssetRecord {
            id: "orig-1".into(),
            project_id: "p1".into(),
            source_url: "https://example.org/src.png".into(),
            provider_id: "openverse".into(),
            original_filename: "src.png".into(),
            local_path: orig.to_string_lossy().into_owned(),
            relative_path: "assets/media/src.png".into(),
            mime_type: "image/png".into(),
            file_size: fs::metadata(&orig).unwrap().len(),
            width: Some(640),
            height: Some(360),
            duration_secs: None,
            content_hash: "abc123".into(),
            author: Some("Alice".into()),
            license: Some("cc0-1.0".into()),
            license_url: None,
            attribution: Some("Alice CC0".into()),
            license_verified: true,
            commercial_use: "allowed".into(),
            downloaded_at: Utc::now().to_rfc3339(),
        })
        .unwrap();

        let res = transform_project_image(
            &db,
            &paths,
            "p1",
            &root,
            &MediaTransformRequest {
                relative_path: "assets/media/src.png".into(),
                operation: "resize".into(),
                max_width: Some(320),
                max_height: Some(240),
                format: Some("jpg".into()),
                quality: Some(85),
            },
        )
        .unwrap();
        assert!(orig.is_file(), "original must be preserved");
        assert_eq!(res["asset"]["width"], 320);
        assert_eq!(res["asset"]["height"], 180);
        assert_eq!(res["asset"]["mimeType"], "image/jpeg");
        assert_eq!(res["asset"]["license"], "cc0-1.0");
        assert_eq!(res["asset"]["licenseVerified"], true);
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn media_cleanup_blocks_referenced_shared_permanent_and_external_paths() {
        let base = std::env::temp_dir().join(format!("fb_broker_clean_{}", uuid::Uuid::new_v4()));
        let paths = Arc::new(crate::paths::AppPaths::from_roots(base.join("data"), base.join("config")).unwrap());
        let db = Arc::new(crate::db::Database::open(&paths).unwrap());
        let secrets = Arc::new(crate::paths::SecretStore::new(paths.secrets_path.clone()));
        let tts = Arc::new(crate::tts::TtsManager::new(&paths.data_dir));
        let audio = Arc::new(crate::audio_studio::AudioStudioManager::new());
        let ctx = AudioToolContext {
            db: db.clone(),
            paths: paths.clone(),
            secrets,
            tts,
            audio,
        };
        let p_dir = paths.projects_dir.join("p1");
        fs::create_dir_all(p_dir.join("assets/media")).unwrap();
        let now = chrono::Utc::now().to_rfc3339();
        db.insert_project(&crate::db::models::Project {
            id: "p1".into(),
            name: "Broker Clean".into(),
            root_path: p_dir.to_string_lossy().into_owned(),
            engine_id: "hyperframes".into(),
            agent_profile_id: None,
            model_id: None,
            selected_skills: vec![],
            archived: false,
            template_id: None,
            created_at: now.clone(),
            updated_at: now.clone(),
            last_opened_at: now,
        }).unwrap();
        let used = p_dir.join("assets/media/used.png");
        let unused = p_dir.join("assets/media/unused.png");
        fs::write(&used, b"USED").unwrap();
        fs::write(&unused, b"UNUSED").unwrap();
        fs::write(p_dir.join("index.html"), r#"<img src="assets/media/used.png">"#).unwrap();

        assert!(invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"assets/media/unused.png","mode":"move_to_trash"})).is_err());
        assert!(invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"assets/media/unused.png","mode":"permanent_delete","approved":true})).is_err());
        assert!(invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"../../etc/passwd","mode":"move_to_trash","approved":true})).is_err());
        assert!(invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"assets/media/used.png","mode":"move_to_trash","approved":true})).is_err());
        let found = invoke_media_tool(&ctx, None, "media.find_unused_assets", &json!({"projectId":"p1"})).unwrap();
        assert_eq!(found["unusedRelPaths"], json!(["assets/media/unused.png"]));
        let res1 = invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"assets/media/unused.png","mode":"move_to_trash","approved":true})).unwrap();
        assert_eq!(res1["deleted"], true);
        assert!(!unused.exists());
        let res2 = invoke_media_tool(&ctx, None, "media.remove_asset", &json!({"projectId":"p1","relativePath":"assets/media/unused.png","mode":"move_to_trash","approved":true})).unwrap();
        assert_eq!(res2["alreadyAbsent"], true);

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn raea_snippet_uses_parent_relative_path_when_compositions_dir_exists() {
        let base = std::env::temp_dir().join(format!("fb_snip_{}", Uuid::new_v4()));
        fs::create_dir_all(base.join("compositions")).unwrap();
        let snip = composition_snippet("raea", &base, "assets/media/a.jpg");
        assert!(snip.contains("../assets/media/a.jpg"), "{snip}");
        let hf = composition_snippet("hyperframes", &base, "assets/media/a.jpg");
        assert!(hf.contains("src=\"assets/media/a.jpg\""), "{hf}");
        let _ = fs::remove_dir_all(&base);
    }
}
