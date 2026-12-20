use crate::{
    shared_http_client, AddonAuth, AudioQualityTier, MusicProvider, ProviderError, ResolvedStream,
    SourceKind, TrackCandidate,
};
use async_trait::async_trait;
use base64::Engine as _;
use serde_json::Value;
use std::collections::HashMap;

fn encode_component(raw: &str) -> String {
    url::form_urlencoded::byte_serialize(raw.as_bytes()).collect()
}

pub fn classify_container_magic(head: &[u8]) -> Option<(AudioQualityTier, &'static str, &'static str)> {
    if head.starts_with(b"fLaC") {
        Some((AudioQualityTier::Lossless, "audio/flac", "flac"))
    } else if head.starts_with(b"ID3") || (head.len() >= 2 && head[0] == 0xFF && (head[1] & 0xE0) == 0xE0) {
        Some((AudioQualityTier::High, "audio/mpeg", "mp3"))
    } else if head.starts_with(b"OggS") {
        Some((AudioQualityTier::Standard, "audio/ogg", "opus"))
    } else if head.len() >= 8 && &head[4..8] == b"ftyp" {
        Some((AudioQualityTier::High, "audio/mp4", "aac"))
    } else if head.windows(4).any(|w| w == b"ftyp") {
        Some((AudioQualityTier::High, "audio/mp4", "aac"))
    } else {
        None
    }
}

#[derive(Clone)]
pub struct AddonProvider {
    base: String,
    auth: Option<AddonAuth>,
    client: reqwest::Client,
    kind: std::sync::Arc<tokio::sync::Mutex<Option<&'static str>>>,
}

impl AddonProvider {
    pub fn new(base: String) -> Self {
        Self::with_auth(base, None)
    }

    pub fn with_auth(base: String, auth: Option<AddonAuth>) -> Self {
        Self {
            base: base.trim_end_matches('/').into(),
            auth,
            client: shared_http_client(),
            kind: Default::default(),
        }
    }

    fn auth_headers(&self) -> HashMap<String, String> {
        let mut headers = HashMap::new();
        match &self.auth {
            Some(AddonAuth::Basic { username, password }) => {
                let encoded = base64::engine::general_purpose::STANDARD
                    .encode(format!("{username}:{password}"));
                headers.insert("Authorization".into(), format!("Basic {encoded}"));
            }
            Some(AddonAuth::Bearer { token }) => {
                headers.insert("Authorization".into(), format!("Bearer {token}"));
            }
            _ => {}
        }
        headers
    }

    fn subsonic_auth_query(&self) -> String {
        match &self.auth {
            Some(AddonAuth::Subsonic {
                username,
                password,
                token,
                salt,
            }) => {
                let u = encode_component(username);
                if let (Some(t), Some(s)) = (token.as_deref(), salt.as_deref()) {
                    format!(
                        "u={u}&t={}&s={}&v=1.16.1&c=Obsidian",
                        encode_component(t),
                        encode_component(s)
                    )
                } else if let Some(p) = password.as_deref() {
                    format!("u={u}&p={}&v=1.16.1&c=Obsidian", encode_component(p))
                } else {
                    format!("u={u}&v=1.16.1&c=Obsidian")
                }
            }
            Some(AddonAuth::Basic { username, password }) => format!(
                "u={}&p={}&v=1.16.1&c=Obsidian",
                encode_component(username),
                encode_component(password)
            ),
            _ => "v=1.16.1&c=Obsidian".to_owned(),
        }
    }

    pub fn search_url(&self, kind: &str, query: &str) -> String {
        let q = encode_component(query);
        match kind {
            "rest" => format!("{}/search?q={q}", self.base),
            "subsonic" => format!(
                "{}/rest/search3.view?query={q}&{}&f=json",
                self.base,
                self.subsonic_auth_query()
            ),
            _ => format!(
                "{}/Items?searchTerm={q}&IncludeItemTypes=Audio&Recursive=true&Limit=20&Fields=MediaSources",
                self.base
            ),
        }
    }

    pub fn stream_url(&self, kind: &str, provider_id: &str) -> String {
        let id = encode_component(provider_id);
        match kind {
            "rest" => format!("{}/stream/{id}", self.base),
            "subsonic" => format!(
                "{}/rest/stream.view?id={id}&format=raw&{}",
                self.base,
                self.subsonic_auth_query()
            ),
            _ => format!("{}/Audio/{id}/stream?static=true", self.base),
        }
    }

    pub async fn detect(&self) -> Result<&'static str, ProviderError> {
        if let Some(k) = *self.kind.lock().await {
            return Ok(k);
        }
        crate::dev_log!("detecting addon protocol: base={}", self.base);
        let subsonic_ping = format!("/rest/ping.view?{}", self.subsonic_auth_query());
        let headers = self.auth_headers();
        for (path, k) in [
            ("/manifest.json", "rest"),
            (subsonic_ping.as_str(), "subsonic"),
            ("/System/Info/Public", "jellyfin"),
        ] {
            let mut req = self.client.get(format!("{}{path}", self.base));
            for (name, value) in &headers {
                req = req.header(name, value);
            }
            if req.send().await.is_ok_and(|r| r.status().is_success()) {
                *self.kind.lock().await = Some(k);
                crate::dev_log!("addon protocol detected: protocol={k}");
                return Ok(k);
            }
        }
        Err(ProviderError::Unavailable(
            "addon protocol not detected".into(),
        ))
    }

    pub async fn probe_container(
        &self,
        url: &str,
        headers: &HashMap<String, String>,
    ) -> Result<(AudioQualityTier, &'static str, &'static str), ProviderError> {
        let mut req = self.client.get(url).header("Range", "bytes=0-63");
        for (name, value) in headers {
            req = req.header(name, value);
        }
        let b = req.send().await?.bytes().await?;
        classify_container_magic(&b)
            .ok_or_else(|| ProviderError::Response("unsupported addon stream container".into()))
    }
}

#[async_trait]
impl MusicProvider for AddonProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::Addon
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let kind = self.detect().await?;
        let url = self.search_url(kind, q);
        let mut req = self.client.get(url);
        for (name, value) in self.auth_headers() {
            req = req.header(name, value);
        }
        let v = req.send().await?.error_for_status()?.json::<Value>().await?;
        Ok(v["results"]
            .as_array()
            .or(v["Items"].as_array())
            .or(v["subsonic-response"]["searchResult3"]["song"].as_array())
            .into_iter()
            .flatten()
            .filter_map(|x| {
                let id = x["id"]
                    .as_str()
                    .or(x["Id"].as_str())
                    .map(str::to_owned)
                    .or_else(|| x["id"].as_u64().map(|n| n.to_string()))?;
                Some(TrackCandidate {
                    id: id.clone(),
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
                    provider_id: id,
                    video_id: None,
                    thumbnail_url: x["artwork"]
                        .as_str()
                        .or(x["coverArt"].as_str())
                        .map(str::to_owned),
                })
            })
            .collect())
    }
    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::Addon {
            return Ok(None);
        }
        let k = self.detect().await?;
        let url = self.stream_url(k, &c.provider_id);
        let headers = self.auth_headers();
        let (quality, mime_type, codec) = self.probe_container(&url, &headers).await?;
        Ok(Some(ResolvedStream {
            candidate: c.clone(),
            source_kind: SourceKind::Addon,
            quality,
            url,
            mime_type: mime_type.into(),
            codec: codec.into(),
            bitrate: 0,
            headers,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_query_and_id_across_all_protocols_with_subsonic_auth() {
        let addon = AddonProvider::with_auth(
            "https://music.example.com/".into(),
            Some(AddonAuth::Subsonic {
                username: "alice".into(),
                password: None,
                token: Some("tok123".into()),
                salt: Some("s+1".into()),
            }),
        );
        assert_eq!(
            addon.search_url("rest", "karan aujla & mxrci"),
            "https://music.example.com/search?q=karan+aujla+%26+mxrci"
        );
        assert!(addon
            .search_url("subsonic", "karan aujla")
            .contains("query=karan+aujla&u=alice&t=tok123&s=s%2B1"));
        assert!(addon
            .search_url("jellyfin", "karan aujla")
            .contains("searchTerm=karan+aujla"));
        assert!(addon
            .stream_url("subsonic", "tr/1 2")
            .contains("id=tr%2F1+2&format=raw&u=alice&t=tok123&s=s%2B1"));
    }

    #[test]
    fn classifies_audio_container_magic_bytes() {
        assert_eq!(
            classify_container_magic(b"fLaC\x00\x00\x00\x22"),
            Some((AudioQualityTier::Lossless, "audio/flac", "flac"))
        );
        assert_eq!(
            classify_container_magic(b"ID3\x04\x00\x00\x00\x00"),
            Some((AudioQualityTier::High, "audio/mpeg", "mp3"))
        );
        assert_eq!(
            classify_container_magic(b"OggS\x00\x02"),
            Some((AudioQualityTier::Standard, "audio/ogg", "opus"))
        );
        assert_eq!(
            classify_container_magic(b"\x00\x00\x00\x20ftypM4A "),
            Some((AudioQualityTier::High, "audio/mp4", "aac"))
        );
        assert_eq!(classify_container_magic(b"<html>403</html>"), None);
    }
}
