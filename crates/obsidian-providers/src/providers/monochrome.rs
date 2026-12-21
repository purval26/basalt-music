use crate::{
    shared_http_client, AudioQualityTier, MusicProvider, ProviderError, ResolvedStream, SourceKind,
    TrackCandidate,
};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;

const UA: &str = "ObsidianMusic/3.5.3 (Android)";

#[derive(Clone)]
pub struct MonochromeProvider {
    client: reqwest::Client,
    session: Option<String>,
}

fn value_id_to_string(v: &Value) -> Option<String> {
    if let Some(s) = v.as_str() {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    } else if let Some(n) = v.as_u64() {
        Some(n.to_string())
    } else {
        v.as_i64().map(|n| n.to_string())
    }
}

fn extract_primary_artist(obj: &Value) -> String {
    if let Some(first) = obj["artistNames"]
        .as_array()
        .and_then(|arr| arr.first())
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        return first.to_owned();
    }
    if let Some(first) = obj["artists"].as_array().and_then(|arr| arr.first()) {
        let name = first["name"]
            .as_str()
            .or_else(|| first["displayName"].as_str())
            .or_else(|| first.as_str())
            .map(str::trim)
            .unwrap_or_default();
        if !name.is_empty() {
            return name.to_owned();
        }
    }
    obj["artist"]["name"]
        .as_str()
        .or_else(|| obj["artist"].as_str())
        .map(str::trim)
        .unwrap_or_default()
        .to_owned()
}

pub fn parse_search_response(root: &Value, limit: usize) -> Vec<TrackCandidate> {
    let items = root["tracks"]
        .as_array()
        .or_else(|| root["data"]["items"].as_array())
        .or_else(|| root["items"].as_array())
        .or_else(|| root["results"].as_array())
        .or_else(|| root.as_array());
    let Some(arr) = items else {
        return Vec::new();
    };
    let mut out = Vec::with_capacity(arr.len().min(limit));
    for obj in arr {
        if out.len() >= limit {
            break;
        }
        if obj["playable"].as_bool() == Some(false) {
            continue;
        }
        let Some(id) = value_id_to_string(&obj["id"])
            .or_else(|| value_id_to_string(&obj["trackId"]))
        else {
            continue;
        };
        let title = obj["title"].as_str().unwrap_or_default().trim();
        if title.is_empty() {
            continue;
        }
        let artist = extract_primary_artist(obj);
        let album = obj["albumTitle"]
            .as_str()
            .or_else(|| obj["album"]["title"].as_str())
            .or_else(|| obj["album"].as_str())
            .unwrap_or_default()
            .trim()
            .to_owned();
        let raw_duration = obj["duration"]
            .as_u64()
            .or_else(|| obj["duration"].as_f64().map(|d| d.max(0.0) as u64))
            .unwrap_or(0);
        // Monochrome endpoints return seconds for typical tracks (<= 1800) and ms above that.
        let duration_ms = if raw_duration == 0 {
            0
        } else if raw_duration > 1_800 {
            raw_duration
        } else {
            raw_duration.saturating_mul(1_000)
        };
        let thumbnail_url = obj["artwork"]
            .as_str()
            .or_else(|| obj["cover"].as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        out.push(TrackCandidate {
            id: id.clone(),
            title: title.to_owned(),
            artist,
            album,
            duration_ms,
            source_kind: SourceKind::Monochrome,
            provider_id: id,
            video_id: None,
            thumbnail_url,
        });
    }
    out
}

impl MonochromeProvider {
    pub fn new(session: Option<String>) -> Self {
        Self {
            client: shared_http_client(),
            session,
        }
    }
    pub async fn refresh_session(
        &self,
        turnstile_token: &str,
    ) -> Result<(String, Option<String>), ProviderError> {
        crate::dev_log!("Monochrome session refresh started");
        let v: Value = self
            .client
            .post("https://apiv2.monochrome.st/session")
            .header("User-Agent", UA)
            .json(&serde_json::json!({"token":turnstile_token}))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok((
            v["session"]
                .as_str()
                .ok_or_else(|| ProviderError::Response("missing session".into()))?
                .to_owned(),
            v["expires"].as_str().map(str::to_owned),
        ))
    }
    async fn get(&self, url: &str) -> Result<Value, ProviderError> {
        crate::dev_log!(
            "Monochrome API request: endpoint={}",
            url.split('?').next().unwrap_or(url)
        );
        let response = self
            .client
            .get(url)
            .header("User-Agent", UA)
            .send()
            .await?;
        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED
            || status == reqwest::StatusCode::FORBIDDEN
        {
            return Err(ProviderError::Unavailable(format!(
                "Monochrome session required (HTTP {status})"
            )));
        }
        Ok(response.error_for_status()?.json().await?)
    }
}

#[async_trait]
impl MusicProvider for MonochromeProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Monochrome
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let v = self
            .client
            .get("https://apiv2.monochrome.st/catalog/search/tracks")
            .query(&[("q", q), ("limit", "25")])
            .header("User-Agent", UA)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(parse_search_response(&v, 25))
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Monochrome {
            return Ok(None);
        }
        let id = if c.provider_id.is_empty() {
            &c.id
        } else {
            &c.provider_id
        };
        let encoded_id: String = url::form_urlencoded::byte_serialize(id.as_bytes()).collect();
        let mut url = format!("https://apiv2.monochrome.st/listen/{encoded_id}?q=lossless");
        if let Some(s) = &self.session {
            url.push_str("&s=");
            url.push_str(&url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>())
        }
        let v = self.get(&url).await?;
        let mut stream = v["url"]
            .as_str()
            .or(v["streamUrl"].as_str())
            .map(str::to_owned);
        if stream.is_none()
            && id.len() >= 17
            && id.len() <= 20
            && id.chars().all(|ch| ch.is_ascii_digit())
        {
            let mut fallback = format!("https://apiv2.monochrome.st/default/track/{encoded_id}");
            if let Some(s) = &self.session {
                fallback.push_str("?s=");
                fallback.push_str(
                    &url::form_urlencoded::byte_serialize(s.as_bytes()).collect::<String>(),
                );
            }
            let f = self.get(&fallback).await?;
            stream = f["url"].as_str().map(str::to_owned);
        }
        let Some(url) = stream else { return Ok(None) };
        let quality = match v["quality"].as_str().unwrap_or("lossless") {
            "hi_res_lossless" | "hires_lossless" => AudioQualityTier::HiResLossless,
            "high" => AudioQualityTier::High,
            "low" => AudioQualityTier::Standard,
            _ => AudioQualityTier::Lossless,
        };
        Ok(Some(ResolvedStream {
            candidate: c.clone(),
            source_kind: SourceKind::Monochrome,
            quality,
            url,
            mime_type: v["mimeType"].as_str().unwrap_or("audio/flac").into(),
            codec: v["codec"].as_str().unwrap_or("flac").into(),
            bitrate: v["bitrate"].as_u64().unwrap_or(0) as u32,
            headers: HashMap::from([("User-Agent".into(), UA.into())]),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_tracks_with_numeric_id_and_skips_unplayable() {
        let json = serde_json::json!({
            "tracks": [
                {
                    "id": 123456789012345678u64,
                    "title": "Straight Up",
                    "artists": [{ "name": "Karan Aujla" }],
                    "albumTitle": "Aujla Szn 1",
                    "duration": 215,
                    "artwork": "https://img.example/cover.jpg",
                    "playable": true
                },
                {
                    "id": "blocked-1",
                    "title": "Unavailable",
                    "playable": false
                }
            ]
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "123456789012345678");
        assert_eq!(items[0].artist, "Karan Aujla");
        assert_eq!(items[0].album, "Aujla Szn 1");
        assert_eq!(items[0].duration_ms, 215_000);
        assert_eq!(
            items[0].thumbnail_url.as_deref(),
            Some("https://img.example/cover.jpg")
        );
    }

    #[test]
    fn parses_data_items_with_track_id_and_ms_duration() {
        let json = serde_json::json!({
            "data": {
                "items": [{
                    "trackId": 987654321u64,
                    "title": "Ashke",
                    "artistNames": ["Karan Aujla", "Mxrci"],
                    "album": { "title": "Single" },
                    "duration": 218058
                }]
            }
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].provider_id, "987654321");
        assert_eq!(items[0].artist, "Karan Aujla");
        assert_eq!(items[0].album, "Single");
        assert_eq!(items[0].duration_ms, 218_058);
    }

    #[test]
    fn parses_root_items_and_display_name_artist() {
        let json = serde_json::json!({
            "items": [{
                "id": "mono_abc",
                "title": "Tauba",
                "artists": [{ "displayName": "Badshah" }],
                "duration": 190
            }]
        });
        let items = parse_search_response(&json, 25);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, "mono_abc");
        assert_eq!(items[0].artist, "Badshah");
        assert_eq!(items[0].duration_ms, 190_000);
    }
}
