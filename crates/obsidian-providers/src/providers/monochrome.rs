use crate::{
    AudioQualityTier, MusicProvider, ProviderError, ResolvedStream, SourceKind, TrackCandidate,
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
impl MonochromeProvider {
    pub fn new(session: Option<String>) -> Self {
        Self {
            client: reqwest::Client::new(),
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
        Ok(self
            .client
            .get(url)
            .header("User-Agent", UA)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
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
        Ok(v["results"]
            .as_array()
            .or(v.as_array())
            .into_iter()
            .flatten()
            .filter_map(|x| {
                Some(TrackCandidate {
                    id: x["id"].as_str()?.into(),
                    title: x["title"].as_str().unwrap_or_default().into(),
                    artist: x["artist"].as_str().unwrap_or_default().into(),
                    album: x["album"].as_str().unwrap_or_default().into(),
                    duration_ms: x["duration"].as_u64().unwrap_or(0) * 1000,
                    source_kind: SourceKind::Monochrome,
                    provider_id: x["id"].as_str()?.into(),
                    video_id: None,
                })
            })
            .collect())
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
        let q = "lossless";
        let mut url = format!("https://apiv2.monochrome.st/listen/{id}?q={q}");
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
            let mut fallback = format!("https://apiv2.monochrome.st/default/track/{id}");
            if let Some(s) = &self.session {
                fallback.push_str("?s=");
                fallback.push_str(s)
            }
            let f = self.get(&fallback).await?;
            stream = f["url"].as_str().map(str::to_owned);
        }
        let Some(url) = stream else { return Ok(None) };
        let quality = match v["quality"].as_str().unwrap_or("lossless") {
            "hi_res_lossless" | "hires_lossless" => AudioQualityTier::HiResLossless,
            "high" => AudioQualityTier::High,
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
