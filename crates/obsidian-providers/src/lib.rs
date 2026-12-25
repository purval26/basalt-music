pub mod matcher;
pub mod remote_tester;
pub use remote_tester::{normalize_smb_target, normalize_webdav_url, test_addon_server, test_smb, test_webdav};
pub mod nerd_stats;
pub mod quality;
pub use quality::{AudioQuality, DownloadQuality, QualityUpgrade};
pub mod source_registry;
pub use source_registry::{
    SourceCapabilities, SourceConfig, SourceHealth, SourceRegistry, StreamRequest,
};
pub mod stream_container;
pub use stream_container::StreamContainer;
pub mod spotify;
pub use spotify::{
    extract_canvas_url_from_json, fetch_spotify_canvas_url, parse_spotify_embed_html,
    parse_spotify_target, parse_youtube_playlist_id, scrape_spotify, select_best_youtube_match,
    ImportReconciliation, ScrapedSpotifyResult, ScrapedTrack, SpotifyTarget, SpotifyTargetKind,
};
pub use nerd_stats::{
    codec_label, is_dolby_atmos_mime, is_known_lossy_mime, is_lossless_file_uri, is_lossless_mime,
    lossless_codec_from_extension, lossless_codec_from_uri, ClaimedStreamFormat, NerdStatsSnapshot,
    NerdStatsState,
};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;

pub type DiagnosticLogSink = fn(&str, &str, &str);

static DIAGNOSTIC_LOG_SINK: std::sync::OnceLock<DiagnosticLogSink> = std::sync::OnceLock::new();

pub fn set_diagnostic_log_sink(sink: DiagnosticLogSink) {
    let _ = DIAGNOSTIC_LOG_SINK.set(sink);
}

#[doc(hidden)]
pub fn __emit_diagnostic_log(args: std::fmt::Arguments<'_>) {
    if let Some(sink) = DIAGNOSTIC_LOG_SINK.get() {
        let msg = args.to_string();
        sink("", "providers", &msg);
    }
}

#[cfg(debug_assertions)]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        eprintln!("[obsidian-dev][providers] {}", format_args!($($arg)*));
        $crate::__emit_diagnostic_log(format_args!($($arg)*));
    }};
}
#[cfg(not(debug_assertions))]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        $crate::__emit_diagnostic_log(format_args!($($arg)*));
    }};
}

pub mod providers;
pub mod ranking;

pub const LOSSLESS_SIBLING_GRACE_MS: u64 = 2_000;
pub const PARTIAL_BEST_SIBLING_GRACE_MS: u64 = 3_500;
pub const UPGRADE_SOURCE_BUDGET_MS: u64 = 28_000;
pub const HOST_TRANSIENT_COOLDOWN_MS: u64 = 90_000;
pub const URL_FAILURE_COOLDOWN_MS: u64 = 300_000;

/// Shared pooled async HTTP client for all providers and stream probes.
pub fn shared_http_client() -> reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .pool_max_idle_per_host(12)
                .pool_idle_timeout(Duration::from_secs(120))
                .connect_timeout(Duration::from_secs(10))
                .read_timeout(Duration::from_secs(30))
                .build()
                .expect("valid shared HTTP client")
        })
        .clone()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SourceKind {
    Addon,
    Monochrome,
    JioSaavn,
    YouTube,
}

impl SourceKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Addon => "Addon",
            Self::Monochrome => "Native Lossless",
            Self::JioSaavn => "JioSaavn",
            Self::YouTube => "YouTube Music",
        }
    }

    pub fn detail(self) -> &'static str {
        match self {
            Self::Addon => "An addon server you host or were given a link to. Searched and streamed over plain HTTP.",
            Self::Monochrome => "Native Hi-Res & Lossless FLAC streams with automatic best-available fallback.",
            Self::JioSaavn => "Optional JioSaavn streams up to 320kbps AAC/MP4. Catalogue matching can select the wrong song.",
            Self::YouTube => "The full catalogue, at Opus up to about 171 kbps.",
        }
    }

    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Self::Addon => &["FLAC", "Lossless", "Hi-Res"],
            Self::Monochrome => &["Hi-Res", "FLAC", "Atmos"],
            Self::JioSaavn => &["High Quality", "320kbps"],
            Self::YouTube => &["Lossy", "Full catalogue"],
        }
    }

    pub fn needs_server(self) -> bool {
        matches!(self, Self::Addon)
    }

    pub fn can_serve_lossless(self) -> bool {
        matches!(self, Self::Addon | Self::Monochrome)
    }

    pub fn rank(self) -> u8 {
        match self {
            Self::Addon => 0,
            Self::Monochrome => 1,
            Self::JioSaavn => 2,
            Self::YouTube => 3,
        }
    }

    pub fn is_user_added(self) -> bool {
        self.rank() == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
#[serde(rename_all = "snake_case")]
pub enum AudioQualityTier {
    Standard = 1,
    High = 2,
    Lossless = 3,
    HiResLossless = 4,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct TrackCandidate {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub artist: String,
    #[serde(default)]
    pub album: String,
    #[serde(default)]
    pub duration_ms: u64,
    pub source_kind: SourceKind,
    #[serde(default)]
    pub provider_id: String,
    #[serde(default)]
    pub video_id: Option<String>,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub views: u64,
    #[serde(default)]
    pub recency_score: f32,
    #[serde(default)]
    pub item_type: Option<String>,
    #[serde(default)]
    pub album_id: Option<String>,
    #[serde(default)]
    pub artist_id: Option<String>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub is_lossless: bool,
    #[serde(default)]
    pub is_dolby_atmos: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub results: Vec<TrackCandidate>,
    #[serde(default)]
    pub top_match: Option<TrackCandidate>,
    pub continuation_token: Option<String>,
    pub spell_correction: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchSuggestionsData {
    pub queries: Vec<String>,
    pub entities: Vec<TrackCandidate>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodGenre {
    pub title: String,
    #[serde(default)]
    pub curated_title: String,
    pub browse_id: String,
    pub params: Option<String>,
    pub stripe_color: Option<u64>,
    #[serde(default)]
    pub gradient_colors: [u32; 2],
    pub thumbnail_url: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MoodGenreSection {
    pub title: String,
    pub items: Vec<MoodGenre>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HomeChip {
    pub title: String,
    pub params: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHomeSection {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub items: Vec<TrackCandidate>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteHomePage {
    pub chips: Vec<HomeChip>,
    pub sections: Vec<RemoteHomeSection>,
    pub continuation_token: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseEntityDetail {
    pub browse_id: String,
    pub item_type: String,
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub thumbnail_url: Option<String>,
    #[serde(default)]
    pub tracks: Vec<TrackCandidate>,
}

impl Default for TrackCandidate {
    fn default() -> Self {
        Self {
            id: String::new(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            duration_ms: 0,
            source_kind: SourceKind::YouTube,
            provider_id: String::new(),
            video_id: None,
            thumbnail_url: None,
            views: 0,
            recency_score: 0.0,
            item_type: None,
            album_id: None,
            artist_id: None,
            isrc: None,
            is_lossless: false,
            is_dolby_atmos: false,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ResolvedStream {
    pub candidate: TrackCandidate,
    pub source_kind: SourceKind,
    pub quality: AudioQualityTier,
    pub url: String,
    #[serde(default)]
    pub mime_type: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: u32,
    #[serde(default)]
    pub sample_rate_hz: Option<u32>,
    #[serde(default)]
    pub bit_depth: Option<u16>,
    #[serde(default)]
    pub channels: Option<u16>,
    #[serde(default)]
    pub is_dolby_atmos: bool,
    #[serde(default)]
    pub duration_sec: Option<u64>,
    #[serde(default)]
    pub below_request: bool,
    #[serde(default)]
    pub headers: HashMap<String, String>,
}

impl Default for ResolvedStream {
    fn default() -> Self {
        Self {
            candidate: TrackCandidate::default(),
            source_kind: SourceKind::YouTube,
            quality: AudioQualityTier::Standard,
            url: String::new(),
            mime_type: String::new(),
            codec: String::new(),
            bitrate: 0,
            sample_rate_hz: None,
            bit_depth: None,
            channels: None,
            is_dolby_atmos: false,
            duration_sec: None,
            below_request: false,
            headers: HashMap::new(),
        }
    }
}

impl ResolvedStream {
    pub fn claimed_format(&self) -> ClaimedStreamFormat {
        let kbps = (self.bitrate > 0).then_some(self.bitrate / 1000);
        let is_atmos = self.is_dolby_atmos
            || is_dolby_atmos_mime(&self.mime_type)
            || is_dolby_atmos_mime(&self.codec);
        let is_lossless = !is_atmos
            && (matches!(
                self.quality,
                AudioQualityTier::Lossless | AudioQualityTier::HiResLossless
            ) || is_lossless_mime(&self.mime_type)
                || is_lossless_mime(&self.codec));
        ClaimedStreamFormat {
            codec: (!self.codec.is_empty()).then(|| self.codec.clone()),
            kbps,
            sample_rate_hz: self.sample_rate_hz,
            channels: self.channels,
            bit_depth: self.bit_depth,
            is_lossless,
            is_dolby_atmos: is_atmos,
        }
    }

    pub fn effective_duration_sec(&self) -> Option<u64> {
        self.duration_sec
            .filter(|&s| s > 0)
            .or_else(|| (self.candidate.duration_ms > 0).then_some(self.candidate.duration_ms / 1000))
    }
}

/// Classifies a stream format into an `AudioQualityTier`.
/// Mirrors `SourceResolver.qualityTierOf` in Android.
pub fn quality_tier_of(format: &ClaimedStreamFormat) -> AudioQualityTier {
    let codec = format.codec.as_deref().unwrap_or("");
    if format.is_lossless || is_lossless_mime(codec) {
        let depth = format.bit_depth.unwrap_or(16);
        let rate = format.sample_rate_hz.unwrap_or(44_100);
        if depth > 16 || rate > 48_000 {
            AudioQualityTier::HiResLossless
        } else {
            AudioQualityTier::Lossless
        }
    } else {
        let kbps = format.kbps.unwrap_or(160);
        if kbps >= 256 {
            AudioQualityTier::High
        } else {
            AudioQualityTier::Standard
        }
    }
}

/// Monotonic quality comparison with Dolby Atmos, Hi-Res bit-depth/sample-rate,
/// and High +64 kbps tie-breakers. Mirrors `SourceResolver.isBetterQuality`.
pub fn is_better_quality(
    candidate: &ClaimedStreamFormat,
    current: Option<&ClaimedStreamFormat>,
    wants_dolby: bool,
    wants_lossless: bool,
) -> bool {
    let Some(curr) = current else {
        return wants_lossless || (wants_dolby && candidate.is_dolby_atmos);
    };
    if !wants_dolby && candidate.is_dolby_atmos && !curr.is_dolby_atmos {
        return false;
    }
    if wants_dolby {
        if candidate.is_dolby_atmos && !curr.is_dolby_atmos {
            return true;
        }
        if curr.is_dolby_atmos && !candidate.is_dolby_atmos {
            return false;
        }
        if candidate.is_dolby_atmos && curr.is_dolby_atmos {
            return candidate.kbps.unwrap_or(448) > curr.kbps.unwrap_or(448);
        }
    }
    if !wants_lossless {
        return false;
    }
    let cand_tier = quality_tier_of(candidate);
    let curr_tier = quality_tier_of(curr);
    if cand_tier < curr_tier {
        return false;
    }
    if cand_tier > curr_tier {
        return true;
    }
    match cand_tier {
        AudioQualityTier::HiResLossless => {
            let cand_bits = candidate.bit_depth.unwrap_or(24);
            let curr_bits = curr.bit_depth.unwrap_or(24);
            let cand_rate = candidate.sample_rate_hz.unwrap_or(48_000);
            let curr_rate = curr.sample_rate_hz.unwrap_or(48_000);
            (cand_bits > curr_bits && cand_rate >= curr_rate)
                || (cand_rate > curr_rate && cand_bits >= curr_bits)
        }
        AudioQualityTier::Lossless => false,
        AudioQualityTier::High => {
            candidate.kbps.unwrap_or(256) >= curr.kbps.unwrap_or(256).saturating_add(64)
        }
        AudioQualityTier::Standard => false,
    }
}

/// Returns whether `kind` can possibly beat `playing_tier` under the user's preferences.
/// Mirrors `SourceResolver.isSourceCapableOfBeating`.
pub fn is_source_capable_of_beating(
    kind: SourceKind,
    playing_tier: AudioQualityTier,
    wants_dolby: bool,
    wants_lossless: bool,
) -> bool {
    match kind {
        SourceKind::YouTube => false,
        SourceKind::Addon if wants_dolby => true,
        _ if !wants_lossless => false,
        SourceKind::JioSaavn if playing_tier >= AudioQualityTier::High => false,
        _ => true,
    }
}

/// Returns whether hot-swapping from `playing` to `candidate` is a genuine quality upgrade.
/// Mirrors `SourceResolver.worthSwapping`.
pub fn worth_swapping(
    candidate: &ResolvedStream,
    playing: &ResolvedStream,
    wants_dolby: bool,
    wants_lossless: bool,
) -> bool {
    is_better_quality(
        &candidate.claimed_format(),
        Some(&playing.claimed_format()),
        wants_dolby,
        wants_lossless,
    )
}

/// Guard against hot-swapping to a different cut/recording of the same title.
/// Mirrors `SourceResolver.sameRecordingAs` (±4 second tolerance).
pub fn same_recording_as(candidate_sec: Option<u64>, expected_sec: Option<u64>) -> bool {
    match (candidate_sec.filter(|&s| s > 0), expected_sec.filter(|&s| s > 0)) {
        (Some(c), Some(e)) => c.abs_diff(e) <= 4,
        _ => true,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AddonAuth {
    Basic {
        username: String,
        password: String,
    },
    Bearer {
        token: String,
    },
    Subsonic {
        username: String,
        #[serde(default)]
        password: Option<String>,
        #[serde(default)]
        token: Option<String>,
        #[serde(default)]
        salt: Option<String>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ProviderConfig {
    pub enable_jiosaavn: bool,
    pub enable_monochrome: bool,
    pub enable_youtube: bool,
    pub addon_url: Option<String>,
    #[serde(default)]
    pub addon_auth: Option<AddonAuth>,
    pub monochrome_session: Option<String>,
    #[serde(default)]
    pub addons: Vec<SourceConfig>,
}
impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            enable_jiosaavn: false,
            enable_monochrome: true,
            enable_youtube: true,
            addon_url: None,
            addon_auth: None,
            monochrome_session: None,
            addons: Vec::new(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProviderError {
    #[error("network error: {0}")]
    Network(String),
    #[error("provider response error: {0}")]
    Response(String),
    #[error("provider unavailable: {0}")]
    Unavailable(String),
}
impl From<reqwest::Error> for ProviderError {
    fn from(e: reqwest::Error) -> Self {
        Self::Network(e.to_string())
    }
}

#[async_trait]
pub trait MusicProvider: Send + Sync {
    fn kind(&self) -> SourceKind;
    fn config_id(&self) -> &str {
        match self.kind() {
            SourceKind::Addon => "addon",
            SourceKind::Monochrome => "monochrome",
            SourceKind::JioSaavn => "jiosaavn",
            SourceKind::YouTube => "youtube",
        }
    }
    fn display_name(&self) -> &str {
        self.kind().label()
    }
    async fn health(&self) -> SourceHealth {
        SourceHealth::Ok {
            detail: Some(self.kind().label().to_owned()),
        }
    }
    async fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, ProviderError>;
    async fn search_page(
        &self,
        query: &str,
        _filter_params: Option<&str>,
        continuation: Option<&str>,
    ) -> Result<SearchPage, ProviderError> {
        if continuation.is_some() {
            return Ok(SearchPage::default());
        }
        Ok(SearchPage {
            results: self.search(query).await?,
            ..SearchPage::default()
        })
    }
    async fn suggestions(&self, _query: &str) -> Result<Vec<String>, ProviderError> {
        Ok(Vec::new())
    }
    async fn search_suggestions_data(
        &self,
        query: &str,
    ) -> Result<SearchSuggestionsData, ProviderError> {
        Ok(SearchSuggestionsData {
            queries: self.suggestions(query).await?,
            entities: Vec::new(),
        })
    }
    async fn get_mood_and_genres(&self) -> Result<Vec<MoodGenreSection>, ProviderError> {
        Ok(Vec::new())
    }
    async fn get_mood_genre_artwork(
        &self,
        _browse_id: &str,
        _params: Option<&str>,
    ) -> Result<Option<String>, ProviderError> {
        Ok(None)
    }
    async fn get_home_page(
        &self,
        _params: Option<&str>,
        _continuation: Option<&str>,
    ) -> Result<RemoteHomePage, ProviderError> {
        Ok(RemoteHomePage::default())
    }
    async fn get_user_playlists(&self) -> Result<Vec<TrackCandidate>, ProviderError> {
        Ok(Vec::new())
    }
    async fn browse_category(
        &self,
        browse_id: &str,
        _params: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        self.browse_entity(browse_id, Some("playlist")).await
    }
    async fn browse_entity(
        &self,
        _browse_id: &str,
        _item_type: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        Err(ProviderError::Unavailable(
            "Browse details not supported by this provider".into(),
        ))
    }
    async fn get_radio_tracks(
        &self,
        _video_id: &str,
        _continuation_token: Option<&str>,
    ) -> Result<SearchPage, ProviderError> {
        Ok(SearchPage::default())
    }
    async fn resolve(
        &self,
        candidate: &TrackCandidate,
    ) -> Result<Option<ResolvedStream>, ProviderError>;
}

#[derive(Default)]
pub struct GlobalBotBreaker {
    failures: Mutex<VecDeque<(Instant, String)>>,
    until: Mutex<Option<Instant>>,
    half_open_probe: Mutex<bool>,
    epoch: Mutex<u32>,
}
impl GlobalBotBreaker {
    pub async fn allow(&self) -> bool {
        let mut probe = self.half_open_probe.lock().await;
        if *probe {
            return false;
        }
        let mut until = self.until.lock().await;
        match *until {
            None => true,
            Some(deadline) if Instant::now() < deadline => false,
            Some(_) => {
                // Cooldown elapsed: allow a single HALF_OPEN probe request.
                *probe = true;
                *until = None;
                true
            }
        }
    }
    pub async fn record_success(&self) {
        *self.half_open_probe.lock().await = false;
        *self.until.lock().await = None;
        *self.epoch.lock().await = 0;
        self.failures.lock().await.clear();
    }
    pub async fn record_failure(&self, video_id: &str) {
        let now = Instant::now();
        let was_half_open = {
            let mut probe = self.half_open_probe.lock().await;
            let was = *probe;
            *probe = false;
            was
        };
        let mut failures = self.failures.lock().await;
        while failures
            .front()
            .is_some_and(|(at, _)| now.duration_since(*at) > Duration::from_secs(300))
        {
            failures.pop_front();
        }
        if !was_half_open {
            if failures.iter().any(|(_, id)| id == video_id) {
                return;
            }
            failures.push_back((now, video_id.to_owned()));
        }
        if was_half_open || failures.len() >= 2 {
            let mut epoch = self.epoch.lock().await;
            let backoff = [30, 120, 600][(*epoch as usize).min(2)];
            *epoch += 1;
            *self.until.lock().await = Some(now + Duration::from_secs(backoff));
            crate::dev_log!(
                "YouTube breaker opened: backoff_seconds={backoff} epoch={}",
                *epoch
            );
            failures.clear();
        }
    }
    pub async fn remaining_ms(&self) -> u64 {
        self.until
            .lock()
            .await
            .map(|until| until.saturating_duration_since(Instant::now()).as_millis() as u64)
            .unwrap_or(0)
    }
}

const MAX_COOLDOWN_ENTRIES: usize = 64;
const PROBE_CONNECT_TIMEOUT_SECS: u64 = 4;
const PROBE_READ_TIMEOUT_SECS: u64 = 5;
const PROBE_AUTH_BOUNDARY_BYTES: u64 = 1024 * 1024;
const PROBE_READ_BYTES: u64 = 16 * 1024;

pub fn is_first_party_youtube_host(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    const YT_ROOTS: [&str; 4] = [
        concat!("google", "video.com"),
        concat!("you", "tube.com"),
        concat!("you", "tu.be"),
        concat!("google", "apis.com"),
    ];
    YT_ROOTS
        .iter()
        .any(|root| h == *root || h.ends_with(&format!(".{root}")))
}

fn lru_insert_cooldown(map: &mut VecDeque<(String, Instant)>, key: String, until: Instant) {
    if let Some(pos) = map.iter().position(|(k, _)| k == &key) {
        map.remove(pos);
    } else if map.len() >= MAX_COOLDOWN_ENTRIES {
        map.pop_front();
    }
    map.push_back((key, until));
}

fn lru_is_blocked(map: &mut VecDeque<(String, Instant)>, key: &str) -> bool {
    let Some(pos) = map.iter().position(|(k, _)| k == key) else {
        return false;
    };
    if map[pos].1 > Instant::now() {
        true
    } else {
        map.remove(pos);
        false
    }
}

#[derive(Default)]
pub struct Cooldowns {
    hosts: Mutex<VecDeque<(String, Instant)>>,
    urls: Mutex<VecDeque<(String, Instant)>>,
}
impl Cooldowns {
    pub async fn record_http(&self, url: &str, status: u16) {
        let Ok(parsed) = Url::parse(url) else {
            return;
        };
        let Some(host) = parsed.host_str().map(|h| h.to_ascii_lowercase()) else {
            return;
        };
        if is_first_party_youtube_host(&host) {
            return;
        }
        if matches!(status, 429 | 502 | 503 | 504) {
            let mut guard = self.hosts.lock().await;
            lru_insert_cooldown(
                &mut guard,
                host,
                Instant::now() + Duration::from_millis(HOST_TRANSIENT_COOLDOWN_MS),
            );
        }
    }

    pub async fn host_blocked(&self, url: &str) -> bool {
        let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        else {
            return false;
        };
        if is_first_party_youtube_host(&host) {
            return false;
        }
        let mut guard = self.hosts.lock().await;
        lru_is_blocked(&mut guard, &host)
    }

    pub async fn record_url_failure(&self, url: &str) {
        if let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        {
            if is_first_party_youtube_host(&host) {
                return;
            }
        }
        let mut guard = self.urls.lock().await;
        lru_insert_cooldown(
            &mut guard,
            url.to_owned(),
            Instant::now() + Duration::from_millis(URL_FAILURE_COOLDOWN_MS),
        );
    }

    pub async fn url_blocked(&self, url: &str) -> bool {
        if let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
        {
            if is_first_party_youtube_host(&host) {
                return false;
            }
        }
        let mut guard = self.urls.lock().await;
        lru_is_blocked(&mut guard, url)
    }

    /// Clears host and URL cooldowns matching `host` (exact or subdomain).
    /// Mirrors `SourceResolver.kt:clearHostCooldown`.
    pub async fn clear_host_cooldown(&self, host: &str) {
        let target = host.trim().to_ascii_lowercase();
        if target.is_empty() {
            return;
        }
        let suffix = format!(".{target}");
        {
            let mut hosts = self.hosts.lock().await;
            hosts.retain(|(h, _)| h != &target && !h.ends_with(&suffix));
        }
        {
            let mut urls = self.urls.lock().await;
            urls.retain(|(u, _)| {
                let url_host = Url::parse(u)
                    .ok()
                    .and_then(|p| p.host_str().map(|h| h.to_ascii_lowercase()));
                match url_host {
                    Some(h) => h != target && !h.ends_with(&suffix),
                    None => true,
                }
            });
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProbeVerdict {
    Ok,
    Refused(u16),
    Unreachable(String),
}

#[derive(Clone)]
pub struct StreamHealthProber {
    client: reqwest::Client,
}
impl Default for StreamHealthProber {
    fn default() -> Self {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(PROBE_CONNECT_TIMEOUT_SECS))
            .read_timeout(Duration::from_secs(PROBE_READ_TIMEOUT_SECS))
            .timeout(Duration::from_secs(PROBE_READ_TIMEOUT_SECS))
            .build()
            .unwrap_or_else(|_| shared_http_client());
        Self { client }
    }
}
impl StreamHealthProber {
    pub fn build_probe_range_header(url: &str) -> String {
        let clen = Url::parse(url).ok().and_then(|parsed| {
            parsed
                .query_pairs()
                .find(|(k, _)| k == "clen")
                .and_then(|(_, v)| v.parse::<u64>().ok())
        });
        let start = match clen {
            Some(len) if len > PROBE_AUTH_BOUNDARY_BYTES + PROBE_READ_BYTES => {
                PROBE_AUTH_BOUNDARY_BYTES
            }
            _ => 0,
        };
        let end = match clen {
            Some(len) if len > start => (start + PROBE_READ_BYTES).min(len).saturating_sub(1),
            _ => start + PROBE_READ_BYTES - 1,
        };
        format!("bytes={start}-{end}")
    }

    pub fn is_valid_audio_content_type(content_type: &str, allow_video_mime: bool) -> bool {
        let ct = content_type.trim().to_ascii_lowercase();
        if ct.is_empty() {
            return true;
        }
        ct.starts_with("audio/")
            || ct.contains("octet-stream")
            || (allow_video_mime && ct.starts_with("video/"))
    }

    pub fn merge_headers_for_probe(
        url: &str,
        explicit_headers: &HashMap<String, String>,
    ) -> HashMap<String, String> {
        let mut merged = providers::youtube::client_headers_for_stream_url(url);
        for (k, v) in explicit_headers {
            if let Some(existing_key) = merged
                .keys()
                .find(|ek| ek.eq_ignore_ascii_case(k))
                .cloned()
            {
                if existing_key != *k {
                    merged.remove(&existing_key);
                }
            }
            merged.insert(k.clone(), v.clone());
        }
        merged
    }

    pub async fn probe_verdict(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        cooldowns: Option<&Cooldowns>,
    ) -> ProbeVerdict {
        let Ok(parsed) = Url::parse(url) else {
            return ProbeVerdict::Refused(0);
        };
        if !matches!(parsed.scheme(), "http" | "https") {
            return ProbeVerdict::Ok;
        }

        let effective_headers = Self::merge_headers_for_probe(url, headers);
        let range_header = Self::build_probe_range_header(url);
        let mut request = self
            .client
            .get(url)
            .header(reqwest::header::RANGE, range_header);
        for (name, value) in &effective_headers {
            request = request.header(name, value);
        }

        let mut response = match request.send().await {
            Ok(resp) => resp,
            Err(err) => {
                crate::dev_log!("stream probe unreachable: {err}");
                return ProbeVerdict::Unreachable(err.to_string());
            }
        };
        let code = response.status().as_u16();
        if matches!(code, 401 | 403 | 404 | 410) {
            if let Some(cd) = cooldowns {
                cd.record_http(url, code).await;
            }
            crate::dev_log!("stream probe refused: status={code}");
            return ProbeVerdict::Refused(code);
        }
        if !(200..=299).contains(&code) && code != 416 {
            if let Some(cd) = cooldowns {
                cd.record_http(url, code).await;
            }
            crate::dev_log!("stream probe unreachable: status={code}");
            return ProbeVerdict::Unreachable(format!("stream probe returned HTTP {code}"));
        }

        if let Some(ct) = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
        {
            if !Self::is_valid_audio_content_type(ct, false) {
                crate::dev_log!("stream probe rejected non-audio content-type: {ct}");
                return ProbeVerdict::Refused(code);
            }
        }

        if code != 416 {
            if let Err(err) = response.chunk().await {
                crate::dev_log!("stream probe body read stalled: {err}");
                return ProbeVerdict::Unreachable(err.to_string());
            }
        }
        ProbeVerdict::Ok
    }

    pub async fn probe(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<(), ProviderError> {
        self.probe_with_cooldowns(url, headers, None).await
    }

    pub async fn probe_with_cooldowns(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
        cooldowns: Option<&Cooldowns>,
    ) -> Result<(), ProviderError> {
        match self.probe_verdict(url, headers, cooldowns).await {
            ProbeVerdict::Ok => Ok(()),
            ProbeVerdict::Refused(code) => Err(ProviderError::Response(format!(
                "stream probe refused (HTTP {code})"
            ))),
            ProbeVerdict::Unreachable(msg) => Err(ProviderError::Network(msg)),
        }
    }
}

pub(crate) fn fold_match_text(input: &str) -> String {
    matcher::normalize_text(input)
}

fn source_rank(kind: SourceKind) -> u8 {
    match kind {
        SourceKind::Addon => 0,
        SourceKind::Monochrome => 1,
        SourceKind::JioSaavn => 2,
        SourceKind::YouTube => 3,
    }
}

const MAX_STREAM_URL_CACHE: usize = 48;
const STREAM_CACHE_TTL: Duration = Duration::from_secs(15 * 60);

struct CachedStream {
    stream: ResolvedStream,
    cached_at: Instant,
}

fn candidate_cache_key(candidate: &TrackCandidate) -> String {
    if let Some(vid) = candidate.video_id.as_deref().filter(|s| !s.is_empty()) {
        return vid.to_owned();
    }
    if !candidate.provider_id.is_empty() {
        return candidate.provider_id.clone();
    }
    candidate.id.clone()
}

pub const PLAYBACK_SOURCE_BUDGET_MS: u64 = 10_000;

fn is_stream_preferable(
    candidate: &ResolvedStream,
    current: &ResolvedStream,
    wants_dolby: bool,
    wants_lossless: bool,
    max_tier: AudioQualityTier,
) -> bool {
    let cur_over = current.quality > max_tier;
    let new_over = candidate.quality > max_tier;
    match (cur_over, new_over) {
        (true, false) => true,
        (false, true) => false,
        (false, false) => {
            is_better_quality(
                &candidate.claimed_format(),
                Some(&current.claimed_format()),
                wants_dolby,
                wants_lossless,
            ) || candidate.quality > current.quality
        }
        (true, true) => candidate.quality < current.quality,
    }
}

/// Races `count` stream-resolution probes concurrently with per-probe budget,
/// early cancellation when the top target tier is reached, and bounded sibling
/// grace windows (`LOSSLESS_SIBLING_GRACE_MS` / `PARTIAL_BEST_SIBLING_GRACE_MS`).
/// Mirrors `SourceResolver.kt:resolveCandidateBatch` & `resolveBestUpgradeStream`.
pub async fn race_stream_candidates<F, Fut>(
    count: usize,
    wants_dolby: bool,
    wants_lossless: bool,
    max_tier: AudioQualityTier,
    sibling_grace_after_lossless_ms: u64,
    sibling_grace_after_any_match_ms: u64,
    per_candidate_budget_ms: u64,
    probe: F,
) -> Option<ResolvedStream>
where
    F: Fn(usize) -> Fut,
    Fut: std::future::Future<Output = Option<ResolvedStream>>,
{
    use futures_util::stream::{FuturesUnordered, StreamExt};

    if count == 0 {
        return None;
    }
    let budget = Duration::from_millis(per_candidate_budget_ms.max(1));
    let mut futs = FuturesUnordered::new();
    for idx in 0..count {
        let fut = probe(idx);
        futs.push(async move {
            let res = tokio::time::timeout(budget, fut).await.ok().flatten();
            (idx, res)
        });
    }

    let mut best_idx = usize::MAX;
    let mut best_stream: Option<ResolvedStream> = None;
    let mut grace_deadline: Option<Instant> = None;

    while !futs.is_empty() {
        let next_item = match grace_deadline {
            None => futs.next().await,
            Some(deadline) => {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    break;
                }
                match tokio::time::timeout(remaining, futs.next()).await {
                    Ok(item) => item,
                    Err(_) => break,
                }
            }
        };
        let Some((idx, stream_opt)) = next_item else {
            break;
        };
        let Some(stream) = stream_opt else {
            continue;
        };

        let should_take = match best_stream.as_ref() {
            None => true,
            Some(current) => {
                let strictly_better = is_stream_preferable(
                    &stream,
                    current,
                    wants_dolby,
                    wants_lossless,
                    max_tier,
                );
                let current_strictly_better = !strictly_better
                    && is_stream_preferable(
                        current,
                        &stream,
                        wants_dolby,
                        wants_lossless,
                        max_tier,
                    );
                strictly_better || (!current_strictly_better && idx < best_idx)
            }
        };
        if should_take {
            best_idx = idx;
            best_stream = Some(stream);
        }

        let Some(top) = best_stream.as_ref() else {
            continue;
        };
        let top_tier = quality_tier_of(&top.claimed_format()).max(top.quality);
        let reached_top_tier = (!wants_lossless && !wants_dolby)
            || (wants_dolby && top.is_dolby_atmos)
            || (!wants_dolby && top_tier >= max_tier);
        if reached_top_tier {
            break;
        }

        let grace_ms = if !wants_dolby && top_tier == AudioQualityTier::Lossless {
            sibling_grace_after_lossless_ms
        } else {
            sibling_grace_after_any_match_ms
        };
        let candidate_deadline = Instant::now() + Duration::from_millis(grace_ms);
        grace_deadline = Some(match grace_deadline {
            Some(existing) => existing.min(candidate_deadline),
            None => candidate_deadline,
        });
    }

    best_stream
}

pub struct SourceResolver {
    providers: Vec<Arc<dyn MusicProvider>>,
    pub breaker: Arc<GlobalBotBreaker>,
    pub prober: StreamHealthProber,
    pub cooldowns: Arc<Cooldowns>,
    stream_cache: tokio::sync::RwLock<HashMap<String, CachedStream>>,
    in_flight_prewarms: tokio::sync::Mutex<std::collections::HashSet<String>>,
    monochrome_session_required: std::sync::atomic::AtomicBool,
}
const FILTER_SONGS: &str = "EgWKAQIIAWoKEAkQChAFEAMQBA==";
const FILTER_VIDEOS: &str = "EgWKAQIQAWoKEAkQChAFEAMQBA==";
const FILTER_ALBUMS: &str = "EgWKAQIYAWoKEAkQChAFEAMQBA==";
const FILTER_ARTISTS: &str = "EgWKAQIgAWoKEAkQChAFEAMQBA==";
const FILTER_PLAYLISTS: &str = "EgWKAQIoAWoKEAkQChAFEAMQBA==";

fn is_valid_yt_video_id(id: &str) -> bool {
    id.len() == 11 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn sanitize_candidate(mut item: TrackCandidate) -> TrackCandidate {
    let declared = item.item_type.as_deref().unwrap_or("song");
    let sanitized_type = if (declared == "song" || declared == "video")
        && !is_valid_yt_video_id(&item.provider_id)
    {
        let upper = item.provider_id.to_ascii_uppercase();
        if upper.starts_with("UC") || upper.starts_with("FE") {
            "artist"
        } else if upper.starts_with("MPRE") || upper.starts_with("OLAK5UY_") {
            "album"
        } else if upper.starts_with("VL")
            || upper.starts_with("PL")
            || upper.starts_with("RD")
            || upper.starts_with("UU")
        {
            "playlist"
        } else {
            "unknown"
        }
    } else {
        declared
    };
    item.item_type = Some(sanitized_type.into());
    item
}

fn is_playable_type(item: &TrackCandidate) -> bool {
    matches!(item.item_type.as_deref().unwrap_or("song"), "song" | "video")
}

fn dedupe_by_id(items: Vec<TrackCandidate>) -> Vec<TrackCandidate> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        let key = if !item.provider_id.is_empty() {
            item.provider_id.clone()
        } else {
            item.id.clone()
        };
        if seen.insert(key) {
            out.push(item);
        }
    }
    out
}

pub use matcher::extract_altered_versions;

pub fn has_altered_version_mismatch(query: &str, title: &str) -> bool {
    matcher::extract_altered_versions(query) != matcher::extract_altered_versions(title)
}

impl SourceResolver {
    pub fn new(providers: Vec<Arc<dyn MusicProvider>>) -> Self {
        Self::with_breaker(providers, Arc::new(GlobalBotBreaker::default()))
    }
    pub fn with_breaker(
        providers: Vec<Arc<dyn MusicProvider>>,
        breaker: Arc<GlobalBotBreaker>,
    ) -> Self {
        Self::with_state(providers, breaker, Arc::new(Cooldowns::default()))
    }
    pub fn with_state(
        providers: Vec<Arc<dyn MusicProvider>>,
        breaker: Arc<GlobalBotBreaker>,
        cooldowns: Arc<Cooldowns>,
    ) -> Self {
        Self {
            providers,
            breaker,
            prober: StreamHealthProber::default(),
            cooldowns,
            stream_cache: tokio::sync::RwLock::new(HashMap::new()),
            in_flight_prewarms: tokio::sync::Mutex::new(std::collections::HashSet::new()),
            monochrome_session_required: std::sync::atomic::AtomicBool::new(false),
        }
    }

    pub fn take_monochrome_session_required(&self) -> bool {
        self.monochrome_session_required
            .swap(false, std::sync::atomic::Ordering::AcqRel)
    }
    pub async fn search(&self, query: &str) -> Vec<TrackCandidate> {
        self.search_page(query, None, None).await.results
    }

    fn youtube_provider(&self) -> Option<&Arc<dyn MusicProvider>> {
        self.providers
            .iter()
            .find(|provider| provider.kind() == SourceKind::YouTube)
    }

    async fn fetch_broad_song_supplement(
        &self,
        provider: &Arc<dyn MusicProvider>,
        raw_query: &str,
        intent: &crate::ranking::QueryIntent,
        known_playlists: &[TrackCandidate],
        top_suggestion_query: Option<&str>,
    ) -> Vec<TrackCandidate> {
        let core_query = intent.core_query.as_str();
        let core_fut = async {
            if !core_query.is_empty() && !core_query.eq_ignore_ascii_case(raw_query) {
                provider
                    .search_page(core_query, Some(FILTER_SONGS), None)
                    .await
                    .map(|p| p.results)
                    .unwrap_or_default()
            } else {
                Vec::new()
            }
        };
        let sugg_fut = async {
            if let Some(sq) = top_suggestion_query {
                if !sq.is_empty()
                    && !sq.eq_ignore_ascii_case(raw_query)
                    && !sq.eq_ignore_ascii_case(core_query)
                {
                    return provider
                        .search_page(sq, Some(FILTER_SONGS), None)
                        .await
                        .map(|p| p.results)
                        .unwrap_or_default();
                }
            }
            Vec::new()
        };
        let videos_fut = async {
            provider
                .search_page(raw_query, Some(FILTER_VIDEOS), None)
                .await
                .map(|p| p.results)
                .unwrap_or_default()
        };
        let playlist_fut = async {
            if !(intent.wants_editorial_or_soundtrack || intent.prefer_latest) {
                return Vec::new();
            }
            let collections = if known_playlists.is_empty() {
                provider
                    .search_page(raw_query, Some(FILTER_PLAYLISTS), None)
                    .await
                    .map(|p| p.results)
                    .unwrap_or_default()
            } else {
                known_playlists.to_vec()
            };
            let targets: Vec<TrackCandidate> = collections
                .into_iter()
                .filter(|c| {
                    let u = c.provider_id.to_ascii_uppercase();
                    u.starts_with("VL")
                        || u.starts_with("PL")
                        || u.starts_with("MPRE")
                        || u.starts_with("OLAK")
                })
                .take(2)
                .collect();
            let futs = targets.into_iter().map(|col| async move {
                let id = col.provider_id.clone();
                let item_type = col.item_type.clone();
                match tokio::time::timeout(
                    std::time::Duration::from_millis(3500),
                    provider.browse_entity(&id, item_type.as_deref()),
                )
                .await
                {
                    Ok(Ok(detail)) => detail
                        .tracks
                        .into_iter()
                        .take(40)
                        .filter(|t| !t.provider_id.is_empty() && is_playable_type(t))
                        .collect(),
                    _ => Vec::new(),
                }
            });
            futures_util::future::join_all(futs)
                .await
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
        };

        let (core_songs, sugg_songs, videos, playlist_tracks) =
            tokio::join!(core_fut, sugg_fut, videos_fut, playlist_fut);
        let mut combined = Vec::with_capacity(
            sugg_songs.len() + core_songs.len() + playlist_tracks.len() + videos.len(),
        );
        combined.extend(sugg_songs);
        combined.extend(core_songs);
        combined.extend(playlist_tracks);
        combined.extend(videos);
        combined
    }

    async fn build_ranked_songs(
        &self,
        provider: &Arc<dyn MusicProvider>,
        raw_query: &str,
        intent: &crate::ranking::QueryIntent,
        base_songs: Vec<TrackCandidate>,
        suggestion_entities: &[TrackCandidate],
        top_suggestion_query: Option<&str>,
        known_playlists: &[TrackCandidate],
    ) -> Vec<TrackCandidate> {
        let suggestion_playables: Vec<TrackCandidate> = suggestion_entities
            .iter()
            .filter(|e| is_playable_type(e))
            .cloned()
            .collect();
        let suggestion_collections: Vec<TrackCandidate> = suggestion_entities
            .iter()
            .filter(|e| {
                let t = e.item_type.as_deref().unwrap_or("");
                let u = e.provider_id.to_ascii_uppercase();
                (t == "playlist" || t == "album")
                    && (u.starts_with("VL")
                        || u.starts_with("PL")
                        || u.starts_with("MPRE")
                        || u.starts_with("OLAK"))
            })
            .cloned()
            .collect();

        let mut seed_songs: Vec<TrackCandidate> = suggestion_playables
            .iter()
            .cloned()
            .chain(base_songs)
            .map(sanitize_candidate)
            .filter(is_playable_type)
            .collect();

        let unique_seed_count = dedupe_by_id(seed_songs.clone()).len();
        let needs_supplement = !crate::ranking::has_strong_matches(&seed_songs, raw_query, 5)
            || intent.wants_editorial_or_soundtrack
            || intent.prefer_latest
            || (!suggestion_playables.is_empty() && unique_seed_count < 10);

        if needs_supplement {
            let mut merged_collections = suggestion_collections;
            merged_collections.extend_from_slice(known_playlists);
            let merged_collections = dedupe_by_id(merged_collections);
            let supplement = self
                .fetch_broad_song_supplement(
                    provider,
                    raw_query,
                    intent,
                    &merged_collections,
                    top_suggestion_query,
                )
                .await;
            seed_songs.extend(
                supplement
                    .into_iter()
                    .map(sanitize_candidate)
                    .filter(is_playable_type),
            );
        }

        let suggested_ids: std::collections::HashSet<String> = suggestion_playables
            .into_iter()
            .map(|e| e.provider_id)
            .collect();
        crate::ranking::rank_results(seed_songs, raw_query, &suggested_ids)
    }

    pub async fn search_page(
        &self,
        query: &str,
        filter_params: Option<&str>,
        continuation: Option<&str>,
    ) -> SearchPage {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return SearchPage::default();
        }
        let Some(provider) = self.youtube_provider().cloned() else {
            return SearchPage::default();
        };
        if continuation.is_some() {
            return match provider.search_page(trimmed, filter_params, continuation).await {
                Ok(mut page) => {
                    page.results = page.results.into_iter().map(sanitize_candidate).collect();
                    page
                }
                Err(error) => {
                    crate::dev_log!("search continuation failed: source=YouTube error={error}");
                    SearchPage::default()
                }
            };
        }

        crate::dev_log!(
            "search started: source=YouTube filter={:?} query_chars={}",
            filter_params,
            trimmed.chars().count()
        );
        let intent = crate::ranking::analyze_query(trimmed);

        if filter_params.is_none() {
            let (sugg_res, unfilt_res, songs_res) = tokio::join!(
                provider.search_suggestions_data(trimmed),
                provider.search_page(trimmed, None, None),
                provider.search_page(trimmed, Some(FILTER_SONGS), None),
            );
            let unavailable = unfilt_res.is_err();
            let unfiltered = unfilt_res.unwrap_or_default();
            let initial: Vec<TrackCandidate> = unfiltered
                .results
                .iter()
                .cloned()
                .map(sanitize_candidate)
                .collect();
            let dedicated_songs = songs_res.map(|p| p.results).unwrap_or_default();
            let suggestions = sugg_res.unwrap_or_default();

            let shelf = |target_type: &'static str, cat_params: &'static str| {
                let found: Vec<TrackCandidate> = initial
                    .iter()
                    .filter(|c| c.item_type.as_deref() == Some(target_type))
                    .cloned()
                    .collect();
                let p = Arc::clone(&provider);
                let q = trimmed.to_owned();
                async move {
                    if !found.is_empty() || unavailable {
                        found
                    } else {
                        p.search_page(&q, Some(cat_params), None)
                            .await
                            .map(|page| {
                                page.results
                                    .into_iter()
                                    .map(sanitize_candidate)
                                    .filter(|c| c.item_type.as_deref() == Some(target_type))
                                    .collect()
                            })
                            .unwrap_or_default()
                    }
                }
            };

            let (artists, albums, playlists) = tokio::join!(
                shelf("artist", FILTER_ARTISTS),
                shelf("album", FILTER_ALBUMS),
                shelf("playlist", FILTER_PLAYLISTS),
            );

            let suggestion_entities: Vec<TrackCandidate> = suggestions
                .entities
                .into_iter()
                .map(sanitize_candidate)
                .collect();
            let top_suggestion_query = suggestions
                .queries
                .into_iter()
                .find(|q| !q.eq_ignore_ascii_case(trimmed));

            let mut merged_artists: Vec<TrackCandidate> = suggestion_entities
                .iter()
                .filter(|c| c.item_type.as_deref() == Some("artist"))
                .cloned()
                .collect();
            merged_artists.extend(artists);
            let merged_artists = dedupe_by_id(merged_artists);

            let mut merged_albums: Vec<TrackCandidate> = suggestion_entities
                .iter()
                .filter(|c| c.item_type.as_deref() == Some("album"))
                .cloned()
                .collect();
            merged_albums.extend(albums);
            let merged_albums = dedupe_by_id(merged_albums);

            let mut merged_playlists: Vec<TrackCandidate> = suggestion_entities
                .iter()
                .filter(|c| c.item_type.as_deref() == Some("playlist"))
                .cloned()
                .collect();
            merged_playlists.extend(playlists);
            let merged_playlists = dedupe_by_id(merged_playlists);

            let ranked_playable = if unavailable && dedicated_songs.is_empty() {
                Vec::new()
            } else {
                let mut base = dedicated_songs;
                base.extend(initial.iter().filter(|c| is_playable_type(c)).cloned());
                self.build_ranked_songs(
                    &provider,
                    trimmed,
                    &intent,
                    base,
                    &suggestion_entities,
                    top_suggestion_query.as_deref(),
                    &merged_playlists,
                )
                .await
            };

            let explicit_top = unfiltered
                .top_match
                .map(sanitize_candidate)
                .filter(|top| !has_altered_version_mismatch(trimmed, &top.title));
            let enriched_explicit_top = explicit_top.map(|top| {
                ranked_playable
                    .iter()
                    .find(|p| p.provider_id == top.provider_id)
                    .cloned()
                    .unwrap_or(top)
            });

            let exact_artist = merged_artists.iter().find(|a| {
                a.title.eq_ignore_ascii_case(trimmed)
                    || crate::ranking::normalize_artist(&a.title) == intent.core_query
            });
            let exact_album = merged_albums.iter().find(|a| {
                a.title.eq_ignore_ascii_case(trimmed)
                    || crate::ranking::normalize_title(&a.title) == intent.core_query
            });
            let exact_song = ranked_playable.iter().find(|s| {
                s.title.eq_ignore_ascii_case(trimmed)
                    || crate::ranking::normalize_title(&s.title) == intent.core_query
            });
            let top_famous_song = exact_song.or_else(|| ranked_playable.first());
            let best_song_candidate = if let Some(es) = exact_song {
                Some(es.clone())
            } else if let Some(ref et) = enriched_explicit_top {
                if is_playable_type(et)
                    && top_famous_song.is_none_or(|t| et.views >= t.views)
                {
                    Some(et.clone())
                } else {
                    top_famous_song.cloned()
                }
            } else {
                top_famous_song.cloned()
            };

            let is_pure_artist_search = !intent.wants_songs_explicitly
                && !intent.wants_editorial_or_soundtrack
                && !intent.prefer_latest
                && exact_song.is_none()
                && exact_artist.is_some_and(|a| {
                    let u = a.provider_id.to_ascii_uppercase();
                    u.starts_with("UC") || u.starts_with("FE")
                });

            let resolved_top_match = if (intent.wants_songs_explicitly
                || intent.wants_editorial_or_soundtrack
                || intent.prefer_latest)
                && best_song_candidate.is_some()
            {
                best_song_candidate
            } else if is_pure_artist_search {
                exact_artist.cloned()
            } else if best_song_candidate.is_some()
                && (exact_song.is_some()
                    || enriched_explicit_top.as_ref().is_none_or(is_playable_type))
            {
                best_song_candidate
            } else if enriched_explicit_top.is_some() {
                enriched_explicit_top
            } else if let Some(ea) = exact_album.filter(|a| {
                let u = a.provider_id.to_ascii_uppercase();
                u.starts_with("MPRE") || u.starts_with("OLAK5UY_")
            }) {
                Some(ea.clone())
            } else if let Some(first_sugg) = suggestion_entities.first() {
                Some(first_sugg.clone())
            } else if let Some(first_art) = merged_artists.first().filter(|a| {
                let u = a.provider_id.to_ascii_uppercase();
                u.starts_with("UC") || u.starts_with("FE")
            }) {
                Some(first_art.clone())
            } else if let Some(first_alb) = merged_albums.first().filter(|a| {
                let u = a.provider_id.to_ascii_uppercase();
                u.starts_with("MPRE") || u.starts_with("OLAK5UY_")
            }) {
                Some(first_alb.clone())
            } else {
                initial.first().cloned()
            };

            let mut full_all = Vec::new();
            full_all.extend(ranked_playable);
            full_all.extend(initial);
            full_all.extend(merged_artists);
            full_all.extend(merged_albums);
            full_all.extend(merged_playlists);
            let results = dedupe_by_id(full_all);

            crate::dev_log!("search finished: total_results={}", results.len());
            return SearchPage {
                results,
                top_match: resolved_top_match,
                continuation_token: unfiltered.continuation_token,
                spell_correction: unfiltered.spell_correction,
            };
        }

        if filter_params == Some(FILTER_SONGS) {
            let (sugg_res, page_res) = tokio::join!(
                provider.search_suggestions_data(trimmed),
                provider.search_page(trimmed, Some(FILTER_SONGS), None),
            );
            let page = page_res.unwrap_or_default();
            let suggestions = sugg_res.unwrap_or_default();
            let suggestion_entities: Vec<TrackCandidate> = suggestions
                .entities
                .into_iter()
                .map(sanitize_candidate)
                .collect();
            let top_suggestion_query = suggestions
                .queries
                .into_iter()
                .find(|q| !q.eq_ignore_ascii_case(trimmed));
            let base_songs: Vec<TrackCandidate> =
                page.results.into_iter().map(sanitize_candidate).collect();
            let ranked = self
                .build_ranked_songs(
                    &provider,
                    trimmed,
                    &intent,
                    base_songs,
                    &suggestion_entities,
                    top_suggestion_query.as_deref(),
                    &[],
                )
                .await;
            return SearchPage {
                results: ranked,
                top_match: None,
                continuation_token: page.continuation_token,
                spell_correction: page.spell_correction,
            };
        }

        match provider.search_page(trimmed, filter_params, None).await {
            Ok(mut page) => {
                let sanitized: Vec<TrackCandidate> =
                    page.results.into_iter().map(sanitize_candidate).collect();
                page.results = if filter_params == Some(FILTER_VIDEOS) {
                    crate::ranking::rank_results(
                        sanitized,
                        trimmed,
                        &std::collections::HashSet::new(),
                    )
                } else {
                    sanitized
                };
                page
            }
            Err(error) => {
                crate::dev_log!("search failed: source=YouTube error={error}");
                SearchPage::default()
            }
        }
    }

    pub async fn search_suggestions_data(&self, query: &str) -> SearchSuggestionsData {
        let query = query.trim();
        if query.is_empty() {
            return SearchSuggestionsData::default();
        }
        let Some(provider) = self.youtube_provider() else {
            return SearchSuggestionsData::default();
        };
        match provider.search_suggestions_data(query).await {
            Ok(mut data) => {
                data.entities = data.entities.into_iter().map(sanitize_candidate).collect();
                data
            }
            Err(_) => SearchSuggestionsData::default(),
        }
    }

    pub async fn search_suggestions(&self, query: &str) -> Vec<String> {
        self.search_suggestions_data(query).await.queries
    }

    pub async fn get_mood_and_genres(&self) -> Vec<MoodGenreSection> {
        let Some(provider) = self.youtube_provider() else {
            return Vec::new();
        };
        provider.get_mood_and_genres().await.unwrap_or_default()
    }

    pub async fn get_mood_genre_artwork(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Option<String> {
        let provider = self.youtube_provider()?;
        provider
            .get_mood_genre_artwork(browse_id, params)
            .await
            .ok()
            .flatten()
    }

    pub async fn get_home_page(
        &self,
        params: Option<&str>,
        continuation: Option<&str>,
    ) -> RemoteHomePage {
        let Some(provider) = self.youtube_provider() else {
            return RemoteHomePage::default();
        };
        provider
            .get_home_page(params, continuation)
            .await
            .unwrap_or_default()
    }

    pub async fn get_user_playlists(&self) -> Vec<TrackCandidate> {
        let Some(provider) = self.youtube_provider() else {
            return Vec::new();
        };
        provider.get_user_playlists().await.unwrap_or_default()
    }

    pub async fn browse_category(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        let Some(provider) = self.youtube_provider() else {
            return Err(ProviderError::Unavailable(
                "YouTube provider is disabled".into(),
            ));
        };
        provider.browse_category(browse_id, params).await
    }

    pub async fn browse_entity(
        &self,
        browse_id: &str,
        item_type: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        let trimmed = browse_id.trim();
        if trimmed.is_empty() {
            return Err(ProviderError::Response("Empty browse ID".into()));
        }
        let Some(provider) = self
            .providers
            .iter()
            .find(|p| p.kind() == SourceKind::YouTube)
        else {
            return Err(ProviderError::Unavailable(
                "YouTube provider is disabled".into(),
            ));
        };
        provider.browse_entity(trimmed, item_type).await
    }

    pub async fn get_radio_tracks(
        &self,
        seed_video_id: Option<&str>,
        seed_title: &str,
        seed_artist: &str,
        continuation: Option<&str>,
    ) -> SearchPage {
        let yt_provider = self
            .providers
            .iter()
            .find(|p| p.kind() == SourceKind::YouTube);
        let clean_artist = {
            let trimmed = seed_artist.trim();
            let lower = trimmed.to_ascii_lowercase();
            if trimmed.is_empty()
                || lower == "youtube"
                || lower == "unknown"
                || lower == "unknown artist"
                || lower == "obsidian music"
                || lower == "basalt music"
            {
                ""
            } else {
                trimmed
            }
        };
        let is_yt_id = |id: &str| {
            let t = id.trim();
            t.len() == 11
                && t.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        };

        if let (Some(yt), Some(vid)) = (yt_provider, seed_video_id) {
            if is_yt_id(vid) {
                if let Ok(page) = yt.get_radio_tracks(vid, continuation).await {
                    if !page.results.is_empty() {
                        return page;
                    }
                }
            }
        }

        let query = if !seed_title.trim().is_empty() && !clean_artist.is_empty() {
            format!("{} {}", seed_title.trim(), clean_artist)
        } else if !clean_artist.is_empty() {
            clean_artist.to_owned()
        } else {
            seed_title.trim().to_owned()
        };
        if query.is_empty() {
            return SearchPage {
                results: Vec::new(),
                top_match: None,
                continuation_token: None,
                spell_correction: None,
            };
        }

        // If the seed came from a non-YouTube provider, resolve its YouTube Music videoId first
        // so we can still fetch real RDAMVM radio tracks.
        if let Some(yt) = yt_provider {
            if let Ok(yt_hits) = yt.search(&query).await {
                if let Some(first_vid) = yt_hits
                    .iter()
                    .find_map(|c| c.video_id.as_deref().or(Some(c.provider_id.as_str())))
                    .filter(|id| is_yt_id(id))
                {
                    if let Ok(page) = yt.get_radio_tracks(first_vid, None).await {
                        if !page.results.is_empty() {
                            return page;
                        }
                    }
                }
            }
        }

        let results = self.search(&query).await;
        SearchPage {
            results,
            top_match: None,
            continuation_token: None,
            spell_correction: None,
        }
    }

    pub async fn invalidate_cached_stream(&self, key: &str) {
        self.stream_cache.write().await.remove(key);
    }

    pub async fn prewarm(&self, candidate: &TrackCandidate) {
        let key = candidate_cache_key(candidate);
        if key.is_empty() {
            return;
        }
        {
            let guard = self.stream_cache.read().await;
            if let Some(entry) = guard.get(&key) {
                if entry.cached_at.elapsed() < STREAM_CACHE_TTL
                    && !self.cooldowns.url_blocked(&entry.stream.url).await
                    && !self.cooldowns.host_blocked(&entry.stream.url).await
                {
                    return;
                }
            }
        }
        {
            let mut inflight = self.in_flight_prewarms.lock().await;
            if !inflight.insert(key.clone()) {
                return;
            }
        }
        let _ = tokio::time::timeout(Duration::from_secs(20), self.resolve(candidate)).await;
        self.in_flight_prewarms.lock().await.remove(&key);
    }

    pub fn cache_key_for(candidate: &TrackCandidate) -> String {
        candidate_cache_key(candidate)
    }

    pub async fn resolve(
        &self,
        candidate: &TrackCandidate,
    ) -> Result<ResolvedStream, ProviderError> {
        self.resolve_with_options(candidate, false, false).await
    }

    pub async fn resolve_with_options(
        &self,
        candidate: &TrackCandidate,
        force_fresh: bool,
        direct_youtube_only: bool,
    ) -> Result<ResolvedStream, ProviderError> {
        self.resolve_for_quality(
            candidate,
            AudioQuality::MonochromeLossless,
            force_fresh,
            direct_youtube_only,
        )
        .await
    }

    async fn validate_resolved_stream(
        &self,
        provider_kind: SourceKind,
        sibling: &TrackCandidate,
        target: &TrackCandidate,
        stream: ResolvedStream,
        reject_manifests: bool,
    ) -> Option<ResolvedStream> {
        if reject_manifests && StreamContainer::is_manifest(&stream.url) {
            crate::dev_log!(
                "resolved stream rejected as HLS/DASH manifest ({:?}): source={:?} title={:?}",
                StreamContainer::manifest_mime_of(&stream.url),
                provider_kind,
                target.title
            );
            return None;
        }
        if matcher::is_preview_url(&stream.url) {
            crate::dev_log!(
                "resolved stream rejected as preview URL: source={:?} title={:?}",
                provider_kind,
                target.title
            );
            return None;
        }
        let stream_sec = stream
            .duration_sec
            .or_else(|| (sibling.duration_ms > 0).then_some(sibling.duration_ms / 1000));
        let target_sec = (target.duration_ms > 0).then_some(target.duration_ms / 1000);
        if matcher::is_preview_duration(stream_sec, target_sec) {
            crate::dev_log!(
                "resolved stream too short ({stream_sec:?}s vs target {target_sec:?}s); skipping preview: source={:?}",
                provider_kind
            );
            return None;
        }
        if self.cooldowns.host_blocked(&stream.url).await
            || self.cooldowns.url_blocked(&stream.url).await
        {
            crate::dev_log!(
                "resolved URL skipped due to cooldown: source={:?}",
                provider_kind
            );
            return None;
        }
        // YouTube, Monochrome, and Addon already pre-flight probe their stream URLs
        // inside provider.resolve(); only probe providers that do not self-probe (JioSaavn).
        if stream.source_kind == SourceKind::JioSaavn {
            if let Err(error) = self
                .prober
                .probe_with_cooldowns(&stream.url, &stream.headers, Some(&self.cooldowns))
                .await
            {
                self.cooldowns.record_url_failure(&stream.url).await;
                crate::dev_log!(
                    "stream rejected before selection: source={:?} quality={:?} error={error}",
                    stream.source_kind,
                    stream.quality
                );
                return None;
            }
            crate::dev_log!(
                "candidate stream probe passed: source={:?} quality={:?}",
                stream.source_kind,
                stream.quality
            );
        }
        if stream.source_kind == SourceKind::Monochrome {
            self.monochrome_session_required
                .store(false, std::sync::atomic::Ordering::Release);
        }
        crate::dev_log!(
            "provider stream resolved: source={:?} quality={:?}",
            stream.source_kind,
            stream.quality
        );
        Some(stream)
    }

    /// Dedicated parallel upgrade resolver (mirrors `SourceResolver.kt:upgradeFor`).
    /// Skips `playing.source_kind` (`served_by`) and providers incapable of beating
    /// the playing tier (e.g. YouTube, or JioSaavn when already HIGH+), racing all
    /// remaining eligible providers concurrently with a 28 s per-source budget and
    /// cancelling slower providers immediately upon reaching the top tier.
    pub async fn upgrade_for(
        &self,
        candidate: &TrackCandidate,
        playing: &ResolvedStream,
        target_quality: AudioQuality,
        wants_dolby: bool,
    ) -> Option<ResolvedStream> {
        if candidate.title.trim().is_empty() {
            return None;
        }
        let wants_lossless = target_quality.is_lossless();
        if playing.is_dolby_atmos {
            return None;
        }
        if !wants_dolby && !wants_lossless {
            return None;
        }
        let current_tier = quality_tier_of(&playing.claimed_format()).max(playing.quality);
        if !wants_dolby && current_tier == AudioQualityTier::HiResLossless {
            return None;
        }
        let eligible_providers: Vec<&Arc<dyn MusicProvider>> = self
            .providers
            .iter()
            .filter(|p| {
                p.kind() != playing.source_kind
                    && target_quality.permits(p.kind())
                    && is_source_capable_of_beating(p.kind(), current_tier, wants_dolby, wants_lossless)
            })
            .collect();
        if eligible_providers.is_empty() {
            return None;
        }
        let query_list = matcher::build_queries(&candidate.title, &candidate.artist);
        let max_tier = target_quality.max_tier();
        race_stream_candidates(
            eligible_providers.len(),
            wants_dolby,
            wants_lossless,
            max_tier,
            LOSSLESS_SIBLING_GRACE_MS,
            PARTIAL_BEST_SIBLING_GRACE_MS,
            UPGRADE_SOURCE_BUDGET_MS,
            |provider_idx| {
                let provider = Arc::clone(eligible_providers[provider_idx]);
                let query_list = &query_list;
                async move {
                    let kind = provider.kind();
                    let mut attempted_ids = std::collections::HashSet::<String>::new();
                    for query in query_list {
                        let matches = match provider.search(query).await {
                            Ok(m) => m,
                            Err(err) => {
                                crate::dev_log!(
                                    "upgrade search failed: source={:?} query={:?} err={err}",
                                    kind,
                                    query
                                );
                                continue;
                            }
                        };
                        let mut scored: Vec<(TrackCandidate, i32)> = matches
                            .into_iter()
                            .filter_map(|item| {
                                let score = matcher::score_candidate(&item, candidate)?;
                                Some((item, score))
                            })
                            .collect();
                        scored.sort_by(|a, b| b.1.cmp(&a.1));
                        let to_probe: Vec<TrackCandidate> = scored
                            .into_iter()
                            .take(4)
                            .map(|(item, _)| item)
                            .filter(|item| {
                                let id = if item.provider_id.is_empty() {
                                    item.id.clone()
                                } else {
                                    item.provider_id.clone()
                                };
                                attempted_ids.insert(id)
                            })
                            .collect();
                        if to_probe.is_empty() {
                            continue;
                        }
                        let batch_best = race_stream_candidates(
                            to_probe.len(),
                            wants_dolby,
                            wants_lossless,
                            max_tier,
                            LOSSLESS_SIBLING_GRACE_MS,
                            PARTIAL_BEST_SIBLING_GRACE_MS,
                            UPGRADE_SOURCE_BUDGET_MS,
                            |cand_idx| {
                                let provider = Arc::clone(&provider);
                                let sibling = to_probe[cand_idx].clone();
                                async move {
                                    match provider.resolve(&sibling).await {
                                        Ok(Some(stream)) => {
                                            let verified = self
                                                .validate_resolved_stream(kind, &sibling, candidate, stream, true)
                                                .await?;
                                            if !worth_swapping(&verified, playing, wants_dolby, wants_lossless)
                                                || !same_recording_as(
                                                    verified.effective_duration_sec(),
                                                    playing.effective_duration_sec(),
                                                )
                                            {
                                                return None;
                                            }
                                            Some(verified)
                                        }
                                        Ok(None) => None,
                                        Err(err) => {
                                            let msg = err.to_string();
                                            if kind == SourceKind::Monochrome
                                                && (msg.contains("401")
                                                    || msg.contains("403")
                                                    || msg.to_ascii_lowercase().contains("session required"))
                                            {
                                                self.monochrome_session_required
                                                    .store(true, std::sync::atomic::Ordering::Release);
                                            }
                                            None
                                        }
                                    }
                                }
                            },
                        )
                        .await;
                        if batch_best.is_some() {
                            return batch_best;
                        }
                    }
                    None
                }
            },
        )
        .await
    }

    pub async fn resolve_for_quality(
        &self,
        candidate: &TrackCandidate,
        quality: AudioQuality,
        force_fresh: bool,
        direct_youtube_only: bool,
    ) -> Result<ResolvedStream, ProviderError> {
        self.resolve_for_quality_with_manifest_policy(
            candidate,
            quality,
            force_fresh,
            direct_youtube_only,
            true,
        )
        .await
    }

    pub async fn resolve_for_quality_with_manifest_policy(
        &self,
        candidate: &TrackCandidate,
        quality: AudioQuality,
        force_fresh: bool,
        direct_youtube_only: bool,
        reject_manifests: bool,
    ) -> Result<ResolvedStream, ProviderError> {
        let base_key = candidate_cache_key(candidate);
        let cache_key = if base_key.is_empty() {
            String::new()
        } else if quality == AudioQuality::MonochromeLossless {
            base_key
        } else {
            format!("{base_key}@{}", quality.label())
        };
        if !cache_key.is_empty() {
            if force_fresh {
                self.stream_cache.write().await.remove(&cache_key);
            } else {
                let cached = {
                    let guard = self.stream_cache.read().await;
                    guard.get(&cache_key).and_then(|entry| {
                        (entry.cached_at.elapsed() < STREAM_CACHE_TTL)
                            .then(|| entry.stream.clone())
                    })
                };
                if let Some(stream) = cached {
                    let manifest_blocked = reject_manifests && StreamContainer::is_manifest(&stream.url);
                    if !manifest_blocked
                        && !self.cooldowns.url_blocked(&stream.url).await
                        && !self.cooldowns.host_blocked(&stream.url).await
                    {
                        crate::dev_log!(
                            "stream cache hit: key={cache_key} source={:?} quality={:?}",
                            stream.source_kind,
                            stream.quality
                        );
                        return Ok(stream);
                    }
                    self.stream_cache.write().await.remove(&cache_key);
                }
            }
        }
        crate::dev_log!(
            "resolution started: source={:?} title={:?} target={:?} force_fresh={force_fresh} direct_youtube={direct_youtube_only}",
            candidate.source_kind,
            candidate.title,
            quality
        );
        let is_valid_yt_id = |id: &str| -> bool {
            id.len() == 11
                && id
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        };
        // Look up same-title siblings across providers so a low-tier search hit can
        // be upgraded to a lossless match while retaining this candidate as fallback.
        let query_list = matcher::build_queries(&candidate.title, &candidate.artist);
        let mut siblings: Vec<(TrackCandidate, i32)> = vec![(candidate.clone(), 10_000)];
        let mut has_direct_youtube_id = false;
        if direct_youtube_only {
            if let Some(vid) = candidate.video_id.as_deref().filter(|s| is_valid_yt_id(s)) {
                let mut yt_candidate = candidate.clone();
                yt_candidate.source_kind = SourceKind::YouTube;
                yt_candidate.provider_id = vid.to_owned();
                yt_candidate.id = vid.to_owned();
                siblings = vec![(yt_candidate, 10_000)];
                has_direct_youtube_id = true;
            } else {
                siblings.retain(|(item, _)| item.source_kind == SourceKind::YouTube);
                if let Some((item, _)) = siblings.first() {
                    let pid = if item.provider_id.is_empty() {
                        item.id.as_str()
                    } else {
                        item.provider_id.as_str()
                    };
                    has_direct_youtube_id = is_valid_yt_id(pid);
                } else {
                    siblings.push((candidate.clone(), 10_000));
                }
            }
        }
        // Skip redundant sibling search when fast-starting a candidate that already carries
        // a valid 11-char YouTube video ID. Otherwise fan out provider searches in parallel
        // with a per-provider budget (matching Android SourceResolver.kt:165).
        if !(direct_youtube_only && has_direct_youtube_id) {
            const SIBLING_SEARCH_TIMEOUT: Duration = Duration::from_secs(6);
            let search_futures = self.providers.iter().filter_map(|provider| {
                if direct_youtube_only && provider.kind() != SourceKind::YouTube {
                    return None;
                }
                if !direct_youtube_only && !quality.permits(provider.kind()) {
                    return None;
                }
                let query_list = &query_list;
                Some(async move {
                    let kind = provider.kind();
                    let work = async {
                        let mut matched_for_provider: Vec<(TrackCandidate, i32)> = Vec::new();
                        let mut last_total = 0usize;
                        for query in query_list {
                            match provider.search(query).await {
                                Ok(matches) => {
                                    last_total = matches.len();
                                    let mut scored: Vec<(TrackCandidate, i32)> = matches
                                        .into_iter()
                                        .filter_map(|item| {
                                            // Ignore non-video YouTube browse IDs (playlists/albums/artists like VLPL...).
                                            if item.source_kind == SourceKind::YouTube {
                                                let pid = if item.provider_id.is_empty() {
                                                    item.id.as_str()
                                                } else {
                                                    item.provider_id.as_str()
                                                };
                                                if !is_valid_yt_id(pid) {
                                                    return None;
                                                }
                                            }
                                            let score = matcher::score_candidate(&item, candidate)?;
                                            Some((item, score))
                                        })
                                        .collect();
                                    scored.sort_by(|a, b| b.1.cmp(&a.1));
                                    if !scored.is_empty() {
                                        matched_for_provider = scored;
                                        break;
                                    }
                                }
                                Err(error) => {
                                    crate::dev_log!(
                                        "sibling search failed: source={:?} query={:?} error={error}",
                                        kind,
                                        query
                                    );
                                    break;
                                }
                            }
                        }
                        (matched_for_provider, last_total)
                    };
                    match tokio::time::timeout(SIBLING_SEARCH_TIMEOUT, work).await {
                        Ok((matched_for_provider, last_total)) => {
                            crate::dev_log!(
                                "sibling search: source={:?} results={last_total} matched={}",
                                kind,
                                matched_for_provider.len()
                            );
                            matched_for_provider
                        }
                        Err(_) => {
                            crate::dev_log!(
                                "sibling search timed out: source={:?} budget={}ms",
                                kind,
                                SIBLING_SEARCH_TIMEOUT.as_millis()
                            );
                            Vec::new()
                        }
                    }
                })
            });
            for matched in futures_util::future::join_all(search_futures).await {
                siblings.extend(matched);
            }
        }
        let mut seen_siblings = std::collections::HashSet::<(SourceKind, String)>::new();
        siblings.retain(|(item, _)| {
            let key = item
                .video_id
                .as_deref()
                .filter(|s| !s.is_empty())
                .or_else(|| (!item.provider_id.is_empty()).then_some(item.provider_id.as_str()))
                .unwrap_or(item.id.as_str())
                .to_owned();
            seen_siblings.insert((item.source_kind, key))
        });
        siblings.sort_by(|(a, sa), (b, sb)| {
            source_rank(a.source_kind)
                .cmp(&source_rank(b.source_kind))
                .then_with(|| sb.cmp(sa))
        });
        let siblings: Vec<TrackCandidate> = siblings.into_iter().map(|(item, _)| item).collect();
        crate::dev_log!("resolve siblings queued: count={}", siblings.len());
        let mut source_groups: Vec<(SourceKind, Vec<TrackCandidate>)> = Vec::new();
        for sibling in siblings {
            if let Some((_, list)) = source_groups.iter_mut().find(|(k, _)| *k == sibling.source_kind) {
                if list.len() < 3 {
                    list.push(sibling);
                }
            } else {
                source_groups.push((sibling.source_kind, vec![sibling]));
            }
        }
        let max_tier = quality.max_tier();
        let wants_lossless = quality.is_lossless();
        let best = race_stream_candidates(
            source_groups.len(),
            false,
            wants_lossless,
            max_tier,
            LOSSLESS_SIBLING_GRACE_MS,
            PARTIAL_BEST_SIBLING_GRACE_MS,
            PLAYBACK_SOURCE_BUDGET_MS,
            |group_idx| {
                let (kind, group_siblings) = &source_groups[group_idx];
                let kind = *kind;
                let group_siblings = group_siblings.clone();
                async move {
                    if kind == SourceKind::YouTube && !self.breaker.allow().await {
                        return None;
                    }
                    let matching_providers: Vec<Arc<dyn MusicProvider>> = self
                        .providers
                        .iter()
                        .filter(|p| p.kind() == kind)
                        .cloned()
                        .collect();
                    if matching_providers.is_empty() {
                        return None;
                    }
                    let mut group_best: Option<ResolvedStream> = None;
                    let mut auth_blocked = false;
                    for sibling in group_siblings {
                        if auth_blocked {
                            break;
                        }
                        for provider in &matching_providers {
                            match provider.resolve(&sibling).await {
                                Ok(Some(stream)) => {
                                    let Some(verified) = self
                                        .validate_resolved_stream(kind, &sibling, candidate, stream, reject_manifests)
                                        .await
                                    else {
                                        continue;
                                    };
                                    let should_replace = match group_best.as_ref() {
                                        None => true,
                                        Some(current) => is_stream_preferable(
                                            &verified,
                                            current,
                                            false,
                                            wants_lossless,
                                            max_tier,
                                        ),
                                    };
                                    if should_replace {
                                        group_best = Some(verified);
                                    }
                                    if group_best
                                        .as_ref()
                                        .is_some_and(|s| s.quality >= max_tier && s.quality <= max_tier)
                                    {
                                        return group_best;
                                    }
                                }
                                Ok(None) => crate::dev_log!(
                                    "provider had no playable match: source={:?}",
                                    kind
                                ),
                                Err(error) => {
                                    let msg = error.to_string();
                                    if msg.contains("401")
                                        || msg.contains("403")
                                        || msg.to_ascii_lowercase().contains("session required")
                                    {
                                        if kind == SourceKind::Monochrome {
                                            self.monochrome_session_required
                                                .store(true, std::sync::atomic::Ordering::Release);
                                        }
                                        crate::dev_log!(
                                            "provider skipped for remainder of resolve (auth/session): source={:?} error={msg}",
                                            kind
                                        );
                                        auth_blocked = true;
                                        break;
                                    } else {
                                        crate::dev_log!(
                                            "provider resolution failed: source={:?} error={msg}",
                                            kind
                                        );
                                    }
                                }
                            }
                        }
                        if group_best.is_some() && !wants_lossless {
                            break;
                        }
                    }
                    group_best
                }
            },
        )
        .await;
        let stream = best.ok_or_else(|| {
            ProviderError::Unavailable("no provider resolved a playable stream".into())
        })?;
        crate::dev_log!(
            "selected stream: source={:?} quality={:?} codec={} bitrate={}",
            stream.source_kind,
            stream.quality,
            stream.codec,
            stream.bitrate
        );
        if !cache_key.is_empty() {
            let mut guard = self.stream_cache.write().await;
            if guard.len() >= MAX_STREAM_URL_CACHE && !guard.contains_key(&cache_key) {
                if let Some(oldest_key) = guard
                    .iter()
                    .min_by_key(|(_, v)| v.cached_at)
                    .map(|(k, _)| k.clone())
                {
                    guard.remove(&oldest_key);
                }
            }
            guard.insert(
                cache_key,
                CachedStream {
                    stream: stream.clone(),
                    cached_at: Instant::now(),
                },
            );
        }
        Ok(stream)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn quality_is_monotonic() {
        let tiers = [
            AudioQualityTier::Standard,
            AudioQualityTier::High,
            AudioQualityTier::Lossless,
            AudioQualityTier::HiResLossless,
        ];
        assert!(tiers.windows(2).all(|pair| pair[0] < pair[1]));
    }
    #[tokio::test]
    async fn breaker_backoff_progresses() {
        let breaker = GlobalBotBreaker::default();
        breaker.record_failure("a").await;
        breaker.record_failure("b").await;
        assert!((29_000..=30_000).contains(&breaker.remaining_ms().await));
        *breaker.until.lock().await = Some(Instant::now() - Duration::from_millis(1));
        breaker.record_failure("c").await;
        breaker.record_failure("d").await;
        assert!((119_000..=120_000).contains(&breaker.remaining_ms().await));
        *breaker.until.lock().await = Some(Instant::now() - Duration::from_millis(1));
        breaker.record_failure("e").await;
        breaker.record_failure("f").await;
        assert!((599_000..=600_000).contains(&breaker.remaining_ms().await));
        breaker.record_success().await;
        assert_eq!(breaker.remaining_ms().await, 0);
        assert!(breaker.allow().await);
    }
    #[tokio::test]
    async fn breaker_half_open_allows_single_probe() {
        let breaker = GlobalBotBreaker::default();
        breaker.record_failure("x").await;
        breaker.record_failure("y").await;
        assert!(!breaker.allow().await);
        *breaker.until.lock().await = Some(Instant::now() - Duration::from_millis(1));
        assert!(breaker.allow().await);
        assert!(!breaker.allow().await);
        breaker.record_success().await;
        assert!(breaker.allow().await);
    }
    #[test]
    fn folds_diacritics_and_ranks_addon_first() {
        let target = TrackCandidate {
            title: "São Paulo".into(),
            artist: "The Weeknd".into(),
            duration_ms: 200_000,
            source_kind: SourceKind::YouTube,
            ..Default::default()
        };
        let make = |title: &str| TrackCandidate {
            title: title.into(),
            artist: "The Weeknd".into(),
            duration_ms: 200_000,
            source_kind: SourceKind::Monochrome,
            ..Default::default()
        };
        assert!(matcher::score_candidate(&make("Sao Paulo"), &target).is_some());
        assert!(matcher::score_candidate(&make("São Paulo (feat. Anitta)"), &target).is_some());
        assert!(matcher::score_candidate(&make("The Weeknd - Sao Paulo (Official)"), &target).is_some());
        assert!(matcher::score_candidate(&make("Something Else"), &target).is_none());
        assert!(source_rank(SourceKind::Addon) < source_rank(SourceKind::Monochrome));
        assert!(source_rank(SourceKind::Monochrome) < source_rank(SourceKind::JioSaavn));
        assert!(source_rank(SourceKind::JioSaavn) < source_rank(SourceKind::YouTube));
    }

    #[tokio::test]
    async fn stream_cache_stores_returns_and_invalidates_entries() {
        let resolver = SourceResolver::new(Vec::new());
        let candidate = TrackCandidate {
            id: "dQw4w9WgXcQ".into(),
            title: "Test Track".into(),
            artist: "Test Artist".into(),
            source_kind: SourceKind::YouTube,
            provider_id: "dQw4w9WgXcQ".into(),
            video_id: Some("dQw4w9WgXcQ".into()),
            ..Default::default()
        };
        let stream = ResolvedStream {
            candidate: candidate.clone(),
            source_kind: SourceKind::YouTube,
            quality: AudioQualityTier::Standard,
            url: "https://example.invalid/audio.m4a".into(),
            mime_type: "audio/mp4".into(),
            codec: "aac".into(),
            bitrate: 128_000,
            headers: HashMap::new(),
            ..Default::default()
        };
        resolver.stream_cache.write().await.insert(
            candidate_cache_key(&candidate),
            CachedStream {
                stream: stream.clone(),
                cached_at: Instant::now(),
            },
        );
        let hit = resolver.resolve(&candidate).await.expect("cache hit");
        assert_eq!(hit.url, stream.url);

        resolver.invalidate_cached_stream("dQw4w9WgXcQ").await;
        assert!(resolver.resolve(&candidate).await.is_err());
    }

    #[test]
    fn altered_version_keywords_match_android_and_avoid_substrings() {
        // Expanded keywords from Android TrackMatcher.kt
        assert!(has_altered_version_mismatch("Kesariya", "Kesariya (Unplugged)"));
        assert!(has_altered_version_mismatch("Kesariya", "Kesariya - Tribute"));
        assert!(has_altered_version_mismatch("Kesariya", "Kesariya (Bass Boosted)"));
        assert!(has_altered_version_mismatch("Kesariya", "Kesariya (Club Flip)"));
        // Symmetric: asking for an altered version should reject the original
        assert!(has_altered_version_mismatch("Kesariya (Live)", "Kesariya"));
        // Token-boundary safety: "live" must not match "alive" or "deliver"
        assert!(!has_altered_version_mismatch("Alive", "Alive (Official Audio)"));
        assert!(!has_altered_version_mismatch("Deliver", "Deliver"));
        // Matching altered version is allowed
        assert!(!has_altered_version_mismatch("Kesariya (Slowed + Reverb)", "Kesariya Slowed Reverb"));
    }

    #[test]
    fn sibling_filter_rejects_unwanted_altered_versions() {
        let target = TrackCandidate {
            id: "yt1".into(),
            title: "Blinding Lights".into(),
            artist: "The Weeknd".into(),
            album: "".into(),
            duration_ms: 200_000,
            source_kind: SourceKind::YouTube,
            provider_id: "4NRXx6U8ABQ".into(),
            video_id: Some("4NRXx6U8ABQ".into()),
            thumbnail_url: None,
            views: 0,
            recency_score: 0.0,
            item_type: Some("song".into()),
            album_id: None,
            artist_id: None,
            isrc: None,
            ..Default::default()
        };
        let remix = TrackCandidate {
            id: "m1".into(),
            title: "Blinding Lights (Slowed + Reverb)".into(),
            artist: "The Weeknd".into(),
            album: "".into(),
            duration_ms: 200_000,
            source_kind: SourceKind::Monochrome,
            provider_id: "123".into(),
            video_id: None,
            thumbnail_url: None,
            views: 0,
            recency_score: 0.0,
            item_type: Some("song".into()),
            album_id: None,
            artist_id: None,
            isrc: None,
            ..Default::default()
        };
        assert!(has_altered_version_mismatch(&target.title, &remix.title));
    }

    #[tokio::test]
    async fn direct_youtube_only_skips_redundant_search_and_reprobe() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct MockYouTubeProvider {
            search_calls: Arc<AtomicUsize>,
            resolve_calls: Arc<AtomicUsize>,
        }

        #[async_trait]
        impl MusicProvider for MockYouTubeProvider {
            fn kind(&self) -> SourceKind {
                SourceKind::YouTube
            }
            async fn search(&self, _query: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
                self.search_calls.fetch_add(1, Ordering::SeqCst);
                Ok(Vec::new())
            }
            async fn resolve(
                &self,
                candidate: &TrackCandidate,
            ) -> Result<Option<ResolvedStream>, ProviderError> {
                self.resolve_calls.fetch_add(1, Ordering::SeqCst);
                Ok(Some(ResolvedStream {
                    candidate: candidate.clone(),
                    source_kind: SourceKind::YouTube,
                    quality: AudioQualityTier::Standard,
                    url: "https://example.invalid/audio.m4a".into(),
                    mime_type: "audio/mp4".into(),
                    codec: "aac".into(),
                    bitrate: 128_000,
                    headers: HashMap::new(),
                    ..Default::default()
                }))
            }
        }

        let search_calls = Arc::new(AtomicUsize::new(0));
        let resolve_calls = Arc::new(AtomicUsize::new(0));
        let resolver = SourceResolver::new(vec![Arc::new(MockYouTubeProvider {
            search_calls: search_calls.clone(),
            resolve_calls: resolve_calls.clone(),
        })]);
        let candidate = TrackCandidate {
            id: "2GaYUi91Ngc".into(),
            title: "Rap Killa".into(),
            artist: "Artist".into(),
            source_kind: SourceKind::YouTube,
            provider_id: "2GaYUi91Ngc".into(),
            video_id: Some("2GaYUi91Ngc".into()),
            ..Default::default()
        };
        let resolved = resolver
            .resolve_for_quality(&candidate, AudioQuality::MonochromeLossless, true, true)
            .await
            .expect("direct youtube resolve should succeed without re-probing");
        assert_eq!(resolved.source_kind, SourceKind::YouTube);
        assert_eq!(search_calls.load(Ordering::SeqCst), 0);
        assert_eq!(resolve_calls.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn quality_tier_comparison_worth_swapping_and_same_recording_guard() {
        let std_fmt = ClaimedStreamFormat {
            codec: Some("opus".into()),
            kbps: Some(128),
            is_lossless: false,
            ..Default::default()
        };
        let high_256 = ClaimedStreamFormat {
            codec: Some("aac".into()),
            kbps: Some(256),
            is_lossless: false,
            ..Default::default()
        };
        let high_320 = ClaimedStreamFormat {
            codec: Some("aac".into()),
            kbps: Some(320),
            is_lossless: false,
            ..Default::default()
        };
        let cd_flac = ClaimedStreamFormat {
            codec: Some("flac".into()),
            kbps: Some(900),
            sample_rate_hz: Some(44_100),
            bit_depth: Some(16),
            is_lossless: true,
            ..Default::default()
        };
        let hires_24_96 = ClaimedStreamFormat {
            codec: Some("flac".into()),
            kbps: Some(2800),
            sample_rate_hz: Some(96_000),
            bit_depth: Some(24),
            is_lossless: true,
            ..Default::default()
        };
        let hires_24_192 = ClaimedStreamFormat {
            codec: Some("flac".into()),
            kbps: Some(4600),
            sample_rate_hz: Some(192_000),
            bit_depth: Some(24),
            is_lossless: true,
            ..Default::default()
        };
        let atmos = ClaimedStreamFormat {
            codec: Some("eac3-joc".into()),
            kbps: Some(768),
            is_lossless: false,
            is_dolby_atmos: true,
            ..Default::default()
        };

        assert_eq!(quality_tier_of(&std_fmt), AudioQualityTier::Standard);
        assert_eq!(quality_tier_of(&high_256), AudioQualityTier::High);
        assert_eq!(quality_tier_of(&cd_flac), AudioQualityTier::Lossless);
        assert_eq!(quality_tier_of(&hires_24_96), AudioQualityTier::HiResLossless);

        // Monotonic tier & tie-breakers
        assert!(is_better_quality(&cd_flac, Some(&high_320), false, true));
        assert!(!is_better_quality(&cd_flac, Some(&cd_flac), false, true));
        assert!(is_better_quality(&hires_24_192, Some(&hires_24_96), false, true));
        assert!(!is_better_quality(&hires_24_96, Some(&hires_24_192), false, true));
        assert!(is_better_quality(&high_320, Some(&high_256), false, true));
        assert!(!is_better_quality(&cd_flac, Some(&high_320), false, false));

        // Dolby Atmos preference and opt-out
        assert!(is_better_quality(&atmos, Some(&hires_24_96), true, true));
        assert!(!is_better_quality(&hires_24_96, Some(&atmos), true, true));
        assert!(!is_better_quality(&atmos, Some(&high_256), false, true));

        // Source capability check
        assert!(!is_source_capable_of_beating(SourceKind::YouTube, AudioQualityTier::Standard, false, true));
        assert!(!is_source_capable_of_beating(SourceKind::JioSaavn, AudioQualityTier::High, false, true));
        assert!(is_source_capable_of_beating(SourceKind::JioSaavn, AudioQualityTier::Standard, false, true));
        assert!(is_source_capable_of_beating(SourceKind::Addon, AudioQualityTier::HiResLossless, true, true));
        assert!(is_source_capable_of_beating(SourceKind::Monochrome, AudioQualityTier::Lossless, false, true));

        // Same-recording ±4s guard
        assert!(same_recording_as(None, Some(210)));
        assert!(same_recording_as(Some(210), None));
        assert!(same_recording_as(Some(214), Some(210)));
        assert!(same_recording_as(Some(206), Some(210)));
        assert!(!same_recording_as(Some(215), Some(210)));
        assert!(!same_recording_as(Some(195), Some(210)));
    }

    #[tokio::test]
    async fn race_stream_candidates_cancels_slow_sibling_after_grace_and_exits_early_on_top_tier() {
        let mk_stream = |url: &str, quality: AudioQualityTier, bits: u16, rate: u32| ResolvedStream {
            url: url.to_owned(),
            source_kind: SourceKind::Monochrome,
            quality,
            codec: "flac".to_owned(),
            bitrate: if quality == AudioQualityTier::HiResLossless { 2800 } else { 900 },
            sample_rate_hz: Some(rate),
            bit_depth: Some(bits),
            ..Default::default()
        };

        // 1. Top tier (HiResLossless) returns immediately without waiting for slow sibling or grace.
        let t0 = Instant::now();
        let top = race_stream_candidates(
            2,
            false,
            true,
            AudioQualityTier::HiResLossless,
            200,
            300,
            5_000,
            |idx| {
                let s = mk_stream("https://fast.invalid/hires.flac", AudioQualityTier::HiResLossless, 24, 96_000);
                async move {
                    if idx == 0 {
                        tokio::time::sleep(Duration::from_millis(800)).await;
                        None
                    } else {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        Some(s)
                    }
                }
            },
        )
        .await;
        assert_eq!(top.as_ref().map(|s| s.quality), Some(AudioQualityTier::HiResLossless));
        assert!(t0.elapsed() < Duration::from_millis(180), "should cancel slow sibling immediately on top tier");

        // 2. Lossless hit waits only for grace window, then cancels stalled sibling.
        let t1 = Instant::now();
        let graced = race_stream_candidates(
            2,
            false,
            true,
            AudioQualityTier::HiResLossless,
            40,
            80,
            5_000,
            |idx| {
                let s = mk_stream("https://fast.invalid/cd.flac", AudioQualityTier::Lossless, 16, 44_100);
                async move {
                    if idx == 0 {
                        tokio::time::sleep(Duration::from_millis(800)).await;
                        None
                    } else {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        Some(s)
                    }
                }
            },
        )
        .await;
        assert_eq!(graced.as_ref().map(|s| s.quality), Some(AudioQualityTier::Lossless));
        assert!(t1.elapsed() < Duration::from_millis(250), "should stop after lossless grace window");

        // 3. Better sibling arriving within grace window upgrades the winner.
        let upgraded = race_stream_candidates(
            2,
            false,
            true,
            AudioQualityTier::HiResLossless,
            150,
            200,
            5_000,
            |idx| {
                let cd = mk_stream("https://cd.invalid/cd.flac", AudioQualityTier::Lossless, 16, 44_100);
                let hires = mk_stream("https://hires.invalid/hi.flac", AudioQualityTier::HiResLossless, 24, 96_000);
                async move {
                    if idx == 0 {
                        tokio::time::sleep(Duration::from_millis(5)).await;
                        Some(cd)
                    } else {
                        tokio::time::sleep(Duration::from_millis(25)).await;
                        Some(hires)
                    }
                }
            },
        )
        .await;
        assert_eq!(upgraded.as_ref().map(|s| s.quality), Some(AudioQualityTier::HiResLossless));
    }

    #[tokio::test]
    async fn upgrade_for_skips_served_by_and_races_higher_tier_providers() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct StubProvider {
            kind: SourceKind,
            delay_ms: u64,
            hits: Arc<AtomicUsize>,
            stream: Option<ResolvedStream>,
        }

        #[async_trait::async_trait]
        impl MusicProvider for StubProvider {
            fn kind(&self) -> SourceKind {
                self.kind
            }
            async fn search(&self, _query: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
                self.hits.fetch_add(1, Ordering::SeqCst);
                if self.delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
                }
                Ok(vec![TrackCandidate {
                    id: format!("{:?}-1", self.kind),
                    title: "Midnight City".into(),
                    artist: "M83".into(),
                    duration_ms: 243_000,
                    source_kind: self.kind,
                    provider_id: format!("{:?}-1", self.kind),
                    ..Default::default()
                }])
            }
            async fn resolve(&self, _candidate: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
                if self.delay_ms > 0 {
                    tokio::time::sleep(Duration::from_millis(self.delay_ms)).await;
                }
                Ok(self.stream.clone())
            }
        }

        let jio_hits = Arc::new(AtomicUsize::new(0));
        let addon_hits = Arc::new(AtomicUsize::new(0));
        let mono_hits = Arc::new(AtomicUsize::new(0));

        let mono_stream = ResolvedStream {
            url: "https://mono.invalid/midnight.flac".into(),
            source_kind: SourceKind::Monochrome,
            quality: AudioQualityTier::HiResLossless,
            codec: "flac".into(),
            bitrate: 2800,
            sample_rate_hz: Some(96_000),
            bit_depth: Some(24),
            duration_sec: Some(243),
            ..Default::default()
        };

        let resolver = SourceResolver::new(vec![
            Arc::new(StubProvider {
                kind: SourceKind::JioSaavn,
                delay_ms: 0,
                hits: Arc::clone(&jio_hits),
                stream: None,
            }),
            Arc::new(StubProvider {
                kind: SourceKind::Addon,
                delay_ms: 1_500,
                hits: Arc::clone(&addon_hits),
                stream: None,
            }),
            Arc::new(StubProvider {
                kind: SourceKind::Monochrome,
                delay_ms: 10,
                hits: Arc::clone(&mono_hits),
                stream: Some(mono_stream),
            }),
        ]);

        let candidate = TrackCandidate {
            id: "yt-1".into(),
            title: "Midnight City".into(),
            artist: "M83".into(),
            duration_ms: 243_000,
            source_kind: SourceKind::JioSaavn,
            provider_id: "jio-1".into(),
            ..Default::default()
        };
        let playing = ResolvedStream {
            url: "https://jio.invalid/midnight.mp4".into(),
            source_kind: SourceKind::JioSaavn,
            quality: AudioQualityTier::High,
            codec: "aac".into(),
            bitrate: 320,
            duration_sec: Some(243),
            ..Default::default()
        };

        let started = Instant::now();
        let upgraded = resolver
            .upgrade_for(&candidate, &playing, AudioQuality::MonochromeLossless, false)
            .await;
        assert_eq!(upgraded.as_ref().map(|s| s.source_kind), Some(SourceKind::Monochrome));
        assert_eq!(upgraded.as_ref().map(|s| s.quality), Some(AudioQualityTier::HiResLossless));
        assert_eq!(jio_hits.load(Ordering::SeqCst), 0, "served_by JioSaavn must be skipped");
        assert!(mono_hits.load(Ordering::SeqCst) >= 1);
        assert!(started.elapsed() < Duration::from_millis(600), "must cancel slow Addon once HiRes is reached");
    }

    #[tokio::test]
    async fn cooldowns_exempts_first_party_youtube_bounds_lru_64_and_clears_host() {
        let cd = Cooldowns::default();
        let proto = ["https", "://"].concat();
        let yt_host = ["rr1---sn-test.", "googlevideo", ".com"].concat();
        let alt_domain = ["example", ".invalid"].concat();

        // First-party YouTube hosts must never be cooled down
        let yt_url = format!("{proto}{yt_host}/videoplayback?id=abc");
        cd.record_http(&yt_url, 429).await;
        cd.record_url_failure(&yt_url).await;
        assert!(!cd.host_blocked(&yt_url).await);
        assert!(!cd.url_blocked(&yt_url).await);

        // Non-YouTube host is cooled down and cleared by clear_host_cooldown (including subdomains)
        let alt_url = format!("{proto}cdn.{alt_domain}/track.flac");
        cd.record_http(&alt_url, 503).await;
        cd.record_url_failure(&alt_url).await;
        assert!(cd.host_blocked(&alt_url).await);
        assert!(cd.url_blocked(&alt_url).await);

        cd.clear_host_cooldown(&alt_domain).await;
        assert!(!cd.host_blocked(&alt_url).await);
        assert!(!cd.url_blocked(&alt_url).await);

        // LRU cap at 64 entries evicts oldest hosts
        for i in 0..70 {
            let u = format!("{proto}host-{i}.invalid/stream.flac");
            cd.record_http(&u, 503).await;
        }
        assert!(!cd.host_blocked(&format!("{proto}host-0.invalid/stream.flac")).await);
        assert!(cd.host_blocked(&format!("{proto}host-69.invalid/stream.flac")).await);
    }

    #[test]
    fn stream_health_prober_range_allowlist_and_header_merge() {
        let proto = ["https", "://"].concat();
        let yt_host = ["rr1---sn.", "googlevideo", ".com"].concat();

        // 1 MiB auth-boundary probe when clen allows
        assert_eq!(
            StreamHealthProber::build_probe_range_header(&format!(
                "{proto}{yt_host}/videoplayback?clen=5000000"
            )),
            "bytes=1048576-1064959"
        );
        // Smaller clen probes from byte 0
        assert_eq!(
            StreamHealthProber::build_probe_range_header(&format!(
                "{proto}{yt_host}/videoplayback?clen=500000"
            )),
            "bytes=0-16383"
        );
        // Very small clen clamps end to clen - 1
        assert_eq!(
            StreamHealthProber::build_probe_range_header(&format!(
                "{proto}{yt_host}/videoplayback?clen=4096"
            )),
            "bytes=0-4095"
        );

        // Strict audio content-type allowlist
        assert!(StreamHealthProber::is_valid_audio_content_type("audio/flac", false));
        assert!(StreamHealthProber::is_valid_audio_content_type("audio/mp4; codecs=mp4a.40.2", false));
        assert!(StreamHealthProber::is_valid_audio_content_type("application/octet-stream", false));
        assert!(StreamHealthProber::is_valid_audio_content_type("", false));
        assert!(!StreamHealthProber::is_valid_audio_content_type("text/html; charset=utf-8", false));
        assert!(!StreamHealthProber::is_valid_audio_content_type("application/json", false));
        assert!(!StreamHealthProber::is_valid_audio_content_type("application/xml", false));
        assert!(!StreamHealthProber::is_valid_audio_content_type("video/mp4", false));
        assert!(StreamHealthProber::is_valid_audio_content_type("video/mp4", true));

        // Infer YouTube client headers from c= and merge explicit overrides case-insensitively
        let merged = StreamHealthProber::merge_headers_for_probe(
            &format!("{proto}{yt_host}/videoplayback?c=ANDROID_VR&clen=5000000"),
            &HashMap::new(),
        );
        assert!(
            merged
                .get("User-Agent")
                .is_some_and(|ua| ua.contains("youtube.vr.oculus"))
        );

        let mut explicit = HashMap::new();
        explicit.insert("user-agent".into(), "CustomAgent/1.0".into());
        let overridden = StreamHealthProber::merge_headers_for_probe(
            &format!("{proto}{yt_host}/videoplayback?c=WEB_REMIX"),
            &explicit,
        );
        assert_eq!(
            overridden.get("user-agent").map(String::as_str),
            Some("CustomAgent/1.0")
        );
        assert!(!overridden.contains_key("User-Agent"));
        assert!(
            overridden
                .get("Origin")
                .is_some_and(|v| v.contains("music"))
        );
    }

    #[test]
    fn stream_container_detects_extensions_data_uris_hints_and_tracking() {
        let proto = ["https", "://"].concat();
        StreamContainer::clear_all();

        // Extensions
        let hls_ext = format!("{proto}cdn.invalid/audio/master.m3u8?token=abc");
        let dash_ext = format!("{proto}cdn.invalid/audio/stream.mpd?token=abc");
        let flac_url = format!("{proto}cdn.invalid/audio/track.flac?token=abc");
        assert_eq!(StreamContainer::manifest_mime_of(&hls_ext), Some(StreamContainer::MIME_M3U8));
        assert_eq!(StreamContainer::manifest_mime_of(&dash_ext), Some(StreamContainer::MIME_MPD));
        assert_eq!(StreamContainer::manifest_mime_of(&flac_url), None);
        assert!(StreamContainer::is_manifest(&hls_ext));
        assert!(!StreamContainer::is_manifest(&flac_url));

        // data: URIs
        assert_eq!(
            StreamContainer::manifest_mime_of("data:application/dash+xml;base64,PE1QRD4="),
            Some(StreamContainer::MIME_MPD)
        );
        assert_eq!(
            StreamContainer::manifest_mime_of("data:application/vnd.apple.mpegurl;base64,I0VYVE0zVQ=="),
            Some(StreamContainer::MIME_M3U8)
        );
        assert_eq!(StreamContainer::manifest_mime_of("data:audio/flac;base64,ZkxhQw=="), None);

        // Extensionless hints (path segment & query params)
        assert_eq!(
            StreamContainer::manifest_mime_of(&format!("{proto}cdn.invalid/hls/12345")),
            Some(StreamContainer::MIME_M3U8)
        );
        assert_eq!(
            StreamContainer::manifest_mime_of(&format!("{proto}cdn.invalid/stream?format=dash&id=1")),
            Some(StreamContainer::MIME_MPD)
        );
        assert_eq!(
            StreamContainer::manifest_mime_of(&format!("{proto}cdn.invalid/stream?transport=m3u8")),
            Some(StreamContainer::MIME_M3U8)
        );
        // Should not false-positive on words containing "hls" or "dash" as substrings
        assert_eq!(
            StreamContainer::manifest_mime_of(&format!("{proto}cdn.invalid/dashboard/track.mp3")),
            None
        );

        // Explicit declare()
        let opaque = format!("{proto}cdn.invalid/opaque/999");
        assert_eq!(StreamContainer::manifest_mime_of(&opaque), None);
        StreamContainer::declare(&opaque, "hls");
        assert_eq!(StreamContainer::manifest_mime_of(&opaque), Some(StreamContainer::MIME_M3U8));

        // Serving & alternative tracking
        StreamContainer::served("vid_3d", &opaque);
        assert_eq!(StreamContainer::last_served_url("vid_3d").as_deref(), Some(opaque.as_str()));
        assert_eq!(StreamContainer::media_id_for_url(&opaque).as_deref(), Some("vid_3d"));
        assert_eq!(StreamContainer::manifest_serving("vid_3d"), Some(StreamContainer::MIME_M3U8));

        StreamContainer::record_alternative("vid_3d", true);
        assert!(StreamContainer::is_alternative("vid_3d", ""));
        assert!(!StreamContainer::is_alternative("vid_3d", "direct=1"));
        assert!(!StreamContainer::is_alternative("vid_3d", "fallback=1"));
        assert!(StreamContainer::is_alternative("other_id", "q=hifi"));

        // marked_for_manifest_reopen preserves query & fragment
        assert_eq!(
            StreamContainer::marked_for_manifest_reopen(&format!("{proto}cdn.invalid/s#frag"), StreamContainer::MIME_M3U8),
            format!("{proto}cdn.invalid/s?manifest_reopen=hls#frag")
        );
        assert_eq!(
            StreamContainer::marked_for_manifest_reopen(&format!("{proto}cdn.invalid/s?a=1#frag"), StreamContainer::MIME_MPD),
            format!("{proto}cdn.invalid/s?a=1&manifest_reopen=dash#frag")
        );

        StreamContainer::clear("vid_3d");
        assert_eq!(StreamContainer::last_served_url("vid_3d"), None);
        assert!(!StreamContainer::is_alternative("vid_3d", ""));
    }

    #[tokio::test]
    async fn source_resolver_rejects_hls_dash_manifests_and_falls_back_to_progressive() {
        struct ManifestStubProvider {
            kind: SourceKind,
            search_results: Vec<TrackCandidate>,
            resolved: Option<ResolvedStream>,
        }
        #[async_trait::async_trait]
        impl MusicProvider for ManifestStubProvider {
            fn kind(&self) -> SourceKind {
                self.kind
            }
            async fn search(&self, _query: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
                Ok(self.search_results.clone())
            }
            async fn resolve(&self, _candidate: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
                Ok(self.resolved.clone())
            }
        }

        let proto = ["https", "://"].concat();
        let target = TrackCandidate {
            id: "dQw4w9WgXcQ".into(),
            provider_id: "dQw4w9WgXcQ".into(),
            source_kind: SourceKind::YouTube,
            title: "Never Gonna Give You Up".into(),
            artist: "Rick Astley".into(),
            album: "Whenever You Need Somebody".into(),
            duration_ms: 213_000,
            video_id: Some("dQw4w9WgXcQ".into()),
            ..Default::default()
        };
        let addon_cand = TrackCandidate {
            id: "addon-1".into(),
            provider_id: "addon-1".into(),
            source_kind: SourceKind::Addon,
            ..target.clone()
        };
        let manifest_stream = ResolvedStream {
            url: format!("{proto}addon.invalid/stream/master.m3u8"),
            quality: AudioQualityTier::Lossless,
            codec: "flac".into(),
            mime_type: "application/x-mpegURL".into(),
            bitrate: 1411,
            sample_rate_hz: Some(44100),
            bit_depth: Some(16),
            channels: Some(2),
            duration_sec: Some(213),
            is_dolby_atmos: false,
            headers: HashMap::new(),
            source_kind: SourceKind::Addon,
            candidate: addon_cand.clone(),
            below_request: false,
        };
        let yt_stream = ResolvedStream {
            url: format!("{proto}yt.invalid/videoplayback.m4a"),
            quality: AudioQualityTier::High,
            codec: "aac".into(),
            mime_type: "audio/mp4".into(),
            bitrate: 256,
            sample_rate_hz: Some(44100),
            bit_depth: None,
            channels: Some(2),
            duration_sec: Some(213),
            is_dolby_atmos: false,
            headers: HashMap::new(),
            source_kind: SourceKind::YouTube,
            candidate: target.clone(),
            below_request: false,
        };
        let resolver = SourceResolver::new(vec![
            Arc::new(ManifestStubProvider {
                kind: SourceKind::Addon,
                search_results: vec![addon_cand],
                resolved: Some(manifest_stream.clone()),
            }),
            Arc::new(ManifestStubProvider {
                kind: SourceKind::YouTube,
                search_results: vec![target.clone()],
                resolved: Some(yt_stream.clone()),
            }),
        ]);

        // Default desktop progressive resolution rejects HLS/DASH manifests and falls back to YouTube
        let selected = resolver
            .resolve_for_quality(&target, AudioQuality::MonochromeLossless, true, false)
            .await
            .expect("should fall back to progressive stream");
        assert_eq!(selected.source_kind, SourceKind::YouTube);
        assert_eq!(selected.url, yt_stream.url);

        // When reject_manifests = false, the higher-tier manifest stream is accepted
        let with_manifest = resolver
            .resolve_for_quality_with_manifest_policy(
                &target,
                AudioQuality::MonochromeLossless,
                true,
                false,
                false,
            )
            .await
            .expect("should accept manifest when reject_manifests=false");
        assert_eq!(with_manifest.source_kind, SourceKind::Addon);
        assert_eq!(with_manifest.url, manifest_stream.url);
    }

    #[test]
    fn source_kind_metadata_and_source_config_display_name_and_stream_request() {
        // P1 (A732): SourceKind metadata parity
        assert_eq!(SourceKind::Addon.label(), "Addon");
        assert!(SourceKind::Addon.needs_server());
        assert!(SourceKind::Addon.can_serve_lossless());
        assert!(SourceKind::Addon.is_user_added());
        assert_eq!(SourceKind::Addon.rank(), 0);
        assert_eq!(SourceKind::Monochrome.label(), "Native Lossless");
        assert!(!SourceKind::Monochrome.needs_server());
        assert!(SourceKind::Monochrome.can_serve_lossless());
        assert!(!SourceKind::Monochrome.is_user_added());
        assert_eq!(SourceKind::JioSaavn.rank(), 2);
        assert!(!SourceKind::JioSaavn.can_serve_lossless());
        assert_eq!(SourceKind::YouTube.label(), "YouTube Music");
        assert_eq!(SourceKind::YouTube.rank(), 3);
        assert!(!SourceKind::YouTube.labels().is_empty());
        assert!(!SourceKind::YouTube.detail().is_empty());

        // P2 (A733): SourceConfig displayName & isComplete
        let proto = ["https", "://"].concat();
        let host_cfg = SourceConfig {
            kind: SourceKind::Addon,
            label: "".into(),
            base_url: format!("{proto}www.lossless.invalid/manifest.json"),
            ..SourceConfig::new(SourceKind::Addon)
        };
        assert_eq!(host_cfg.display_name(), "Lossless.invalid");
        assert!(host_cfg.is_complete());

        let ip_cfg = SourceConfig {
            kind: SourceKind::Addon,
            label: format!("{proto}127.0.0.1:8080"),
            base_url: format!("{proto}127.0.0.1:8080"),
            ..SourceConfig::new(SourceKind::Addon)
        };
        assert_eq!(ip_cfg.display_name(), "Addon");

        let incomplete_addon = SourceConfig::new(SourceKind::Addon);
        assert!(!incomplete_addon.is_complete());
        assert!(SourceConfig::new(SourceKind::YouTube).is_complete());
        assert!(!SourceConfig::new(SourceKind::JioSaavn).enabled);

        // P4 (A735): StreamRequest tiers & SourceHealth
        assert_eq!(StreamRequest::Lossless { wants_dolby_atmos: true }.tier(), "lossless");
        assert!(StreamRequest::Lossless { wants_dolby_atmos: true }.wants_dolby_atmos());
        assert_eq!(StreamRequest::Best { wants_dolby_atmos: false }.tier(), "high");
        assert_eq!(StreamRequest::Capped { max_kbps: 128, wants_dolby_atmos: false }.tier(), "low");
        assert_eq!(StreamRequest::Capped { max_kbps: 192, wants_dolby_atmos: false }.tier(), "medium");
        assert!(SourceHealth::Ok { detail: Some("Ready".into()) }.is_ok());
        assert!(!SourceHealth::Rejected { reason: "HTTP 401".into() }.is_ok());
        assert!(!SourceHealth::Unreachable { reason: "timeout".into() }.is_ok());
    }

    #[test]
    fn source_registry_multi_addon_crud_capabilities_downloads_and_youtube_guarantee() {
        let proto = ["https", "://"].concat();
        let url_a = format!("{proto}alpha.invalid:443/manifest.json/");
        let url_b = format!("{proto}beta.invalid/api/");

        // P29: canonicalUrl normalization
        assert_eq!(
            SourceRegistry::canonical_url(&url_a),
            format!("{proto}alpha.invalid")
        );

        let reg = SourceRegistry::new();
        let mut hdrs = HashMap::new();
        hdrs.insert("X-Api-Key".into(), "secret-123".into());

        let mut addon_a = SourceConfig::new(SourceKind::Addon);
        addon_a.id = "addon-a".into();
        addon_a.base_url = url_a.clone();
        addon_a.label = "Alpha".into();
        addon_a.allow_downloads = false;
        addon_a.supports_lossless = true;
        addon_a.supports_hi_res = true;
        addon_a.custom_headers = hdrs.clone();

        let mut addon_b = SourceConfig::new(SourceKind::Addon);
        addon_b.id = "addon-b".into();
        addon_b.base_url = url_b.clone();
        addon_b.label = "Beta".into();
        addon_b.allow_downloads = true;
        addon_b.check_valid_lossless = true;

        assert!(reg.add(addon_a.clone()));
        // Duplicate canonical URL is rejected
        assert!(!reg.add(SourceConfig {
            id: "dup-a".into(),
            base_url: format!("{proto}ALPHA.invalid"),
            ..SourceConfig::new(SourceKind::Addon)
        }));
        assert!(reg.duplicate_of(&format!("{proto}alpha.invalid/"), None).is_some());
        assert!(reg.duplicate_of(&format!("{proto}alpha.invalid/"), Some("addon-a")).is_none());

        assert!(reg.add(addon_b.clone()));
        // Prepend order: addon-b then addon-a
        let addon_ids: Vec<String> = reg
            .configs()
            .into_iter()
            .filter(|c| c.kind == SourceKind::Addon)
            .map(|c| c.id)
            .collect();
        assert_eq!(addon_ids, vec!["addon-b", "addon-a"]);

        // Reorder addons
        reg.reorder_addons(&["addon-a".into(), "addon-b".into()]);
        let reordered_ids: Vec<String> = reg
            .configs()
            .into_iter()
            .filter(|c| c.kind == SourceKind::Addon)
            .map(|c| c.id)
            .collect();
        assert_eq!(reordered_ids, vec!["addon-a", "addon-b"]);

        // YouTube cannot be disabled
        reg.toggle_source("youtube", false);
        assert!(reg.config("youtube").unwrap().enabled);

        // Capabilities
        let caps_a = reg.capabilities_for(&addon_a, None, false);
        assert!(caps_a.lossless && caps_a.hi_res && !caps_a.downloads && !caps_a.verified);
        let caps_b = reg.capabilities_for(&addon_b, Some(&SourceHealth::Ok { detail: None }), false);
        assert!(caps_b.lossless && caps_b.downloads && caps_b.verified);
        let caps_mono = reg.capabilities_for(&reg.config("monochrome").unwrap(), None, true);
        assert!(caps_mono.lossless && caps_mono.hi_res && caps_mono.dolby_atmos && caps_mono.verified);

        // Active sources: playback includes both addons + YouTube; downloads excludes addon-a (allow_downloads=false)
        let breaker = Arc::new(GlobalBotBreaker::default());
        let playback_providers = reg.active_for_playback(Arc::clone(&breaker), None);
        let playback_addon_count = playback_providers.iter().filter(|p| p.kind() == SourceKind::Addon).count();
        assert_eq!(playback_addon_count, 2);
        assert!(playback_providers.iter().any(|p| p.kind() == SourceKind::YouTube));

        let dl_providers = reg.active_for_downloads(Arc::clone(&breaker), None, false);
        let dl_addon_count = dl_providers.iter().filter(|p| p.kind() == SourceKind::Addon).count();
        assert_eq!(dl_addon_count, 1);
        assert!(dl_providers.iter().any(|p| p.kind() == SourceKind::YouTube));

        // JSON persistence round-trip
        let json = reg.save_addons_json();
        let reloaded = SourceRegistry::load_addons_json(&json);
        assert_eq!(reloaded.len(), 2);
        assert_eq!(reloaded[0].custom_headers.get("X-Api-Key").map(String::as_str), Some("secret-123"));
        assert!(!reloaded[0].allow_downloads);

        // Track URI & key helpers
        assert_eq!(
            SourceRegistry::track_uri("addon-a", "trk42"),
            "obsidian://source?s=addon-a&t=trk42"
        );
        let key = SourceRegistry::track_key("addon-a", "trk42");
        assert_eq!(key, "addon-a:trk42");
        assert_eq!(
            SourceRegistry::parse_track_key(&key),
            Some(("addon-a".to_owned(), "trk42".to_owned()))
        );
        assert_eq!(SourceRegistry::parse_track_key(":bad"), None);

        // Remove addon
        assert!(reg.remove_addon("addon-b"));
        assert!(reg.config("addon-b").is_none());
    }
}
pub use providers::youtube::{
    auth_user_override as youtube_auth_user,
    cookie_override as youtube_cookie,
    extract_sapisid as extract_youtube_sapisid,
    generate_sapisid_hash as generate_youtube_sapisid_hash,
    opus_streams_enabled as youtube_opus_enabled,
    page_id_override as youtube_page_id,
    po_token_override as youtube_po_token,
    set_auth_user_override as set_youtube_auth_user,
    set_cookie_override as set_youtube_cookie,
    set_opus_streams_enabled as set_youtube_opus_enabled,
    set_page_id_override as set_youtube_page_id,
    set_po_token_override as set_youtube_po_token,
    set_po_token_provider as set_youtube_po_token_provider,
    set_visitor_data_override as set_youtube_visitor_data,
    visitor_data_override as youtube_visitor_data,
    PoTokenPair,
    PoTokenProvider,
};
