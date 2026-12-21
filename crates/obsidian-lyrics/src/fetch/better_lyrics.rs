use url::Url;

use crate::fetch::http::lyrics_get;
use crate::models::LyricLine;
use crate::provider;

const BASE: &str = "https://lyrics-api.boidu.dev/getLyrics";
const PORTATO: &str = "https://lyrics-api.boidu.dev/qq/getLyrics";

/// Word-synced lyrics via BetterLyrics API (and QQ Music karaoke via Portato).
pub struct BetterLyrics;

impl BetterLyrics {
    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
    ) -> Option<Vec<LyricLine>> {
        fetch(BASE, title, artist, duration_ms, album).await
    }

    /// QQ Music's karaoke timings through BetterLyrics' Portato endpoint.
    pub async fn portato(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
    ) -> Option<Vec<LyricLine>> {
        fetch(PORTATO, title, artist, duration_ms, album).await
    }
}

async fn fetch(
    endpoint: &str,
    title: &str,
    artist: &str,
    duration_ms: i64,
    album: Option<&str>,
) -> Option<Vec<LyricLine>> {
    let mut url = Url::parse(endpoint).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        pairs.append_pair("s", title).append_pair("a", artist);
        let seconds = duration_ms / 1000;
        if seconds > 0 {
            pairs.append_pair("d", &seconds.to_string());
        }
        if let Some(alb) = album.filter(|a| !a.trim().is_empty()) {
            pairs.append_pair("al", alb);
        }
    }
    let body = lyrics_get(url.as_str()).await?;
    provider::parse(&body).filter(|lines| !lines.is_empty())
}
