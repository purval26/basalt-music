use crate::{
    shared_http_client, AddonAuth, AudioQualityTier, MusicProvider, ProviderError, ResolvedStream,
    SourceKind, TrackCandidate,
};
use async_trait::async_trait;
use base64::Engine as _;
use serde_json::Value;
use std::collections::HashMap;

const ADDON_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

fn encode_component(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

/// Matches `AddonClient.isAllowedUrlScheme`: allows HTTPS always, and HTTP only
/// for loopback / `.local` / RFC1918 private LAN addresses.
pub fn is_allowed_url_scheme(url: &url::Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => {
            let Some(host) = url.host_str() else {
                return false;
            };
            let h = host.to_ascii_lowercase();
            if h == "localhost"
                || h == "127.0.0.1"
                || h == "::1"
                || h == "[::1]"
                || h.ends_with(".local")
            {
                return true;
            }
            if let Ok(ip) = h.parse::<std::net::Ipv4Addr>() {
                let [a, b, _, _] = ip.octets();
                return a == 10 || (a == 192 && b == 168) || (a == 172 && (16..=31).contains(&b));
            }
            false
        }
        _ => false,
    }
}

/// Mirrors `AddonClient.extractErrorMessage` for Subsonic and JSON error payloads.
pub fn extract_addon_error_message(json: &Value) -> Option<String> {
    if let Some(subsonic) = json.get("subsonic-response") {
        let status = subsonic["status"].as_str().unwrap_or_default();
        if !status.eq_ignore_ascii_case("ok") {
            let err_obj = subsonic.get("error");
            let err_msg = err_obj
                .and_then(|e| e["message"].as_str())
                .unwrap_or_default()
                .trim();
            let err_code = err_obj.and_then(|e| e["code"].as_u64()).unwrap_or(0);
            let code_suffix = if err_code > 0 {
                format!(" (code {err_code})")
            } else {
                String::new()
            };
            let fallback = if status.is_empty() {
                "request failed"
            } else {
                status
            };
            let detail = if err_msg.is_empty() { fallback } else { err_msg };
            return Some(format!("Subsonic error{code_suffix}: {detail}"));
        }
    }
    if let Some(err_val) = json.get("error").filter(|v| !v.is_null()) {
        let err_text = match err_val {
            Value::Object(map) => map
                .get("message")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .or_else(|| map.get("error").and_then(Value::as_str))
                .unwrap_or_default(),
            Value::Bool(true) => json["message"].as_str().unwrap_or("error"),
            Value::Bool(false) => "",
            Value::String(s) => s.as_str(),
            _ => "",
        }
        .trim();
        if !err_text.is_empty()
            && !err_text.eq_ignore_ascii_case("false")
            && !err_text.eq_ignore_ascii_case("null")
        {
            return Some(format!("Addon error: {err_text}"));
        }
    }
    if let Some(status_str) = json["status"].as_str().map(|s| s.trim().to_ascii_lowercase()) {
        if matches!(status_str.as_str(), "error" | "fail" | "failed" | "not_found") {
            let msg = json["message"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .or_else(|| json["detail"].as_str())
                .unwrap_or(status_str.as_str())
                .trim();
            return Some(format!("Addon error: {msg}"));
        }
    }
    None
}

pub fn classify_container_magic(head: &[u8]) -> Option<(AudioQualityTier, &'static str, &'static str)> {
    if head.starts_with(b"fLaC") {
        Some((AudioQualityTier::Lossless, "audio/flac", "flac"))
    } else if head.len() >= 12 && &head[0..4] == b"RIFF" && &head[8..12] == b"WAVE" {
        Some((AudioQualityTier::Lossless, "audio/wav", "wav"))
    } else if head.len() >= 12
        && &head[0..4] == b"FORM"
        && (&head[8..12] == b"AIFF" || &head[8..12] == b"AIFC")
    {
        Some((AudioQualityTier::Lossless, "audio/aiff", "aiff"))
    } else if head.starts_with(b"ID3")
        || (head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0)
    {
        Some((AudioQualityTier::High, "audio/mpeg", "mp3"))
    } else if head.starts_with(b"OggS") {
        Some((AudioQualityTier::Standard, "audio/ogg", "opus"))
    } else if (head.len() >= 8 && &head[4..8] == b"ftyp")
        || head.windows(4).any(|w| w == b"ftyp")
    {
        Some((AudioQualityTier::High, "audio/mp4", "aac"))
    } else {
        None
    }
}

pub fn extract_track_array(v: &Value) -> Vec<&Value> {
    if let Some(arr) = v.as_array() {
        return arr.iter().collect();
    }
    if let Some(subsonic) = v.get("subsonic-response") {
        let search_res = subsonic
            .get("searchResult3")
            .or_else(|| subsonic.get("searchResult2"));
        if let Some(res) = search_res {
            if let Some(arr) = res["song"].as_array() {
                return arr.iter().collect();
            }
            if res["song"].is_object() {
                return vec![&res["song"]];
            }
        }
        return Vec::new();
    }
    if let Some(arr) = v["Items"].as_array() {
        return arr.iter().collect();
    }
    const TOP_KEYS: &[&str] = &[
        "tracks", "items", "results", "songs", "records", "entries", "list",
    ];
    for key in TOP_KEYS {
        if let Some(arr) = v[*key].as_array() {
            return arr.iter().collect();
        }
        if v[*key].is_object() {
            for inner_key in TOP_KEYS {
                if let Some(arr) = v[*key][*inner_key].as_array() {
                    return arr.iter().collect();
                }
            }
        }
    }
    for wrapper in ["data", "result", "payload", "response"] {
        if let Some(arr) = v[wrapper].as_array() {
            return arr.iter().collect();
        }
        if v[wrapper].is_object() {
            for key in TOP_KEYS {
                if let Some(arr) = v[wrapper][*key].as_array() {
                    return arr.iter().collect();
                }
                if v[wrapper][*key].is_object() {
                    for inner_key in TOP_KEYS {
                        if let Some(arr) = v[wrapper][*key][*inner_key].as_array() {
                            return arr.iter().collect();
                        }
                    }
                }
            }
        }
    }
    Vec::new()
}

pub fn extract_stream_url_and_headers(
    json: &Value,
    base_url: &str,
) -> Option<(String, HashMap<String, String>)> {
    let direct_keys = ["url", "streamUrl", "streamURL", "stream_url", "link", "src"];
    let array_keys = ["streams", "sources", "urls", "formats", "qualities"];
    let unwrapped = if direct_keys
        .iter()
        .chain(array_keys.iter())
        .any(|k| !json[*k].is_null())
    {
        json
    } else if json["data"].is_object() {
        &json["data"]
    } else if json["result"].is_object() {
        &json["result"]
    } else {
        json
    };

    let parse_headers = |obj: &Value| -> HashMap<String, String> {
        obj["headers"]
            .as_object()
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_owned())))
                    .collect()
            })
            .unwrap_or_default()
    };

    let resolve_rel = |raw: &str| -> String {
        let trimmed = raw.trim();
        if trimmed.starts_with('/') {
            format!("{}{trimmed}", base_url.trim_end_matches('/'))
        } else {
            trimmed.to_owned()
        }
    };

    for key in direct_keys {
        if let Some(u) = unwrapped[key].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            return Some((resolve_rel(u), parse_headers(unwrapped)));
        }
    }
    for key in array_keys {
        if let Some(arr) = unwrapped[key].as_array() {
            // Prefer lossless/flac entry when multiple streams are returned.
            let best = arr
                .iter()
                .filter(|item| {
                    item["isEncrypted"].as_bool() != Some(true)
                        && direct_keys
                            .iter()
                            .any(|dk| item[*dk].as_str().is_some_and(|s| !s.trim().is_empty()))
                })
                .max_by_key(|item| {
                    let hint = format!(
                        "{} {} {}",
                        item["codec"].as_str().unwrap_or_default(),
                        item["format"].as_str().unwrap_or_default(),
                        item["quality"].as_str().unwrap_or_default()
                    )
                    .to_ascii_lowercase();
                    if hint.contains("flac") || hint.contains("lossless") {
                        2
                    } else if hint.contains("320") || hint.contains("high") {
                        1
                    } else {
                        0
                    }
                });
            if let Some(item) = best {
                if let Some(u) = direct_keys
                    .iter()
                    .find_map(|dk| item[*dk].as_str().map(str::trim).filter(|s| !s.is_empty()))
                {
                    let mut headers = parse_headers(unwrapped);
                    headers.extend(parse_headers(item));
                    return Some((resolve_rel(u), headers));
                }
            }
        }
    }
    None
}

/// Resolves a redirect `location` against `request_url`, restoring any leading
/// token/path prefix from `base_url` (e.g. `/<token>` before `/music/...`) when
/// a load balancer strips that prefix while forwarding to a worker host.
/// Mirrors `AddonClient.resolveRedirectUrl` in reference-android.
pub fn resolve_redirect_url(
    base_url: &str,
    request_url: &url::Url,
    location: &str,
) -> Option<url::Url> {
    let mut resolved = request_url.join(location).ok()?;
    let base = url::Url::parse(base_url).ok()?;
    let base_segs: Vec<&str> = base.path_segments()?.filter(|s| !s.is_empty()).collect();
    if base_segs.len() < 2 {
        return Some(resolved);
    }
    let req_segs: Vec<&str> = request_url
        .path_segments()?
        .filter(|s| !s.is_empty())
        .collect();
    if req_segs.len() <= base_segs.len() || req_segs[..base_segs.len()] != base_segs[..] {
        return Some(resolved);
    }
    let loc_segs: Vec<&str> = resolved
        .path_segments()
        .map(|it| it.filter(|s| !s.is_empty()).collect())
        .unwrap_or_default();
    for k in 1..base_segs.len() {
        if loc_segs == req_segs[k..] {
            let mut restored = String::new();
            for seg in &base_segs[..k] {
                restored.push('/');
                restored.push_str(seg);
            }
            for seg in &loc_segs {
                restored.push('/');
                restored.push_str(seg);
            }
            resolved.set_path(&restored);
            return Some(resolved);
        }
    }
    Some(resolved)
}

fn no_redirect_client() -> reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .pool_max_idle_per_host(12)
                .pool_idle_timeout(std::time::Duration::from_secs(120))
                .connect_timeout(std::time::Duration::from_secs(10))
                .build()
                .expect("valid no-redirect HTTP client")
        })
        .clone()
}

#[derive(Clone)]
pub struct AddonProvider {
    base: String,
    base_query: Vec<(String, String)>,
    auth: Option<AddonAuth>,
    client: reqwest::Client,
    kind: std::sync::Arc<tokio::sync::Mutex<Option<&'static str>>>,
}

impl AddonProvider {
    pub fn new(base: String) -> Self {
        Self::with_auth(base, None)
    }

    pub fn with_auth(base: String, auth: Option<AddonAuth>) -> Self {
        let trimmed = base.trim();
        let (clean_base, base_query) = match url::Url::parse(trimmed) {
            Ok(parsed) => {
                let query_pairs: Vec<(String, String)> = parsed
                    .query_pairs()
                    .map(|(k, v)| (k.into_owned(), v.into_owned()))
                    .collect();
                let mut stripped = parsed;
                stripped.set_query(None);
                stripped.set_fragment(None);
                let path_clean = stripped.as_str().trim_end_matches('/');
                let path_clean = path_clean
                    .strip_suffix("/manifest.json")
                    .unwrap_or(path_clean)
                    .trim_end_matches('/')
                    .to_owned();
                (path_clean, query_pairs)
            }
            Err(_) => (trimmed.trim_end_matches('/').to_owned(), Vec::new()),
        };
        Self {
            base: clean_base,
            base_query,
            auth,
            client: shared_http_client(),
            kind: Default::default(),
        }
    }

    fn with_base_query(&self, raw_url: &str) -> String {
        if self.base_query.is_empty() {
            return raw_url.to_owned();
        }
        let Ok(mut parsed) = url::Url::parse(raw_url) else {
            return raw_url.to_owned();
        };
        let existing_keys: std::collections::HashSet<String> = parsed
            .query_pairs()
            .map(|(k, _)| k.into_owned())
            .collect();
        let mut pairs = parsed.query_pairs_mut();
        for (k, v) in &self.base_query {
            if !existing_keys.contains(k) {
                pairs.append_pair(k, v);
            }
        }
        drop(pairs);
        parsed.into()
    }

    fn is_same_origin_host(&self, target_url: &str) -> bool {
        let Ok(base) = url::Url::parse(&self.base) else {
            return false;
        };
        let Ok(target) = url::Url::parse(target_url) else {
            return false;
        };
        match (base.host_str(), target.host_str()) {
            (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            _ => false,
        }
    }

    fn auth_headers(&self) -> HashMap<String, String> {
        let mut headers = HashMap::new();
        headers.insert("User-Agent".into(), ADDON_USER_AGENT.into());
        headers.insert("Accept".into(), "application/json".into());
        match &self.auth {
            Some(AddonAuth::Basic { username, password }) => {
                let encoded = base64::engine::general_purpose::STANDARD
                    .encode(format!("{username}:{password}"));
                headers.insert("Authorization".into(), format!("Basic {encoded}"));
            }
            Some(AddonAuth::Bearer { token }) => {
                headers.insert("Authorization".into(), format!("Bearer {token}"));
            }
            _ => {}
        }
        headers
    }

    fn subsonic_auth_query(&self) -> String {
        match &self.auth {
            Some(AddonAuth::Subsonic {
                username,
                password,
                token,
                salt,
            }) => {
                let u = encode_component(username);
                if let (Some(t), Some(s)) = (token.as_deref(), salt.as_deref()) {
                    format!(
                        "u={u}&t={}&s={}&v=1.16.1&c=Obsidian",
                        encode_component(t),
                        encode_component(s)
                    )
                } else if let Some(p) = password.as_deref() {
                    format!("u={u}&p={}&v=1.16.1&c=Obsidian", encode_component(p))
                } else {
                    format!("u={u}&v=1.16.1&c=Obsidian")
                }
            }
            Some(AddonAuth::Basic { username, password }) => format!(
                "u={}&p={}&v=1.16.1&c=Obsidian",
                encode_component(username),
                encode_component(password)
            ),
            _ => "v=1.16.1&c=Obsidian".to_owned(),
        }
    }

    pub fn search_url(&self, kind: &str, query: &str) -> String {
        let q = encode_component(query);
        let raw = match kind {
            "rest" => format!("{}/search?q={q}&quality=lossless", self.base),
            "subsonic" => format!(
                "{}/rest/search3.view?query={q}&songCount=20&{}&f=json",
                self.base,
                self.subsonic_auth_query()
            ),
            _ => format!(
                "{}/Items?searchTerm={q}&IncludeItemTypes=Audio&Recursive=true&Limit=20&Fields=MediaSources",
                self.base
            ),
        };
        self.with_base_query(&raw)
    }

    pub fn stream_url(&self, kind: &str, provider_id: &str) -> String {
        let id = encode_component(provider_id);
        let raw = match kind {
            "rest" => format!("{}/stream/{id}?quality=lossless", self.base),
            "subsonic" => format!(
                "{}/rest/stream.view?id={id}&format=raw&{}",
                self.base,
                self.subsonic_auth_query()
            ),
            _ => format!("{}/Audio/{id}/stream?static=true", self.base),
        };
        self.with_base_query(&raw)
    }

    fn rest_stream_query_url(&self, provider_id: &str) -> String {
        let raw = format!(
            "{}/stream?id={}&quality=lossless",
            self.base,
            encode_component(provider_id)
        );
        self.with_base_query(&raw)
    }

    pub async fn detect(&self) -> Result<&'static str, ProviderError> {
        if let Some(k) = *self.kind.lock().await {
            return Ok(k);
        }
        crate::dev_log!("detecting addon protocol: base={}", self.base);
        let subsonic_ping = format!("/rest/ping.view?{}", self.subsonic_auth_query());
        let headers = self.auth_headers();
        for (path, k) in [
            ("/manifest.json", "rest"),
            (subsonic_ping.as_str(), "subsonic"),
            ("/System/Info/Public", "jellyfin"),
        ] {
            let probe_url = self.with_base_query(&format!("{}{path}", self.base));
            let mut req = self.client.get(probe_url);
            for (name, value) in &headers {
                req = req.header(name, value);
            }
            if req.send().await.is_ok_and(|r| r.status().is_success()) {
                *self.kind.lock().await = Some(k);
                crate::dev_log!("addon protocol detected: protocol={k}");
                return Ok(k);
            }
        }
        // Simple REST servers may not expose /manifest.json; match AddonClient.kt
        // by falling back to REST instead of failing detection outright.
        *self.kind.lock().await = Some("rest");
        crate::dev_log!("addon protocol defaulting to REST (no manifest/ping matched)");
        Ok("rest")
    }

    async fn get_preserving_prefix(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<reqwest::Response, ProviderError> {
        let client = no_redirect_client();
        let mut current = url::Url::parse(url)
            .map_err(|e| ProviderError::Response(format!("invalid addon URL: {e}")))?;
        let mut send_auth = true;
        for _ in 0..5 {
            let mut req = client.get(current.clone());
            for (name, value) in headers {
                if !send_auth && name.eq_ignore_ascii_case("authorization") {
                    continue;
                }
                req = req.header(name, value);
            }
            let resp = req.send().await?;
            if !resp.status().is_redirection() {
                return Ok(resp);
            }
            let Some(loc) = resp
                .headers()
                .get(reqwest::header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .map(str::to_owned)
            else {
                return Ok(resp);
            };
            let next = resolve_redirect_url(&self.base, &current, &loc).unwrap_or(current.clone());
            if !is_allowed_url_scheme(&next) {
                return Err(ProviderError::Response(format!(
                    "Insecure HTTP redirect blocked ({})",
                    next.host_str().unwrap_or("unknown")
                )));
            }
            if next.host_str() != current.host_str() {
                send_auth = false;
            }
            current = next;
        }
        Err(ProviderError::Response("too many addon redirects".into()))
    }

    async fn get_stream_with_retry(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<reqwest::Response, ProviderError> {
        for attempt in 0..3 {
            let resp = self.get_preserving_prefix(url, headers).await?;
            let status = resp.status();
            if !matches!(status.as_u16(), 502 | 503 | 504) || attempt == 2 {
                return Ok(resp);
            }
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            let is_preparing = if status == reqwest::StatusCode::SERVICE_UNAVAILABLE {
                let body = resp.text().await.unwrap_or_default().to_ascii_lowercase();
                body.contains("prepared") || body.contains("queued")
            } else {
                false
            };
            let delay_ms = if status == reqwest::StatusCode::SERVICE_UNAVAILABLE
                && (retry_after.is_some() || is_preparing)
            {
                retry_after.unwrap_or(3).clamp(1, 5) * 1000
            } else {
                350
            };
            crate::dev_log!(
                "addon stream returned HTTP {status}; retrying in {delay_ms}ms (attempt {}/3)",
                attempt + 1
            );
            tokio::time::sleep(std::time::Duration::from_millis(delay_ms)).await;
        }
        Err(ProviderError::Unavailable("addon stream unavailable".into()))
    }

    pub async fn probe_container(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<(AudioQualityTier, &'static str, &'static str), ProviderError> {
        let mut req = self
            .client
            .get(url)
            .header("Accept", "*/*")
            .header("Range", "bytes=0-63");
        for (name, value) in headers {
            req = req.header(name, value);
        }
        let resp = req.send().await?;
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if content_type.contains("text/html") || content_type.contains("application/json") {
            return Err(ProviderError::Response(format!(
                "addon stream returned {content_type} instead of audio"
            )));
        }
        if content_type.starts_with("video/") {
            return Err(ProviderError::Response(format!(
                "addon stream returned {content_type} video, not audio"
            )));
        }
        let b = resp.bytes().await?;
        if let Some(detected) = classify_container_magic(&b) {
            return Ok(detected);
        }
        if content_type.contains("flac") {
            return Ok((AudioQualityTier::Lossless, "audio/flac", "flac"));
        }
        if content_type.contains("wav") || content_type.contains("wave") {
            return Ok((AudioQualityTier::Lossless, "audio/wav", "wav"));
        }
        if content_type.contains("aiff") {
            return Ok((AudioQualityTier::Lossless, "audio/aiff", "aiff"));
        }
        if content_type.contains("mp4") || content_type.contains("m4a") || content_type.contains("aac") {
            return Ok((AudioQualityTier::High, "audio/mp4", "aac"));
        }
        if content_type.contains("mpeg") || content_type.contains("mp3") {
            return Ok((AudioQualityTier::High, "audio/mpeg", "mp3"));
        }
        if content_type.contains("ogg") || content_type.contains("opus") {
            return Ok((AudioQualityTier::Standard, "audio/ogg", "opus"));
        }
        Err(ProviderError::Response(
            "unsupported addon stream container".into(),
        ))
    }
}

#[async_trait]
impl MusicProvider for AddonProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Addon
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let kind = self.detect().await?;
        let url = self.search_url(kind, trimmed);
        let mut req = self.client.get(url);
        for (name, value) in self.auth_headers() {
            req = req.header(name, value);
        }
        let v = req.send().await?.error_for_status()?.json::<Value>().await?;
        if let Some(err_msg) = extract_addon_error_message(&v) {
            crate::dev_log!("addon search error: {err_msg}");
            return Err(ProviderError::Response(err_msg));
        }
        let raw_tracks = extract_track_array(&v);
        if raw_tracks.is_empty() {
            let keys: Vec<&str> = v
                .as_object()
                .map(|m| m.keys().map(String::as_str).collect())
                .unwrap_or_default();
            crate::dev_log!("addon search returned 0 tracks (top keys={keys:?})");
        }
        Ok(raw_tracks
            .into_iter()
            .filter_map(|x| {
                let id = x["id"]
                    .as_str()
                    .or(x["Id"].as_str())
                    .or(x["trackId"].as_str())
                    .map(str::to_owned)
                    .or_else(|| x["id"].as_u64().map(|n| n.to_string()))
                    .or_else(|| x["trackId"].as_u64().map(|n| n.to_string()))?;
                let artist = x["artist"]
                    .as_str()
                    .or(x["Artist"].as_str())
                    .map(str::to_owned)
                    .or_else(|| {
                        let joined: Vec<&str> = x["artists"]
                            .as_array()?
                            .iter()
                            .filter_map(|a| {
                                a["name"]
                                    .as_str()
                                    .or_else(|| a.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                            })
                            .collect();
                        (!joined.is_empty()).then(|| joined.join(", "))
                    })
                    .or_else(|| {
                        let joined: Vec<&str> = x["artistNames"]
                            .as_array()?
                            .iter()
                            .filter_map(|a| a.as_str().map(str::trim).filter(|s| !s.is_empty()))
                            .collect();
                        (!joined.is_empty()).then(|| joined.join(", "))
                    })
                    .unwrap_or_default();
                let album = x["album"]
                    .as_str()
                    .or(x["Album"].as_str())
                    .or_else(|| x["albumTitle"].as_str())
                    .or_else(|| x["album"]["title"].as_str())
                    .unwrap_or_default();
                let parse_u64 = |v: &Value| {
                    v.as_u64()
                        .or_else(|| v.as_str().and_then(|s| s.trim().parse::<u64>().ok()))
                };
                let duration_ms = parse_u64(&x["duration_ms"])
                    .or_else(|| parse_u64(&x["durationSec"]).map(|s| s * 1000))
                    .or_else(|| {
                        parse_u64(&x["duration"]).map(|d| if d > 1800 { d } else { d * 1000 })
                    })
                    .unwrap_or(0);
                Some(TrackCandidate {
                    id: id.clone(),
                    title: x["title"]
                        .as_str()
                        .or(x["Name"].as_str())
                        .unwrap_or("Addon track")
                        .into(),
                    artist,
                    album: album.into(),
                    duration_ms,
                    source_kind: SourceKind::Addon,
                    provider_id: id,
                    video_id: None,
                    thumbnail_url: x["artwork"]
                        .as_str()
                        .or(x["coverArt"].as_str())
                        .or(x["thumbnail"].as_str())
                        .map(str::to_owned),
                    item_type: Some("song".into()),
                    isrc: x["isrc"]
                        .as_str()
                        .or_else(|| x["ISRC"].as_str())
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .map(str::to_owned),
                    ..Default::default()
                })
            })
            .collect())
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Addon {
            return Ok(None);
        }
        let k = self.detect().await?;
        let base_headers = self.auth_headers();
        let merge_origin_headers = |target_url: &str, mut extra: HashMap<String, String>| {
            let same_origin = self.is_same_origin_host(target_url);
            for (hk, hv) in &base_headers {
                if !same_origin && hk.eq_ignore_ascii_case("authorization") {
                    continue;
                }
                if hk.eq_ignore_ascii_case("accept") {
                    continue;
                }
                extra.entry(hk.clone()).or_insert_with(|| hv.clone());
            }
            extra
        };
        let (audio_url, stream_headers) = if k == "rest" {
            let primary = self.stream_url(k, &c.provider_id);
            let mut resp = self.get_stream_with_retry(&primary, &base_headers).await?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND
                || resp.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED
            {
                let fallback = self.rest_stream_query_url(&c.provider_id);
                resp = self.get_stream_with_retry(&fallback, &base_headers).await?;
            }
            let resp = resp.error_for_status()?;
            let content_type = resp
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            if content_type.contains("json") {
                let json: Value = resp.json().await?;
                if json["encrypted"].as_bool() == Some(true)
                    || json["isEncrypted"].as_bool() == Some(true)
                {
                    return Err(ProviderError::Response(
                        "addon returned encrypted/DRM stream".into(),
                    ));
                }
                let Some((resolved_url, extra_headers)) =
                    extract_stream_url_and_headers(&json, &self.base)
                else {
                    crate::dev_log!(
                        "addon REST stream JSON had no playable URL (keys={:?})",
                        json.as_object()
                            .map(|m| m.keys().map(String::as_str).collect::<Vec<_>>())
                            .unwrap_or_default()
                    );
                    return Err(ProviderError::Response(
                        "addon stream response had no playable URL".into(),
                    ));
                };
                let merged = merge_origin_headers(&resolved_url, extra_headers);
                (resolved_url, merged)
            } else if content_type.starts_with("audio/") || content_type.contains("octet-stream") {
                let merged = merge_origin_headers(&primary, HashMap::new());
                (primary, merged)
            } else {
                let body = resp.bytes().await?;
                if let Ok(json) = serde_json::from_slice::<Value>(&body) {
                    let Some((resolved_url, extra_headers)) =
                        extract_stream_url_and_headers(&json, &self.base)
                    else {
                        return Err(ProviderError::Response(
                            "addon stream response had no playable URL".into(),
                        ));
                    };
                    let merged = merge_origin_headers(&resolved_url, extra_headers);
                    (resolved_url, merged)
                } else {
                    let merged = merge_origin_headers(&primary, HashMap::new());
                    (primary, merged)
                }
            }
        } else {
            let url = self.stream_url(k, &c.provider_id);
            let merged = merge_origin_headers(&url, HashMap::new());
            (url, merged)
        };
        let (quality, mime_type, codec) = self.probe_container(&audio_url, &stream_headers).await?;
        Ok(Some(ResolvedStream {
            candidate: c.clone(),
            source_kind: SourceKind::Addon,
            quality,
            url: audio_url,
            mime_type: mime_type.into(),
            codec: codec.into(),
            bitrate: 0,
            headers: stream_headers,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_and_id_across_all_protocols_with_subsonic_auth() {
        let addon = AddonProvider::with_auth(
            "https://music.example.com/".into(),
            Some(AddonAuth::Subsonic {
                username: "alice".into(),
                password: None,
                token: Some("tok123".into()),
                salt: Some("s+1".into()),
            }),
        );
        assert_eq!(
            addon.search_url("rest", "karan aujla & mxrci"),
            "https://music.example.com/search?q=karan+aujla+%26+mxrci&quality=lossless"
        );
        assert!(addon
            .search_url("subsonic", "karan aujla")
            .contains("query=karan+aujla&songCount=20&u=alice&t=tok123&s=s%2B1"));
        assert!(addon
            .search_url("jellyfin", "karan aujla")
            .contains("searchTerm=karan+aujla"));
        assert!(addon
            .stream_url("subsonic", "tr/1 2")
            .contains("id=tr%2F1+2&format=raw&u=alice&t=tok123&s=s%2B1"));
    }

    #[test]
    fn classifies_audio_container_magic_bytes() {
        assert_eq!(
            classify_container_magic(b"fLaC\x00\x00\x00\x22"),
            Some((AudioQualityTier::Lossless, "audio/flac", "flac"))
        );
        assert_eq!(
            classify_container_magic(b"ID3\x04\x00\x00\x00\x00"),
            Some((AudioQualityTier::High, "audio/mpeg", "mp3"))
        );
        assert_eq!(
            classify_container_magic(b"OggS\x00\x02"),
            Some((AudioQualityTier::Standard, "audio/ogg", "opus"))
        );
        assert_eq!(
            classify_container_magic(b"\x00\x00\x00\x20ftypM4A "),
            Some((AudioQualityTier::High, "audio/mp4", "aac"))
        );
        assert_eq!(classify_container_magic(b"<html>403</html>"), None);
    }

    #[test]
    fn extracts_tracks_from_common_rest_addon_wrappers() {
        let wrapped = serde_json::json!({
            "data": { "tracks": [{ "id": "t1", "title": "Song" }] }
        });
        assert_eq!(extract_track_array(&wrapped).len(), 1);
        let direct = serde_json::json!([{ "id": "t2", "title": "Song 2" }]);
        assert_eq!(extract_track_array(&direct).len(), 1);
    }

    #[test]
    fn extracts_rest_stream_url_and_prefers_lossless() {
        let single = serde_json::json!({
            "data": { "streamUrl": "/audio/123.flac", "headers": { "X-Test": "1" } }
        });
        let (u, h) = extract_stream_url_and_headers(&single, "https://addon.example/music").unwrap();
        assert_eq!(u, "https://addon.example/music/audio/123.flac");
        assert_eq!(h.get("X-Test").map(String::as_str), Some("1"));

        let multi = serde_json::json!({
            "streams": [
                { "url": "https://cdn/low.mp3", "quality": "128" },
                { "url": "https://cdn/lossless.flac", "codec": "flac" }
            ]
        });
        let (best, _) = extract_stream_url_and_headers(&multi, "https://addon.example").unwrap();
        assert_eq!(best, "https://cdn/lossless.flac");
    }

    #[test]
    fn restores_stripped_token_prefix_on_balancer_redirect() {
        let base = "https://stream.pencarimovie.com/66ff097863dedb7ccd8401d5ffe616f3/music";
        let req = url::Url::parse(
            "https://stream.pencarimovie.com/66ff097863dedb7ccd8401d5ffe616f3/music/stream/XbFPtI?quality=lossless",
        )
        .unwrap();
        let next = resolve_redirect_url(
            base,
            &req,
            "https://pms5-b2f21b5c6ad8.herokuapp.com/music/stream/XbFPtI?quality=lossless",
        )
        .unwrap();
        assert_eq!(
            next.as_str(),
            "https://pms5-b2f21b5c6ad8.herokuapp.com/66ff097863dedb7ccd8401d5ffe616f3/music/stream/XbFPtI?quality=lossless"
        );
    }
}
