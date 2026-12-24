use std::collections::{HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{AudioQualityTier, ResolvedStream, SourceKind};

const MAX_UPGRADE_CACHE: usize = 64;
const MAX_TRACKED_ID_CACHE: usize = 128;
const SCAN_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const FAILED_SCAN_RETRY_TTL: Duration = Duration::from_secs(30);

/// Stream bitrate / source ceiling on playback.
/// Mirrors `core/settings/AudioQuality.kt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioQuality {
    /// ~64 kbps • smallest transfer (YouTube only).
    #[serde(alias = "LOW")]
    Low,
    /// ~171 kbps Opus (YouTube only).
    #[serde(alias = "MEDIUM", alias = "normal", alias = "NORMAL")]
    Medium,
    /// Up to 320 kbps (JioSaavn / YouTube, excludes lossless-only sources).
    #[serde(alias = "HIGH")]
    High,
    /// Bit-exact lossless where available (Addons + JioSaavn, excludes Monochrome).
    #[serde(alias = "LOSSLESS")]
    Lossless,
    /// Native Hi-Res / Lossless FLAC with automatic best fallback.
    #[default]
    #[serde(
        alias = "MONOCHROME_LOSSLESS",
        alias = "monochrome",
        alias = "hi_res",
        alias = "HI_RES"
    )]
    MonochromeLossless,
}

impl AudioQuality {
    pub const fn max_kbps(self) -> u32 {
        match self {
            Self::Low => 64,
            Self::Medium | Self::High | Self::Lossless | Self::MonochromeLossless => u32::MAX,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
            Self::Lossless => "Lossless",
            Self::MonochromeLossless => "Native Lossless",
        }
    }

    pub const fn is_lossless(self) -> bool {
        matches!(self, Self::Lossless | Self::MonochromeLossless)
    }

    pub const fn max_tier(self) -> AudioQualityTier {
        match self {
            Self::Low | Self::Medium => AudioQualityTier::Standard,
            Self::High => AudioQualityTier::High,
            Self::Lossless => AudioQualityTier::Lossless,
            Self::MonochromeLossless => AudioQualityTier::HiResLossless,
        }
    }

    pub const fn permits(self, kind: SourceKind) -> bool {
        match self {
            Self::MonochromeLossless | Self::Lossless => true,
            Self::High => !matches!(kind, SourceKind::Monochrome | SourceKind::Addon),
            Self::Medium | Self::Low => matches!(kind, SourceKind::YouTube),
        }
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "low" | "48" | "64" => Self::Low,
            "medium" | "normal" | "med" | "96" => Self::Medium,
            "high" | "160" | "320" => Self::High,
            "lossless" | "flac" => Self::Lossless,
            "monochrome_lossless" | "monochrome" | "native_lossless" | "hi_res" | "hires" => {
                Self::MonochromeLossless
            }
            s if s.contains("monochrome") || s.contains("hi_res") || s.contains("hires") => {
                Self::MonochromeLossless
            }
            s if s.starts_with("low") => Self::Low,
            s if s.starts_with("med") || s.starts_with("norm") => Self::Medium,
            s if s.starts_with("hi") => Self::High,
            s if s.contains("loss") || s.contains("flac") => Self::Lossless,
            _ => Self::MonochromeLossless,
        }
    }
}

/// Target quality when saving a track for offline playback.
/// Mirrors `core/download/DownloadQuality.kt`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DownloadQuality {
    /// ~128 kbps Opus • fits more on disk.
    #[serde(alias = "STANDARD", alias = "low", alias = "medium", alias = "normal")]
    Standard,
    /// Best lossy audio on offer.
    #[serde(alias = "HIGH")]
    High,
    /// Bit-exact if a source has it, best lossy if not.
    #[default]
    #[serde(alias = "LOSSLESS")]
    Lossless,
    /// Native Hi-Res / Lossless FLAC with best fallback.
    #[serde(alias = "MONOCHROME_LOSSLESS", alias = "monochrome", alias = "hi_res")]
    MonochromeLossless,
}

impl DownloadQuality {
    pub const fn keeps_lossless(self) -> bool {
        matches!(self, Self::Lossless | Self::MonochromeLossless)
    }

    pub const fn to_audio_quality(self) -> AudioQuality {
        match self {
            Self::Standard => AudioQuality::Medium,
            Self::High => AudioQuality::High,
            Self::Lossless => AudioQuality::Lossless,
            Self::MonochromeLossless => AudioQuality::MonochromeLossless,
        }
    }

    pub const fn max_tier(self) -> AudioQualityTier {
        self.to_audio_quality().max_tier()
    }

    pub fn from_name(name: &str) -> Self {
        match name.trim().to_ascii_lowercase().as_str() {
            "standard" | "low" | "medium" | "normal" => Self::Standard,
            "high" => Self::High,
            "lossless" | "flac" => Self::Lossless,
            "monochrome_lossless" | "monochrome" | "native_lossless" | "hi_res" | "hires" => {
                Self::MonochromeLossless
            }
            s if s.contains("monochrome") || s.contains("hi_res") || s.contains("hires") => {
                Self::MonochromeLossless
            }
            s if s.contains("standard") || s.contains("medium") || s.contains("low") => {
                Self::Standard
            }
            s if s.contains("high") && !s.contains("flac") => Self::High,
            _ => Self::Lossless,
        }
    }
}

/// Manages background second-look quality upgrades for tracks that fast-start
/// at a lower bitrate (e.g. YouTube) and seamlessly upgrade to Lossless/Hi-Res.
/// Mirrors `core/sources/QualityUpgrade.kt`.
pub struct QualityUpgrade {
    forced: Mutex<VecDeque<(String, ResolvedStream)>>,
    scanned_verdicts: Mutex<VecDeque<(String, Instant, Duration)>>,
    in_flight: Mutex<HashSet<String>>,
    refused: Mutex<HashSet<String>>,
    hand_asked: Mutex<HashSet<String>>,
}

impl Default for QualityUpgrade {
    fn default() -> Self {
        Self::new()
    }
}

impl QualityUpgrade {
    pub fn new() -> Self {
        Self {
            forced: Mutex::new(VecDeque::with_capacity(MAX_UPGRADE_CACHE)),
            scanned_verdicts: Mutex::new(VecDeque::with_capacity(MAX_TRACKED_ID_CACHE)),
            in_flight: Mutex::new(HashSet::new()),
            refused: Mutex::new(HashSet::new()),
            hand_asked: Mutex::new(HashSet::new()),
        }
    }

    pub fn on_settings_changed(&self) {
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            v.clear();
        }
        if let Ok(mut r) = self.refused.lock() {
            r.clear();
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.clear();
        }
    }

    pub fn trim_memory(&self) {
        self.on_settings_changed();
    }

    fn record_verdict(&self, id: &str, ttl: Duration) {
        if let Ok(mut verdicts) = self.scanned_verdicts.lock() {
            if let Some(pos) = verdicts.iter().position(|(k, _, _)| k == id) {
                verdicts.remove(pos);
            } else if verdicts.len() >= MAX_TRACKED_ID_CACHE {
                verdicts.pop_front();
            }
            verdicts.push_back((id.to_owned(), Instant::now(), ttl));
        }
    }

    pub fn forced_stream(&self, media_id: &str) -> Option<ResolvedStream> {
        let id = media_id.trim();
        if id.is_empty() {
            return None;
        }
        let mut guard = self.forced.lock().ok()?;
        let pos = guard.iter().position(|(k, _)| k == id)?;
        let entry = guard.remove(pos)?;
        let stream = entry.1.clone();
        guard.push_back(entry);
        Some(stream)
    }

    pub fn has_recent_verdict(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        if self
            .hand_asked
            .lock()
            .map(|h| h.contains(id))
            .unwrap_or(false)
        {
            return false;
        }
        let Ok(mut guard) = self.scanned_verdicts.lock() else {
            return false;
        };
        if let Some(pos) = guard.iter().position(|(k, _, _)| k == id) {
            if guard[pos].1.elapsed() < guard[pos].2 {
                return true;
            }
            guard.remove(pos);
        }
        false
    }

    pub fn should_probe_upgrade(
        &self,
        media_id: &str,
        current: &ResolvedStream,
        target: AudioQuality,
    ) -> bool {
        let id = media_id.trim();
        if id.is_empty() || !target.is_lossless() {
            return false;
        }
        if current.quality >= target.max_tier() {
            return false;
        }
        if self
            .in_flight
            .lock()
            .map(|s| s.contains(id))
            .unwrap_or(true)
        {
            return false;
        }
        if self
            .refused
            .lock()
            .map(|s| s.contains(id))
            .unwrap_or(false)
        {
            return false;
        }
        !self.has_recent_verdict(id)
    }

    pub fn begin_probe(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        self.in_flight
            .lock()
            .map(|mut s| s.insert(id.to_owned()))
            .unwrap_or(false)
    }

    pub fn finish_probe(&self, media_id: &str, upgraded: Option<ResolvedStream>) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut s) = self.in_flight.lock() {
            s.remove(id);
        }
        match upgraded {
            Some(stream) => {
                if let Ok(mut forced) = self.forced.lock() {
                    if let Some(pos) = forced.iter().position(|(k, _)| k == id) {
                        forced.remove(pos);
                    } else if forced.len() >= MAX_UPGRADE_CACHE {
                        forced.pop_front();
                    }
                    forced.push_back((id.to_owned(), stream));
                }
            }
            None => {
                // Failed scans retry after 30s instead of locking out for 10m.
                self.record_verdict(id, FAILED_SCAN_RETRY_TTL);
            }
        }
    }

    /// Marks an upgrade as actually applied to active playback so transient or
    /// unapplied lookups never lock `media_id` out from follow-up scans.
    pub fn confirm_upgrade_applied(
        &self,
        media_id: &str,
        tier: AudioQualityTier,
        target: AudioQuality,
    ) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.remove(id);
        }
        let needs_lossless_follow_up = target.is_lossless() && tier < AudioQualityTier::Lossless;
        if needs_lossless_follow_up {
            return;
        }
        self.record_verdict(id, SCAN_CACHE_TTL);
    }

    /// Clears transient retry/scan lockouts on fresh playback or repeat when no
    /// upgraded stream is currently locked in `forced`.
    pub fn prepare_fresh_playback_attempt(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if self.forced_stream(id).is_some() {
            return;
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _)| k == id) {
                v.remove(pos);
            }
        }
    }

    /// Marks a track for a manual upgrade scan, bypassing recent verdicts and refusals.
    pub fn ask_by_hand(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            if h.len() >= MAX_TRACKED_ID_CACHE {
                h.clear();
            }
            h.insert(id.to_owned());
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _)| k == id) {
                v.remove(pos);
            }
        }
    }

    pub fn clear_unapplied_upgrade(&self, media_id: &str, stream_url: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        let mut cleared = false;
        if let Ok(mut forced) = self.forced.lock() {
            if let Some(pos) = forced
                .iter()
                .position(|(k, s)| k == id && s.url == stream_url)
            {
                forced.remove(pos);
                cleared = true;
            }
        }
        if cleared {
            if let Ok(mut v) = self.scanned_verdicts.lock() {
                if let Some(pos) = v.iter().position(|(k, _, _)| k == id) {
                    v.remove(pos);
                }
            }
        }
    }

    pub fn forget(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut forced) = self.forced.lock() {
            if let Some(pos) = forced.iter().position(|(k, _)| k == id) {
                forced.remove(pos);
            }
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _)| k == id) {
                v.remove(pos);
            }
        }
        if let Ok(mut s) = self.in_flight.lock() {
            s.remove(id);
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.remove(id);
        }
    }

    pub fn refuse(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.remove(id);
        }
        if let Ok(mut r) = self.refused.lock() {
            if r.len() >= MAX_TRACKED_ID_CACHE {
                r.clear();
            }
            r.insert(id.to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TrackCandidate;

    fn dummy_stream(tier: AudioQualityTier, source: SourceKind) -> ResolvedStream {
        ResolvedStream {
            source_kind: source,
            quality: tier,
            candidate: TrackCandidate {
                id: "vid1".to_owned(),
                title: "Track".to_owned(),
                artist: "Artist".to_owned(),
                album: String::new(),
                duration_ms: 180_000,
                source_kind: source,
                provider_id: "vid1".to_owned(),
                video_id: Some("vid1".to_owned()),
                thumbnail_url: None,
                views: 0,
                recency_score: 0.0,
                item_type: None,
                album_id: None,
                artist_id: None,
                isrc: None,
                ..Default::default()
            },
            url: String::new(),
            mime_type: "audio/webm".to_owned(),
            codec: "opus".to_owned(),
            bitrate: 160,
            headers: Default::default(),
            ..Default::default()
        }
    }

    #[test]
    fn audio_quality_permits_expected_sources() {
        assert!(AudioQuality::Low.permits(SourceKind::YouTube));
        assert!(!AudioQuality::Low.permits(SourceKind::JioSaavn));
        assert!(AudioQuality::High.permits(SourceKind::JioSaavn));
        assert!(!AudioQuality::High.permits(SourceKind::Monochrome));
        assert!(AudioQuality::Lossless.permits(SourceKind::Addon));
        assert!(AudioQuality::Lossless.permits(SourceKind::Monochrome));
        assert!(AudioQuality::MonochromeLossless.permits(SourceKind::Monochrome));

        assert_eq!(AudioQuality::from_name("normal"), AudioQuality::Medium);
        assert_eq!(AudioQuality::from_name("hi_res"), AudioQuality::MonochromeLossless);
        assert_eq!(DownloadQuality::from_name("hi_res"), DownloadQuality::MonochromeLossless);
        assert!(DownloadQuality::Lossless.keeps_lossless());
        assert!(!DownloadQuality::Standard.keeps_lossless());
    }

    #[test]
    fn quality_upgrade_dedups_caches_and_resets_on_settings_change() {
        let up = QualityUpgrade::new();
        let yt = dummy_stream(AudioQualityTier::Standard, SourceKind::YouTube);
        let flac = dummy_stream(AudioQualityTier::Lossless, SourceKind::Monochrome);

        assert!(up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));
        assert!(!up.should_probe_upgrade("vid1", &yt, AudioQuality::High));
        assert!(up.begin_probe("vid1"));
        assert!(!up.begin_probe("vid1"));
        assert!(!up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));

        up.finish_probe("vid1", Some(flac.clone()));
        assert_eq!(
            up.forced_stream("vid1").map(|s| s.quality),
            Some(AudioQualityTier::Lossless)
        );
        // Unconfirmed upgrade does not lock the 10m verdict yet.
        assert!(up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));

        // Intermediate lossy/high upgrade does not lock a lossless target either.
        up.confirm_upgrade_applied("vid1", AudioQualityTier::High, AudioQuality::MonochromeLossless);
        assert!(up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));

        // Confirmed lossless upgrade locks the 10m verdict until settings change.
        up.confirm_upgrade_applied("vid1", AudioQualityTier::Lossless, AudioQuality::MonochromeLossless);
        assert!(!up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));

        up.on_settings_changed();
        assert!(up.should_probe_upgrade("vid1", &yt, AudioQuality::MonochromeLossless));
    }

    #[test]
    fn failed_scan_uses_30s_ttl_and_fresh_attempt_clears_lockouts() {
        let up = QualityUpgrade::new();
        let yt = dummy_stream(AudioQualityTier::Standard, SourceKind::YouTube);

        assert!(up.begin_probe("vid2"));
        up.finish_probe("vid2", None);
        assert!(!up.should_probe_upgrade("vid2", &yt, AudioQuality::MonochromeLossless));
        {
            let verdicts = up.scanned_verdicts.lock().unwrap();
            let entry = verdicts.iter().find(|(k, _, _)| k == "vid2").unwrap();
            assert_eq!(entry.2, FAILED_SCAN_RETRY_TTL);
        }

        // Fresh playback attempt clears failed scan verdict when no forced stream exists.
        up.prepare_fresh_playback_attempt("vid2");
        assert!(up.should_probe_upgrade("vid2", &yt, AudioQuality::MonochromeLossless));

        // Refused track stays skipped until ask_by_hand or prepare_fresh_playback_attempt.
        up.refuse("vid2");
        assert!(!up.should_probe_upgrade("vid2", &yt, AudioQuality::MonochromeLossless));
        up.ask_by_hand("vid2");
        assert!(up.should_probe_upgrade("vid2", &yt, AudioQuality::MonochromeLossless));
    }

    #[test]
    fn clear_unapplied_upgrade_and_forget_remove_entries() {
        let up = QualityUpgrade::new();
        let mut flac = dummy_stream(AudioQualityTier::Lossless, SourceKind::Monochrome);
        flac.url = "stream://flac-1".to_owned();

        up.finish_probe("vid3", Some(flac));
        up.confirm_upgrade_applied("vid3", AudioQualityTier::Lossless, AudioQuality::MonochromeLossless);
        assert!(up.forced_stream("vid3").is_some());
        assert!(up.has_recent_verdict("vid3"));

        // Wrong URL leaves forced entry intact.
        up.clear_unapplied_upgrade("vid3", "stream://other");
        assert!(up.forced_stream("vid3").is_some());

        // Matching URL clears forced entry and scan verdict.
        up.clear_unapplied_upgrade("vid3", "stream://flac-1");
        assert!(up.forced_stream("vid3").is_none());
        assert!(!up.has_recent_verdict("vid3"));

        up.refuse("vid4");
        up.ask_by_hand("vid4");
        up.forget("vid4");
        assert!(!up.has_recent_verdict("vid4"));
    }
}
