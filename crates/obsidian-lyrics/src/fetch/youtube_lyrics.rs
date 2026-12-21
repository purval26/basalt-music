use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::json;

use crate::fetch::http::{lyrics_get, shared_client};
use crate::models::LyricLine;
use crate::provider;

static YOUTUBE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[A-Za-z0-9_-]{11}$").expect("valid regex"));

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlayerResponse {
    captions: Option<Captions>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Captions {
    player_captions_tracklist_renderer: Option<TracklistRenderer>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TracklistRenderer {
    caption_tracks: Option<Vec<CaptionTrack>>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptionTrack {
    pub base_url: Option<String>,
    pub kind: Option<String>,
}

/// Picks the best caption track: prefers manual tracks over auto-generated (`kind == "asr"`).
pub fn select_best_caption_track(tracks: &[CaptionTrack]) -> Option<&CaptionTrack> {
    tracks
        .iter()
        .find(|t| {
            t.kind.as_deref() != Some("asr")
                && t.base_url.as_deref().map(|u| !u.is_empty()).unwrap_or(false)
        })
        .or_else(|| {
            tracks
                .iter()
                .find(|t| t.base_url.as_deref().map(|u| !u.is_empty()).unwrap_or(false))
        })
}

/// Timed YouTube transcript/captions for the playing video via InnerTube `/player`.
pub struct YouTubeTranscriptLyrics;

impl YouTubeTranscriptLyrics {
    pub async fn lyrics(video_id: &str) -> Option<Vec<LyricLine>> {
        if !YOUTUBE_ID.is_match(video_id) {
            return None;
        }
        let payload = json!({
            "context": {
                "client": {
                    "clientName": "WEB",
                    "clientVersion": "2.20250101.00.00",
                    "hl": "en",
                    "gl": "US"
                }
            },
            "videoId": video_id
        });
        let resp = shared_client()
            .post("https://www.youtube.com/youtubei/v1/player?prettyPrint=false")
            .json(&payload)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let parsed: PlayerResponse = resp.json().await.ok()?;
        let tracks = parsed
            .captions?
            .player_captions_tracklist_renderer?
            .caption_tracks?;
        let best = select_best_caption_track(&tracks)?;
        let base_url = best.base_url.as_deref()?;
        let content = lyrics_get(base_url).await?;
        provider::parse(&content).filter(|lines| !lines.is_empty())
    }
}

/// Plain/caption fallback exposed for YouTube Music.
pub struct YouTubeMusicLyrics;

impl YouTubeMusicLyrics {
    pub async fn lyrics(video_id: &str) -> Option<Vec<LyricLine>> {
        YouTubeTranscriptLyrics::lyrics(video_id).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_manual_caption_track_over_asr() {
        let tracks = vec![
            CaptionTrack {
                base_url: Some("https://example.com/auto".into()),
                kind: Some("asr".into()),
            },
            CaptionTrack {
                base_url: Some("https://example.com/manual".into()),
                kind: None,
            },
        ];
        assert_eq!(
            select_best_caption_track(&tracks).and_then(|t| t.base_url.as_deref()),
            Some("https://example.com/manual")
        );
    }
}
