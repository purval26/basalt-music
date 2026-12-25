//! Manifest and stream container detection & tracking.
//!
//! Direct port of Android `StreamContainer.kt` (`P54`/`A885`, `P55`/`A886`).
//! Tracks declared manifest transports, detects HLS/DASH manifests from
//! extensions, `data:` URIs, and extensionless URL hints, and records per-track
//! served URLs and alternative-source flags.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

const MAX_REMEMBERED: usize = 64;
const REOPEN_PARAMETER: &str = "manifest_reopen";

#[derive(Default)]
struct StreamContainerState {
    declared: HashMap<String, &'static str>,
    serving: HashMap<String, String>,
    alternatives: HashMap<String, bool>,
}

fn state() -> &'static Mutex<StreamContainerState> {
    static STATE: OnceLock<Mutex<StreamContainerState>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(StreamContainerState::default()))
}

pub struct StreamContainer;

impl StreamContainer {
    pub const MIME_M3U8: &'static str = "application/x-mpegURL";
    pub const MIME_MPD: &'static str = "application/dash+xml";

    /// Explicitly declares a stream URL's manifest transport (`"hls"`, `"m3u8"`,
    /// `"dash"`, or `"mpd"`).
    pub fn declare(url: &str, transport: &str) {
        let mime = match transport.trim().to_ascii_lowercase().as_str() {
            "hls" | "m3u8" => Self::MIME_M3U8,
            "dash" | "mpd" => Self::MIME_MPD,
            _ => return,
        };
        if let Ok(mut guard) = state().lock() {
            if guard.declared.len() >= MAX_REMEMBERED && !guard.declared.contains_key(url) {
                guard.declared.clear();
            }
            guard.declared.insert(url.to_owned(), mime);
        }
    }

    /// Maps an HTTP `Content-Type` header value to a manifest MIME type if it
    /// represents an HLS or DASH playlist/manifest.
    pub fn is_manifest_content_type(content_type: &str) -> Option<&'static str> {
        let lower = content_type.trim().to_ascii_lowercase();
        let media_type = lower.split(';').next().unwrap_or("").trim();
        match media_type {
            "application/vnd.apple.mpegurl"
            | "application/x-mpegurl"
            | "audio/mpegurl"
            | "audio/x-mpegurl" => Some(Self::MIME_M3U8),
            "application/dash+xml" | "application/mpd" => Some(Self::MIME_MPD),
            _ => None,
        }
    }

    /// Detects whether `url` points to an HLS or DASH manifest via:
    /// 1. Explicit `declare()` table
    /// 2. `data:` URI MIME prefix
    /// 3. Path extension (`.m3u8` / `.mpd`)
    /// 4. Extensionless path segment or query parameter hints
    pub fn manifest_mime_of(url: &str) -> Option<&'static str> {
        if let Ok(guard) = state().lock() {
            if let Some(&mime) = guard.declared.get(url) {
                return Some(mime);
            }
        }
        let lower = url.to_ascii_lowercase();
        if lower.starts_with("data:") {
            if lower.starts_with("data:application/dash+xml")
                || lower.starts_with("data:application/mpd")
            {
                return Some(Self::MIME_MPD);
            }
            if lower.starts_with("data:application/vnd.apple.mpegurl")
                || lower.starts_with("data:application/x-mpegurl")
            {
                return Some(Self::MIME_M3U8);
            }
            return None;
        }
        let path_part = lower.split('?').next().unwrap_or(&lower);
        let path_part = path_part.split('#').next().unwrap_or(path_part);
        if let Some((_, ext)) = path_part.rsplit_once('.') {
            if ext == "m3u8" {
                return Some(Self::MIME_M3U8);
            }
            if ext == "mpd" {
                return Some(Self::MIME_MPD);
            }
        }
        if has_extensionless_hint(&lower, &["hls", "m3u8"]) {
            return Some(Self::MIME_M3U8);
        }
        if has_extensionless_hint(&lower, &["dash", "mpd"]) {
            return Some(Self::MIME_MPD);
        }
        None
    }

    pub fn is_manifest(url: &str) -> bool {
        Self::manifest_mime_of(url).is_some()
    }

    pub fn served(media_id: &str, url: &str) {
        if media_id.is_empty() || url.is_empty() {
            return;
        }
        if let Ok(mut guard) = state().lock() {
            if guard.serving.len() >= MAX_REMEMBERED && !guard.serving.contains_key(media_id) {
                guard.serving.clear();
            }
            guard.serving.insert(media_id.to_owned(), url.to_owned());
        }
    }

    pub fn last_served_url(media_id: &str) -> Option<String> {
        state()
            .lock()
            .ok()
            .and_then(|guard| guard.serving.get(media_id).cloned())
    }

    pub fn media_id_for_url(url: &str) -> Option<String> {
        state().lock().ok().and_then(|guard| {
            guard
                .serving
                .iter()
                .find(|(_, v)| v.as_str() == url)
                .map(|(k, _)| k.clone())
        })
    }

    pub fn manifest_serving(media_id: &str) -> Option<&'static str> {
        Self::last_served_url(media_id).and_then(|url| Self::manifest_mime_of(&url))
    }

    pub fn record_alternative(media_id: &str, is_alternative: bool) {
        if media_id.is_empty() {
            return;
        }
        if let Ok(mut guard) = state().lock() {
            if guard.alternatives.len() >= MAX_REMEMBERED
                && !guard.alternatives.contains_key(media_id)
            {
                guard.alternatives.clear();
            }
            guard.alternatives.insert(media_id.to_owned(), is_alternative);
        }
    }

    pub fn is_alternative(media_id: &str, uri: &str) -> bool {
        if uri.contains("direct=1") || uri.contains("fallback=1") {
            return false;
        }
        if uri.contains("q=hifi") {
            return true;
        }
        state()
            .lock()
            .ok()
            .and_then(|guard| guard.alternatives.get(media_id).copied())
            .unwrap_or(false)
    }

    pub fn clear(media_id: &str) {
        if let Ok(mut guard) = state().lock() {
            guard.serving.remove(media_id);
            guard.alternatives.remove(media_id);
        }
    }

    pub fn clear_all() {
        if let Ok(mut guard) = state().lock() {
            guard.serving.clear();
            guard.alternatives.clear();
            guard.declared.clear();
        }
    }

    /// Appends `manifest_reopen=hls|dash` before any `#fragment`, preserving
    /// existing query parameters.
    pub fn marked_for_manifest_reopen(uri: &str, mime: &str) -> String {
        let transport = match mime {
            Self::MIME_MPD => "dash",
            Self::MIME_M3U8 => "hls",
            _ => return uri.to_owned(),
        };
        let (base, fragment) = match uri.find('#') {
            Some(idx) => (&uri[..idx], &uri[idx..]),
            None => (uri, ""),
        };
        let sep = if base.contains('?') { '&' } else { '?' };
        format!("{base}{sep}{REOPEN_PARAMETER}={transport}{fragment}")
    }
}

/// Matches `(?:[?&](?:manifest_reopen|format|type|mime|transport|container)=|/)(?:<tokens>)(?:[/?&#]|$)`
/// on an already-lowercased URL string without requiring a regex crate.
fn has_extensionless_hint(lower: &str, tokens: &[&str]) -> bool {
    const PARAM_KEYS: &[&str] = &[
        "manifest_reopen=",
        "format=",
        "type=",
        "mime=",
        "transport=",
        "container=",
    ];
    let bytes = lower.as_bytes();
    for (idx, &b) in bytes.iter().enumerate() {
        if b == b'/' {
            // Skip scheme separator `://`
            if idx > 0 && bytes[idx - 1] == b':' {
                continue;
            }
            let rest = &lower[idx + 1..];
            if matches_token_at_boundary(rest, tokens) {
                return true;
            }
        } else if b == b'?' || b == b'&' {
            let after_sep = &lower[idx + 1..];
            for key in PARAM_KEYS {
                if let Some(after_key) = after_sep.strip_prefix(key) {
                    if matches_token_at_boundary(after_key, tokens) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

fn matches_token_at_boundary(s: &str, tokens: &[&str]) -> bool {
    for token in tokens {
        if let Some(after) = s.strip_prefix(token) {
            if after.is_empty()
                || matches!(after.as_bytes()[0], b'/' | b'?' | b'&' | b'#')
            {
                return true;
            }
        }
    }
    false
}
