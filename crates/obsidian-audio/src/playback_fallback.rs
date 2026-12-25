use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const MAX_EXHAUSTED_KEYS: usize = 64;
const DEFAULT_MAX_RETRIES: u32 = 3;
const DEFAULT_EXHAUSTED_COOLDOWN_MS: u64 = 120_000;
const STABLE_PLAYBACK_RESET_MS: u64 = 12_000;
const DEFAULT_TRANSIENT_RETRY_AFTER_MS: u64 = 1_500;

/// Clean recovery helpers for tracks that fail on an alternative
/// (Addon / JioSaavn / Upgraded Hi-Res) source.
/// Mirrors `core/playback/PlaybackFallback.kt`.
pub struct PlaybackFallback;

impl PlaybackFallback {
    pub fn should_skip_fallback(media_id: Option<&str>, uri: &str) -> bool {
        let lower_uri = uri.to_ascii_lowercase();
        if lower_uri.starts_with("content:") || lower_uri.starts_with("file:") {
            return true;
        }
        if let Some(id) = media_id {
            let trimmed = id.trim();
            let lower_id = trimmed.to_ascii_lowercase();
            if lower_id.starts_with("local:")
                || lower_id.starts_with("file:")
                || lower_id.starts_with("content:")
            {
                return true;
            }
            // Local filesystem paths (Windows drive letter or Unix absolute path)
            if trimmed.starts_with('/')
                || (trimmed.len() >= 3
                    && trimmed.as_bytes()[0].is_ascii_alphabetic()
                    && trimmed.as_bytes()[1] == b':'
                    && matches!(trimmed.as_bytes()[2], b'\\' | b'/'))
            {
                return true;
            }
        }
        false
    }
}

/// Decision returned by `StreamRetryState::on_error`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StreamRetryDecision {
    pub should_retry: bool,
    pub attempt: u32,
    pub force_fresh: bool,
    pub backoff_ms: u64,
    pub just_exhausted: bool,
}

fn is_non_retryable_http_status(status: Option<u16>) -> bool {
    matches!(status, Some(400 | 401 | 403 | 404 | 410 | 422 | 451))
}

fn is_transient_busy_http_status(status: Option<u16>) -> bool {
    matches!(status, Some(429 | 500..=599))
}

/// Extract a likely HTTP status code from a decoder/stream error message.
pub fn extract_http_status(message: &str) -> Option<u16> {
    for code in [401u16, 403, 404, 410, 416, 422, 429, 451, 500, 502, 503, 504] {
        let needle = code.to_string();
        if let Some(pos) = message.find(&needle) {
            let before_ok = pos == 0 || !message.as_bytes()[pos - 1].is_ascii_digit();
            let after_idx = pos + needle.len();
            let after_ok =
                after_idx == message.len() || !message.as_bytes()[after_idx].is_ascii_digit();
            if before_ok && after_ok {
                return Some(code);
            }
        }
    }
    None
}

/// Extract a `Retry-After` delay (in milliseconds) from an HTTP error message,
/// falling back to 1500 ms on transient busy statuses (429 / 5xx) to match
/// `ChunkedDataSource.kt` (`retryAfterDelayMsOf`).
pub fn extract_retry_after_ms(message: &str, http_status: Option<u16>) -> u64 {
    let lower = message.to_ascii_lowercase();
    for key in ["retry-after", "retry_after", "retry after"] {
        if let Some(idx) = lower.find(key) {
            let rest = &lower[idx + key.len()..];
            let trimmed = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ':' || c == '=');
            let digits: String = trimmed.chars().take_while(|c| c.is_ascii_digit()).collect();
            if let Ok(secs) = digits.parse::<u64>() {
                return secs.max(1).saturating_mul(1_000).saturating_add(250);
            }
        }
    }
    if is_transient_busy_http_status(http_status) {
        DEFAULT_TRANSIENT_RETRY_AFTER_MS
    } else {
        0
    }
}

/// Returns true when a playback error requires forcing a fresh URL resolve instead
/// of reusing a cached URL (mirrors `ObsidianPlaybackService.kt:shouldForceFreshOnPlaybackError`).
pub fn should_force_fresh_on_playback_error(message: &str, http_status: Option<u16>) -> bool {
    if is_non_retryable_http_status(http_status) || matches!(http_status, Some(416 | 503)) {
        return true;
    }
    let lower = message.to_ascii_lowercase();
    lower.contains("eofexception")
        || lower.contains("unexpected eof")
        || lower.contains("premature eof")
        || lower.contains("end of file")
        || lower.contains("malformed")
        || lower.contains("corrupt")
        || lower.contains("invalid header")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("connectexception")
}

/// Returns true when an error confirms permanent track unavailability so retries
/// should halt immediately without burning attempts (mirrors `isConfirmedUnavailableReason`).
pub fn is_confirmed_unavailable_error(
    message: &str,
    http_status: Option<u16>,
    is_local_file: bool,
) -> bool {
    if matches!(http_status, Some(404 | 410 | 451)) {
        return true;
    }
    let lower = message.to_ascii_lowercase();
    if is_local_file
        && (lower.contains("not found")
            || lower.contains("no such file")
            || lower.contains("permission denied")
            || lower.contains("access is denied"))
    {
        return true;
    }
    lower.contains("invalid id")
        || lower.contains("private video")
        || lower.contains("video unavailable")
        || lower.contains("not available in your country")
        || lower.contains("geo-restricted")
        || lower.contains("age-restricted")
        || lower.contains("age restricted")
        || lower.contains("music premium")
}

/// Formats a concise user-facing error notice when a track exhausts retries
/// (mirrors `ObsidianPlaybackService.kt:2227–2236`).
pub fn format_terminal_playback_error(
    message: &str,
    http_status: Option<u16>,
    is_local_file: bool,
) -> String {
    if is_local_file {
        return "Unable to read local audio. Check the file and permissions.".to_owned();
    }
    match http_status {
        Some(429) => "Provider rate limit reached. Please wait before retrying.".to_owned(),
        Some(401) => "The audio provider needs sign-in.".to_owned(),
        Some(403) => "The audio provider denied access.".to_owned(),
        Some(416) => "Audio stream range could not be satisfied.".to_owned(),
        Some(code) => format!("Audio provider returned HTTP {code}."),
        None => {
            let lower = message.to_ascii_lowercase();
            if lower.contains("failed to lookup")
                || lower.contains("unknownhost")
                || lower.contains("no such host")
                || lower.contains("dns")
                || lower.contains("network unreachable")
            {
                "Cannot reach the audio provider. Check your connection.".to_owned()
            } else if lower.contains("timed out") || lower.contains("timeout") {
                "Audio stream timed out. Please try again.".to_owned()
            } else {
                "Playback failed. Please try again.".to_owned()
            }
        }
    }
}

/// Bounded per-track playback retry coordinator.
/// Prevents retry counters from resetting back to attempt 1 (`force_fresh = false`)
/// after exhaustion on the same broken track, while allowing explicit user retry.
/// Mirrors `StreamRetryState` in `ObsidianPlaybackService.kt`.
pub struct StreamRetryState {
    max_retries: u32,
    exhausted_cooldown: Duration,
    current_media_id: Option<String>,
    attempts: u32,
    exhausted_media_ids: VecDeque<(String, Instant)>,
    force_fresh_next: bool,
}

impl Default for StreamRetryState {
    fn default() -> Self {
        Self::new()
    }
}

impl StreamRetryState {
    pub fn new() -> Self {
        Self::with_config(DEFAULT_MAX_RETRIES, DEFAULT_EXHAUSTED_COOLDOWN_MS)
    }

    pub fn with_config(max_retries: u32, exhausted_cooldown_ms: u64) -> Self {
        Self {
            max_retries,
            exhausted_cooldown: Duration::from_millis(exhausted_cooldown_ms),
            current_media_id: None,
            attempts: 0,
            exhausted_media_ids: VecDeque::with_capacity(MAX_EXHAUSTED_KEYS),
            force_fresh_next: false,
        }
    }

    pub fn consecutive_errors(&self) -> u32 {
        self.attempts
    }

    fn prune_if_expired(&mut self, media_id: &str) -> bool {
        let Some(pos) = self
            .exhausted_media_ids
            .iter()
            .position(|(k, _)| k == media_id)
        else {
            return false;
        };
        let exhausted_at = self.exhausted_media_ids[pos].1;
        if !self.exhausted_cooldown.is_zero() && exhausted_at.elapsed() >= self.exhausted_cooldown {
            self.exhausted_media_ids.remove(pos);
            if self.current_media_id.as_deref() == Some(media_id) {
                self.attempts = 0;
                self.force_fresh_next = true;
            }
            return false;
        }
        true
    }

    fn mark_key_exhausted(&mut self, media_id: &str) {
        if let Some(pos) = self
            .exhausted_media_ids
            .iter()
            .position(|(k, _)| k == media_id)
        {
            self.exhausted_media_ids.remove(pos);
        } else if self.exhausted_media_ids.len() >= MAX_EXHAUSTED_KEYS {
            self.exhausted_media_ids.pop_front();
        }
        self.exhausted_media_ids
            .push_back((media_id.to_owned(), Instant::now()));
    }

    pub fn is_exhausted(&mut self, media_id: Option<&str>) -> bool {
        match media_id {
            Some(id) if !id.is_empty() => self.prune_if_expired(id),
            _ => false,
        }
    }

    pub fn on_track_changed(&mut self, media_id: Option<&str>) {
        if self.current_media_id.as_deref() != media_id {
            self.current_media_id = media_id.map(str::to_owned);
            self.attempts = 0;
            self.force_fresh_next = false;
        }
    }

    pub fn on_playback_stable(&mut self, playing_ms: u64) {
        if playing_ms >= STABLE_PLAYBACK_RESET_MS {
            self.attempts = 0;
            if let Some(ref current) = self.current_media_id {
                self.exhausted_media_ids.retain(|(k, _)| k != current);
            }
            self.force_fresh_next = false;
        }
    }

    /// Explicit user play action clears exhaustion for this track and forces a fresh resolve.
    pub fn on_user_play_requested(&mut self, media_id: Option<&str>) -> bool {
        let Some(id) = media_id.filter(|s| !s.is_empty()) else {
            return false;
        };
        if let Some(pos) = self.exhausted_media_ids.iter().position(|(k, _)| k == id) {
            self.exhausted_media_ids.remove(pos);
            self.attempts = 0;
            self.force_fresh_next = true;
            return true;
        }
        false
    }

    pub fn mark_exhausted(&mut self, media_id: Option<&str>) {
        self.current_media_id = media_id.map(str::to_owned);
        if let Some(id) = media_id.filter(|s| !s.is_empty()) {
            self.mark_key_exhausted(id);
        }
        self.attempts = self.max_retries.saturating_add(1);
        self.force_fresh_next = true;
    }

    pub fn on_error(
        &mut self,
        media_id: Option<&str>,
        force_fresh_on_error: bool,
        http_status: Option<u16>,
        retry_after_ms: u64,
        allow_client_rotation: bool,
    ) -> StreamRetryDecision {
        if self.current_media_id.as_deref() != media_id {
            self.current_media_id = media_id.map(str::to_owned);
            self.attempts = 0;
            self.force_fresh_next = false;
        }
        if let Some(id) = media_id.filter(|s| !s.is_empty()) {
            if self.prune_if_expired(id) {
                return StreamRetryDecision {
                    should_retry: false,
                    attempt: self.attempts,
                    force_fresh: true,
                    backoff_ms: 0,
                    just_exhausted: false,
                };
            }
        }
        self.attempts = self.attempts.saturating_add(1);
        let attempt = self.attempts;
        let limit = if http_status == Some(401) || retry_after_ms > 10_000 {
            0
        } else if http_status == Some(403) && allow_client_rotation {
            self.max_retries
        } else if is_non_retryable_http_status(http_status) || http_status == Some(429) {
            self.max_retries.min(1)
        } else {
            self.max_retries
        };

        if attempt > limit {
            if let Some(id) = media_id.filter(|s| !s.is_empty()) {
                self.mark_key_exhausted(id);
            }
            self.force_fresh_next = true;
            return StreamRetryDecision {
                should_retry: false,
                attempt,
                force_fresh: true,
                backoff_ms: 0,
                just_exhausted: true,
            };
        }

        let force_fresh = self.force_fresh_next || force_fresh_on_error || attempt >= 2;
        self.force_fresh_next = false;
        let shift = attempt.saturating_sub(1).min(5);
        let base_backoff = 350u64.saturating_mul(1u64 << shift);
        let jitter = (Instant::now().elapsed().subsec_nanos() as u64) % 151;
        let backoff_ms = retry_after_ms.max(base_backoff.saturating_add(jitter));

        StreamRetryDecision {
            should_retry: true,
            attempt,
            force_fresh,
            backoff_ms,
            just_exhausted: false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn playback_fallback_skips_local_sources() {
        assert!(PlaybackFallback::should_skip_fallback(
            Some("local:123"),
            "file:/music/a.flac"
        ));
        assert!(PlaybackFallback::should_skip_fallback(
            Some("C:\\Music\\song.mp3"),
            "C:\\Music\\song.mp3"
        ));
        assert!(!PlaybackFallback::should_skip_fallback(
            Some("yt:abc123"),
            "https://example.invalid/stream.flac"
        ));
    }

    #[test]
    fn stream_retry_state_exhausts_and_respects_http_status() {
        let mut state = StreamRetryState::with_config(3, 120_000);
        let d1 = state.on_error(Some("vid1"), false, None, 0, false);
        assert!(d1.should_retry && d1.attempt == 1 && !d1.force_fresh);
        let d2 = state.on_error(Some("vid1"), false, None, 0, false);
        assert!(d2.should_retry && d2.attempt == 2 && d2.force_fresh);
        let d3 = state.on_error(Some("vid1"), false, None, 0, false);
        assert!(d3.should_retry && d3.attempt == 3 && d3.force_fresh);
        let d4 = state.on_error(Some("vid1"), false, None, 0, false);
        assert!(!d4.should_retry && d4.just_exhausted);
        assert!(state.is_exhausted(Some("vid1")));

        // User play clears exhaustion and forces fresh resolve.
        assert!(state.on_user_play_requested(Some("vid1")));
        assert!(!state.is_exhausted(Some("vid1")));
        let d_retry = state.on_error(Some("vid1"), false, Some(403), 0, true);
        assert!(d_retry.should_retry && d_retry.force_fresh);

        // 401 halts immediately.
        let mut auth_state = StreamRetryState::with_config(3, 120_000);
        let d_auth = auth_state.on_error(Some("vid2"), false, Some(401), 0, false);
        assert!(!d_auth.should_retry && d_auth.just_exhausted);

        // Stable playback resets consecutive errors.
        state.on_playback_stable(12_000);
        assert_eq!(state.consecutive_errors(), 0);
    }

    #[test]
    fn extract_http_status_matches_word_boundaries() {
        assert_eq!(extract_http_status("HTTP 403 Forbidden"), Some(403));
        assert_eq!(extract_http_status("upstream returned 429 too many"), Some(429));
        assert_eq!(extract_http_status("port 4030 unreachable"), None);
    }

    #[test]
    fn non_youtube_403_caps_at_single_retry_while_rotation_allows_max() {
        let mut alt = StreamRetryState::with_config(3, 120_000);
        let d1 = alt.on_error(Some("alt1"), false, Some(403), 0, false);
        assert!(d1.should_retry && d1.attempt == 1);
        let d2 = alt.on_error(Some("alt1"), false, Some(403), 0, false);
        assert!(!d2.should_retry && d2.just_exhausted);

        let mut yt = StreamRetryState::with_config(3, 120_000);
        assert!(yt.on_error(Some("yt1"), false, Some(403), 0, true).should_retry);
        assert!(yt.on_error(Some("yt1"), false, Some(403), 0, true).should_retry);
        assert!(yt.on_error(Some("yt1"), false, Some(403), 0, true).should_retry);
        assert!(!yt.on_error(Some("yt1"), false, Some(403), 0, true).should_retry);
    }

    #[test]
    fn extract_retry_after_ms_parses_header_and_defaults_on_transient_busy() {
        assert_eq!(
            extract_retry_after_ms("HTTP 429 Too Many Requests (Retry-After: 5)", Some(429)),
            5_250
        );
        assert_eq!(
            extract_retry_after_ms("upstream 503 retry-after=12", Some(503)),
            12_250
        );
        assert_eq!(
            extract_retry_after_ms("HTTP 503 Service Unavailable", Some(503)),
            1_500
        );
        assert_eq!(
            extract_retry_after_ms("HTTP 404 Not Found", Some(404)),
            0
        );
    }

    #[test]
    fn error_classification_detects_eof_416_and_confirmed_unavailable() {
        assert_eq!(extract_http_status("HTTP 416 Range Not Satisfiable"), Some(416));
        assert!(should_force_fresh_on_playback_error("Unexpected EOFException reading FLAC", None));
        assert!(should_force_fresh_on_playback_error("HTTP 416 Range Not Satisfiable", Some(416)));
        assert!(should_force_fresh_on_playback_error("HTTP 503 Service Unavailable", Some(503)));
        assert!(should_force_fresh_on_playback_error("malformed container header", None));
        assert!(!should_force_fresh_on_playback_error("temporary buffer underrun", None));

        assert!(is_confirmed_unavailable_error("Video unavailable: private video", None, false));
        assert!(is_confirmed_unavailable_error("Track not available in your country", None, false));
        assert!(is_confirmed_unavailable_error("HTTP 410 Gone", Some(410), false));
        assert!(is_confirmed_unavailable_error("Permission denied opening track", None, true));
        assert!(!is_confirmed_unavailable_error("HTTP 503 Service Unavailable", Some(503), false));
    }

    #[test]
    fn format_terminal_playback_error_maps_http_local_and_network_errors() {
        assert_eq!(
            format_terminal_playback_error("missing file", None, true),
            "Unable to read local audio. Check the file and permissions."
        );
        assert_eq!(
            format_terminal_playback_error("HTTP 429", Some(429), false),
            "Provider rate limit reached. Please wait before retrying."
        );
        assert_eq!(
            format_terminal_playback_error("HTTP 401", Some(401), false),
            "The audio provider needs sign-in."
        );
        assert_eq!(
            format_terminal_playback_error("HTTP 403", Some(403), false),
            "The audio provider denied access."
        );
        assert_eq!(
            format_terminal_playback_error("failed to lookup address information", None, false),
            "Cannot reach the audio provider. Check your connection."
        );
        assert_eq!(
            format_terminal_playback_error("Stream resolution timed out after 20000ms", None, false),
            "Audio stream timed out. Please try again."
        );
    }
}
