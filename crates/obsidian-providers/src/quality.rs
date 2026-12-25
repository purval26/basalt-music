use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::{AudioQualityTier, ResolvedStream, SourceKind};

const MAX_UPGRADE_CACHE: usize = 64;
const MAX_TRACKED_ID_CACHE: usize = 128;
const SCAN_CACHE_TTL: Duration = Duration::from_secs(10 * 60);
const FAILED_SCAN_RETRY_TTL: Duration = Duration::from_secs(30);
const ALTERNATIVE_URL_MAX_AGE: Duration = Duration::from_secs(15 * 60);

fn is_local_or_collection_id(media_id: &str) -> bool {
    let id = media_id.trim();
    if id.is_empty() {
        return true;
    }
    let lower = id.to_ascii_lowercase();
    if lower.starts_with("local:") || lower.starts_with("file:") || lower.starts_with("content:") {
        return true;
    }
    id.starts_with("VL")
        || id.starts_with("PL")
        || id.starts_with("OLAK")
        || id.starts_with("MPRE")
        || id.starts_with("UC")
}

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
    forced: Mutex<VecDeque<(String, ResolvedStream, Instant)>>,
    shelved: Mutex<VecDeque<(String, ResolvedStream, Instant)>>,
    scanned_verdicts: Mutex<VecDeque<(String, String, Instant, Duration)>>,
    source_fingerprint: Mutex<String>,
    in_flight: Mutex<HashSet<String>>,
    running_tasks: Mutex<HashMap<String, tokio::task::AbortHandle>>,
    auditioning: Mutex<HashSet<String>>,
    applying_tokens: Mutex<HashMap<String, u64>>,
    next_apply_token: AtomicU64,
    asked: Mutex<HashSet<String>>,
    refused: Mutex<HashSet<String>>,
    hand_asked: Mutex<HashSet<String>>,
    auto_retry_counts: Mutex<HashMap<String, u8>>,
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
            shelved: Mutex::new(VecDeque::with_capacity(MAX_UPGRADE_CACHE)),
            scanned_verdicts: Mutex::new(VecDeque::with_capacity(MAX_TRACKED_ID_CACHE)),
            source_fingerprint: Mutex::new(String::new()),
            in_flight: Mutex::new(HashSet::new()),
            running_tasks: Mutex::new(HashMap::new()),
            auditioning: Mutex::new(HashSet::new()),
            applying_tokens: Mutex::new(HashMap::new()),
            next_apply_token: AtomicU64::new(1),
            asked: Mutex::new(HashSet::new()),
            refused: Mutex::new(HashSet::new()),
            hand_asked: Mutex::new(HashSet::new()),
            auto_retry_counts: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_source_fingerprint(&self, fingerprint: impl Into<String>) {
        if let Ok(mut fp) = self.source_fingerprint.lock() {
            *fp = fingerprint.into();
        }
    }

    fn current_fingerprint(&self) -> String {
        self.source_fingerprint
            .lock()
            .map(|fp| fp.clone())
            .unwrap_or_default()
    }

    pub fn on_settings_changed(&self) {
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            v.clear();
        }
        if let Ok(mut a) = self.asked.lock() {
            a.clear();
        }
        if let Ok(mut r) = self.refused.lock() {
            r.clear();
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.clear();
        }
        if let Ok(mut c) = self.auto_retry_counts.lock() {
            c.clear();
        }
    }

    pub fn trim_memory(&self) {
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            v.clear();
        }
        if let Ok(mut a) = self.asked.lock() {
            if a.len() > MAX_TRACKED_ID_CACHE {
                a.clear();
            }
        }
        if let Ok(mut r) = self.refused.lock() {
            if r.len() > MAX_TRACKED_ID_CACHE {
                r.clear();
            }
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            if h.len() > MAX_TRACKED_ID_CACHE {
                h.clear();
            }
        }
    }

    pub fn begin_applying(&self, media_id: &str) -> u64 {
        let id = media_id.trim();
        if id.is_empty() {
            return 0;
        }
        let token = self.next_apply_token.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut tokens) = self.applying_tokens.lock() {
            tokens.insert(id.to_owned(), token);
        }
        token
    }

    pub fn end_applying(&self, media_id: &str, token: Option<u64>) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut tokens) = self.applying_tokens.lock() {
            match token {
                Some(t) if t > 0 => {
                    if tokens.get(id).copied() == Some(t) {
                        tokens.remove(id);
                    }
                }
                _ => {
                    tokens.remove(id);
                }
            }
        }
    }

    pub fn is_scanning_or_applying(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        let in_flight = self
            .in_flight
            .lock()
            .map(|s| s.contains(id))
            .unwrap_or(false);
        let applying = self
            .applying_tokens
            .lock()
            .map(|m| m.contains_key(id))
            .unwrap_or(false);
        in_flight || applying
    }

    pub fn begin_audition(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut a) = self.auditioning.lock() {
            a.insert(id.to_owned());
        }
    }

    pub fn end_audition(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut a) = self.auditioning.lock() {
            a.remove(id);
        }
    }

    pub fn is_auditioning(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        self.auditioning
            .lock()
            .map(|a| a.contains(id))
            .unwrap_or(false)
    }

    fn take_if_fresh(
        cache: &Mutex<VecDeque<(String, ResolvedStream, Instant)>>,
        id: &str,
    ) -> Option<ResolvedStream> {
        let mut guard = cache.lock().ok()?;
        let pos = guard.iter().position(|(k, _, _)| k == id)?;
        let entry = guard.remove(pos)?;
        if entry.2.elapsed() >= ALTERNATIVE_URL_MAX_AGE {
            return None;
        }
        let stream = entry.1.clone();
        guard.push_back(entry);
        Some(stream)
    }

    fn insert_bounded(
        cache: &Mutex<VecDeque<(String, ResolvedStream, Instant)>>,
        id: &str,
        stream: ResolvedStream,
    ) {
        if let Ok(mut guard) = cache.lock() {
            if let Some(pos) = guard.iter().position(|(k, _, _)| k == id) {
                guard.remove(pos);
            } else if guard.len() >= MAX_UPGRADE_CACHE {
                guard.pop_front();
            }
            guard.push_back((id.to_owned(), stream, Instant::now()));
        }
    }

    pub fn force(&self, media_id: &str, stream: ResolvedStream) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        Self::insert_bounded(&self.forced, id, stream);
    }

    pub fn shelve(&self, media_id: &str, stream: ResolvedStream) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        Self::insert_bounded(&self.shelved, id, stream);
        if let Ok(mut a) = self.asked.lock() {
            a.remove(id);
        }
    }

    pub fn shelved_for(&self, media_id: &str) -> Option<ResolvedStream> {
        let id = media_id.trim();
        if id.is_empty() {
            return None;
        }
        Self::take_if_fresh(&self.shelved, id)
    }

    pub fn unshelve(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut s) = self.shelved.lock() {
            if let Some(pos) = s.iter().position(|(k, _, _)| k == id) {
                s.remove(pos);
            }
        }
    }

    /// Promotes `stream` to `forced` and clears any pending `shelved` entry once opened directly.
    pub fn mark_served_directly(&self, media_id: &str, stream: ResolvedStream) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        self.force(id, stream);
        self.unshelve(id);
    }

    fn record_verdict(&self, id: &str, ttl: Duration) {
        let fp = self.current_fingerprint();
        if let Ok(mut verdicts) = self.scanned_verdicts.lock() {
            if let Some(pos) = verdicts.iter().position(|(k, _, _, _)| k == id) {
                verdicts.remove(pos);
            } else if verdicts.len() >= MAX_TRACKED_ID_CACHE {
                verdicts.pop_front();
            }
            verdicts.push_back((id.to_owned(), fp, Instant::now(), ttl));
        }
    }

    pub fn forced_stream(&self, media_id: &str) -> Option<ResolvedStream> {
        let id = media_id.trim();
        if id.is_empty() {
            return None;
        }
        Self::take_if_fresh(&self.forced, id).or_else(|| Self::take_if_fresh(&self.shelved, id))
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
        let fp = self.current_fingerprint();
        let Ok(mut guard) = self.scanned_verdicts.lock() else {
            return false;
        };
        if let Some(pos) = guard.iter().position(|(k, _, _, _)| k == id) {
            if guard[pos].1 == fp && guard[pos].2.elapsed() < guard[pos].3 {
                return true;
            }
            guard.remove(pos);
        }
        false
    }

    pub fn needs_lossless_follow_up(
        current: &ResolvedStream,
        target: AudioQuality,
        wants_dolby: bool,
    ) -> bool {
        if wants_dolby && !current.is_dolby_atmos {
            return true;
        }
        target.is_lossless() && !current.is_dolby_atmos && current.quality < AudioQualityTier::Lossless
    }

    pub fn should_probe_upgrade(
        &self,
        media_id: &str,
        current: &ResolvedStream,
        target: AudioQuality,
    ) -> bool {
        self.should_probe_upgrade_with_dolby(media_id, current, target, false)
    }

    pub fn should_probe_upgrade_with_dolby(
        &self,
        media_id: &str,
        current: &ResolvedStream,
        target: AudioQuality,
        wants_dolby: bool,
    ) -> bool {
        let id = media_id.trim();
        if is_local_or_collection_id(id) || (!target.is_lossless() && !wants_dolby) {
            return false;
        }
        if current.is_dolby_atmos {
            return false;
        }
        if !wants_dolby && current.quality >= target.max_tier() {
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
        if self
            .asked
            .lock()
            .map(|s| s.contains(id))
            .unwrap_or(false)
            && !self.is_hand_asked(id)
        {
            return false;
        }
        !self.has_recent_verdict(id)
    }

    /// Adopts an active track that opened without a pending lossless upgrade so
    /// the background upgrade pipeline can still search for lossless/Hi-Res/Atmos.
    pub fn adopt_unresolved(
        &self,
        media_id: &str,
        current: &ResolvedStream,
        target: AudioQuality,
        wants_dolby: bool,
    ) -> bool {
        let id = media_id.trim();
        if is_local_or_collection_id(id) {
            return false;
        }
        if current.is_dolby_atmos {
            if let Ok(mut a) = self.asked.lock() {
                a.insert(id.to_owned());
            }
            return false;
        }
        if !wants_dolby && crate::is_lossless_mime(&current.mime_type)
            || (!wants_dolby && current.quality >= AudioQualityTier::Lossless)
        {
            if let Ok(mut a) = self.asked.lock() {
                a.insert(id.to_owned());
            }
            return false;
        }
        self.should_probe_upgrade_with_dolby(id, current, target, wants_dolby)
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

    pub fn register_running_task(&self, media_id: &str, handle: tokio::task::AbortHandle) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut tasks) = self.running_tasks.lock() {
            if let Some(prev) = tasks.insert(id.to_owned(), handle) {
                prev.abort();
            }
        }
    }

    pub fn cancel_stale_searches(&self, keep_media_ids: &HashSet<String>) {
        let stale: Vec<(String, tokio::task::AbortHandle)> = {
            let Ok(mut tasks) = self.running_tasks.lock() else {
                return;
            };
            let keys: Vec<String> = tasks
                .keys()
                .filter(|id| !keep_media_ids.contains(*id))
                .cloned()
                .collect();
            keys.into_iter()
                .filter_map(|id| tasks.remove(&id).map(|h| (id, h)))
                .collect()
        };
        for (id, handle) in stale {
            handle.abort();
            if let Ok(mut s) = self.in_flight.lock() {
                s.remove(&id);
            }
            if let Ok(mut t) = self.applying_tokens.lock() {
                t.remove(&id);
            }
        }
    }

    pub fn finish_probe(&self, media_id: &str, upgraded: Option<ResolvedStream>) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut s) = self.in_flight.lock() {
            s.remove(id);
        }
        if let Ok(mut tasks) = self.running_tasks.lock() {
            tasks.remove(id);
        }
        match upgraded {
            Some(stream) => {
                self.force(id, stream.clone());
                self.shelve(id, stream);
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
        self.unshelve(id);
        self.clear_auto_retry(id);
        if let Ok(mut h) = self.hand_asked.lock() {
            h.remove(id);
        }
        let needs_lossless_follow_up = target.is_lossless() && tier < AudioQualityTier::Lossless;
        if needs_lossless_follow_up {
            return;
        }
        self.record_verdict(id, SCAN_CACHE_TTL);
        if tier == AudioQualityTier::HiResLossless {
            if let Ok(mut a) = self.asked.lock() {
                if a.len() >= MAX_TRACKED_ID_CACHE {
                    a.clear();
                }
                a.insert(id.to_owned());
            }
        }
    }

    /// Allows at most 1 automatic hot-swap retry per track before stopping.
    pub fn try_consume_auto_retry(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        if let Ok(mut counts) = self.auto_retry_counts.lock() {
            let entry = counts.entry(id.to_owned()).or_insert(0);
            if *entry < 1 {
                *entry += 1;
                return true;
            }
        }
        false
    }

    pub fn clear_auto_retry(&self, media_id: &str) {
        let id = media_id.trim();
        if id.is_empty() {
            return;
        }
        if let Ok(mut counts) = self.auto_retry_counts.lock() {
            counts.remove(id);
        }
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
        if let Ok(mut a) = self.asked.lock() {
            a.remove(id);
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        self.clear_auto_retry(id);
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _, _)| k == id) {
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
        if let Ok(mut a) = self.asked.lock() {
            a.remove(id);
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _, _)| k == id) {
                v.remove(pos);
            }
        }
    }

    pub fn is_hand_asked(&self, media_id: &str) -> bool {
        let id = media_id.trim();
        if id.is_empty() {
            return false;
        }
        self.hand_asked
            .lock()
            .map(|h| h.contains(id))
            .unwrap_or(false)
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
                .position(|(k, s, _)| k == id && s.url == stream_url)
            {
                forced.remove(pos);
                cleared = true;
            }
        }
        if let Ok(mut shelved) = self.shelved.lock() {
            if let Some(pos) = shelved
                .iter()
                .position(|(k, s, _)| k == id && s.url == stream_url)
            {
                shelved.remove(pos);
                cleared = true;
            }
        }
        if cleared {
            if let Ok(mut a) = self.asked.lock() {
                a.remove(id);
            }
            if let Ok(mut v) = self.scanned_verdicts.lock() {
                if let Some(pos) = v.iter().position(|(k, _, _, _)| k == id) {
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
        if let Ok(mut tasks) = self.running_tasks.lock() {
            if let Some(handle) = tasks.remove(id) {
                handle.abort();
            }
        }
        if let Ok(mut forced) = self.forced.lock() {
            if let Some(pos) = forced.iter().position(|(k, _, _)| k == id) {
                forced.remove(pos);
            }
        }
        if let Ok(mut shelved) = self.shelved.lock() {
            if let Some(pos) = shelved.iter().position(|(k, _, _)| k == id) {
                shelved.remove(pos);
            }
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            if let Some(pos) = v.iter().position(|(k, _, _, _)| k == id) {
                v.remove(pos);
            }
        }
        if let Ok(mut s) = self.in_flight.lock() {
            s.remove(id);
        }
        if let Ok(mut a) = self.auditioning.lock() {
            a.remove(id);
        }
        if let Ok(mut t) = self.applying_tokens.lock() {
            t.remove(id);
        }
        if let Ok(mut a) = self.asked.lock() {
            a.remove(id);
        }
        if let Ok(mut r) = self.refused.lock() {
            r.remove(id);
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.remove(id);
        }
        self.clear_auto_retry(id);
    }

    pub fn forget_last_session(&self) {
        if let Ok(mut tasks) = self.running_tasks.lock() {
            for (_, handle) in tasks.drain() {
                handle.abort();
            }
        }
        if let Ok(mut f) = self.forced.lock() {
            f.clear();
        }
        if let Ok(mut s) = self.shelved.lock() {
            s.clear();
        }
        if let Ok(mut v) = self.scanned_verdicts.lock() {
            v.clear();
        }
        if let Ok(mut i) = self.in_flight.lock() {
            i.clear();
        }
        if let Ok(mut a) = self.auditioning.lock() {
            a.clear();
        }
        if let Ok(mut t) = self.applying_tokens.lock() {
            t.clear();
        }
        if let Ok(mut a) = self.asked.lock() {
            a.clear();
        }
        if let Ok(mut r) = self.refused.lock() {
            r.clear();
        }
        if let Ok(mut h) = self.hand_asked.lock() {
            h.clear();
        }
        if let Ok(mut c) = self.auto_retry_counts.lock() {
            c.clear();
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
            let entry = verdicts.iter().find(|(k, _, _, _)| k == "vid2").unwrap();
            assert_eq!(entry.3, FAILED_SCAN_RETRY_TTL);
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

    #[test]
    fn shelve_unshelve_mark_served_directly_and_forced_fallback() {
        let up = QualityUpgrade::new();
        let mut flac = dummy_stream(AudioQualityTier::Lossless, SourceKind::Monochrome);
        flac.url = "stream://shelved-flac".to_owned();

        up.shelve("vid_s1", flac.clone());
        assert_eq!(
            up.shelved_for("vid_s1").map(|s| s.url),
            Some("stream://shelved-flac".to_owned())
        );
        // forced_stream falls back to shelved when forced has no entry
        assert_eq!(
            up.forced_stream("vid_s1").map(|s| s.url),
            Some("stream://shelved-flac".to_owned())
        );

        // mark_served_directly promotes to forced and clears shelved
        up.mark_served_directly("vid_s1", flac.clone());
        assert!(up.shelved_for("vid_s1").is_none());
        assert_eq!(
            up.forced_stream("vid_s1").map(|s| s.url),
            Some("stream://shelved-flac".to_owned())
        );

        up.shelve("vid_s2", flac);
        up.unshelve("vid_s2");
        assert!(up.shelved_for("vid_s2").is_none());
    }

    #[test]
    fn auditioning_applying_tokens_and_auto_retry_cap() {
        let up = QualityUpgrade::new();
        assert!(!up.is_auditioning("vid_a1"));
        up.begin_audition("vid_a1");
        assert!(up.is_auditioning("vid_a1"));
        up.end_audition("vid_a1");
        assert!(!up.is_auditioning("vid_a1"));

        let t1 = up.begin_applying("vid_a1");
        assert!(t1 > 0);
        assert!(up.is_scanning_or_applying("vid_a1"));
        let t2 = up.begin_applying("vid_a1");
        // Ending stale token t1 does not clear active token t2
        up.end_applying("vid_a1", Some(t1));
        assert!(up.is_scanning_or_applying("vid_a1"));
        up.end_applying("vid_a1", Some(t2));
        assert!(!up.is_scanning_or_applying("vid_a1"));

        // Auto-retry cap allows exactly 1 automatic retry per track
        assert!(up.try_consume_auto_retry("vid_a1"));
        assert!(!up.try_consume_auto_retry("vid_a1"));
        up.on_settings_changed();
        assert!(up.try_consume_auto_retry("vid_a1"));
    }

    #[test]
    fn adopt_unresolved_needs_lossless_follow_up_and_id_guards() {
        let up = QualityUpgrade::new();
        let yt = dummy_stream(AudioQualityTier::Standard, SourceKind::YouTube);
        let jio = dummy_stream(AudioQualityTier::High, SourceKind::JioSaavn);
        let mut atmos = dummy_stream(AudioQualityTier::Lossless, SourceKind::Addon);
        atmos.is_dolby_atmos = true;

        assert!(QualityUpgrade::needs_lossless_follow_up(&jio, AudioQuality::MonochromeLossless, false));
        assert!(!QualityUpgrade::needs_lossless_follow_up(&jio, AudioQuality::High, false));
        assert!(!QualityUpgrade::needs_lossless_follow_up(&atmos, AudioQuality::MonochromeLossless, true));

        // Local & collection IDs are rejected
        assert!(!up.should_probe_upgrade("local:123", &yt, AudioQuality::MonochromeLossless));
        assert!(!up.should_probe_upgrade("VLPL12345", &yt, AudioQuality::MonochromeLossless));
        assert!(!up.should_probe_upgrade("vid_atmos", &atmos, AudioQuality::MonochromeLossless));

        // adopt_unresolved adopts a lossy track once, rejects local/lossless
        assert!(!up.adopt_unresolved("local:99", &yt, AudioQuality::MonochromeLossless, false));
        let flac = dummy_stream(AudioQualityTier::Lossless, SourceKind::Monochrome);
        assert!(!up.adopt_unresolved("vid_lossless", &flac, AudioQuality::MonochromeLossless, false));
        assert!(up.adopt_unresolved("vid_adopt", &yt, AudioQuality::MonochromeLossless, false));
    }

    #[test]
    fn source_fingerprint_invalidates_recent_verdict() {
        let up = QualityUpgrade::new();
        up.set_source_fingerprint("addon1|Lossless|mono:true");
        up.confirm_upgrade_applied("vid_fp", AudioQualityTier::Lossless, AudioQuality::MonochromeLossless);
        assert!(up.has_recent_verdict("vid_fp"));

        // Changing fingerprint invalidates previous scan verdicts automatically
        up.set_source_fingerprint("addon1,addon2|MonochromeLossless|mono:true");
        assert!(!up.has_recent_verdict("vid_fp"));
    }
}
