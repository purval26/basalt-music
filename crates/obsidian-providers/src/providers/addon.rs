use crate::{
    shared_http_client, AddonAuth, AudioQualityTier, MusicProvider, ProviderError, ResolvedStream,
    SourceCapabilities, SourceConfig, SourceHealth, SourceKind, SourceRegistry, TrackCandidate,
};
use std::sync::atomic::{AtomicBool, Ordering};
use async_trait::async_trait;
use base64::Engine as _;
use serde_json::Value;
use std::collections::HashMap;
use std::time::{Duration, Instant};

const ADDON_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

const AUTH_BLOCK_COOLDOWN: Duration = Duration::from_secs(5 * 60);
const AUTH_BACKOFF_STEP2: Duration = Duration::from_secs(15 * 60);
const AUTH_BACKOFF_MAX: Duration = Duration::from_secs(30 * 60);
const RATE_LIMIT_COOLDOWN: Duration = Duration::from_secs(60);
const SERVICE_UNAVAILABLE_COOLDOWN: Duration = Duration::from_secs(60);
const TRANSIENT_COOLDOWN: Duration = Duration::from_secs(45);
const TRANSIENT_FAILURE_THRESHOLD: u32 = 3;

const UNAVAILABLE_TTL: Duration = Duration::from_secs(10 * 60);
const TRANSIENT_UNAVAILABLE_TTL: Duration = Duration::from_secs(15);

/// Matches `AddonProtocol` in `AddonModels.kt`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddonProtocol {
    Rest,
    OpenSubsonic,
    Jellyfin,
}

impl AddonProtocol {
    pub fn as_kind_str(self) -> &'static str {
        match self {
            Self::Rest => "rest",
            Self::OpenSubsonic => "subsonic",
            Self::Jellyfin => "jellyfin",
        }
    }
}

/// Matches `AddonSetting` in `AddonModels.kt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonSetting {
    pub key: String,
    pub default_value: Option<String>,
    pub options: Vec<String>,
}

/// Matches `AddonManifest` in `AddonModels.kt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AddonManifest {
    pub id: String,
    pub name: String,
    pub version: String,
    pub resources: Vec<String>,
    pub settings: Vec<AddonSetting>,
    pub downloads_allowed: bool,
    pub requires_lossless_output: bool,
    pub protocol: AddonProtocol,
    pub capabilities_lossless: bool,
    pub capabilities_hi_res: bool,
    pub capabilities_dolby_atmos: bool,
}

fn opt_flexible_bool(json: &Value, key: &str, default_value: bool) -> bool {
    let Some(v) = json.get(key).filter(|v| !v.is_null()) else {
        return default_value;
    };
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_i64().map(|i| i != 0).unwrap_or(default_value),
        Value::String(s) => match s.trim().to_ascii_lowercase().as_str() {
            "true" | "1" | "yes" => true,
            "false" | "0" | "no" => false,
            _ => default_value,
        },
        _ => default_value,
    }
}

fn has_atmos_hint(raw: &str) -> bool {
    let s = raw.to_ascii_lowercase();
    [
        "atmos", "dolby", "eac3_joc", "eac3-joc", "eac3joc", "e-ac-3", "eac-3", "e-ac3", "eac3",
        "ec-3", "ec3", "ac-4", "ac4", "joc", "dd+", "ddp", "true-hd", "truehd", "360 ra", "360ra",
        "spatial",
    ]
    .iter()
    .any(|kw| s.contains(kw))
}

fn has_hi_res_hint(raw: &str) -> bool {
    let s = raw.to_ascii_lowercase();
    [
        "hi_res", "hi-res", "hires", "24_bit", "24-bit", "24bit", "studio_master", "studio master",
        "studio-master", "master_quality", "master quality", "master-quality",
    ]
    .iter()
    .any(|kw| s.contains(kw))
}

fn has_lossless_hint(raw: &str) -> bool {
    let s = raw.to_ascii_lowercase();
    has_hi_res_hint(&s)
        || s.contains("lossless")
        || s.contains("flac")
        || s.contains("alac")
        || s.contains("wav")
        || s.contains("aiff")
        || s.contains("pcm")
}

impl AddonManifest {
    pub fn display_name(&self) -> &str {
        if self.name.trim().is_empty() {
            self.id.as_str()
        } else {
            self.name.as_str()
        }
    }

    pub fn is_playable(&self) -> bool {
        self.resources.is_empty()
            || self
                .resources
                .iter()
                .any(|r| r.eq_ignore_ascii_case("search"))
    }

    pub fn supports_dolby_atmos(&self) -> bool {
        if self.capabilities_dolby_atmos {
            return true;
        }
        if let Some(atmos) = self
            .settings
            .iter()
            .find(|s| s.key.eq_ignore_ascii_case("atmos"))
        {
            let is_disabled = |v: &str| {
                matches!(
                    v.trim().to_ascii_lowercase().as_str(),
                    "off" | "false" | "0" | "no" | "none" | "never" | "disabled"
                )
            };
            let has_active_opt = atmos.options.iter().any(|o| !is_disabled(o));
            let default_active = atmos.default_value.as_deref().is_some_and(|v| !is_disabled(v));
            if has_active_opt || default_active || atmos.options.is_empty() {
                return true;
            }
        }
        if let Some(quality) = self
            .settings
            .iter()
            .find(|s| s.key.eq_ignore_ascii_case("quality"))
        {
            let all_opts = quality
                .options
                .iter()
                .map(String::as_str)
                .chain(quality.default_value.as_deref());
            if all_opts.into_iter().any(has_atmos_hint) {
                return true;
            }
        }
        false
    }

    pub fn supports_hi_res(&self) -> bool {
        if self.capabilities_hi_res {
            return true;
        }
        let Some(quality) = self
            .settings
            .iter()
            .find(|s| s.key.eq_ignore_ascii_case("quality"))
        else {
            return false;
        };
        quality
            .options
            .iter()
            .map(String::as_str)
            .chain(quality.default_value.as_deref())
            .any(|opt| {
                let trimmed = opt.trim();
                has_hi_res_hint(trimmed)
                    || trimmed.eq_ignore_ascii_case("max")
                    || trimmed.eq_ignore_ascii_case("master")
            })
    }

    pub fn supports_lossless(&self) -> bool {
        if self.capabilities_lossless || self.requires_lossless_output || self.supports_hi_res() {
            return true;
        }
        if matches!(self.protocol, AddonProtocol::OpenSubsonic | AddonProtocol::Jellyfin) {
            return true;
        }
        let Some(quality) = self
            .settings
            .iter()
            .find(|s| s.key.eq_ignore_ascii_case("quality"))
        else {
            return false;
        };
        quality
            .options
            .iter()
            .map(String::as_str)
            .chain(quality.default_value.as_deref())
            .any(has_lossless_hint)
    }

    /// Mirrors `AddonManifest.fromJson` in `AddonModels.kt`.
    pub fn from_json(json: &Value) -> Self {
        if let Some(subsonic) = json.get("subsonic-response") {
            if subsonic["status"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("ok"))
            {
                let server_type = subsonic["type"]
                    .as_str()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or("OpenSubsonic");
                let version = subsonic["serverVersion"]
                    .as_str()
                    .or_else(|| subsonic["version"].as_str())
                    .unwrap_or_default();
                return Self {
                    id: server_type.to_ascii_lowercase(),
                    name: server_type.to_owned(),
                    version: version.to_owned(),
                    resources: vec!["search".into(), "stream".into()],
                    settings: Vec::new(),
                    downloads_allowed: true,
                    requires_lossless_output: false,
                    protocol: AddonProtocol::OpenSubsonic,
                    capabilities_lossless: false,
                    capabilities_hi_res: false,
                    capabilities_dolby_atmos: false,
                };
            }
        }

        if json.get("ServerName").is_some()
            && json.get("Id").is_some()
            && json.get("Version").is_some()
        {
            let name = json["ServerName"]
                .as_str()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or("Jellyfin");
            return Self {
                id: json["Id"].as_str().unwrap_or("jellyfin").to_owned(),
                name: name.to_owned(),
                version: json["Version"].as_str().unwrap_or_default().to_owned(),
                resources: vec!["search".into(), "stream".into()],
                settings: Vec::new(),
                downloads_allowed: true,
                requires_lossless_output: false,
                protocol: AddonProtocol::Jellyfin,
                capabilities_lossless: false,
                capabilities_hi_res: false,
                capabilities_dolby_atmos: false,
            };
        }

        let mut resources = Vec::new();
        if let Some(arr) = json["resources"].as_array() {
            for item in arr {
                if let Some(s) = item.as_str() {
                    resources.push(s.to_owned());
                }
            }
        }
        let cap_obj = json.get("capabilities").and_then(Value::as_object);
        if resources.is_empty() {
            let fallback_obj = cap_obj.or_else(|| json.get("endpoints").and_then(Value::as_object));
            if let Some(obj) = fallback_obj {
                if obj.get("search").is_some_and(|v| !v.is_null() && v != false) {
                    resources.push("search".into());
                }
                if obj.get("stream").is_some_and(|v| !v.is_null() && v != false) {
                    resources.push("stream".into());
                }
            }
        }

        let mut settings = Vec::new();
        if let Some(arr) = json["settings"].as_array() {
            for s_obj in arr {
                let Some(key) = s_obj["key"].as_str().map(str::trim).filter(|s| !s.is_empty()) else {
                    continue;
                };
                let default_value = s_obj.get("default").and_then(|v| match v {
                    Value::String(s) => Some(s.trim().to_owned()),
                    Value::Bool(b) => Some(b.to_string()),
                    Value::Number(n) => Some(n.to_string()),
                    _ => None,
                });
                let mut options = Vec::new();
                if let Some(opt_arr) = s_obj["options"].as_array() {
                    for opt in opt_arr {
                        let val = opt
                            .as_object()
                            .and_then(|m| m.get("value"))
                            .and_then(|v| match v {
                                Value::String(s) => Some(s.trim().to_owned()),
                                Value::Bool(b) => Some(b.to_string()),
                                Value::Number(n) => Some(n.to_string()),
                                _ => None,
                            })
                            .or_else(|| opt.as_str().map(|s| s.trim().to_owned()));
                        if let Some(v) = val.filter(|s| !s.is_empty()) {
                            options.push(v);
                        }
                    }
                }
                settings.push(AddonSetting {
                    key: key.to_owned(),
                    default_value,
                    options,
                });
            }
        }

        let downloads_allowed = if json.get("allowDownloads").is_some_and(|v| !v.is_null()) {
            opt_flexible_bool(json, "allowDownloads", true)
        } else if json.get("downloads").is_some_and(|v| !v.is_null()) {
            opt_flexible_bool(json, "downloads", true)
        } else if let Some(cap) = cap_obj {
            let cap_val = Value::Object(cap.clone());
            if cap.contains_key("allowDownloads") {
                opt_flexible_bool(&cap_val, "allowDownloads", true)
            } else if cap.contains_key("downloads") {
                opt_flexible_bool(&cap_val, "downloads", true)
            } else {
                true
            }
        } else {
            true
        };

        let cap_val = cap_obj.map(|m| Value::Object(m.clone()));
        let cap_bool = |key: &str| {
            opt_flexible_bool(json, key, false)
                || cap_val
                    .as_ref()
                    .is_some_and(|c| opt_flexible_bool(c, key, false))
        };

        Self {
            id: json["id"].as_str().unwrap_or_default().to_owned(),
            name: json["name"].as_str().unwrap_or_default().to_owned(),
            version: json["version"].as_str().unwrap_or_default().to_owned(),
            resources,
            settings,
            downloads_allowed,
            requires_lossless_output: opt_flexible_bool(json, "checkValidLossless", false),
            protocol: AddonProtocol::Rest,
            capabilities_lossless: cap_bool("lossless"),
            capabilities_hi_res: cap_bool("hiRes") || cap_bool("hi_res"),
            capabilities_dolby_atmos: cap_bool("atmos")
                || cap_bool("dolbyAtmos")
                || cap_bool("dolby_atmos"),
        }
    }

    /// Fallback manifest when no manifest endpoint matches, matching `SourceFormats.synthesised`.
    pub fn synthesised(base: &str) -> Self {
        let host = url::Url::parse(base)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
            .filter(|h| !h.is_empty())
            .unwrap_or_else(|| base.to_owned());
        Self {
            id: base.to_owned(),
            name: host,
            version: String::new(),
            resources: vec!["search".into(), "stream".into()],
            settings: Vec::new(),
            downloads_allowed: true,
            requires_lossless_output: false,
            protocol: AddonProtocol::Rest,
            capabilities_lossless: false,
            capabilities_hi_res: false,
            capabilities_dolby_atmos: false,
        }
    }
}

/// Matches `DetectedFormat` in `SourceFormats.kt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DetectedAddonFormat {
    Addon { manifest: AddonManifest },
    Unsupported { reason: String },
}

/// Basic health result mirroring `SourceHealth` in `AddonSource.kt`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddonHealth {
    Ok {
        detail: Option<String>,
        latency_ms: u64,
    },
    Rejected {
        reason: String,
    },
    Unreachable {
        reason: String,
    },
}

/// Mirrors `SourceFormats.detect(body, baseUrl)` to validate manifest/ping response bodies.
pub fn detect_manifest_body(body: &str) -> DetectedAddonFormat {
    let trimmed = body.trim();
    if trimmed.is_empty() {
        return DetectedAddonFormat::Unsupported {
            reason: "Empty response from server".into(),
        };
    }
    if trimmed.starts_with('[') {
        return DetectedAddonFormat::Unsupported {
            reason: "That JSON is a list, but an addon manifest must be a JSON object".into(),
        };
    }
    if !trimmed.starts_with('{') {
        return DetectedAddonFormat::Unsupported {
            reason: "Address did not return valid JSON".into(),
        };
    }
    let Ok(json) = serde_json::from_str::<Value>(trimmed) else {
        return DetectedAddonFormat::Unsupported {
            reason: "Invalid JSON structure".into(),
        };
    };
    if let Some(err_msg) = extract_addon_error_message(&json) {
        return DetectedAddonFormat::Unsupported { reason: err_msg };
    }
    let looks_like_manifest = json.get("resources").is_some()
        || json.get("subsonic-response").is_some()
        || (json.get("ServerName").is_some()
            && json.get("Id").is_some()
            && json.get("Version").is_some())
        || json.get("endpoints").is_some()
        || json.get("capabilities").is_some()
        || (json.get("id").is_some()
            && (json.get("name").is_some() || json.get("version").is_some()));
    if looks_like_manifest {
        let manifest = AddonManifest::from_json(&json);
        if !manifest.resources.is_empty() && !manifest.is_playable() {
            let declared = manifest.resources.join(", ");
            return DetectedAddonFormat::Unsupported {
                reason: format!("Addon declares [{declared}] — Obsidian requires search capability"),
            };
        }
        return DetectedAddonFormat::Addon { manifest };
    }
    DetectedAddonFormat::Unsupported {
        reason: "Unrecognized JSON object — not an addon manifest".into(),
    }
}

/// Per-addon cooldown state machine mirroring `AddonClient.kt`.
#[derive(Debug, Default)]
pub struct AddonCooldownState {
    cooldown_until: Option<Instant>,
    consecutive_failures: u32,
    consecutive_auth_failures: u32,
    last_auth_http_code: Option<u16>,
}

impl AddonCooldownState {
    pub fn is_cooling_down(&self, now: Instant) -> bool {
        self.cooldown_until.is_some_and(|until| now < until)
    }

    pub fn auth_rejection_code(&self, now: Instant) -> Option<u16> {
        if self.is_cooling_down(now) {
            self.last_auth_http_code
        } else {
            None
        }
    }

    pub fn record_success(&mut self) {
        self.consecutive_failures = 0;
        self.consecutive_auth_failures = 0;
        self.last_auth_http_code = None;
        self.cooldown_until = None;
    }

    pub fn record_failure(
        &mut self,
        http_code: Option<u16>,
        retry_after_secs: Option<u64>,
        is_per_track_stream_failure: bool,
        now: Instant,
    ) {
        match http_code {
            Some(401) | Some(403) => {
                self.consecutive_auth_failures += 1;
                self.last_auth_http_code = http_code;
                let backoff = match self.consecutive_auth_failures {
                    0 | 1 => AUTH_BLOCK_COOLDOWN,
                    2 => AUTH_BACKOFF_STEP2,
                    _ => AUTH_BACKOFF_MAX,
                };
                self.cooldown_until = Some(now + backoff);
            }
            Some(429) => {
                let wait = retry_after_secs
                    .map(|s| Duration::from_secs(s.clamp(5, 600)))
                    .unwrap_or(RATE_LIMIT_COOLDOWN);
                self.cooldown_until = Some(now + wait);
            }
            Some(502) | Some(503) | Some(504) => {
                if !is_per_track_stream_failure {
                    let wait = retry_after_secs
                        .map(|s| Duration::from_secs(s.clamp(5, 600)))
                        .unwrap_or(SERVICE_UNAVAILABLE_COOLDOWN);
                    self.cooldown_until = Some(now + wait);
                }
            }
            _ => {
                if !is_per_track_stream_failure {
                    self.consecutive_failures += 1;
                    if self.consecutive_failures >= TRANSIENT_FAILURE_THRESHOLD {
                        self.cooldown_until = Some(now + TRANSIENT_COOLDOWN);
                    }
                }
            }
        }
    }
}

/// Mirrors `AddonSource.unavailableTtlMs` (10m permanent / 15s transient).
pub fn unavailable_ttl(http_code: Option<u16>, detail_message: &str) -> Duration {
    if matches!(http_code, Some(502 | 503 | 504 | 429)) {
        return TRANSIENT_UNAVAILABLE_TTL;
    }
    let msg = detail_message.to_ascii_lowercase();
    if [
        "prepared",
        "queued",
        "timeout",
        "timed out",
        "non-json",
        "<!doctype",
        "<html",
    ]
    .iter()
    .any(|kw| msg.contains(kw))
    {
        return TRANSIENT_UNAVAILABLE_TTL;
    }
    UNAVAILABLE_TTL
}

/// Per-track unavailable TTL cache mirroring `AddonSource.unavailableTracks`.
#[derive(Debug, Default)]
pub struct UnavailableTrackCache {
    entries: HashMap<String, (Instant, Duration)>,
}

impl UnavailableTrackCache {
    pub fn is_unavailable(&mut self, track_id: &str, now: Instant) -> bool {
        if let Some(&(recorded_at, ttl)) = self.entries.get(track_id) {
            if now.saturating_duration_since(recorded_at) < ttl {
                return true;
            }
            self.entries.remove(track_id);
        }
        false
    }

    pub fn mark_unavailable(
        &mut self,
        track_id: &str,
        http_code: Option<u16>,
        detail_message: &str,
        now: Instant,
    ) {
        let ttl = unavailable_ttl(http_code, detail_message);
        self.entries.insert(track_id.to_owned(), (now, ttl));
    }

    pub fn clear(&mut self, track_id: &str) {
        self.entries.remove(track_id);
    }
}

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

/// Parsed FLAC `STREAMINFO` header fields from the first 42 bytes of a FLAC stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlacStreamInfo {
    pub sample_rate_hz: u32,
    pub channels: u8,
    pub bit_depth: u8,
    pub total_samples: u64,
}

/// Parses FLAC `STREAMINFO` metadata starting at byte 0 (`fLaC` + block type 0 + len >= 34).
pub fn parse_flac_streaminfo(head: &[u8]) -> Option<FlacStreamInfo> {
    if head.len() < 42 || &head[0..4] != b"fLaC" {
        return None;
    }
    let block_type = head[4] & 0x7F;
    let block_len = ((head[5] as usize) << 16) | ((head[6] as usize) << 8) | (head[7] as usize);
    if block_type != 0 || block_len < 34 {
        return None;
    }
    let sample_rate_hz = ((head[18] as u32) << 12) | ((head[19] as u32) << 4) | ((head[20] as u32) >> 4);
    if sample_rate_hz == 0 {
        return None;
    }
    let channels = ((head[20] >> 1) & 0x07) + 1;
    let bit_depth = (((head[20] & 0x01) << 4) | (head[21] >> 4)) + 1;
    let total_samples = ((head[21] as u64 & 0x0F) << 32)
        | ((head[22] as u64) << 24)
        | ((head[23] as u64) << 16)
        | ((head[24] as u64) << 8)
        | (head[25] as u64);
    Some(FlacStreamInfo {
        sample_rate_hz,
        channels,
        bit_depth,
        total_samples,
    })
}

/// Parses the total byte size from an HTTP `Content-Range` header (e.g. `bytes 0-63/12345678`).
pub fn parse_content_range_total(header_value: &str) -> Option<u64> {
    let (_, total_part) = header_value.trim().split_once('/')?;
    let total = total_part.trim();
    if total.is_empty() || total == "*" {
        return None;
    }
    total.parse::<u64>().ok()
}

/// Validates the first bytes and optional total size of an addon stream response,
/// rejecting empty/HTML/JSON bodies, stub FLAC sizes, and fake-FLAC containers.
/// Mirrors `AddonClient.inspectAudioStream`.
pub fn validate_stream_head(
    head: &[u8],
    content_type: &str,
    total_size: Option<u64>,
    claimed_codec: Option<&str>,
    claimed_is_lossless: bool,
) -> Result<(), ProviderError> {
    if head.is_empty() {
        return Err(ProviderError::Response(
            "Stream URL returned empty audio payload".into(),
        ));
    }
    let ascii_head = String::from_utf8_lossy(head)
        .trim_start()
        .to_ascii_lowercase();
    if ascii_head.starts_with("<!doctype")
        || ascii_head.starts_with("<html")
        || ascii_head.starts_with('{')
    {
        return Err(ProviderError::Response(
            "Stream URL returned non-audio text/HTML".into(),
        ));
    }
    let is_flac_magic = head.starts_with(b"fLaC");
    let is_id3_magic = head.starts_with(b"ID3");
    let is_mp4_ftyp = (head.len() >= 8 && &head[4..8] == b"ftyp")
        || head.windows(4).any(|w| w == b"ftyp");
    let is_ogg_magic = head.starts_with(b"OggS");
    let ct = content_type.to_ascii_lowercase();
    let codec_lower = claimed_codec.unwrap_or_default().to_ascii_lowercase();
    if codec_lower.contains("flac") {
        if let Some(total) = total_size {
            if total > 0 && total < 42 {
                return Err(ProviderError::Response(format!(
                    "Invalid FLAC stream: total size is only {total} bytes"
                )));
            }
        }
        if is_mp4_ftyp || is_ogg_magic || (!is_flac_magic && !(is_id3_magic && ct.contains("flac")))
        {
            let actual = if is_mp4_ftyp {
                "MP4"
            } else if is_ogg_magic {
                "OGG"
            } else if ct.trim().is_empty() {
                "non-FLAC"
            } else {
                ct.as_str()
            };
            return Err(ProviderError::Response(format!(
                "Fake lossless stream: claimed FLAC but served {actual}"
            )));
        }
    } else if claimed_is_lossless && is_ogg_magic {
        return Err(ProviderError::Response(
            "Fake lossless stream: server served lossy OGG".into(),
        ));
    }
    Ok(())
}

/// Mirrors `AddonClient.matchTier` to pick the best manifest quality option for a wanted tier.
pub fn match_tier(wanted: &str, options: &[String], wants_dolby_atmos: bool) -> Option<String> {
    if options.is_empty() {
        return None;
    }
    if wants_dolby_atmos && wanted == "lossless" {
        if let Some(opt) = options.iter().find(|opt| {
            let l = opt.to_ascii_lowercase();
            l.contains("atmos") || l.contains("dolby")
        }) {
            return Some(opt.clone());
        }
    }
    let matched = match wanted {
        "lossless" => options
            .iter()
            .find(|opt| {
                let l = opt.to_ascii_lowercase();
                [
                    "hi-res", "hi_res", "hires", "24-bit", "24bit", "max", "master", "studio",
                    "ultra",
                ]
                .iter()
                .any(|kw| l.contains(kw))
            })
            .or_else(|| {
                options.iter().find(|opt| {
                    let l = opt.to_ascii_lowercase();
                    ["lossless", "flac", "alac", "wav", "aiff", "cd"]
                        .iter()
                        .any(|kw| l.contains(kw))
                })
            }),
        "high" => options.iter().find(|opt| {
            let l = opt.to_ascii_lowercase();
            l.contains("high") || l.contains("320")
        }),
        "low" => options.iter().find(|opt| {
            let l = opt.to_ascii_lowercase();
            l.contains("low") || l.contains("128")
        }),
        _ => None,
    };
    matched
        .or_else(|| options.iter().find(|opt| opt.eq_ignore_ascii_case(wanted)))
        .cloned()
}

/// Mirrors `AddonClient.settingsFor` to map quality tier and Dolby Atmos preference
/// onto declared manifest setting query parameters.
pub fn settings_for(
    manifest: Option<&AddonManifest>,
    tier: &str,
    wants_dolby_atmos: bool,
) -> Vec<(String, String)> {
    let declared = manifest.map(|m| m.settings.as_slice()).unwrap_or(&[]);
    let mut params: Vec<(String, String)> = Vec::new();
    let set_param = |list: &mut Vec<(String, String)>, key: &str, value: String| {
        if let Some((_, existing)) = list.iter_mut().find(|(k, _)| k == key) {
            *existing = value;
        } else {
            list.push((key.to_owned(), value));
        }
    };
    for setting in declared {
        let key = setting.key.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(default_val) = &setting.default_value {
            set_param(&mut params, key, default_val.clone());
        }
    }
    if !tier.trim().is_empty() {
        let quality_opts = declared
            .iter()
            .find(|s| s.key == "quality")
            .map(|s| s.options.as_slice())
            .unwrap_or(&[]);
        let chosen = match_tier(tier, quality_opts, wants_dolby_atmos)
            .unwrap_or_else(|| tier.to_owned());
        set_param(&mut params, "quality", chosen);
    }
    if wants_dolby_atmos {
        let atmos_opts = declared
            .iter()
            .find(|s| s.key == "atmos")
            .map(|s| s.options.as_slice())
            .unwrap_or(&[]);
        let atmos_val = atmos_opts
            .iter()
            .find(|opt| {
                opt.eq_ignore_ascii_case("always")
                    || opt.eq_ignore_ascii_case("true")
                    || opt.eq_ignore_ascii_case("on")
            })
            .cloned()
            .unwrap_or_else(|| "always".to_owned());
        set_param(&mut params, "atmos", atmos_val);
    } else if !params.iter().any(|(k, _)| k == "atmos") {
        params.push(("atmos".to_owned(), "auto".to_owned()));
    }
    params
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
                .connect_timeout(std::time::Duration::from_secs(6))
                .read_timeout(std::time::Duration::from_secs(15))
                .build()
                .expect("valid no-redirect HTTP client")
        })
        .clone()
}

#[derive(Clone)]
pub struct AddonProvider {
    config_id: String,
    display_name: String,
    base: String,
    base_query: Vec<(String, String)>,
    auth: Option<AddonAuth>,
    custom_headers: HashMap<String, String>,
    allow_downloads: bool,
    check_valid_lossless: bool,
    client: reqwest::Client,
    kind: std::sync::Arc<tokio::sync::Mutex<Option<&'static str>>>,
    manifest: std::sync::Arc<tokio::sync::Mutex<Option<AddonManifest>>>,
    manifest_cached: std::sync::Arc<AtomicBool>,
    runtime_health: std::sync::Arc<std::sync::Mutex<Option<SourceHealth>>>,
    cooldown: std::sync::Arc<std::sync::Mutex<AddonCooldownState>>,
    unavailable_tracks: std::sync::Arc<std::sync::Mutex<UnavailableTrackCache>>,
}

impl AddonProvider {
    pub fn new(base: String) -> Self {
        Self::with_auth(base, None)
    }

    pub fn with_config(cfg: &SourceConfig) -> Self {
        let mut provider = Self::with_auth(cfg.base_url.clone(), cfg.auth.clone());
        provider.config_id = cfg.id.clone();
        provider.display_name = cfg.display_name();
        provider.custom_headers = cfg.custom_headers.clone();
        provider.allow_downloads = cfg.allow_downloads;
        provider.check_valid_lossless = cfg.check_valid_lossless;
        provider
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
            config_id: "addon".to_owned(),
            display_name: "Addon".to_owned(),
            base: clean_base,
            base_query,
            auth,
            custom_headers: HashMap::new(),
            allow_downloads: true,
            check_valid_lossless: false,
            client: shared_http_client(),
            kind: Default::default(),
            manifest: Default::default(),
            manifest_cached: std::sync::Arc::new(AtomicBool::new(false)),
            runtime_health: Default::default(),
            cooldown: Default::default(),
            unavailable_tracks: Default::default(),
        }
    }

    pub async fn latest_manifest(&self) -> Option<AddonManifest> {
        self.manifest.lock().await.clone()
    }

    pub fn has_cached_manifest(&self) -> bool {
        self.manifest_cached.load(Ordering::Acquire)
    }

    pub fn current_runtime_health(&self) -> Option<SourceHealth> {
        self.runtime_health.lock().ok().and_then(|g| g.clone())
    }

    fn set_runtime_health(&self, health: SourceHealth) {
        if let Ok(mut g) = self.runtime_health.lock() {
            *g = Some(health);
        }
    }

    pub fn capabilities(&self, health: Option<&SourceHealth>) -> SourceCapabilities {
        let verified = health.is_some_and(SourceHealth::is_ok);
        if let Ok(guard) = self.manifest.try_lock() {
            if let Some(ref m) = *guard {
                return SourceCapabilities {
                    lossless: m.supports_lossless() || self.check_valid_lossless,
                    hi_res: m.supports_hi_res(),
                    dolby_atmos: m.supports_dolby_atmos(),
                    downloads: self.allow_downloads && m.downloads_allowed,
                    verified,
                };
            }
        }
        SourceCapabilities {
            lossless: self.check_valid_lossless,
            hi_res: false,
            dolby_atmos: false,
            downloads: self.allow_downloads,
            verified,
        }
    }

    pub async fn verify_deep(&self) -> SourceHealth {
        let h = <Self as MusicProvider>::health(self).await;
        if !h.is_ok() {
            return h;
        }
        // Deep verification: confirm search endpoint responds cleanly
        match self.search("a").await {
            Ok(_) => h,
            Err(err) => {
                let diag = SourceRegistry::diagnose_connection_error(&err);
                self.set_runtime_health(diag.clone());
                diag
            }
        }
    }

    pub fn is_cooling_down(&self) -> bool {
        self.cooldown
            .lock()
            .map(|c| c.is_cooling_down(Instant::now()))
            .unwrap_or(false)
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
        let mut headers: HashMap<String, String> = HashMap::new();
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
        for (k, v) in &self.custom_headers {
            let tk = k.trim();
            let tv = v.trim();
            if !tk.is_empty() && !tv.is_empty() {
                let existing_key = headers
                    .keys()
                    .find(|ek| ek.eq_ignore_ascii_case(tk))
                    .cloned();
                if let Some(old_k) = existing_key {
                    headers.remove(&old_k);
                }
                headers.insert(tk.to_owned(), tv.to_owned());
            }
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

    fn append_query_params(raw_url: &str, params: &[(String, String)]) -> String {
        if params.is_empty() {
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
        for (k, v) in params {
            if !existing_keys.contains(k) {
                pairs.append_pair(k, v);
            }
        }
        drop(pairs);
        parsed.into()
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

    pub fn search_url_with_settings(
        &self,
        kind: &str,
        query: &str,
        manifest: Option<&AddonManifest>,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> String {
        let q = encode_component(query);
        let raw = match kind {
            "rest" => {
                let base = format!("{}/search?q={q}", self.base);
                let params = settings_for(manifest, tier, wants_dolby_atmos);
                Self::append_query_params(&base, &params)
            }
            _ => return self.search_url(kind, query),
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

    pub fn stream_url_with_settings(
        &self,
        kind: &str,
        provider_id: &str,
        manifest: Option<&AddonManifest>,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> String {
        let id = encode_component(provider_id);
        let raw = match kind {
            "rest" => {
                let base = format!("{}/stream/{id}", self.base);
                let params = settings_for(manifest, tier, wants_dolby_atmos);
                Self::append_query_params(&base, &params)
            }
            _ => return self.stream_url(kind, provider_id),
        };
        self.with_base_query(&raw)
    }

    fn rest_stream_query_url_with_settings(
        &self,
        provider_id: &str,
        manifest: Option<&AddonManifest>,
        tier: &str,
        wants_dolby_atmos: bool,
    ) -> String {
        let base = format!("{}/stream?id={}", self.base, encode_component(provider_id));
        let params = settings_for(manifest, tier, wants_dolby_atmos);
        let raw = Self::append_query_params(&base, &params);
        self.with_base_query(&raw)
    }

    /// Basic health check mirroring `AddonSource.health()` (validates scheme, manifest,
    /// playability, and `/search` probe, returning status and latency).
    pub async fn health(&self) -> AddonHealth {
        let trimmed = self.base.trim();
        if trimmed.is_empty() {
            return AddonHealth::Rejected {
                reason: "An addon URL is required".into(),
            };
        }
        let Ok(parsed_base) = url::Url::parse(trimmed) else {
            return AddonHealth::Rejected {
                reason: "Invalid addon URL".into(),
            };
        };
        if !is_allowed_url_scheme(&parsed_base) {
            return AddonHealth::Rejected {
                reason: "HTTPS required — plain http:// is not allowed for remote addons".into(),
            };
        }
        let started = Instant::now();
        if let Err(err) = self.detect().await {
            let reason = err.to_string();
            return if matches!(err, ProviderError::Unavailable(_)) {
                AddonHealth::Rejected { reason }
            } else {
                AddonHealth::Unreachable { reason }
            };
        }
        let manifest = self.latest_manifest().await;
        if let Some(m) = manifest.as_ref() {
            if !m.resources.is_empty() && !m.is_playable() {
                let declared = m.resources.join(", ");
                return AddonHealth::Rejected {
                    reason: format!("Addon declares [{declared}] — Obsidian requires search capability"),
                };
            }
        }
        match self.search("test").await {
            Ok(_) => {
                let latency_ms = started.elapsed().as_millis() as u64;
                let detail = manifest.and_then(|m| {
                    let name = m.display_name().trim().to_owned();
                    let ver = m.version.trim().to_owned();
                    if name.is_empty() {
                        Some("Connected (search works)".into())
                    } else if ver.is_empty() {
                        Some(name)
                    } else {
                        Some(format!("{name} v{ver}"))
                    }
                });
                AddonHealth::Ok { detail, latency_ms }
            }
            Err(ProviderError::Unavailable(msg))
                if msg.contains("401")
                    || msg.contains("403")
                    || msg.to_ascii_lowercase().contains("authentication") =>
            {
                AddonHealth::Rejected { reason: msg }
            }
            Err(err) => AddonHealth::Unreachable {
                reason: format!("Search failed: {err}"),
            },
        }
    }

    pub async fn detect(&self) -> Result<&'static str, ProviderError> {
        if let Some(k) = *self.kind.lock().await {
            return Ok(k);
        }
        let parsed_base = url::Url::parse(&self.base)
            .map_err(|e| ProviderError::Response(format!("invalid addon URL: {e}")))?;
        if !is_allowed_url_scheme(&parsed_base) {
            return Err(ProviderError::Response(
                "HTTPS required — plain http:// is not allowed for remote addons".into(),
            ));
        }
        crate::dev_log!("detecting addon protocol: base={}", self.base);
        let subsonic_ping = format!("/rest/ping.view?{}", self.subsonic_auth_query());
        let headers = self.auth_headers();
        for path in [
            "/manifest.json",
            "/info",
            "/health",
            subsonic_ping.as_str(),
            "/System/Info/Public",
        ] {
            let probe_url = self.with_base_query(&format!("{}{path}", self.base));
            let mut req = self
                .client
                .get(probe_url)
                .timeout(std::time::Duration::from_secs(4));
            for (name, value) in &headers {
                req = req.header(name, value);
            }
            let Ok(resp) = req.send().await else {
                continue;
            };
            let status = resp.status();
            if matches!(status.as_u16(), 401 | 403) {
                if let Ok(mut c) = self.cooldown.lock() {
                    c.record_failure(Some(status.as_u16()), None, false, Instant::now());
                }
                return Err(ProviderError::Unavailable(format!(
                    "addon authentication rejected (HTTP {})",
                    status.as_u16()
                )));
            }
            if !status.is_success() {
                continue;
            }
            let Ok(body) = resp.text().await else {
                continue;
            };
            if let DetectedAddonFormat::Addon { manifest } = detect_manifest_body(&body) {
                let detected_kind = manifest.protocol.as_kind_str();
                *self.manifest.lock().await = Some(manifest);
                self.manifest_cached.store(true, Ordering::Release);
                *self.kind.lock().await = Some(detected_kind);
                crate::dev_log!("addon protocol detected: protocol={detected_kind}");
                return Ok(detected_kind);
            }
        }
        // Simple REST servers may not expose /manifest.json; match AddonClient.kt
        // by falling back to REST with a synthesised manifest instead of failing outright.
        *self.manifest.lock().await = Some(AddonManifest::synthesised(&self.base));
        self.manifest_cached.store(true, Ordering::Release);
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
            let mut req = client
                .get(current.clone())
                .timeout(std::time::Duration::from_secs(15));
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
        if let Some(mime) = crate::StreamContainer::manifest_mime_of(url) {
            return Err(ProviderError::Response(format!(
                "addon stream is an unsupported manifest ({mime})"
            )));
        }
        let mut req = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(5))
            .header("Accept", "*/*")
            .header("Range", "bytes=0-63");
        for (name, value) in headers {
            req = req.header(name, value);
        }
        let resp = req.send().await?;
        let status = resp.status();
        if !status.is_success() {
            return Err(ProviderError::Response(format!(
                "addon stream probe failed with HTTP {}",
                status.as_u16()
            )));
        }
        let content_type = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let total_size = resp
            .headers()
            .get(reqwest::header::CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(parse_content_range_total)
            .or_else(|| {
                if status == reqwest::StatusCode::PARTIAL_CONTENT {
                    None
                } else {
                    resp.headers()
                        .get(reqwest::header::CONTENT_LENGTH)
                        .and_then(|v| v.to_str().ok())
                        .and_then(|v| v.trim().parse::<u64>().ok())
                }
            });
        if let Some(mime) = crate::StreamContainer::is_manifest_content_type(&content_type) {
            let transport = if mime == crate::StreamContainer::MIME_MPD {
                "dash"
            } else {
                "hls"
            };
            crate::StreamContainer::declare(url, transport);
            return Err(ProviderError::Response(format!(
                "addon stream returned manifest {content_type} ({mime})"
            )));
        }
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
        let claimed_flac = content_type.contains("flac");
        validate_stream_head(
            &b,
            &content_type,
            total_size,
            claimed_flac.then_some("flac"),
            claimed_flac,
        )?;
        if let Some(info) = parse_flac_streaminfo(&b) {
            crate::dev_log!(
                "addon FLAC STREAMINFO: {} Hz, {}-bit, {} ch",
                info.sample_rate_hz,
                info.bit_depth,
                info.channels
            );
            let tier = if info.bit_depth > 16 || info.sample_rate_hz > 48_000 {
                AudioQualityTier::HiResLossless
            } else {
                AudioQualityTier::Lossless
            };
            return Ok((tier, "audio/flac", "flac"));
        }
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
    fn config_id(&self) -> &str {
        &self.config_id
    }
    fn display_name(&self) -> &str {
        &self.display_name
    }
    async fn health(&self) -> SourceHealth {
        match self.detect().await {
            Ok(proto) => {
                let detail = self
                    .latest_manifest()
                    .await
                    .map(|m| format!("{} ({proto})", m.display_name()))
                    .or_else(|| Some(proto.to_owned()));
                let h = SourceHealth::Ok { detail };
                self.set_runtime_health(h.clone());
                h
            }
            Err(err) => {
                let h = SourceRegistry::diagnose_connection_error(&err);
                self.set_runtime_health(h.clone());
                h
            }
        }
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let trimmed = q.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        if self.is_cooling_down() {
            return Err(ProviderError::Unavailable(
                "addon is cooling down after recent failures".into(),
            ));
        }
        let kind = self.detect().await?;
        let manifest = self.latest_manifest().await;
        let wants_atmos = manifest
            .as_ref()
            .is_some_and(AddonManifest::supports_dolby_atmos);
        let url = self.search_url_with_settings(kind, trimmed, manifest.as_ref(), "lossless", wants_atmos);
        let mut req = self
            .client
            .get(url)
            .timeout(std::time::Duration::from_secs(10));
        for (name, value) in self.auth_headers() {
            req = req.header(name, value);
        }
        let resp = match req.send().await {
            Ok(r) => r,
            Err(e) => {
                if let Ok(mut c) = self.cooldown.lock() {
                    c.record_failure(None, None, false, Instant::now());
                }
                return Err(e.into());
            }
        };
        let status = resp.status();
        if !status.is_success() {
            let retry_after = resp
                .headers()
                .get(reqwest::header::RETRY_AFTER)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.parse::<u64>().ok());
            if let Ok(mut c) = self.cooldown.lock() {
                c.record_failure(Some(status.as_u16()), retry_after, false, Instant::now());
            }
            return Err(resp.error_for_status().unwrap_err().into());
        }
        let v = match resp.json::<Value>().await {
            Ok(val) => val,
            Err(e) => {
                if let Ok(mut c) = self.cooldown.lock() {
                    c.record_failure(None, None, false, Instant::now());
                }
                return Err(e.into());
            }
        };
        if let Some(err_msg) = extract_addon_error_message(&v) {
            if let Ok(mut c) = self.cooldown.lock() {
                c.record_failure(None, None, false, Instant::now());
            }
            crate::dev_log!("addon search error: {err_msg}");
            return Err(ProviderError::Response(err_msg));
        }
        if let Ok(mut c) = self.cooldown.lock() {
            c.record_success();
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
                    is_lossless: x["isLossless"]
                        .as_bool()
                        .or_else(|| x["is_lossless"].as_bool())
                        .or_else(|| x["lossless"].as_bool())
                        .unwrap_or(false),
                    is_dolby_atmos: x["isDolbyAtmos"]
                        .as_bool()
                        .or_else(|| x["is_dolby_atmos"].as_bool())
                        .or_else(|| x["atmos"].as_bool())
                        .unwrap_or(false),
                    ..Default::default()
                })
            })
            .collect())
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Addon {
            return Ok(None);
        }
        if self.is_cooling_down() {
            return Err(ProviderError::Unavailable(
                "addon is cooling down after recent failures".into(),
            ));
        }
        if self
            .unavailable_tracks
            .lock()
            .map(|mut cache| cache.is_unavailable(&c.provider_id, Instant::now()))
            .unwrap_or(false)
        {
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
            let manifest = self.latest_manifest().await;
            let wants_atmos = manifest
                .as_ref()
                .is_some_and(AddonManifest::supports_dolby_atmos);
            let primary =
                self.stream_url_with_settings(k, &c.provider_id, manifest.as_ref(), "lossless", wants_atmos);
            let mut resp = self.get_stream_with_retry(&primary, &base_headers).await?;
            if resp.status() == reqwest::StatusCode::NOT_FOUND
                || resp.status() == reqwest::StatusCode::METHOD_NOT_ALLOWED
            {
                let fallback = self.rest_stream_query_url_with_settings(
                    &c.provider_id,
                    manifest.as_ref(),
                    "lossless",
                    wants_atmos,
                );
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
                for key in ["transport", "container", "format"] {
                    if let Some(transport) = json.get(key).and_then(Value::as_str) {
                        crate::StreamContainer::declare(&resolved_url, transport);
                    }
                }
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
        let (quality, mime_type, codec) = match self.probe_container(&audio_url, &stream_headers).await {
            Ok(info) => info,
            Err(err) => {
                if let Ok(mut cache) = self.unavailable_tracks.lock() {
                    cache.mark_unavailable(&c.provider_id, None, &err.to_string(), Instant::now());
                }
                if let Ok(mut cd) = self.cooldown.lock() {
                    cd.record_failure(None, None, true, Instant::now());
                }
                return Err(err);
            }
        };
        if let Ok(mut cache) = self.unavailable_tracks.lock() {
            cache.clear(&c.provider_id);
        }
        if let Ok(mut cd) = self.cooldown.lock() {
            cd.record_success();
        }
        let is_atmos = c.is_dolby_atmos
            || crate::is_dolby_atmos_mime(mime_type)
            || crate::is_dolby_atmos_mime(codec);
        Ok(Some(ResolvedStream {
            candidate: c.clone(),
            source_kind: SourceKind::Addon,
            quality,
            url: audio_url,
            mime_type: mime_type.into(),
            codec: codec.into(),
            bitrate: 0,
            is_dolby_atmos: is_atmos,
            duration_sec: (c.duration_ms > 0).then_some(c.duration_ms / 1000),
            headers: stream_headers,
            ..Default::default()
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

    #[test]
    fn parses_addon_manifests_across_rest_subsonic_and_jellyfin() {
        let rest_json = serde_json::json!({
            "id": "demo-addon",
            "name": "Demo Addon",
            "version": "1.2.0",
            "resources": ["search", "stream"],
            "allowDownloads": "false",
            "capabilities": { "lossless": true, "hiRes": 1 },
            "settings": [
                {
                    "key": "quality",
                    "default": "lossless",
                    "options": ["low", { "value": "hi-res" }]
                },
                {
                    "key": "atmos",
                    "default": "off",
                    "options": ["off", "on"]
                }
            ]
        });
        let rest = AddonManifest::from_json(&rest_json);
        assert_eq!(rest.protocol, AddonProtocol::Rest);
        assert_eq!(rest.display_name(), "Demo Addon");
        assert!(rest.is_playable());
        assert!(!rest.downloads_allowed);
        assert!(rest.supports_lossless());
        assert!(rest.supports_hi_res());
        assert!(rest.supports_dolby_atmos());

        let subsonic_json = serde_json::json!({
            "subsonic-response": { "status": "ok", "type": "Navidrome", "serverVersion": "0.53.0" }
        });
        let subsonic = AddonManifest::from_json(&subsonic_json);
        assert_eq!(subsonic.protocol, AddonProtocol::OpenSubsonic);
        assert_eq!(subsonic.id, "navidrome");
        assert!(subsonic.supports_lossless());

        let jellyfin_json = serde_json::json!({
            "Id": "jf1",
            "ServerName": "Home Jellyfin",
            "Version": "10.9.0"
        });
        let jellyfin = AddonManifest::from_json(&jellyfin_json);
        assert_eq!(jellyfin.protocol, AddonProtocol::Jellyfin);
        assert_eq!(jellyfin.display_name(), "Home Jellyfin");
        assert!(jellyfin.supports_lossless());
    }

    #[test]
    fn detect_manifest_body_validates_structure_and_rejects_errors() {
        assert!(matches!(
            detect_manifest_body(""),
            DetectedAddonFormat::Unsupported { .. }
        ));
        assert!(matches!(
            detect_manifest_body("<html><body>hello</body></html>"),
            DetectedAddonFormat::Unsupported { .. }
        ));
        assert!(matches!(
            detect_manifest_body("[1, 2, 3]"),
            DetectedAddonFormat::Unsupported { .. }
        ));
        assert!(matches!(
            detect_manifest_body(r#"{"id":"x","name":"NoSearch","resources":["stream"]}"#),
            DetectedAddonFormat::Unsupported { .. }
        ));
        assert!(matches!(
            detect_manifest_body(r#"{"subsonic-response":{"status":"failed","error":{"code":40,"message":"Wrong password"}}}"#),
            DetectedAddonFormat::Unsupported { .. }
        ));
        assert!(matches!(
            detect_manifest_body(r#"{"id":"ok","name":"Good","resources":["search","stream"]}"#),
            DetectedAddonFormat::Addon { .. }
        ));
    }

    #[test]
    fn addon_cooldown_state_machine_enforces_backoff_and_thresholds() {
        let mut cd = AddonCooldownState::default();
        let t0 = Instant::now();

        // Auth backoff: 5m -> 15m -> 30m
        cd.record_failure(Some(401), None, false, t0);
        assert!(cd.is_cooling_down(t0 + Duration::from_secs(299)));
        assert!(!cd.is_cooling_down(t0 + Duration::from_secs(301)));
        assert_eq!(cd.auth_rejection_code(t0 + Duration::from_secs(1)), Some(401));

        cd.record_failure(Some(403), None, false, t0);
        assert!(cd.is_cooling_down(t0 + Duration::from_secs(15 * 60 - 1)));
        assert!(!cd.is_cooling_down(t0 + Duration::from_secs(15 * 60 + 1)));

        cd.record_failure(Some(403), None, false, t0);
        assert!(cd.is_cooling_down(t0 + Duration::from_secs(30 * 60 - 1)));
        assert!(!cd.is_cooling_down(t0 + Duration::from_secs(30 * 60 + 1)));

        cd.record_success();
        assert!(!cd.is_cooling_down(t0));
        assert_eq!(cd.auth_rejection_code(t0), None);

        // 429 respects Retry-After clamped to 5..=600s
        cd.record_failure(Some(429), Some(2), false, t0);
        assert!(cd.is_cooling_down(t0 + Duration::from_secs(4)));
        assert!(!cd.is_cooling_down(t0 + Duration::from_secs(6)));

        // Per-track 503 does not cool down whole addon
        cd.record_success();
        cd.record_failure(Some(503), None, true, t0);
        assert!(!cd.is_cooling_down(t0));

        // 3 consecutive transient failures trigger 45s cooldown
        cd.record_failure(None, None, false, t0);
        cd.record_failure(None, None, false, t0);
        assert!(!cd.is_cooling_down(t0));
        cd.record_failure(None, None, false, t0);
        assert!(cd.is_cooling_down(t0 + Duration::from_secs(44)));
        assert!(!cd.is_cooling_down(t0 + Duration::from_secs(46)));
    }

    #[test]
    fn unavailable_track_cache_applies_permanent_and_transient_ttls() {
        let mut cache = UnavailableTrackCache::default();
        let t0 = Instant::now();

        cache.mark_unavailable("perm-1", Some(404), "not found", t0);
        assert!(cache.is_unavailable("perm-1", t0 + Duration::from_secs(9 * 60)));
        assert!(!cache.is_unavailable("perm-1", t0 + Duration::from_secs(10 * 60 + 1)));

        cache.mark_unavailable("trans-1", Some(503), "queued", t0);
        assert!(cache.is_unavailable("trans-1", t0 + Duration::from_secs(14)));
        assert!(!cache.is_unavailable("trans-1", t0 + Duration::from_secs(16)));

        cache.mark_unavailable("html-1", None, "returned <!DOCTYPE html>", t0);
        assert!(cache.is_unavailable("html-1", t0 + Duration::from_secs(14)));
        assert!(!cache.is_unavailable("html-1", t0 + Duration::from_secs(16)));
    }

    #[test]
    fn parses_flac_streaminfo_and_rejects_short_or_non_flac() {
        // fLaC + STREAMINFO block (type 0, last=false, length=34)
        // sample_rate=96000 (0x17700), channels=2 (encoded 1), bit_depth=24 (encoded 23)
        let mut head = [0u8; 42];
        head[0..4].copy_from_slice(b"fLaC");
        head[4] = 0x00; // block_type=0 (STREAMINFO)
        head[5..8].copy_from_slice(&[0x00, 0x00, 34]);
        // bytes 18..22 pack: 20-bit sample_rate | 3-bit (ch-1) | 5-bit (bps-1) | top 4 bits of total_samples
        let sr = 96_000u32;
        let ch_m1 = 1u8; // stereo
        let bps_m1 = 23u8; // 24-bit
        head[18] = (sr >> 12) as u8;
        head[19] = (sr >> 4) as u8;
        head[20] = (((sr & 0x0F) as u8) << 4) | (ch_m1 << 1) | (bps_m1 >> 4);
        head[21] = (bps_m1 & 0x0F) << 4;
        // total_samples = 480000 (0x75300)
        head[23] = 0x07;
        head[24] = 0x53;
        head[25] = 0x00;

        let info = parse_flac_streaminfo(&head).expect("valid FLAC STREAMINFO");
        assert_eq!(info.sample_rate_hz, 96_000);
        assert_eq!(info.channels, 2);
        assert_eq!(info.bit_depth, 24);
        assert_eq!(info.total_samples, 480_000);

        assert!(parse_flac_streaminfo(&head[..41]).is_none());
        assert!(parse_flac_streaminfo(b"ID3\x04\x00\x00\x00\x00").is_none());
    }

    #[test]
    fn parses_content_range_total_and_rejects_fake_flac_or_stubs() {
        assert_eq!(parse_content_range_total("bytes 0-63/12345678"), Some(12_345_678));
        assert_eq!(parse_content_range_total("bytes 0-63/*"), None);
        assert_eq!(parse_content_range_total("invalid"), None);

        // Reject MP4 disguised as FLAC
        let mp4 = b"\x00\x00\x00\x20ftypM4A ";
        assert!(validate_stream_head(mp4, "audio/mp4", Some(500_000), Some("flac"), true).is_err());

        // Reject OGG disguised as lossless
        let ogg = b"OggS\x00\x02";
        assert!(validate_stream_head(ogg, "audio/ogg", Some(500_000), None, true).is_err());

        // Reject HTML error body even with audio content-type
        assert!(validate_stream_head(b"<!DOCTYPE html>error", "audio/flac", Some(1200), Some("flac"), true).is_err());

        // Reject tiny stub Content-Range total for FLAC
        assert!(validate_stream_head(b"fLaC\x00\x00\x00\x22", "audio/flac", Some(16), Some("flac"), true).is_err());

        // Accept real FLAC or ID3-wrapped FLAC
        assert!(validate_stream_head(b"fLaC\x00\x00\x00\x22", "audio/flac", Some(25_000_000), Some("flac"), true).is_ok());
        assert!(validate_stream_head(b"ID3\x04\x00", "audio/flac", Some(25_000_000), Some("flac"), true).is_ok());
    }

    #[test]
    fn match_tier_and_settings_for_select_best_manifest_options() {
        let opts = vec![
            "128".to_string(),
            "320".to_string(),
            "lossless".to_string(),
            "hi-res".to_string(),
            "dolby-atmos".to_string(),
        ];
        assert_eq!(match_tier("lossless", &opts, true).as_deref(), Some("dolby-atmos"));
        assert_eq!(match_tier("lossless", &opts, false).as_deref(), Some("hi-res"));
        assert_eq!(match_tier("high", &opts, false).as_deref(), Some("320"));
        assert_eq!(match_tier("low", &opts, false).as_deref(), Some("128"));
        assert_eq!(match_tier("custom", &["custom".to_string()], false).as_deref(), Some("custom"));
        assert_eq!(match_tier("lossless", &[], false), None);

        let manifest = AddonManifest {
            id: "m".into(),
            name: "M".into(),
            version: "1".into(),
            resources: vec!["search".into(), "stream".into()],
            settings: vec![
                AddonSetting {
                    key: "region".into(),
                    default_value: Some("US".into()),
                    options: vec!["US".into(), "IN".into()],
                },
                AddonSetting {
                    key: "quality".into(),
                    default_value: Some("lossless".into()),
                    options: opts,
                },
                AddonSetting {
                    key: "atmos".into(),
                    default_value: None,
                    options: vec!["off".into(), "on".into()],
                },
            ],
            downloads_allowed: true,
            requires_lossless_output: false,
            protocol: AddonProtocol::Rest,
            capabilities_lossless: true,
            capabilities_hi_res: true,
            capabilities_dolby_atmos: true,
        };

        let atmos_params = settings_for(Some(&manifest), "lossless", true);
        assert!(atmos_params.contains(&("region".into(), "US".into())));
        assert!(atmos_params.contains(&("quality".into(), "dolby-atmos".into())));
        assert!(atmos_params.contains(&("atmos".into(), "on".into())));

        let default_params = settings_for(Some(&manifest), "lossless", false);
        assert!(default_params.contains(&("quality".into(), "hi-res".into())));
        assert!(default_params.contains(&("atmos".into(), "auto".into())));
    }

    #[tokio::test]
    async fn health_rejects_blank_and_invalid_urls() {
        let blank = AddonProvider::new("   ".into());
        assert!(matches!(blank.health().await, AddonHealth::Rejected { .. }));

        let invalid = AddonProvider::new("not a url".into());
        assert!(matches!(invalid.health().await, AddonHealth::Rejected { .. }));
    }
}
