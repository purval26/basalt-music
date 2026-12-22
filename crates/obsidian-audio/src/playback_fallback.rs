use std::collections::VecDeque;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

const DIRECT_YOUTUBE_PARAM: &str = "direct";
const FALLBACK_PARAM: &str = "fallback";
const MANIFEST_REOPEN_PARAM: &str = "manifest_reopen";
const MAX_EXHAUSTED_KEYS: usize = 64;
const DEFAULT_MAX_RETRIES: u32 = 3;
const DEFAULT_EXHAUSTED_COOLDOWN_MS: u64 = 120_000;
const STABLE_PLAYBACK_RESET_MS: u64 = 12_000;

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

    pub fn is_alternative(uri: &str, media_id: &str) -> bool {
        if Self::should_skip_fallback(Some(media_id), uri) {
            return false;
        }
        if uri.contains("direct=1") || uri.contains("fallback=1") {
            return false;
        }
        if uri.contains("q=hifi") {
            return true;
        }
        let lower = uri.to_ascii_lowercase();
        if lower.starts_with("youtube://") {
            return false;
        }
        lower.starts_with("http://") || lower.starts_with("https://")
    }

    /// Rewrites a stream URI to force a direct YouTube fallback while stripping
    /// one-shot quality/fallback/manifest parameters.
    pub fn direct_youtube_source_uri(uri: &str) -> String {
        let (without_fragment, fragment) = match uri.find('#') {
            Some(idx) => (&uri[..idx], &uri[idx..]),
            None => (uri, ""),
        };
        let (base, query) = match without_fragment.find('?') {
            Some(idx) => (&without_fragment[..idx], Some(&without_fragment[idx + 1..])),
            None => (without_fragment, None),
        };
        let mut params: Vec<&str> = query
            .map(|q| {
                q.split('&')
                    .filter(|part| {
                        if part.is_empty() {
                            return false;
                        }
                        let key = part.split('=').next().unwrap_or(part);
                        key != DIRECT_YOUTUBE_PARAM
                            && key != FALLBACK_PARAM
                            && !key.starts_with('q')
                            && key != MANIFEST_REOPEN_PARAM
                            && key != "manifest_ticket"
                    })
                    .collect()
            })
            .unwrap_or_default();
        params.push("direct=1");
        format!("{base}?{}{fragment}", params.join("&"))
    }

    /// Strips one-shot fallback flags so future replays can search for Lossless/Atmos again.
    pub fn without_direct_flags(uri: &str) -> String {
        let (without_fragment, fragment) = match uri.find('#') {
            Some(idx) => (&uri[..idx], &uri[idx..]),
            None => (uri, ""),
        };
        let (base, query) = match without_fragment.find('?') {
            Some(idx) => (&without_fragment[..idx], &without_fragment[idx + 1..]),
            None => return uri.to_owned(),
        };
        let kept: Vec<&str> = query
            .split('&')
            .filter(|part| {
                if part.is_empty() {
                    return false;
                }
                let key = part.split('=').next().unwrap_or(part);
                key != DIRECT_YOUTUBE_PARAM
                    && key != FALLBACK_PARAM
                    && key != MANIFEST_REOPEN_PARAM
                    && key != "manifest_ticket"
            })
            .collect();
        if kept.is_empty() {
            format!("{base}{fragment}")
        } else {
            format!("{base}?{}{fragment}", kept.join("&"))
        }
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
    matches!(status, Some(400 | 404 | 410 | 422 | 451))
}

/// Extract a likely HTTP status code from a decoder/stream error message.
pub fn extract_http_status(message: &str) -> Option<u16> {
    for code in [401u16, 403, 404, 410, 422, 429, 451, 500, 502, 503, 504] {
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
    fn playback_fallback_skips_local_and_rewrites_flags() {
        assert!(PlaybackFallback::should_skip_fallback(
            Some("local:123"),
            "file:/music/a.flac"
        ));
        assert!(PlaybackFallback::should_skip_fallback(
            Some("C:\\Music\\song.mp3"),
            "C:\\Music\\song.mp3"
        ));
        assert!(!PlaybackFallback::is_alternative(
            "youtube://abc123?direct=1",
            "abc123"
        ));
        let alt_uri = ["https", "://", "stream.invalid/track?q=hifi"].concat();
        assert!(PlaybackFallback::is_alternative(&alt_uri, "abc123"));
        assert_eq!(
            PlaybackFallback::direct_youtube_source_uri(
                "youtube://abc123?n=Song&q=hifi&fallback=1&manifest_reopen=1#t=10"
            ),
            "youtube://abc123?n=Song&direct=1#t=10"
        );
        assert_eq!(
            PlaybackFallback::without_direct_flags("youtube://abc123?direct=1&fallback=1"),
            "youtube://abc123"
        );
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
}
