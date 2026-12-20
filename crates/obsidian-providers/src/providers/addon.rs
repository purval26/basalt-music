use crate::{
    AudioQualityTier, MusicProvider, ProviderError, ResolvedStream, SourceKind, TrackCandidate,
};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
#[derive(Clone)]
pub struct AddonProvider {
    base: String,
    client: reqwest::Client,
    kind: std::sync::Arc<tokio::sync::Mutex<Option<&'static str>>>,
}
impl AddonProvider {
    pub fn new(base: String) -> Self {
        Self {
            base: base.trim_end_matches('/').into(),
            client: reqwest::Client::new(),
            kind: Default::default(),
        }
    }
    pub async fn detect(&self) -> Result<&'static str, ProviderError> {
        if let Some(k) = *self.kind.lock().await {
            return Ok(k);
        }
        crate::dev_log!("detecting addon protocol: base={}", self.base);
        for (path, k) in [
            ("/manifest.json", "rest"),
            (
                "/rest/ping.view?u=obsidian&p=obsidian&v=1.16.1&c=Obsidian",
                "subsonic",
            ),
            ("/System/Info/Public", "jellyfin"),
        ] {
            if self
                .client
                .get(format!("{}{path}", self.base))
                .send()
                .await
                .is_ok_and(|r| r.status().is_success())
            {
                *self.kind.lock().await = Some(k);
                crate::dev_log!("addon protocol detected: protocol={k}");
                return Ok(k);
            }
        }
        Err(ProviderError::Unavailable(
            "addon protocol not detected".into(),
        ))
    }
    pub async fn verify_magic(&self, url: &str) -> Result<bool, ProviderError> {
        let b = self
            .client
            .get(url)
            .header("Range", "bytes=0-63")
            .send()
            .await?
            .bytes()
            .await?;
        Ok(b.starts_with(b"fLaC")
            || b.starts_with(b"ID3")
            || b.windows(4).any(|w| w == b"ftyp")
            || b.starts_with(b"OggS"))
    }
}
#[async_trait]
impl MusicProvider for AddonProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Addon
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let kind = self.detect().await?;
        let url=match kind{"rest"=>format!("{}/search?q={}",self.base,url::form_urlencoded::byte_serialize(q.as_bytes()).collect::<String>()),"subsonic"=>format!("{}/rest/search3.view?query={}&u=obsidian&p=obsidian&v=1.16.1&c=Obsidian&f=json",self.base,q),_=>format!("{}/Items?searchTerm={}&IncludeItemTypes=Audio&Recursive=true&Limit=20&Fields=MediaSources",self.base,q)};
        let v = self
            .client
            .get(url)
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        Ok(v["results"]
            .as_array()
            .or(v["Items"].as_array())
            .or(v["subsonic-response"]["searchResult3"]["song"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|x| {
                Some(TrackCandidate {
                    id: x["id"].as_str().or(x["Id"].as_str())?.into(),
                    title: x["title"]
                        .as_str()
                        .or(x["Name"].as_str())
                        .unwrap_or("Addon track")
                        .into(),
                    artist: x["artist"]
                        .as_str()
                        .or(x["Artist"].as_str())
                        .unwrap_or_default()
                        .into(),
                    album: x["album"]
                        .as_str()
                        .or(x["Album"].as_str())
                        .unwrap_or_default()
                        .into(),
                    duration_ms: x["duration_ms"].as_u64().unwrap_or(0),
                    source_kind: SourceKind::Addon,
                    provider_id: x["id"].as_str().or(x["Id"].as_str())?.into(),
                    video_id: None,
                })
            })
            .collect())
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Addon {
            return Ok(None);
        }
        let k = self.detect().await?;
        let url = match k {
            "rest" => format!("{}/stream/{}", self.base, c.provider_id),
            "subsonic" => format!(
                "{}/rest/stream.view?id={}&format=raw&v=1.16.1&c=Obsidian",
                self.base, c.provider_id
            ),
            _ => format!("{}/Audio/{}/stream?static=true", self.base, c.provider_id),
        };
        if !self.verify_magic(&url).await? {
            return Err(ProviderError::Response(
                "unsupported addon stream container".into(),
            ));
        }
        Ok(Some(ResolvedStream {
            candidate: c.clone(),
            source_kind: SourceKind::Addon,
            quality: AudioQualityTier::Lossless,
            url,
            mime_type: "audio/flac".into(),
            codec: "flac".into(),
            bitrate: 0,
            headers: HashMap::new(),
        }))
    }
}
