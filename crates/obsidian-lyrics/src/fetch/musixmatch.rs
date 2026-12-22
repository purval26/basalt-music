use std::sync::{LazyLock, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine as _;
use regex::Regex;
use serde::Deserialize;
use url::Url;

use crate::fetch::http::shared_client;
use crate::lrc::parse_lrc;
use crate::models::{with_instrumental_gaps, LyricAlignment, LyricLine};
use crate::runs::{words_from_runs, TimedRun};

const BASE: &str = "https://apic.musixmatch.com/ws/1.1";
const APP_ID: &str = "mobile-app-v1.0";
const SEARCH_PAGE: &str = "https://www.musixmatch.com/search";
const BROWSER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";

static SCRIPT_SRC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<script[^>]+src=["']([^"']+)["']"#).expect("valid regex"));
static SECRET_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"["']([a-f0-9]{32})["']"#).expect("valid regex"));
static CLEAN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\(feat\..*?\)|\(ft\..*?\)|\(with.*?\)|\[.*?]").expect("valid regex")
});
static WS_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+").expect("valid regex"));

static CACHED_SECRET: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));
static CACHED_TOKEN: LazyLock<Mutex<Option<String>>> = LazyLock::new(|| Mutex::new(None));

// Pure-Rust SHA-1 (FIPS 180-4) + HMAC-SHA1 (RFC 2104) so no extra crypto crate is required.
fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h0: u32 = 0x67452301;
    let mut h1: u32 = 0xEFCDAB89;
    let mut h2: u32 = 0x98BADCFE;
    let mut h3: u32 = 0x10325476;
    let mut h4: u32 = 0xC3D2E1F0;

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in msg.chunks_exact(64) {
        for i in 0..16 {
            w[i] = u32::from_be_bytes([
                chunk[i * 4],
                chunk[i * 4 + 1],
                chunk[i * 4 + 2],
                chunk[i * 4 + 3],
            ]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h0, h1, h2, h3, h4);
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h0 = h0.wrapping_add(a);
        h1 = h1.wrapping_add(b);
        h2 = h2.wrapping_add(c);
        h3 = h3.wrapping_add(d);
        h4 = h4.wrapping_add(e);
    }

    let mut out = [0u8; 20];
    out[0..4].copy_from_slice(&h0.to_be_bytes());
    out[4..8].copy_from_slice(&h1.to_be_bytes());
    out[8..12].copy_from_slice(&h2.to_be_bytes());
    out[12..16].copy_from_slice(&h3.to_be_bytes());
    out[16..20].copy_from_slice(&h4.to_be_bytes());
    out
}

fn hmac_sha1(key: &[u8], message: &[u8]) -> [u8; 20] {
    let mut k_block = [0u8; 64];
    if key.len() > 64 {
        let hashed = sha1(key);
        k_block[..20].copy_from_slice(&hashed);
    } else {
        k_block[..key.len()].copy_from_slice(key);
    }
    let mut ipad = Vec::with_capacity(64 + message.len());
    let mut opad = Vec::with_capacity(64 + 20);
    for &b in &k_block {
        ipad.push(b ^ 0x36);
        opad.push(b ^ 0x5C);
    }
    ipad.extend_from_slice(message);
    let inner = sha1(&ipad);
    opad.extend_from_slice(&inner);
    sha1(&opad)
}

/// Formats the current UTC date as `YYYYMMDD` without requiring `chrono`.
fn utc_yyyymmdd() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let z = secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    format!("{year:04}{m:02}{d:02}")
}

fn process_guid() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!(
        "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
        (nanos & 0xffff_ffff) as u32,
        ((nanos >> 32) & 0xffff) as u16,
        ((nanos >> 48) & 0x0fff) as u16,
        ((nanos >> 60) & 0x0fff) as u16,
        (nanos.wrapping_mul(2654435761) & 0xffff_ffff_ffff) as u64
    )
}

#[derive(Debug, Deserialize)]
struct SearchResponse {
    message: Option<SearchMessage>,
}
#[derive(Debug, Deserialize)]
struct SearchMessage {
    body: Option<SearchBody>,
}
#[derive(Debug, Deserialize)]
struct SearchBody {
    #[serde(default)]
    track_list: Vec<TrackContainer>,
}
#[derive(Debug, Deserialize)]
struct TrackContainer {
    track: Option<Track>,
}
#[derive(Debug, Clone, Deserialize)]
struct Track {
    #[serde(default)]
    track_id: i64,
    #[serde(default)]
    track_name: String,
    #[serde(default)]
    artist_name: String,
    #[serde(default)]
    track_length: i64,
    #[serde(default)]
    has_subtitles: i32,
    #[serde(default)]
    has_richsync: i32,
}

#[derive(Debug, Deserialize)]
struct TokenResponse {
    message: Option<TokenMessage>,
}
#[derive(Debug, Deserialize)]
struct TokenMessage {
    body: Option<TokenBody>,
}
#[derive(Debug, Deserialize)]
struct TokenBody {
    user_token: Option<String>,
}

#[derive(Debug, Deserialize)]
struct SubtitleResponse {
    message: Option<SubtitleMessage>,
}
#[derive(Debug, Deserialize)]
struct SubtitleMessage {
    body: Option<SubtitleBody>,
}
#[derive(Debug, Deserialize)]
struct SubtitleBody {
    subtitle: Option<SubtitleData>,
}
#[derive(Debug, Deserialize)]
struct SubtitleData {
    subtitle_body: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RichSyncResponse {
    message: Option<RichSyncMessage>,
}
#[derive(Debug, Deserialize)]
struct RichSyncMessage {
    body: Option<RichSyncBody>,
}
#[derive(Debug, Deserialize)]
struct RichSyncBody {
    richsync: Option<RichSyncData>,
}
#[derive(Debug, Deserialize)]
struct RichSyncData {
    richsync_body: Option<String>,
}

#[derive(Debug, Deserialize)]
struct RichSyncLine {
    ts: f64,
    te: f64,
    #[serde(default)]
    l: Vec<RichSyncWord>,
}

#[derive(Debug, Deserialize)]
struct RichSyncWord {
    c: String,
    o: f64,
    d: f64,
}

/// Rich word timing with line-synced fallback from Musixmatch's web API (1:1 port of `Musixmatch.kt`).
pub struct Musixmatch;

impl Musixmatch {
    pub async fn lyrics(title: &str, artist: &str, duration_ms: i64) -> Option<Vec<LyricLine>> {
        let seconds = duration_ms / 1000;
        let track = best_track(title, artist, seconds).await?;
        if track.has_richsync != 0 {
            if let Some(rich) = fetch_rich_sync(track.track_id).await {
                if !rich.is_empty() {
                    return Some(rich);
                }
            }
        }
        if track.has_subtitles != 0 {
            if let Some(subs) = fetch_subtitles(track.track_id).await {
                if !subs.is_empty() {
                    return Some(subs);
                }
            }
        }
        None
    }
}

async fn best_track(title: &str, artist: &str, seconds: i64) -> Option<Track> {
    let candidates = search(title, artist).await?;
    candidates
        .into_iter()
        .filter(|t| t.has_subtitles != 0 || t.has_richsync != 0)
        .filter_map(|t| {
            let s = score(&t, title, artist, seconds);
            (s >= 10).then_some((t, s))
        })
        .max_by_key(|(_, s)| *s)
        .map(|(t, _)| t)
}

async fn search(title: &str, artist: &str) -> Option<Vec<Track>> {
    let clean_title = clean(title);
    let clean_artist = clean(artist);
    let exact = search_with(&[
        ("q_track", &clean_title),
        ("q_artist", &clean_artist),
        ("s_track_rating", "desc"),
    ])
    .await;
    if let Some(list) = exact.filter(|l| !l.is_empty()) {
        return Some(list);
    }
    let combined = format!("{clean_artist} {clean_title}");
    search_with(&[("q", combined.trim()), ("s_track_rating", "desc")]).await
}

async fn search_with(params: &[(&str, &str)]) -> Option<Vec<Track>> {
    let tok = token().await?;
    let mut query: Vec<(&str, &str)> = params.to_vec();
    query.push(("usertoken", &tok));
    query.push(("app_id", APP_ID));
    let body = get_signed("track.search", &query).await?;
    let parsed: SearchResponse = serde_json::from_str(&body).ok()?;
    Some(
        parsed
            .message?
            .body?
            .track_list
            .into_iter()
            .filter_map(|c| c.track)
            .collect(),
    )
}

async fn fetch_rich_sync(track_id: i64) -> Option<Vec<LyricLine>> {
    let tok = token().await?;
    let id_str = track_id.to_string();
    let body = get_signed(
        "track.richsync.get",
        &[("track_id", &id_str), ("usertoken", &tok), ("app_id", APP_ID)],
    )
    .await?;
    let parsed: RichSyncResponse = serde_json::from_str(&body).ok()?;
    let raw = parsed.message?.body?.richsync?.richsync_body?;
    let lines: Vec<RichSyncLine> = serde_json::from_str(&raw).ok()?;
    let result = parse_rich_sync(&lines);
    if result.is_empty() {
        None
    } else {
        Some(result)
    }
}

async fn fetch_subtitles(track_id: i64) -> Option<Vec<LyricLine>> {
    let tok = token().await?;
    let id_str = track_id.to_string();
    let body = get_signed(
        "track.subtitle.get",
        &[("track_id", &id_str), ("usertoken", &tok), ("app_id", APP_ID)],
    )
    .await?;
    let parsed: SubtitleResponse = serde_json::from_str(&body).ok()?;
    let raw = parsed.message?.body?.subtitle?.subtitle_body?;
    let lines = parse_lrc(&raw);
    if lines.is_empty() {
        None
    } else {
        Some(lines)
    }
}

fn parse_rich_sync(lines: &[RichSyncLine]) -> Vec<LyricLine> {
    let mut parsed: Vec<LyricLine> = lines
        .iter()
        .filter_map(|line| {
            let start_ms = (line.ts * 1000.0) as i64;
            let end_ms = (line.te * 1000.0) as i64;
            let runs: Vec<TimedRun> = line
                .l
                .iter()
                .filter(|w| !w.c.is_empty())
                .map(|w| {
                    let word_start = start_ms + (w.o * 1000.0) as i64;
                    let word_end = word_start + (w.d * 1000.0) as i64;
                    TimedRun {
                        start_ms: word_start,
                        end_ms: word_end,
                        raw: w.c.clone(),
                    }
                })
                .collect();
            let words = words_from_runs(&runs, false);
            if words.is_empty() {
                return None;
            }
            let time_ms = start_ms.min(words[0].start_ms);
            let sung_until_ms = Some(end_ms.max(words[words.len() - 1].end_ms));
            let text = words
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            Some(LyricLine {
                time_ms,
                text,
                words,
                sung_until_ms,
                background: None,
                alignment: LyricAlignment::Start,
                translation: None,
                romanization: None,
            })
        })
        .collect();
    parsed.sort_by_key(|l| l.time_ms);
    with_instrumental_gaps(parsed)
}

async fn token() -> Option<String> {
    if let Some(cached) = CACHED_TOKEN.lock().ok().and_then(|g| g.clone()) {
        return Some(cached);
    }
    let guid = process_guid();
    let body = get_signed("token.get", &[("app_id", APP_ID), ("guid", &guid)]).await?;
    let parsed: TokenResponse = serde_json::from_str(&body).ok()?;
    let tok = parsed.message?.body?.user_token.filter(|t| !t.trim().is_empty())?;
    if let Ok(mut guard) = CACHED_TOKEN.lock() {
        *guard = Some(tok.clone());
    }
    Some(tok)
}

async fn secret() -> Option<String> {
    if let Some(cached) = CACHED_SECRET.lock().ok().and_then(|g| g.clone()) {
        return Some(cached);
    }
    let scraped = scrape_secret().await?;
    if let Ok(mut guard) = CACHED_SECRET.lock() {
        *guard = Some(scraped.clone());
    }
    Some(scraped)
}

async fn scrape_secret() -> Option<String> {
    let html = shared_client()
        .get(SEARCH_PAGE)
        .header(reqwest::header::USER_AGENT, BROWSER_AGENT)
        .send()
        .await
        .ok()?
        .text()
        .await
        .ok()?;

    let srcs: Vec<String> = SCRIPT_SRC
        .captures_iter(&html)
        .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
        .take(12)
        .collect();

    for src in srcs {
        let absolute = if src.starts_with("http") {
            src
        } else {
            format!("https://www.musixmatch.com{src}")
        };
        let Ok(resp) = shared_client()
            .get(&absolute)
            .header(reqwest::header::USER_AGENT, BROWSER_AGENT)
            .send()
            .await
        else {
            continue;
        };
        if !resp.status().is_success() {
            continue;
        }
        let Ok(js) = resp.text().await else { continue };
        if let Some(found) = SECRET_PATTERN.captures(&js).and_then(|c| c.get(1)) {
            return Some(found.as_str().to_string());
        }
    }
    None
}

async fn get_signed(endpoint: &str, params: &[(&str, &str)]) -> Option<String> {
    let sec = secret().await?;
    let mut url = Url::parse(&format!("{BASE}/{endpoint}")).ok()?;
    {
        let mut pairs = url.query_pairs_mut();
        for (k, v) in params {
            pairs.append_pair(k, v);
        }
    }
    let full = url.as_str().to_string();
    let message = format!("{full}{}", utc_yyyymmdd());
    let mac = hmac_sha1(sec.as_bytes(), message.as_bytes());
    let signature = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(mac);
    url.query_pairs_mut()
        .append_pair("signature", &signature)
        .append_pair("signature_protocol", "sha1");

    let resp = shared_client()
        .get(url.as_str())
        .header(reqwest::header::USER_AGENT, BROWSER_AGENT)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .ok()?;
    if !resp.status().is_success() {
        return None;
    }
    resp.text().await.ok()
}

fn score(candidate: &Track, title: &str, artist: &str, seconds: i64) -> i32 {
    let target_title = normalize(title);
    let candidate_title = normalize(&candidate.track_name);
    let target_artist = normalize(artist);
    let candidate_artist = normalize(&candidate.artist_name);
    let mut points = 0;

    if candidate_title == target_title {
        points += 60;
    } else if candidate_title.contains(&target_title) || target_title.contains(&candidate_title) {
        points += 35;
    }
    if !target_artist.is_empty() && !candidate_artist.is_empty() {
        if candidate_artist == target_artist {
            points += 40;
        } else if candidate_artist.contains(&target_artist)
            || target_artist.contains(&candidate_artist)
        {
            points += 25;
        }
    }
    if seconds > 0 && candidate.track_length > 0 {
        let diff = (seconds - candidate.track_length).abs();
        if diff <= 2 {
            points += 30;
        } else if diff <= 5 {
            points += 20;
        } else if diff <= 10 {
            points += 10;
        } else if diff > 30 {
            points -= 25;
        }
    }
    points
}

fn clean(value: &str) -> String {
    let s = CLEAN_RE.replace_all(value, "");
    let s = WS_RE.replace_all(&s, " ");
    let trimmed = s.trim();
    if trimmed.is_empty() {
        value.to_string()
    } else {
        trimmed.to_string()
    }
}

fn normalize(value: &str) -> String {
    let lower = value.to_lowercase();
    let stripped = CLEAN_RE.replace_all(&lower, "");
    stripped
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hmac_sha1_matches_rfc2202_test_vector() {
        let mac = hmac_sha1(b"Jefe", b"what do ya want for nothing?");
        let hex: String = mac.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "effcdf6ae5eb2fa2d27416d5f184df9c259a7c79");
    }

    #[test]
    fn parses_richsync_words_with_instrumental_gaps() {
        let raw = r#"[
            {"ts": 5.0, "te": 6.5, "l": [{"c": "Hel", "o": 0.0, "d": 0.5}, {"c": "lo ", "o": 0.5, "d": 0.4}, {"c": "world", "o": 0.9, "d": 0.6}]}
        ]"#;
        let lines: Vec<RichSyncLine> = serde_json::from_str(raw).unwrap();
        let parsed = parse_rich_sync(&lines);
        assert!(parsed[0].is_gap());
        assert_eq!(parsed[1].text, "Hello world");
        assert!(parsed[1].is_word_synced());
    }
}
