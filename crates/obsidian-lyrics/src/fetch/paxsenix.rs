use serde_json::Value;
use url::Url;

use crate::fetch::http::lyrics_get;
use crate::lrc::parse_lrc;
use crate::models::LyricLine;
use crate::ttml::parse as parse_ttml;

const PUBLIC_PROXY: &str = "https://lyrics.paxsenix.org";

/// Public PaxSenix lyrics provider (no API key required).
pub struct PaxSenix;

impl PaxSenix {
    pub async fn lyrics(
        title: &str,
        artist: &str,
        duration_ms: i64,
    ) -> Option<Vec<LyricLine>> {
        let mut url = Url::parse(&format!("{PUBLIC_PROXY}/lyrics")).ok()?;
        {
            let mut pairs = url.query_pairs_mut();
            pairs.append_pair("title", title);
            pairs.append_pair("artist", artist);
            if duration_ms > 0 {
                pairs.append_pair("duration", &(duration_ms / 1000).to_string());
            }
        }
        let body = lyrics_get(url.as_str()).await?;
        parse_paxsenix_response(&body)
    }
}

pub fn parse_paxsenix_response(raw: &str) -> Option<Vec<LyricLine>> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("<tt") || trimmed.starts_with("<?xml") {
        let lines = parse_ttml(trimmed);
        return (!lines.is_empty()).then_some(lines);
    }
    if let Ok(json) = serde_json::from_str::<Value>(trimmed) {
        if let Some(ttml) = json.get("ttml").and_then(Value::as_str) {
            let lines = parse_ttml(ttml);
            if !lines.is_empty() {
                return Some(lines);
            }
        }
        if let Some(lrc) = json
            .get("lyrics")
            .or_else(|| json.get("lrc"))
            .or_else(|| json.get("plain"))
            .and_then(Value::as_str)
        {
            let lines = parse_lrc(lrc);
            if !lines.is_empty() {
                return Some(lines);
            }
            let plain: Vec<LyricLine> = lrc
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(|l| LyricLine::plain(0, l))
                .collect();
            if !plain.is_empty() {
                return Some(plain);
            }
        }
    }
    let lines = parse_lrc(trimmed);
    (!lines.is_empty()).then_some(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_paxsenix_json_and_raw_lrc() {
        let json = serde_json::json!({
            "lyrics": "[00:02.00]First line\n[00:06.00]Second line"
        })
        .to_string();
        let lines = parse_paxsenix_response(&json).expect("should parse JSON LRC");
        let sung: Vec<_> = lines.iter().filter(|l| !l.text.trim().is_empty()).collect();
        assert_eq!(sung.len(), 2);
        assert_eq!(sung[0].text, "First line");

        let plain_json = serde_json::json!({ "plain": "Line A\nLine B" }).to_string();
        let plain = parse_paxsenix_response(&plain_json).expect("should parse plain");
        assert_eq!(plain.len(), 2);
        assert_eq!(plain[1].text, "Line B");
    }
}
