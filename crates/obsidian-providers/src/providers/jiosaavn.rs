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

/// Selects the best JioSaavn stream URL and bitrate matching `JioSaavnService.selectBestSaavnStream`.
pub fn select_best_saavn_stream(
    decrypted_url: &str,
    supports_320: bool,
) -> Option<(String, Option<u32>)> {
    let url = decrypted_url.trim();
    if url.is_empty() {
        return None;
    }
    let (path, query) = match url.split_once(['?', '#']) {
        Some((p, _)) => {
            let split_at = p.len();
            (&url[..split_at], &url[split_at..])
        }
        None => (url, ""),
    };
    let Some(dot) = path.rfind('.') else {
        return Some((url.to_owned(), None));
    };
    let stem = &path[..dot];
    let ext = &path[dot..];
    let ext_lower = ext.to_ascii_lowercase();
    if !matches!(ext_lower.as_str(), ".mp4" | ".aac" | ".mp3" | ".m4a") {
        return Some((url.to_owned(), None));
    }
    for (suffix, kbps) in [("_320", 320u32), ("_160", 160), ("_96", 96), ("_48", 48)] {
        if stem.ends_with(suffix) {
            if !supports_320 {
                return Some((url.to_owned(), Some(kbps)));
            }
            let prefix = &stem[..stem.len() - suffix.len()];
            return Some((format!("{prefix}_320{ext}{query}"), Some(320)));
        }
    }
    Some((url.to_owned(), None))
}

fn parse_saavn_duration_ms(more_info: &Value, obj: &Value) -> u64 {
    let raw = more_info
        .get("duration")
        .or_else(|| more_info.get("song_duration"))
        .or_else(|| obj.get("duration"));
    let secs = match raw {
        Some(Value::String(s)) => s.trim().parse::<u64>().ok(),
        Some(Value::Number(n)) => n.as_u64(),
        _ => None,
    };
    secs.unwrap_or(0) * 1000
}

fn extract_saavn_artists(more_info: &Value, obj: &Value) -> String {
    if let Some(arr) = more_info["artistMap"]["primary_artists"].as_array() {
        let names: Vec<&str> = arr
            .iter()
            .filter_map(|a| a["name"].as_str().map(str::trim).filter(|s| !s.is_empty()))
            .collect();
        if !names.is_empty() {
            return names.join(", ");
        }
    }
    obj["artist"]
        .as_str()
        .or_else(|| more_info["music"].as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Unknown Artist")
        .to_owned()
}

fn extract_saavn_song_object<'a>(result: &'a Value, song_id: &str) -> Option<&'a Value> {
    if let Some(first) = result["songs"].as_array().and_then(|a| a.first()) {
        if first.is_object() {
            return Some(first);
        }
    }
    if let Some(obj) = result.get(song_id).filter(|v| v.is_object()) {
        return Some(obj);
    }
    if let Some(first) = result.as_array().and_then(|a| a.first()) {
        if first.is_object() {
            return Some(first);
        }
    }
    if let Some(map) = result.as_object() {
        if result.get("more_info").is_some() || result.get("encrypted_media_url").is_some() {
            return Some(result);
        }
        if let Some(first_obj) = map.values().find(|v| v.is_object()) {
            return Some(first_obj);
        }
    }
    None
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

        let mut last_err = None;
        let mut count_failure = false;
        for attempt in 0..=1 {
            let response = self
                .client
                .get(API)
                .timeout(std::time::Duration::from_secs(10))
                .query(params)
                .header("User-Agent", UA)
                .header("Accept", "application/json")
                .header("X-Forwarded-For", "49.36.0.1")
                .send()
                .await;
            match response {
                Ok(resp) => {
                    let status = resp.status();
                    if status.is_success() {
                        match resp.json::<Value>().await {
                            Ok(v) => {
                                self.failures.store(0, Ordering::Relaxed);
                                if let Ok(mut slot) = self.cooldown_until.lock() {
                                    *slot = None;
                                }
                                return Ok(v);
                            }
                            Err(e) => {
                                count_failure = true;
                                last_err = Some(ProviderError::from(e));
                                break;
                            }
                        }
                    } else {
                        count_failure = status.as_u16() == 429 || status.is_server_error();
                        last_err = Some(ProviderError::Network(format!("JioSaavn HTTP {status}")));
                        break;
                    }
                }
                Err(error) => {
                    let retryable = error.is_timeout() || error.is_connect();
                    count_failure = true;
                    last_err = Some(ProviderError::from(error));
                    if attempt == 0 && retryable {
                        tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                        continue;
                    }
                    break;
                }
            }
        }
        let err =
            last_err.unwrap_or_else(|| ProviderError::Network("JioSaavn request failed".into()));
        if count_failure && self.failures.fetch_add(1, Ordering::Relaxed) + 1 >= 3 {
            self.failures.store(0, Ordering::Relaxed);
            if let Ok(mut slot) = self.cooldown_until.lock() {
                *slot = Some(std::time::Instant::now() + std::time::Duration::from_secs(45));
            }
        }
        crate::dev_log!("JioSaavn request failed: {err}");
        Err(err)
    }
}

#[async_trait]
impl MusicProvider for JioSaavnProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::JioSaavn
    }
    async fn search(&self, query: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Ok(Vec::new());
        }
        let result = self
            .call(&[
                ("__call", "search.getResults"),
                ("_format", "json"),
                ("_marker", "0"),
                ("api_version", "4"),
                ("ctx", "android"),
                ("q", trimmed),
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
                let more_info = &v["more_info"];
                let artist_raw = extract_saavn_artists(more_info, v);
                let album_raw = more_info["album"]
                    .as_str()
                    .or_else(|| v["album"].as_str())
                    .unwrap_or_default();
                let image = v["image"]
                    .as_str()
                    .filter(|s| !s.is_empty())
                    .map(|s| s.replace("150x150", "500x500").replace("50x50", "500x500"));
                Some(TrackCandidate {
                    id: id.into(),
                    title: decode_html_entities(v["title"].as_str().unwrap_or_default()),
                    artist: decode_html_entities(&artist_raw),
                    album: decode_html_entities(album_raw),
                    duration_ms: parse_saavn_duration_ms(more_info, v),
                    source_kind: SourceKind::JioSaavn,
                    provider_id: id.into(),
                    video_id: None,
                    thumbnail_url: image,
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
        let Some(song) = extract_saavn_song_object(&result, &candidate.provider_id) else {
            crate::dev_log!(
                "JioSaavn song.getDetails returned no song object for id={}",
                candidate.provider_id
            );
            return Ok(None);
        };
        let more = song.get("more_info").unwrap_or(song);
        let is_320 = more["320kbps"]
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("true"))
            || song["320kbps"]
                .as_str()
                .is_some_and(|s| s.eq_ignore_ascii_case("true"));
        let encrypted = more["encrypted_media_url"]
            .as_str()
            .or_else(|| song["encrypted_media_url"].as_str())
            .filter(|s| !s.trim().is_empty())
            .ok_or_else(|| ProviderError::Response("missing encrypted media URL".into()))?;
        let decrypted = decrypt_media_url(encrypted)?;
        let Some((url, kbps_opt)) = select_best_saavn_stream(&decrypted, is_320) else {
            return Ok(None);
        };
        if let Some(kbps) = kbps_opt {
            if kbps <= 160 {
                crate::dev_log!(
                    "JioSaavn candidate rejected: id={} bitrate_kbps={kbps}",
                    candidate.provider_id
                );
                return Ok(None);
            }
        }
        let reported_kbps = kbps_opt.unwrap_or(320);
        crate::dev_log!(
            "JioSaavn candidate accepted: id={} bitrate_kbps={reported_kbps} upgraded_320={is_320}",
            candidate.provider_id
        );
        Ok(Some(ResolvedStream {
            candidate: candidate.clone(),
            source_kind: SourceKind::JioSaavn,
            quality: if reported_kbps >= 256 {
                AudioQualityTier::High
            } else {
                AudioQualityTier::Standard
            },
            url,
            mime_type: "audio/mp4".into(),
            codec: "aac".into(),
            bitrate: reported_kbps * 1000,
            duration_sec: (candidate.duration_ms > 0).then_some(candidate.duration_ms / 1000),
            headers: HashMap::from([
                ("User-Agent".into(), UA.into()),
                ("X-Forwarded-For".into(), "49.36.0.1".into()),
            ]),
            ..Default::default()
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
