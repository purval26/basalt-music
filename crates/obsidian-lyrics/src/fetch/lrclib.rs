use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::lrc::parse_lrc;
use crate::models::LyricLine;

const BASE: &str = "https://lrclib.net/api";

static NOISE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\((?:from|feat\.?|official|lyrical|video|audio|remix)[^)]*\)|\[[^]]*]|\b(?:official (?:video|audio|music video)|lyrical|full song|4k video)\b",
    )
    .expect("valid regex")
});
static WHITESPACE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LrcLibHit {
    synced_lyrics: Option<String>,
    duration: Option<f64>,
}

/// Lyrics from LRCLIB — a free, key-less, community lyrics database.
pub struct LrcLib;

impl LrcLib {
    pub async fn lyrics(title: &str, artist: &str, duration_ms: i64) -> Option<Vec<LyricLine>> {
        let clean_title = clean(title);
        let clean_artist = clean(artist);
        let seconds = (duration_ms / 1000).max(0);

        let synced = match exact_match(&clean_title, &clean_artist, seconds).await {
            Some(s) if !s.trim().is_empty() => Some(s),
            _ => best_search_hit(&clean_title, &clean_artist, seconds).await,
        }?;

        let lines = parse_lrc(&synced);
        if lines.is_empty() {
            None
        } else {
            Some(lines)
        }
    }
}

async fn exact_match(title: &str, artist: &str, seconds: i64) -> Option<String> {
    let mut url = Url::parse(&format!("{BASE}/get")).ok()?;
    url.query_pairs_mut()
        .append_pair("track_name", title)
        .append_pair("artist_name", artist)
        .append_pair("duration", &seconds.to_string());
    let body = lyrics_get(url.as_str()).await?;
    let hit: LrcLibHit = serde_json::from_str(&body).ok()?;
    hit.synced_lyrics.filter(|s| !s.trim().is_empty())
}

async fn best_search_hit(title: &str, artist: &str, seconds: i64) -> Option<String> {
    let mut url = Url::parse(&format!("{BASE}/search")).ok()?;
    url.query_pairs_mut()
        .append_pair("track_name", title)
        .append_pair("artist_name", artist);
    let body = lyrics_get(url.as_str()).await?;
    let hits: Vec<LrcLibHit> = serde_json::from_str(&body).ok()?;
    hits.into_iter()
        .filter(|h| {
            h.synced_lyrics
                .as_deref()
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false)
        })
        .min_by(|a, b| {
            let da = (a.duration.unwrap_or(0.0) - seconds as f64).abs();
            let db = (b.duration.unwrap_or(0.0) - seconds as f64).abs();
            da.total_cmp(&db)
        })
        .and_then(|h| h.synced_lyrics)
}

fn clean(value: &str) -> String {
    let stripped = NOISE.replace_all(value, " ");
    let before_pipe = stripped.split(" | ").next().unwrap_or(&stripped);
    let collapsed = WHITESPACE.replace_all(before_pipe, " ");
    let trimmed = collapsed.trim();
    if trimmed.is_empty() {
        value.to_string()
    } else {
        trimmed.to_string()
    }
}
