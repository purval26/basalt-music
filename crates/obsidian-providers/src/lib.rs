pub mod remote_tester;
pub use remote_tester::{normalize_smb_target, normalize_webdav_url, test_addon_server, test_smb, test_webdav};
pub mod nerd_stats;
pub mod spotify;
pub use spotify::{
    extract_canvas_url_from_json, fetch_spotify_canvas_url, parse_spotify_embed_html,
    parse_spotify_target, parse_youtube_playlist_id, scrape_spotify, ImportReconciliation,
    ScrapedSpotifyResult, ScrapedTrack, SpotifyTarget, SpotifyTargetKind,
};
pub use nerd_stats::{NerdStatsSnapshot, NerdStatsState};
use std::{
    collections::{HashMap, VecDeque},
    sync::{Arc, OnceLock},
    time::{Duration, Instant},
};

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;
use url::Url;

#[cfg(debug_assertions)]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {{ eprintln!("[obsidian-dev][providers] {}", format_args!($($arg)*)); }};
}
#[cfg(not(debug_assertions))]
#[macro_export]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        ()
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
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchPage {
    pub results: Vec<TrackCandidate>,
    pub continuation_token: Option<String>,
    pub spell_correction: Option<String>,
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
    pub headers: HashMap<String, String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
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
        Ok(SearchPage {
            results: Vec::new(),
            continuation_token: None,
            spell_correction: None,
        })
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

#[derive(Default)]
pub struct Cooldowns {
    hosts: Mutex<HashMap<String, Instant>>,
    urls: Mutex<HashMap<String, Instant>>,
}
impl Cooldowns {
    pub async fn record_http(&self, url: &str, status: u16) {
        if let Ok(parsed) = Url::parse(url) {
            if matches!(status, 429 | 502 | 503 | 504) {
                self.hosts.lock().await.insert(
                    parsed.host_str().unwrap_or_default().to_owned(),
                    Instant::now() + Duration::from_millis(HOST_TRANSIENT_COOLDOWN_MS),
                );
            }
        }
    }
    pub async fn host_blocked(&self, url: &str) -> bool {
        let Some(host) = Url::parse(url)
            .ok()
            .and_then(|u| u.host_str().map(str::to_owned))
        else {
            return false;
        };
        self.hosts
            .lock()
            .await
            .get(&host)
            .is_some_and(|until| *until > Instant::now())
    }
    pub async fn record_url_failure(&self, url: &str) {
        self.urls.lock().await.insert(
            url.to_owned(),
            Instant::now() + Duration::from_millis(URL_FAILURE_COOLDOWN_MS),
        );
    }
    pub async fn url_blocked(&self, url: &str) -> bool {
        self.urls
            .lock()
            .await
            .get(url)
            .is_some_and(|until| *until > Instant::now())
    }
}

#[derive(Clone)]
pub struct StreamHealthProber {
    client: reqwest::Client,
}
impl Default for StreamHealthProber {
    fn default() -> Self {
        Self {
            client: shared_http_client(),
        }
    }
}
impl StreamHealthProber {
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
        let mut request = self
            .client
            .get(url)
            .timeout(Duration::from_millis(2_500))
            .header(reqwest::header::RANGE, "bytes=0-63");
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let mut response = request.send().await?;
        let status = response.status();
        if !status.is_success() && status != reqwest::StatusCode::PARTIAL_CONTENT {
            if let Some(cd) = cooldowns {
                cd.record_http(url, status.as_u16()).await;
            }
            crate::dev_log!("stream probe failed: status={status}");
            return Err(ProviderError::Response(format!(
                "stream probe returned {status}"
            )));
        }
        if let Some(ct) = response
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(|s| s.to_ascii_lowercase())
        {
            if ct.contains("text/html")
                || ct.contains("application/json")
                || ct.contains("text/plain")
            {
                crate::dev_log!("stream probe rejected non-audio content-type: {ct}");
                return Err(ProviderError::Response(format!(
                    "stream probe returned non-audio content-type: {ct}"
                )));
            }
        }
        let _ = response.chunk().await?;
        Ok(())
    }
}

fn fold_match_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut last_space = true;
    for ch in input.trim().to_lowercase().chars() {
        let folded = match ch {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'ç' => 'c',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ñ' => 'n',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            'ý' | 'ÿ' => 'y',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        };
        if folded == ' ' {
            if !last_space {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(folded);
            last_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn titles_match(candidate_title: &str, expected_folded: &str) -> bool {
    let item = fold_match_text(candidate_title);
    if item == expected_folded {
        return true;
    }
    if expected_folded.is_empty() {
        return false;
    }
    item.starts_with(&format!("{expected_folded} "))
        || item.ends_with(&format!(" {expected_folded}"))
        || item.contains(&format!(" {expected_folded} "))
}

fn source_rank(kind: SourceKind) -> u8 {
    match kind {
        SourceKind::Addon => 0,
        SourceKind::Monochrome => 1,
        SourceKind::JioSaavn => 2,
        SourceKind::YouTube => 3,
    }
}

pub struct SourceResolver {
    providers: Vec<Arc<dyn MusicProvider>>,
    pub breaker: Arc<GlobalBotBreaker>,
    pub prober: StreamHealthProber,
    pub cooldowns: Arc<Cooldowns>,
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
        }
    }
    pub async fn search(&self, query: &str) -> Vec<TrackCandidate> {
        self.search_page(query, None, None).await.results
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
        if continuation.is_some() {
            let Some(provider) = self.providers.iter().find(|provider| provider.kind() == SourceKind::YouTube) else {
                return SearchPage::default();
            };
            return match provider.search_page(trimmed, filter_params, continuation).await {
                Ok(mut page) => {
                    page.results = crate::ranking::rank_results(
                        page.results,
                        trimmed,
                        &std::collections::HashSet::new(),
                    );
                    page
                }
                Err(error) => {
                    crate::dev_log!("search continuation failed: source=YouTube error={error}");
                    SearchPage::default()
                }
            };
        }
        crate::dev_log!(
            "search started: providers={} query_chars={}",
            self.providers.len(),
            trimmed.chars().count()
        );
        let jobs = self.providers.iter().map(|p| {
            crate::dev_log!("search request: source={:?}", p.kind());
            async move {
                if p.kind() == SourceKind::YouTube {
                    p.search_page(trimmed, filter_params, None).await
                } else if filter_params.is_none() || filter_params == Some("SONGS") {
                    Ok(SearchPage {
                        results: p.search(trimmed).await?,
                        ..SearchPage::default()
                    })
                } else {
                    Ok(SearchPage::default())
                }
            }
        });
        let mut result = Vec::new();
        let mut continuation_token = None;
        let mut spell_correction = None;
        for (provider, job) in self
            .providers
            .iter()
            .zip(futures_util::future::join_all(jobs).await)
        {
            match job {
                Ok(page) => {
                    crate::dev_log!(
                        "search completed: source={:?} results={}",
                        provider.kind(),
                        page.results.len()
                    );
                    result.extend(page.results);
                    if provider.kind() == SourceKind::YouTube {
                        continuation_token = page.continuation_token;
                        spell_correction = page.spell_correction;
                    }
                }
                Err(error) => {
                    crate::dev_log!("search failed: source={:?} error={error}", provider.kind())
                }
            }
        }
        let ranked = crate::ranking::rank_results(result, trimmed, &std::collections::HashSet::new());
        crate::dev_log!("search finished: total_results={}", ranked.len());
        SearchPage {
            results: ranked,
            continuation_token,
            spell_correction,
        }
    }

    pub async fn search_suggestions(&self, query: &str) -> Vec<String> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let jobs = self.providers.iter().map(|provider| provider.suggestions(query));
        let mut suggestions = Vec::new();
        for result in futures_util::future::join_all(jobs).await {
            if let Ok(items) = result {
                for item in items {
                    if !suggestions.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&item)) {
                        suggestions.push(item);
                    }
                }
            }
        }
        suggestions.truncate(8);
        suggestions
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
            continuation_token: None,
            spell_correction: None,
        }
    }

    pub async fn resolve(
        &self,
        candidate: &TrackCandidate,
    ) -> Result<ResolvedStream, ProviderError> {
        crate::dev_log!(
            "resolution started: source={:?} title={:?}",
            candidate.source_kind,
            candidate.title
        );
        // Look up same-title siblings across providers so a low-tier search hit can
        // be upgraded to a lossless match while retaining this candidate as fallback.
        let query = format!("{} {}", candidate.title, candidate.artist);
        let expected = fold_match_text(&candidate.title);
        let artist_hint = fold_match_text(&candidate.artist);
        let has_artist_hint = !artist_hint.is_empty() && artist_hint != "youtube";
        let mut siblings = vec![candidate.clone()];
        for provider in &self.providers {
            match provider.search(&query).await {
                Ok(matches) => {
                    let total = matches.len();
                    let matched: Vec<TrackCandidate> = matches
                        .into_iter()
                        .filter(|item| {
                            // Ignore non-video YouTube browse IDs (playlists/albums/artists like VLPL...).
                            if item.source_kind == SourceKind::YouTube {
                                let pid = if item.provider_id.is_empty() {
                                    item.id.as_str()
                                } else {
                                    item.provider_id.as_str()
                                };
                                if pid.len() != 11
                                    || !pid
                                        .chars()
                                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
                                {
                                    return false;
                                }
                            }
                            if !titles_match(&item.title, &expected) {
                                return false;
                            }
                            let item_title_exact = fold_match_text(&item.title) == expected;
                            let item_artist = fold_match_text(&item.artist);
                            !has_artist_hint
                                || item_title_exact
                                || item_artist.is_empty()
                                || item_artist == "youtube"
                                || item_artist.contains(&artist_hint)
                                || artist_hint.contains(&item_artist)
                        })
                        .collect();
                    crate::dev_log!(
                        "sibling search: source={:?} results={total} matched={}",
                        provider.kind(),
                        matched.len()
                    );
                    siblings.extend(matched);
                }
                Err(error) => crate::dev_log!(
                    "sibling search failed: source={:?} error={error}",
                    provider.kind()
                ),
            }
        }
        siblings.sort_by_key(|item| source_rank(item.source_kind));
        siblings.dedup_by(|a, b| a.source_kind == b.source_kind && a.provider_id == b.provider_id);
        crate::dev_log!("resolve siblings queued: count={}", siblings.len());
        let mut best: Option<ResolvedStream> = None;
        let mut auth_blocked = std::collections::HashSet::<SourceKind>::new();
        for sibling in siblings {
            if auth_blocked.contains(&sibling.source_kind) {
                continue;
            }
            // Once we have a verified lossless stream, skip same/lower ranks.
            // If we only have a lossy High stream from a rank-0 Addon, still allow
            // Monochrome (rank 1) to upgrade to Lossless while skipping JioSaavn/YouTube.
            if let Some(current) = best.as_ref() {
                let sib_rank = source_rank(sibling.source_kind);
                if current.quality >= AudioQualityTier::Lossless
                    && sib_rank >= source_rank(current.source_kind)
                {
                    continue;
                }
                if current.quality >= AudioQualityTier::High
                    && sib_rank >= source_rank(current.source_kind)
                    && sib_rank > source_rank(SourceKind::Monochrome)
                {
                    continue;
                }
            }
            for provider in &self.providers {
                if provider.kind() != sibling.source_kind {
                    continue;
                }
                if provider.kind() == SourceKind::YouTube && !self.breaker.allow().await {
                    continue;
                }
                match provider.resolve(&sibling).await {
                    Ok(Some(stream)) => {
                        if self.cooldowns.host_blocked(&stream.url).await
                            || self.cooldowns.url_blocked(&stream.url).await
                        {
                            crate::dev_log!(
                                "resolved URL skipped due to cooldown: source={:?}",
                                provider.kind()
                            );
                            continue;
                        }
                        if let Err(error) = self
                            .prober
                            .probe_with_cooldowns(&stream.url, &stream.headers, Some(&self.cooldowns))
                            .await
                        {
                            self.cooldowns.record_url_failure(&stream.url).await;
                            crate::dev_log!("stream rejected before selection: source={:?} quality={:?} error={error}", stream.source_kind, stream.quality);
                            continue;
                        }
                        crate::dev_log!(
                            "candidate stream probe passed: source={:?} quality={:?}",
                            stream.source_kind,
                            stream.quality
                        );
                        crate::dev_log!(
                            "provider stream resolved: source={:?} quality={:?}",
                            stream.source_kind,
                            stream.quality
                        );
                        if best
                            .as_ref()
                            .is_none_or(|current| stream.quality > current.quality)
                        {
                            best = Some(stream);
                        }
                        if best
                            .as_ref()
                            .is_some_and(|s| s.quality == AudioQualityTier::HiResLossless)
                        {
                            break;
                        }
                    }
                    Ok(None) => crate::dev_log!(
                        "provider had no playable match: source={:?}",
                        provider.kind()
                    ),
                    Err(error) => {
                        let msg = error.to_string();
                        if msg.contains("401")
                            || msg.contains("403")
                            || msg.to_ascii_lowercase().contains("session required")
                        {
                            crate::dev_log!(
                                "provider skipped for remainder of resolve (auth/session): source={:?} error={msg}",
                                provider.kind()
                            );
                            auth_blocked.insert(provider.kind());
                        } else {
                            crate::dev_log!(
                                "provider resolution failed: source={:?} error={msg}",
                                provider.kind()
                            );
                        }
                    }
                }
            }
            if best
                .as_ref()
                .is_some_and(|s| s.quality == AudioQualityTier::HiResLossless)
            {
                break;
            }
        }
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
        let expected = fold_match_text("São Paulo");
        assert!(titles_match("Sao Paulo", &expected));
        assert!(titles_match("São Paulo (feat. Anitta)", &expected));
        assert!(titles_match("The Weeknd - Sao Paulo (Official)", &expected));
        assert!(!titles_match("Something Else", &expected));
        assert!(source_rank(SourceKind::Addon) < source_rank(SourceKind::Monochrome));
        assert!(source_rank(SourceKind::Monochrome) < source_rank(SourceKind::JioSaavn));
        assert!(source_rank(SourceKind::JioSaavn) < source_rank(SourceKind::YouTube));
    }
}
pub use providers::youtube::{
    opus_streams_enabled as youtube_opus_enabled,
    po_token_override as youtube_po_token,
    set_opus_streams_enabled as set_youtube_opus_enabled,
    set_po_token_override as set_youtube_po_token,
};
