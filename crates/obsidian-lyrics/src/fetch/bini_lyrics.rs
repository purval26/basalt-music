use serde::{Deserialize, Serialize};
use url::Url;

use crate::fetch::http::{lyrics_get, SharedDocuments};
use crate::models::LyricLine;
use crate::ttml;

const BASE: &str = "https://lyrics-api.binimum.org/";

#[derive(Debug, Clone)]
pub struct Match {
    pub isrc: Option<String>,
    pub lines: Vec<LyricLine>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Response {
    pub total: Option<i32>,
    pub source: Option<String>,
    pub results: Option<Vec<Hit>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Hit {
    pub track_name: Option<String>,
    pub artist_name: Option<String>,
    pub album_name: Option<String>,
    pub duration: Option<i32>,
    pub isrc: Option<String>,
    pub timing_type: Option<String>,
    #[serde(rename = "lyricsUrl")]
    pub lyrics_url: Option<String>,
}

/// Word-synced TTML lookup matching on recording/ISRC or track metadata.
pub struct BiniLyrics;

impl BiniLyrics {
    pub async fn identify(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
        isrc: Option<&str>,
    ) -> Option<Hit> {
        let mut url = Url::parse(BASE).ok()?;
        {
            let mut pairs = url.query_pairs_mut();
            if let Some(code) = isrc.filter(|c| !c.trim().is_empty()) {
                pairs.append_pair("isrc", code);
            } else {
                pairs.append_pair("track", title).append_pair("artist", artist);
                if let Some(alb) = album.filter(|a| !a.trim().is_empty()) {
                    pairs.append_pair("album", alb);
                }
                let seconds = duration_ms / 1000;
                if seconds > 0 {
                    pairs.append_pair("duration", &seconds.to_string());
                }
            }
        }
        let body = lyrics_get(url.as_str()).await?;
        let response: Response = serde_json::from_str(&body).ok()?;
        response.results?.into_iter().next()
    }

    pub async fn lyrics_for(hit: &Hit, docs: &SharedDocuments) -> Option<Match> {
        let doc_url = hit.lyrics_url.as_deref().filter(|u| !u.trim().is_empty())?;
        let body = docs.get(doc_url).await?;
        let lines = ttml::parse(&body);
        if lines.is_empty() {
            return None;
        }
        Some(Match {
            isrc: hit.isrc.as_deref().filter(|s| !s.trim().is_empty()).map(str::to_string),
            lines,
        })
    }

    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
        isrc: Option<&str>,
        docs: &SharedDocuments,
    ) -> Option<Match> {
        let hit = Self::identify(title, artist, duration_ms, album, isrc).await?;
        Self::lyrics_for(&hit, docs).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserializes_bini_response_with_camel_and_snake_fields() {
        let raw = r#"{
            "total": 1,
            "source": "apple",
            "results": [{
                "track_name": "Blinding Lights",
                "artist_name": "The Weeknd",
                "album_name": "After Hours",
                "duration": 200,
                "isrc": "USUG11904206",
                "timing_type": "syllable",
                "lyricsUrl": "https://example.com/song.ttml"
            }]
        }"#;
        let parsed: Response = serde_json::from_str(raw).expect("valid response");
        assert_eq!(parsed.total, Some(1));
        let hit = &parsed.results.expect("results")[0];
        assert_eq!(hit.isrc.as_deref(), Some("USUG11904206"));
        assert_eq!(hit.lyrics_url.as_deref(), Some("https://example.com/song.ttml"));
    }
}
