use crate::{
    providers::addon::{classify_container_magic, parse_flac_streaminfo}, shared_http_client,
    AudioQualityTier, MusicProvider, ProviderError, ResolvedStream, SourceKind, TrackCandidate,
};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
use std::time::Duration;

const UA: &str = "ObsidianMusic/3.5.3 (Android)";
const LISTEN_BASE: &str = "https://apiv2.monochrome.st/listen/";
const PROBE_TIMEOUT_MS: u64 = 6_000;
const SEARCH_TIMEOUT_SECS: u64 = 10;
const SESSION_TIMEOUT_SECS: u64 = 12;

fn encode_part(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

/// Strips `tracks:` / `mono:` / `tracks:track:` / `mono:track:` prefixes (mirrors `MonochromeSource.normalizeTrackId`).
pub fn normalize_track_id(raw: &str) -> String {
    let s = raw.trim();
    for prefix in ["tracks:track:", "mono:track:", "tracks:", "mono:"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    s.to_owned()
}

pub fn is_numeric_snowflake_id(id: &str) -> bool {
    let clean = normalize_track_id(id);
    (17..=20).contains(&clean.len()) && clean.chars().all(|ch| ch.is_ascii_digit())
}

/// Normalizes Monochrome `/session` `expires` timestamps (epoch seconds, ms, or relative seconds).
pub fn normalize_session_expiry_epoch_sec(raw_expires: i64, now_epoch_sec: i64) -> i64 {
    if raw_expires <= 0 {
        0
    } else if raw_expires > 10_000_000_000 {
        raw_expires / 1000
    } else if raw_expires < 100_000_000 {
        now_epoch_sec.saturating_add(raw_expires)
    } else {
        raw_expires
    }
}

pub fn build_listen_url(track_id: &str, quality: &str, session: Option<&str>, attempt: u8) -> String {
    let clean = normalize_track_id(track_id);
    let mut url = format!("{LISTEN_BASE}{}?q={}", encode_part(&clean), encode_part(quality));
    if attempt > 0 {
        url.push_str(&format!("&n={attempt}"));
    }
    if let Some(s) = session.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str("&s=");
        url.push_str(&encode_part(s));
    }
    url
}

fn build_default_track_url(track_id: &str, session: Option<&str>) -> String {
    let clean = normalize_track_id(track_id);
    let mut url = format!(
        "https://apiv2.monochrome.st/default/track/{}",
        encode_part(&clean)
    );
    if let Some(s) = session.map(str::trim).filter(|s| !s.is_empty()) {
        url.push_str("?s=");
        url.push_str(&encode_part(s));
    }
    url
}

/// Classifies a direct `/listen` binary response from magic bytes and headers,
/// rejecting HTML/JSON payloads. Mirrors `MonochromeSource.parseStreamFormat`.
pub fn parse_listen_stream_format(
    head: &[u8],
    content_type: &str,
    requested_quality: &str,
    header_bitrate_kbps: Option<u32>,
) -> Option<(AudioQualityTier, String, String, u32)> {
    let ct = content_type.trim().to_ascii_lowercase();
    if ct.contains("text/html") || ct.contains("application/json") || ct.contains("text/plain") {
        return None;
    }
    if let Some(trimmed) = head.iter().position(|b| !b.is_ascii_whitespace()).map(|i| &head[i..]) {
        if trimmed.starts_with(b"{") || trimmed.starts_with(b"<") {
            return None;
        }
    }
    if let Some(flac_info) = parse_flac_streaminfo(head) {
        let est_kbps = if flac_info.sample_rate_hz > 0 && flac_info.bit_depth > 0 && flac_info.channels > 0 {
            ((flac_info.sample_rate_hz as u64 * flac_info.bit_depth as u64 * flac_info.channels as u64) / 2_000)
                .max(320) as u32
        } else {
            header_bitrate_kbps.unwrap_or(0)
        };
        let tier = if flac_info.bit_depth > 16 || flac_info.sample_rate_hz > 48_000 {
            AudioQualityTier::HiResLossless
        } else {
            AudioQualityTier::Lossless
        };
        return Some((tier, "audio/flac".into(), "flac".into(), est_kbps * 1000));
    }
    if let Some((tier, mime, codec)) = classify_container_magic(head) {
        let bitrate = if codec == "flac" {
            header_bitrate_kbps.unwrap_or(0) * 1000
        } else {
            header_bitrate_kbps.unwrap_or(320) * 1000
        };
        return Some((tier, mime.into(), codec.into(), bitrate));
    }
    if ct.contains("flac") {
        return Some((AudioQualityTier::Lossless, "audio/flac".into(), "flac".into(), 0));
    }
    if ct.contains("mp4") || ct.contains("aac") {
        let kbps = header_bitrate_kbps.unwrap_or(if requested_quality == "low" { 96 } else { 320 });
        return Some((AudioQualityTier::High, "audio/mp4".into(), "aac".into(), kbps * 1000));
    }
    if ct.contains("mpeg") {
        return Some((
            AudioQualityTier::High,
            "audio/mpeg".into(),
            "mp3".into(),
            header_bitrate_kbps.unwrap_or(320) * 1000,
        ));
    }
    if ct.contains("ogg") || ct.contains("opus") {
        return Some((
            AudioQualityTier::Standard,
            "audio/ogg".into(),
            "ogg".into(),
            header_bitrate_kbps.unwrap_or(160) * 1000,
        ));
    }
    match requested_quality {
        "lossless" => Some((AudioQualityTier::Lossless, "audio/flac".into(), "flac".into(), 0)),
        "high" => Some((
            AudioQualityTier::High,
            "audio/mp4".into(),
            "aac".into(),
            header_bitrate_kbps.unwrap_or(320) * 1000,
        )),
        _ => Some((
            AudioQualityTier::Standard,
            "audio/mp4".into(),
            "aac".into(),
            header_bitrate_kbps.unwrap_or(96) * 1000,
        )),
    }
}

enum ProbeOutcome {
    Found(ResolvedStream),
    SessionRequired(String),
    NotFoundOnListen,
    RetryNext,
}

#[derive(Clone)]
pub struct MonochromeProvider {
    client: reqwest::Client,
    session: Option<String>,
}

fn value_id_to_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    } else if let Some(n) = v.as_u64() {
        Some(n.to_string())
    } else {
        v.as_i64().map(|n| n.to_string())
    }
}

fn extract_primary_artist(obj: &Value) -> String {
    if let Some(first) = obj["artistNames"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return first.to_owned();
    }
    if let Some(first) = obj["artists"].as_array().and_then(|arr| arr.first()) {
        let name = first["name"]
            .as_str()
            .or_else(|| first["displayName"].as_str())
            .or_else(|| first.as_str())
            .map(str::trim)
            .unwrap_or_default();
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    obj["artist"]["name"]
        .as_str()
        .or_else(|| obj["artist"].as_str())
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

pub fn parse_search_response(root: &Value, limit: usize) -> Vec<TrackCandidate> {
    let items = root["tracks"]
        .as_array()
        .or_else(|| root["data"]["items"].as_array())
        .or_else(|| root["items"].as_array())
        .or_else(|| root["results"].as_array())
        .or_else(|| root.as_array());
    let Some(arr) = items else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len().min(limit));
    for obj in arr {
        if out.len() >= limit {
            break;
        }
        if obj["playable"].as_bool() == Some(false) {
            continue;
        }
        let Some(id) = value_id_to_string(&obj["id"])
            .or_else(|| value_id_to_string(&obj["trackId"]))
        else {
            continue;
        };
        let title = obj["title"].as_str().unwrap_or_default().trim();
        if title.is_empty() {
            continue;
        }
        let artist = extract_primary_artist(obj);
        let album = obj["albumTitle"]
            .as_str()
            .or_else(|| obj["album"]["title"].as_str())
            .or_else(|| obj["album"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        let raw_duration = obj["duration"]
            .as_u64()
            .or_else(|| obj["duration"].as_f64().map(|d| d.max(0.0) as u64))
            .unwrap_or(0);
        // Monochrome endpoints return seconds for typical tracks (<= 1800) and ms above that.
        let duration_ms = if raw_duration == 0 {
            0
        } else if raw_duration > 1_800 {
            raw_duration
        } else {
            raw_duration.saturating_mul(1_000)
        };
        let thumbnail_url = obj["artwork"]
            .as_str()
            .or_else(|| obj["cover"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let isrc = obj["isrc"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push(TrackCandidate {
            id: id.clone(),
            title: title.to_owned(),
            artist,
            album,
            duration_ms,
            source_kind: SourceKind::Monochrome,
            provider_id: id,
            video_id: None,
            thumbnail_url,
            item_type: Some("song".into()),
            isrc,
            is_lossless: true,
            ..Default::default()
        });
    }
    out
}

impl MonochromeProvider {
    pub fn new(session: Option<String>) -> Self {
        Self {
            client: shared_http_client(),
            session,
        }
    }
    pub async fn refresh_session(
        &self,
        turnstile_token: &str,
    ) -> Result<(String, Option<String>), ProviderError> {
        crate::dev_log!("Monochrome session refresh started");
        let v: Value = self
            .client
            .post("https://apiv2.monochrome.st/session")
            .timeout(Duration::from_secs(SESSION_TIMEOUT_SECS))
            .header("User-Agent", UA)
            .json(&serde_json::json!({"token":turnstile_token}))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let session = v["session"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| ProviderError::Response("missing session".into()))?
            .to_owned();
        let now_sec = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let expires = if let Some(raw_num) = v["expires"].as_i64() {
            let norm = normalize_session_expiry_epoch_sec(raw_num, now_sec);
            (norm > 0).then(|| norm.to_string())
        } else if let Some(raw_str) = v["expires"].as_str().map(str::trim).filter(|s| !s.is_empty()) {
            if let Ok(parsed) = raw_str.parse::<i64>() {
                let norm = normalize_session_expiry_epoch_sec(parsed, now_sec);
                (norm > 0).then(|| norm.to_string())
            } else {
                Some(raw_str.to_owned())
            }
        } else {
            None
        };
        Ok((session, expires))
    }
    async fn probe_stream(
        &self,
        candidate: &TrackCandidate,
        probe_url: &str,
        requested_quality: &str,
    ) -> ProbeOutcome {
        crate::dev_log!(
            "Monochrome stream probe: endpoint={}",
            probe_url.split('?').next().unwrap_or(probe_url)
        );
        let response = match self
            .client
            .get(probe_url)
            .timeout(Duration::from_millis(PROBE_TIMEOUT_MS))
            .header("User-Agent", UA)
            .header("Accept", "audio/*, */*")
            .header(reqwest::header::RANGE, "bytes=0-63")
            .send()
            .await
        {
            Ok(resp) => resp,
            Err(error) => {
                crate::dev_log!("Monochrome probe error: {error}");
                return ProbeOutcome::RetryNext;
            }
        };
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            let body = response.text().await.unwrap_or_default();
            if status == reqwest::StatusCode::UNAUTHORIZED
                || body.to_ascii_uppercase().contains("SESSION_REQUIRED")
            {
                return ProbeOutcome::SessionRequired(format!(
                    "Monochrome session required (HTTP {status})"
                ));
            }
            return ProbeOutcome::RetryNext;
        }
        if status == reqwest::StatusCode::NOT_FOUND {
            return if probe_url.starts_with(LISTEN_BASE) {
                ProbeOutcome::NotFoundOnListen
            } else {
                ProbeOutcome::RetryNext
            };
        }
        if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
            crate::dev_log!("Monochrome probe returned HTTP {status}");
            return ProbeOutcome::RetryNext;
        }
        let content_type = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .unwrap_or_default()
            .to_owned();
        let header_bitrate = response
            .headers()
            .get("X-Bitrate")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.trim().parse::<u32>().ok())
            .filter(|b| *b > 0);
        let head = match response.bytes().await {
            Ok(bytes) => bytes,
            Err(error) => {
                crate::dev_log!("Monochrome probe body read error: {error}");
                return ProbeOutcome::RetryNext;
            }
        };
        let Some((quality, mime_type, codec, bitrate)) =
            parse_listen_stream_format(&head, &content_type, requested_quality, header_bitrate)
        else {
            crate::dev_log!("Monochrome rejected non-audio payload (ct={content_type})");
            return ProbeOutcome::RetryNext;
        };
        ProbeOutcome::Found(ResolvedStream {
            candidate: candidate.clone(),
            source_kind: SourceKind::Monochrome,
            quality,
            url: probe_url.to_owned(),
            mime_type,
            codec,
            bitrate,
            duration_sec: (candidate.duration_ms > 0).then_some(candidate.duration_ms / 1000),
            headers: HashMap::from([("User-Agent".into(), UA.into())]),
            ..Default::default()
        })
    }
}

#[async_trait]
impl MusicProvider for MonochromeProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Monochrome
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let v = self
            .client
            .get("https://apiv2.monochrome.st/catalog/search/tracks")
            .timeout(Duration::from_secs(SEARCH_TIMEOUT_SECS))
            .query(&[("q", q), ("limit", "25")])
            .header("User-Agent", UA)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(parse_search_response(&v, 25))
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Monochrome {
            return Ok(None);
        }
        let id = if c.provider_id.is_empty() {
            &c.id
        } else {
            &c.provider_id
        };
        let session = self.session.as_deref();
        let is_snowflake = is_numeric_snowflake_id(id);
        // Mirror Android MonochromeFocusQuality.fallbackChain(): cascade lossless -> high -> low
        for listen_param in ["lossless", "high", "low"] {
            let mut candidates = vec![build_listen_url(id, listen_param, session, 0)];
            if listen_param == "lossless" && is_snowflake {
                candidates.push(build_default_track_url(id, session));
            }
            candidates.push(build_listen_url(id, listen_param, session, 1));
            let mut skip_listen_retries = false;
            for probe_url in candidates {
                if skip_listen_retries && probe_url.starts_with(LISTEN_BASE) {
                    continue;
                }
                match self.probe_stream(c, &probe_url, listen_param).await {
                    ProbeOutcome::Found(stream) => return Ok(Some(stream)),
                    ProbeOutcome::SessionRequired(msg) => {
                        return Err(ProviderError::Unavailable(msg));
                    }
                    ProbeOutcome::NotFoundOnListen => {
                        skip_listen_retries = true;
                    }
                    ProbeOutcome::RetryNext => {}
                }
            }
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_tracks_with_numeric_id_and_skips_unplayable() {
        let json = serde_json::json!({
            "tracks": [
                {
                    "id": 123456789012345678u64,
                    "title": "Straight Up",
                    "artists": [{ "name": "Karan Aujla" }],
                    "albumTitle": "Aujla Szn 1",
                    "duration": 215,
                    "artwork": "https://img.example/cover.jpg",
                    "playable": true
                },
                {
                    "id": "blocked-1",
                    "title": "Unavailable",
                    "playable": false
                }
            ]
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "123456789012345678");
        assert_eq!(items[0].artist, "Karan Aujla");
        assert_eq!(items[0].album, "Aujla Szn 1");
        assert_eq!(items[0].duration_ms, 215_000);
        assert_eq!(
            items[0].thumbnail_url.as_deref(),
            Some("https://img.example/cover.jpg")
        );
    }

    #[test]
    fn parses_data_items_with_track_id_and_ms_duration() {
        let json = serde_json::json!({
            "data": {
                "items": [{
                    "trackId": 987654321u64,
                    "title": "Ashke",
                    "artistNames": ["Karan Aujla", "Mxrci"],
                    "album": { "title": "Single" },
                    "duration": 218058
                }]
            }
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].provider_id, "987654321");
        assert_eq!(items[0].artist, "Karan Aujla");
        assert_eq!(items[0].album, "Single");
        assert_eq!(items[0].duration_ms, 218_058);
    }

    #[test]
    fn parses_root_items_and_display_name_artist() {
        let json = serde_json::json!({
            "items": [{
                "id": "mono_abc",
                "title": "Tauba",
                "artists": [{ "displayName": "Badshah" }],
                "duration": 190
            }]
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "mono_abc");
        assert_eq!(items[0].artist, "Badshah");
        assert_eq!(items[0].duration_ms, 190_000);
    }

    #[test]
    fn classifies_direct_listen_binary_and_rejects_json_html() {
        let flac = parse_listen_stream_format(b"fLaC\x00\x00\x00\x22", "audio/flac", "lossless", Some(1411))
            .expect("flac accepted");
        assert_eq!(flac.0, AudioQualityTier::Lossless);
        assert_eq!(flac.2, "flac");
        assert!(parse_listen_stream_format(br#"{"url":"x"}"#, "application/json", "lossless", None).is_none());
        assert!(parse_listen_stream_format(b"<html>err</html>", "text/html", "lossless", None).is_none());
        assert!(parse_listen_stream_format(br#"{"error":"SESSION_REQUIRED"}"#, "application/octet-stream", "lossless", None).is_none());
        assert_eq!(
            build_listen_url("tracks:x:abc", "lossless", Some("tok 1"), 1),
            "https://apiv2.monochrome.st/listen/x%3Aabc?q=lossless&n=1&s=tok+1"
        );
        assert_eq!(normalize_track_id("mono:track:12345"), "12345");
        assert_eq!(normalize_session_expiry_epoch_sec(3600, 1_700_000_000), 1_700_003_600);
        assert_eq!(normalize_session_expiry_epoch_sec(1_700_003_600_000, 1_700_000_000), 1_700_003_600);
        assert_eq!(normalize_session_expiry_epoch_sec(1_700_003_600, 1_700_000_000), 1_700_003_600);
    }

    #[test]
    fn detects_hires_flac_from_streaminfo_header() {
        // Minimal valid 42-byte FLAC header: 96000 Hz, 2 ch, 24-bit
        let mut head = vec![0u8; 42];
        head[0..4].copy_from_slice(b"fLaC");
        head[4] = 0x80; // last metadata block, type 0 (STREAMINFO)
        head[7] = 34; // block length = 34
        // STREAMINFO starts at offset 8; bytes 18..21 encode sample_rate(20), ch-1(3), bps-1(5)
        // 96000 = 0x17700, ch-1 = 1 (001), bps-1 = 23 (10111)
        let packed: u32 = (96_000u32 << 12) | (1u32 << 9) | (23u32 << 4);
        head[18] = ((packed >> 24) & 0xFF) as u8;
        head[19] = ((packed >> 16) & 0xFF) as u8;
        head[20] = ((packed >> 8) & 0xFF) as u8;
        head[21] = (packed & 0xFF) as u8;
        let (tier, mime, codec, bitrate) = parse_listen_stream_format(&head, "audio/flac", "lossless", None)
            .expect("hi-res flac parsed");
        assert_eq!(tier, AudioQualityTier::HiResLossless);
        assert_eq!(mime, "audio/flac");
        assert_eq!(codec, "flac");
        assert!(bitrate >= 2_000_000);
    }
}
