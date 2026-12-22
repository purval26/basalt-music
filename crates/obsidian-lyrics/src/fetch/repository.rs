use std::collections::{HashSet, VecDeque};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::task::JoinHandle;

use crate::fetch::better_lyrics::BetterLyrics;
use crate::fetch::bini_lyrics::{BiniLyrics, Hit as BiniHit};
use crate::fetch::genius::Genius;
use crate::fetch::http::SharedDocuments;
use crate::fetch::kugou::KuGou;
use crate::fetch::lrc_red::LrcRed;
use crate::fetch::lrclib::LrcLib;
use crate::fetch::lyrics_plus::LyricsPlus;
use crate::fetch::megalobiz::Megalobiz;
use crate::fetch::musixmatch::Musixmatch;
use crate::fetch::paxsenix::PaxSenix;
use crate::fetch::query::{artist_for_lyrics_search, for_lyrics_search};
use crate::fetch::unison::Unison;
use crate::fetch::youtube_lyrics::{YouTubeMusicLyrics, YouTubeTranscriptLyrics};
use crate::models::{with_background_vocals, LyricLine, LyricsSource};

const IDENTIFY_TIMEOUT: Duration = Duration::from_millis(2_500);
const REMEMBERED_ISRCS: usize = 100;

static ISRC_CACHE: LazyLock<Mutex<VecDeque<(String, String)>>> =
    LazyLock::new(|| Mutex::new(VecDeque::with_capacity(REMEMBERED_ISRCS)));

fn get_cached_isrc(video_id: &str) -> Option<String> {
    if video_id.is_empty() {
        return None;
    }
    let mut cache = ISRC_CACHE.lock().ok()?;
    let pos = cache.iter().position(|(k, _)| k == video_id)?;
    let entry = cache.remove(pos)?;
    let value = entry.1.clone();
    cache.push_back(entry);
    Some(value)
}

fn remember_isrc(video_id: &str, isrc: Option<&str>) {
    let Some(code) = isrc.filter(|s| !s.trim().is_empty()) else {
        return;
    };
    if video_id.is_empty() {
        return;
    }
    if let Ok(mut cache) = ISRC_CACHE.lock() {
        if let Some(pos) = cache.iter().position(|(k, _)| k == video_id) {
            cache.remove(pos);
        }
        cache.push_back((video_id.to_string(), code.to_string()));
        while cache.len() > REMEMBERED_ISRCS {
            cache.pop_front();
        }
    }
}

/// Lyrics and the source that provided them.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsResult {
    pub source: LyricsSource,
    pub lines: Vec<LyricLine>,
}

/// Parameters for multi-provider lyrics resolution.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricsRequest {
    #[serde(default)]
    pub video_id: String,
    pub title: String,
    pub artist: String,
    #[serde(default)]
    pub duration_ms: i64,
    #[serde(default)]
    pub album: Option<String>,
    #[serde(default)]
    pub isrc: Option<String>,
    #[serde(default)]
    pub sources: Option<Vec<LyricsSource>>,
    #[serde(default)]
    pub order: Option<Vec<LyricsSource>>,
    #[serde(default)]
    pub prioritize_syllable_sync: bool,
}

/// Sources currently backed by desktop HTTP fetchers.
pub const SUPPORTED_SOURCES: &[LyricsSource] = &[
    LyricsSource::LrcRed,
    LyricsSource::BetterLyrics,
    LyricsSource::BetterLyricsPortato,
    LyricsSource::Paxsenix,
    LyricsSource::LyricsPlus,
    LyricsSource::BiniLyrics,
    LyricsSource::Unison,
    LyricsSource::Musixmatch,
    LyricsSource::Kugou,
    LyricsSource::YoutubeTranscript,
    LyricsSource::YoutubeMusic,
    LyricsSource::Lrclib,
    LyricsSource::Megalobiz,
    LyricsSource::Genius,
];

/// Multi-provider lyrics resolver mirroring `LyricsRepository.kt`.
pub struct LyricsRepository;

impl LyricsRepository {
    pub async fn lyrics(req: LyricsRequest) -> Option<LyricsResult> {
        let enabled: HashSet<LyricsSource> = req
            .sources
            .as_deref()
            .map(|s| s.iter().copied().collect())
            .unwrap_or_else(|| SUPPORTED_SOURCES.iter().copied().collect());

        let mut sequence = Vec::new();
        let mut seen = HashSet::new();
        let saved_order = req.order.as_deref().unwrap_or(&[]);
        for &src in saved_order.iter().chain(LyricsSource::offered().iter()) {
            if !src.hidden()
                && enabled.contains(&src)
                && SUPPORTED_SOURCES.contains(&src)
                && seen.insert(src)
            {
                sequence.push(src);
            }
        }
        if sequence.is_empty() {
            return None;
        }

        let search_title = for_lyrics_search(&req.title);
        let search_artist = artist_for_lyrics_search(&req.artist);

        let known_isrc = req
            .isrc
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| get_cached_isrc(&req.video_id));

        let hit = if known_isrc.is_none() {
            identify(
                &req.video_id,
                &search_title,
                &search_artist,
                req.duration_ms,
                req.album.as_deref(),
                &sequence,
            )
            .await
        } else {
            None
        };

        let recording = known_isrc.or_else(|| {
            hit.as_ref()
                .and_then(|h| h.isrc.as_deref())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
        });
        let docs = SharedDocuments::new();

        let mut has_genius = false;
        let mut racing: Vec<(LyricsSource, JoinHandle<Option<LyricsResult>>)> =
            Vec::with_capacity(sequence.len());

        for source in sequence {
            if source == LyricsSource::Genius {
                has_genius = true;
                continue;
            }
            let video_id = req.video_id.clone();
            let title = search_title.clone();
            let artist = search_artist.clone();
            let album = req.album.clone();
            let isrc = recording.clone();
            let hit_clone = hit.clone();
            let docs_clone = docs.clone();
            let duration_ms = req.duration_ms;

            let handle = tokio::spawn(async move {
                let lines = fetch_one(
                    source,
                    &video_id,
                    &title,
                    &artist,
                    duration_ms,
                    album.as_deref(),
                    isrc.as_deref(),
                    hit_clone.as_ref(),
                    &docs_clone,
                )
                .await?;
                Some(LyricsResult {
                    source,
                    lines: with_background_vocals(lines),
                })
            });
            racing.push((source, handle));
        }

        let mut line_synced: Option<LyricsResult> = None;
        let mut chosen: Option<LyricsResult> = None;

        for (_, handle) in &mut racing {
            let Ok(Some(found)) = handle.await else {
                continue;
            };
            if found.lines.iter().any(LyricLine::is_word_synced) {
                chosen = Some(found);
                break;
            }
            if !req.prioritize_syllable_sync && found.lines.iter().any(|l| l.time_ms > 0) {
                chosen = Some(found);
                break;
            }
            if line_synced.is_none() {
                line_synced = Some(found);
            }
        }

        for (_, handle) in racing {
            handle.abort();
        }

        if let Some(res) = chosen.or(line_synced) {
            return Some(res);
        }
        if has_genius {
            if let Some(lines) = Genius::lyrics(&search_title, &search_artist).await {
                return Some(LyricsResult {
                    source: LyricsSource::Genius,
                    lines: with_background_vocals(lines),
                });
            }
        }
        None
    }

    /// Dedicated single-source fetcher used when a provider is selected on demand.
    pub async fn fetch_specific(
        source: LyricsSource,
        video_id: &str,
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
        isrc: Option<&str>,
    ) -> Option<LyricsResult> {
        let search_title = for_lyrics_search(title);
        let search_artist = artist_for_lyrics_search(artist);
        let known_isrc = isrc
            .filter(|s| !s.trim().is_empty())
            .map(str::to_string)
            .or_else(|| get_cached_isrc(video_id));

        let needs_isrc = matches!(
            source,
            LyricsSource::BiniLyrics | LyricsSource::LrcRed | LyricsSource::LyricsPlus
        );
        let hit = if known_isrc.is_none() && needs_isrc {
            identify(
                video_id,
                &search_title,
                &search_artist,
                duration_ms,
                album,
                &[LyricsSource::BiniLyrics],
            )
            .await
        } else {
            None
        };
        let recording = known_isrc.or_else(|| {
            hit.as_ref()
                .and_then(|h| h.isrc.as_deref())
                .filter(|s| !s.trim().is_empty())
                .map(str::to_string)
        });
        let docs = SharedDocuments::new();
        let lines = fetch_one(
            source,
            video_id,
            &search_title,
            &search_artist,
            duration_ms,
            album,
            recording.as_deref(),
            hit.as_ref(),
            &docs,
        )
        .await?;
        Some(LyricsResult {
            source,
            lines: with_background_vocals(lines),
        })
    }
}

async fn identify(
    video_id: &str,
    title: &str,
    artist: &str,
    duration_ms: i64,
    album: Option<&str>,
    sequence: &[LyricsSource],
) -> Option<BiniHit> {
    let needed = sequence.iter().any(|s| {
        matches!(
            s,
            LyricsSource::BiniLyrics | LyricsSource::LrcRed | LyricsSource::LyricsPlus
        )
    });
    if !needed {
        return None;
    }
    let hit = tokio::time::timeout(
        IDENTIFY_TIMEOUT,
        BiniLyrics::identify(title, artist, duration_ms, album, None),
    )
    .await
    .ok()??;
    remember_isrc(video_id, hit.isrc.as_deref());
    Some(hit)
}

#[allow(clippy::too_many_arguments)]
async fn fetch_one(
    source: LyricsSource,
    video_id: &str,
    title: &str,
    artist: &str,
    duration_ms: i64,
    album: Option<&str>,
    isrc: Option<&str>,
    hit: Option<&BiniHit>,
    docs: &SharedDocuments,
) -> Option<Vec<LyricLine>> {
    match source {
        LyricsSource::LrcRed => LrcRed::lyrics(title, artist, duration_ms, isrc, docs).await,
        LyricsSource::BetterLyrics => BetterLyrics::lyrics(title, artist, duration_ms, album).await,
        LyricsSource::BetterLyricsPortato => {
            BetterLyrics::portato(title, artist, duration_ms, album).await
        }
        LyricsSource::LyricsPlus => {
            LyricsPlus::lyrics(title, artist, duration_ms, album, isrc).await
        }
        LyricsSource::BiniLyrics => {
            let matched = match hit {
                Some(h) => match BiniLyrics::lyrics_for(h, docs).await {
                    Some(m) => Some(m),
                    None => BiniLyrics::lyrics(title, artist, duration_ms, album, isrc, docs).await,
                },
                None => BiniLyrics::lyrics(title, artist, duration_ms, album, isrc, docs).await,
            }?;
            remember_isrc(video_id, matched.isrc.as_deref());
            Some(matched.lines)
        }
        LyricsSource::YoutubeTranscript => YouTubeTranscriptLyrics::lyrics(video_id).await,
        LyricsSource::YoutubeMusic => YouTubeMusicLyrics::lyrics(video_id).await,
        LyricsSource::Paxsenix => PaxSenix::lyrics(title, artist, duration_ms).await,
        LyricsSource::Unison => Unison::lyrics(title, artist, duration_ms, album).await,
        LyricsSource::Musixmatch => Musixmatch::lyrics(title, artist, duration_ms).await,
        LyricsSource::Kugou => KuGou::lyrics(title, artist, duration_ms, album).await,
        LyricsSource::Megalobiz => Megalobiz::lyrics(title, artist).await,
        LyricsSource::Genius => Genius::lyrics(title, artist).await,
        LyricsSource::Lrclib => LrcLib::lyrics(title, artist, duration_ms).await,
        _ => None,
    }
}
