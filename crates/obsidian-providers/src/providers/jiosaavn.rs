use crate::{
    shared_http_client, AudioQualityTier, MusicProvider, ProviderError, ResolvedStream, SourceKind,
    TrackCandidate,
};
use async_trait::async_trait;
use base64::Engine as _;
use des::{
    cipher::{block_padding::Pkcs7, BlockDecryptMut, KeyInit},
    Des,
};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc, Mutex,
};

type DesEcbDec = ecb::Decryptor<Des>;
const API: &str = "https://www.jiosaavn.com/api.php";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

pub fn decode_html_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        if let Some(semi) = after.find(';').filter(|i| *i <= 12) {
            let entity = &after[..semi];
            let decoded = match entity {
                "amp" => Some('&'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "nbsp" => Some(' '),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &after[semi + 1..];
                continue;
            }
        }
        out.push('&');
        rest = after;
    }
    out.push_str(rest);
    out
}

pub fn decrypt_media_url(encoded: &str) -> Result<String, ProviderError> {
    let mut data = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|e| ProviderError::Response(e.to_string()))?;
    let plaintext = DesEcbDec::new_from_slice(b"38346591")
        .map_err(|e| ProviderError::Response(e.to_string()))?
        .decrypt_padded_mut::<Pkcs7>(&mut data)
        .map_err(|e| ProviderError::Response(e.to_string()))?;
    String::from_utf8(plaintext.to_vec()).map_err(|e| ProviderError::Response(e.to_string()))
}

pub fn rewrite_320(url: &str, enabled: bool) -> String {
    if !enabled {
        return url.to_owned();
    }
    let (path, query) = match url.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (url, None),
    };
    let Some(dot) = path.rfind('.') else {
        return url.to_owned();
    };
    let stem = &path[..dot];
    let ext = &path[dot..];
    let ext_lower = ext.to_ascii_lowercase();
    if !matches!(ext_lower.as_str(), ".mp4" | ".m4a" | ".aac" | ".mp3") {
        return url.to_owned();
    }
    for suffix in ["_48", "_96", "_160", "_320"] {
        if stem.ends_with(suffix) {
            let rewritten = format!("{}_320{ext}", &stem[..stem.len() - suffix.len()]);
            return match query {
                Some(q) => format!("{rewritten}?{q}"),
                None => rewritten,
            };
        }
    }
    url.to_owned()
}

#[derive(Clone)]
pub struct JioSaavnProvider {
    client: reqwest::Client,
    failures: Arc<AtomicUsize>,
    cooldown_until: Arc<Mutex<Option<std::time::Instant>>>,
}

impl Default for JioSaavnProvider {
    fn default() -> Self {
        Self {
            client: shared_http_client(),
            failures: Arc::new(AtomicUsize::new(0)),
            cooldown_until: Arc::new(Mutex::new(None)),
        }
    }
}

impl JioSaavnProvider {
    async fn call(&self, params: &[(&str, &str)]) -> Result<Value, ProviderError> {
        crate::dev_log!(
            "JioSaavn request: operation={}",
            params
                .iter()
                .find(|(key, _)| *key == "__call")
                .map(|(_, value)| *value)
                .unwrap_or("unknown")
        );
        if self
            .cooldown_until
            .lock()
            .ok()
            .and_then(|g| *g)
            .is_some_and(|until| until > std::time::Instant::now())
        {
            return Err(ProviderError::Unavailable(
                "JioSaavn cooling down after repeated failures".into(),
            ));
        }
        let response = self
            .client
            .get(API)
            .query(params)
            .header("User-Agent", UA)
            .header("Accept", "application/json")
            .header("X-Forwarded-For", "49.36.0.1")
            .send()
            .await;
        let (result, count_failure) = match response {
            Ok(resp) => {
                let status = resp.status();
                if status.is_success() {
                    match resp.json().await {
                        Ok(v) => (Ok(v), false),
                        Err(e) => (Err(ProviderError::from(e)), true),
                    }
                } else {
                    let retryable = status.as_u16() == 429 || status.is_server_error();
                    (
                        Err(ProviderError::Network(format!("JioSaavn HTTP {status}"))),
                        retryable,
                    )
                }
            }
            Err(error) => (Err(ProviderError::from(error)), true),
        };
        if count_failure {
            if self.failures.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
                self.failures.store(0, Ordering::Relaxed);
                if let Ok(mut slot) = self.cooldown_until.lock() {
                    *slot = Some(std::time::Instant::now() + std::time::Duration::from_secs(45));
                }
            }
        } else if result.is_ok() {
            self.failures.store(0, Ordering::Relaxed);
        }
        if let Err(error) = &result {
            crate::dev_log!("JioSaavn request failed: {error}");
        }
        result
    }
}

#[async_trait]
impl MusicProvider for JioSaavnProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::JioSaavn
    }
    async fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let result = self
            .call(&[
                ("__call", "search.getResults"),
                ("_format", "json"),
                ("_marker", "0"),
                ("api_version", "4"),
                ("ctx", "android"),
                ("q", query),
                ("p", "1"),
                ("n", "10"),
            ])
            .await?;
        Ok(result["results"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|v| {
                let id = v["id"].as_str()?;
                let artist_raw = v["more_info"]["music"]
                    .as_str()
                    .or_else(|| {
                        v["more_info"]["artistMap"]["primary_artists"][0]["name"].as_str()
                    })
                    .unwrap_or_default();
                Some(TrackCandidate {
                    id: id.into(),
                    title: decode_html_entities(v["title"].as_str().unwrap_or_default()),
                    artist: decode_html_entities(artist_raw),
                    album: decode_html_entities(v["album"].as_str().unwrap_or_default()),
                    duration_ms: v["more_info"]["song_duration"]
                        .as_str()
                        .and_then(|s| s.parse::<u64>().ok())
                        .unwrap_or(0)
                        * 1000,
                    source_kind: SourceKind::JioSaavn,
                    provider_id: id.into(),
                    video_id: None,
                    thumbnail_url: v["image"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(|s| s.replace("150x150", "500x500")),
                    item_type: Some("song".into()),
                    ..Default::default()
                })
            })
            .collect())
    }
    async fn resolve(
        &self,
        candidate: &TrackCandidate,
    ) -> Result<Option<ResolvedStream>, ProviderError> {
        if candidate.source_kind != SourceKind::JioSaavn {
            return Ok(None);
        }
        let result = self
            .call(&[
                ("__call", "song.getDetails"),
                ("_format", "json"),
                ("_marker", "0"),
                ("api_version", "4"),
                ("ctx", "android"),
                ("pids", &candidate.provider_id),
            ])
            .await?;
        let song = result
            .get(&candidate.provider_id)
            .or_else(|| result.as_array().and_then(|a| a.first()))
            .unwrap_or(&result);
        let more = song.get("more_info").unwrap_or(song);
        let is_320 =
            more["320kbps"].as_str() == Some("true") || song["320kbps"].as_str() == Some("true");
        let kbps = more["bitrate"]
            .as_str()
            .and_then(|s| s.trim_end_matches("kbps").parse::<u32>().ok())
            .or_else(|| song["bitrate"].as_str().and_then(|s| s.parse::<u32>().ok()))
            .unwrap_or(if is_320 { 320 } else { 0 });
        if kbps <= 160 {
            crate::dev_log!(
                "JioSaavn candidate rejected: id={} bitrate_kbps={kbps}",
                candidate.provider_id
            );
            return Ok(None);
        }
        let encrypted = more["encrypted_media_url"]
            .as_str()
            .or_else(|| song["encrypted_media_url"].as_str())
            .ok_or_else(|| ProviderError::Response("missing encrypted media URL".into()))?;
        let url = rewrite_320(&decrypt_media_url(encrypted)?, is_320);
        crate::dev_log!(
            "JioSaavn candidate accepted: id={} bitrate_kbps={kbps} upgraded_320={is_320}",
            candidate.provider_id
        );
        Ok(Some(ResolvedStream {
            candidate: candidate.clone(),
            source_kind: SourceKind::JioSaavn,
            quality: if is_320 {
                AudioQualityTier::High
            } else {
                AudioQualityTier::Standard
            },
            url,
            mime_type: "audio/mp4".into(),
            codec: "aac".into(),
            bitrate: kbps * 1000,
            headers: HashMap::from([
                ("User-Agent".into(), UA.into()),
                ("X-Forwarded-For".into(), "49.36.0.1".into()),
            ]),
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use des::cipher::{BlockEncrypt, KeyInit};

    #[test]
    fn decrypt_and_rewrite_320() {
        let message = b"https://x/song_160.mp4";
        let mut plain = message.to_vec();
        let pad = 8 - plain.len() % 8;
        plain.extend(std::iter::repeat_n(pad as u8, pad));
        let encryptor = Des::new_from_slice(b"38346591").unwrap();
        for chunk in plain.chunks_exact_mut(8) {
            encryptor.encrypt_block(des::cipher::generic_array::GenericArray::from_mut_slice(
                chunk,
            ));
        }
        let encoded = base64::engine::general_purpose::STANDARD.encode(plain);
        let decoded = decrypt_media_url(&encoded).unwrap();
        assert_eq!(rewrite_320(&decoded, true), "https://x/song_320.mp4");
    }

    #[test]
    fn decodes_html_entities_in_metadata() {
        assert_eq!(
            decode_html_entities("Rock &amp; Roll &#039;26 &quot;Live&quot; &#x2192;"),
            "Rock & Roll '26 \"Live\" →"
        );
        assert_eq!(decode_html_entities("Clean Title"), "Clean Title");
    }

    #[test]
    fn rewrite_320_is_anchored_to_audio_extension() {
        assert_eq!(
            rewrite_320("https://aac.saavncdn.com/123/abc_96.mp4?token=x_96.foo", true),
            "https://aac.saavncdn.com/123/abc_320.mp4?token=x_96.foo"
        );
        assert_eq!(
            rewrite_320("https://aac.saavncdn.com/123/abc_96.jpg", true),
            "https://aac.saavncdn.com/123/abc_96.jpg"
        );
    }
}
