use serde::Deserialize;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::models::LyricLine;
use crate::lrc::parse_lrc;
use crate::ttml::parse as parse_ttml;

const BASE: &str = "https://unison.boidu.dev/lyrics";

#[derive(Debug, Deserialize)]
struct UnisonResponse {
    success: Option<bool>,
    data: Option<UnisonEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct UnisonEntry {
    lyrics: Option<String>,
    format: Option<String>,
    sync_type: Option<String>,
}

/// Community-submitted lyrics provider mirroring `Unison.kt`.
pub struct Unison;

impl Unison {
    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
        album: Option<&str>,
    ) -> Option<Vec<LyricLine>> {
        let mut url = Url::parse(BASE).ok()?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("song", title);
            pairs.append_pair("artist", artist);
            if let Some(alb) = album.map(str::trim).filter(|s| !s.is_empty()) {
                pairs.append_pair("album", alb);
            }
            let seconds = duration_ms / 1000;
            if seconds > 0 {
                pairs.append_pair("duration", &seconds.to_string());
            }
        }
        let body = lyrics_get(url.as_str()).await?;
        parse_unison_response(&body)
    }
}

pub fn parse_unison_response(body: &str) -> Option<Vec<LyricLine>> {
    let resp: UnisonResponse = serde_json::from_str(body).ok()?;
    if resp.success != Some(true) {
        return None;
    }
    let entry = resp.data?;
    let text = entry.lyrics.filter(|s| !s.trim().is_empty())?;
    let lines = if entry
        .format
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("ttml"))
    {
        parse_ttml(&text)
    } else if entry
        .sync_type
        .as_deref()
        .is_some_and(|s| s.eq_ignore_ascii_case("plain"))
    {
        text.lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(|l| LyricLine::plain(0, l))
            .collect()
    } else {
        parse_lrc(&text)
    };
    (!lines.is_empty()).then_some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_unison_lrc_and_plain_responses() {
        let lrc_json = serde_json::json!({
            "success": true,
            "data": {
                "lyrics": "[00:05.00]Hello world\n[00:10.50]Second line",
                "format": "lrc",
                "syncType": "line"
            }
        })
        .to_string();
        let lines = parse_unison_response(&lrc_json).expect("should parse LRC");
        let sung: Vec<_> = lines.iter().filter(|l| !l.text.trim().is_empty()).collect(); assert_eq!(sung.len(), 2);
        assert_eq!(sung[0].time_ms, 5000);
        assert_eq!(sung[0].text, "Hello world");

        let plain_json = serde_json::json!({
            "success": true,
            "data": {
                "lyrics": "Line one\n\nLine two",
                "syncType": "plain"
            }
        })
        .to_string();
        let plain = parse_unison_response(&plain_json).expect("should parse plain");
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[1].text, "Line two");

        let failed = serde_json::json!({ "success": false }).to_string();
        assert!(parse_unison_response(&failed).is_none());
    }
}
