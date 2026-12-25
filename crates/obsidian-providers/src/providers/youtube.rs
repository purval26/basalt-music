use std::sync::{OnceLock, RwLock};

static OVERRIDE_PO_TOKEN: OnceLock<RwLock<Option<String>>> = OnceLock::new();

fn po_token_slot() -> &'static RwLock<Option<String>> {
    OVERRIDE_PO_TOKEN.get_or_init(|| RwLock::new(None))
}

/// Set or clear an active YouTube BotGuard PoToken used during stream resolution.
pub fn set_po_token_override(token: Option<String>) {
    let cleaned = token.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Ok(mut guard) = po_token_slot().write() {
        *guard = cleaned;
    }
}

pub fn po_token_override() -> Option<String> {
    po_token_slot().read().ok().and_then(|g| g.clone())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PoTokenPair {
    pub visitor_data: String,
    pub session_po_token: String,
    pub content_po_token: String,
}

pub trait PoTokenProvider: Send + Sync {
    fn get_po_token<'a>(
        &'a self,
        video_id: &'a str,
        visitor_data: &'a str,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Option<PoTokenPair>> + Send + 'a>>;
}

static PO_TOKEN_PROVIDER: OnceLock<RwLock<Option<std::sync::Arc<dyn PoTokenProvider>>>> =
    OnceLock::new();

fn po_token_provider_slot() -> &'static RwLock<Option<std::sync::Arc<dyn PoTokenProvider>>> {
    PO_TOKEN_PROVIDER.get_or_init(|| RwLock::new(None))
}

/// Register or clear a dynamic PoToken provider (e.g. desktop BotGuard WebView2 minter).
pub fn set_po_token_provider(provider: Option<std::sync::Arc<dyn PoTokenProvider>>) {
    if let Ok(mut guard) = po_token_provider_slot().write() {
        *guard = provider;
    }
}

pub fn po_token_provider() -> Option<std::sync::Arc<dyn PoTokenProvider>> {
    po_token_provider_slot().read().ok().and_then(|g| g.clone())
}

async fn resolve_active_po_token(
    video_id: &str,
    visitor_data: Option<&str>,
    provider: Option<std::sync::Arc<dyn PoTokenProvider>>,
) -> Option<String> {
    if let Some(manual) = po_token_override() {
        return Some(manual);
    }
    let (Some(prov), Some(visitor)) = (provider, visitor_data.filter(|v| !v.trim().is_empty()))
    else {
        return None;
    };
    if video_id.trim().is_empty() {
        return None;
    }
    let pair = prov.get_po_token(video_id, visitor).await?;
    let tok = if !pair.content_po_token.trim().is_empty() {
        pair.content_po_token
    } else {
        pair.session_po_token
    };
    Some(tok).filter(|s| !s.trim().is_empty())
}

static OVERRIDE_YOUTUBE_COOKIE: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static OVERRIDE_YOUTUBE_VISITOR_DATA: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static OVERRIDE_YOUTUBE_AUTH_USER: OnceLock<RwLock<Option<String>>> = OnceLock::new();
static OVERRIDE_YOUTUBE_PAGE_ID: OnceLock<RwLock<Option<String>>> = OnceLock::new();

fn youtube_cookie_slot() -> &'static RwLock<Option<String>> {
    OVERRIDE_YOUTUBE_COOKIE.get_or_init(|| RwLock::new(None))
}

fn youtube_visitor_data_slot() -> &'static RwLock<Option<String>> {
    OVERRIDE_YOUTUBE_VISITOR_DATA.get_or_init(|| RwLock::new(None))
}

fn youtube_auth_user_slot() -> &'static RwLock<Option<String>> {
    OVERRIDE_YOUTUBE_AUTH_USER.get_or_init(|| RwLock::new(None))
}

fn youtube_page_id_slot() -> &'static RwLock<Option<String>> {
    OVERRIDE_YOUTUBE_PAGE_ID.get_or_init(|| RwLock::new(None))
}

/// Set or clear an active YouTube Music session cookie header used for authenticated InnerTube calls.
pub fn set_cookie_override(cookie: Option<String>) {
    let cleaned = cookie.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
    if let Ok(mut guard) = youtube_cookie_slot().write() {
        *guard = cleaned;
    }
}

pub fn cookie_override() -> Option<String> {
    youtube_cookie_slot().read().ok().and_then(|g| g.clone())
}

/// Set or clear an active YouTube `visitorData` token used for InnerTube calls.
pub fn set_visitor_data_override(visitor_data: Option<String>) {
    let cleaned = visitor_data
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s != "null");
    if let Ok(mut guard) = youtube_visitor_data_slot().write() {
        *guard = cleaned;
    }
}

pub fn visitor_data_override() -> Option<String> {
    youtube_visitor_data_slot()
        .read()
        .ok()
        .and_then(|g| g.clone())
}

/// Set or clear the active Google `X-Goog-AuthUser` session index.
pub fn set_auth_user_override(auth_user: Option<String>) {
    let cleaned = auth_user
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s != "null");
    if let Ok(mut guard) = youtube_auth_user_slot().write() {
        *guard = cleaned;
    }
}

pub fn auth_user_override() -> Option<String> {
    youtube_auth_user_slot()
        .read()
        .ok()
        .and_then(|g| g.clone())
}

/// Set or clear the active Google `X-Goog-PageId` delegated brand/channel ID.
pub fn set_page_id_override(page_id: Option<String>) {
    let cleaned = page_id
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty() && s != "null");
    if let Ok(mut guard) = youtube_page_id_slot().write() {
        *guard = cleaned;
    }
}

pub fn page_id_override() -> Option<String> {
    youtube_page_id_slot()
        .read()
        .ok()
        .and_then(|g| g.clone())
}

pub fn extract_sapisid(cookie: &str) -> Option<String> {
    for part in cookie.split(';') {
        if let Some((k, v)) = part.trim().split_once('=') {
            let key = k.trim();
            if matches!(key, "SAPISID" | "__Secure-3PAPISID" | "__Secure-1PAPISID") {
                let val = v.trim();
                if !val.is_empty() {
                    return Some(val.to_owned());
                }
            }
        }
    }
    None
}

// Pure-Rust SHA-1 (FIPS 180-4) for YouTube SAPISIDHASH signing without extra crate dependencies.
fn sha1_hex(data: &[u8]) -> String {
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

    format!("{h0:08x}{h1:08x}{h2:08x}{h3:08x}{h4:08x}")
}

pub fn generate_sapisid_hash(sapisid: &str, origin: &str) -> String {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let digest = sha1_hex(format!("{ts} {sapisid} {origin}").as_bytes());
    format!("SAPISIDHASH {ts}_{digest}")
}
use std::sync::atomic::{AtomicBool, Ordering as AtomicOrdering};

static OPUS_STREAMS_ENABLED: AtomicBool = AtomicBool::new(false);

/// Enable or disable YouTube WebM/Opus audio streams (e.g. itag=251) based on
/// runtime Opus decoder availability.
pub fn set_opus_streams_enabled(enabled: bool) {
    OPUS_STREAMS_ENABLED.store(enabled, AtomicOrdering::Release);
}

pub fn opus_streams_enabled() -> bool {
    OPUS_STREAMS_ENABLED.load(AtomicOrdering::Acquire)
}

fn is_supported_audio_mime(mime: &str) -> bool {
    if mime.starts_with("audio/mp4") || mime.starts_with("audio/aac") {
        return true;
    }
    if opus_streams_enabled() && (mime.starts_with("audio/webm") || mime.contains("opus")) {
        return true;
    }
    false
}

use crate::{
    AudioQualityTier, GlobalBotBreaker, MusicProvider, ProviderError, ResolvedStream, SourceKind,
    BrowseEntityDetail, SearchPage, StreamHealthProber, TrackCandidate,
};
use async_trait::async_trait;
use serde_json::Value;
use std::collections::HashMap;
const CLIENTS: &[(&str, &str, &str)] = &[
    ("VISIONOS", "1.02", "101"),
    ("IOS", "20.10.4", "5"),
    ("ANDROID_VR", "1.65.10", "28"),
    ("TVHTML5", "7.20260707.07.00", "7"),
    ("WEB_REMIX", "1.20260707.12.00", "67"),
    ("ANDROID", "21.26.364", "3"),
    ("WEB", "2.20260708.00.00", "1"),
];

fn client_device_fields(client: &str) -> serde_json::Map<String, Value> {
    let value = match client {
        "VISIONOS" => serde_json::json!({
            "deviceMake": "Apple",
            "deviceModel": "RealityDevice17,1",
            "osName": "visionOS",
            "osVersion": "26.5.23O471",
        }),
        "IOS" => serde_json::json!({
            "deviceMake": "Apple",
            "deviceModel": "iPhone16,2",
            "osName": "iPhone",
            "osVersion": "18.3.2.22D82",
        }),
        "ANDROID_VR" => serde_json::json!({
            "androidSdkVersion": 32,
            "deviceMake": "Oculus",
            "deviceModel": "Quest 3",
            "osName": "Android",
            "osVersion": "12L",
        }),
        "ANDROID" => serde_json::json!({
            "androidSdkVersion": 35,
            "deviceMake": "Google",
            "deviceModel": "Pixel 9 Pro",
            "osName": "Android",
            "osVersion": "15",
        }),
        "TVHTML5" => serde_json::json!({ "platform": "TV" }),
        "WEB_REMIX" | "WEB" => serde_json::json!({ "platform": "DESKTOP" }),
        _ => serde_json::json!({}),
    };
    value.as_object().cloned().unwrap_or_default()
}

fn client_tag_for_url(url: &str) -> String {
    let client = url::Url::parse(url)
        .ok()
        .and_then(|parsed| {
            parsed
                .query_pairs()
                .find(|(key, _)| key.eq_ignore_ascii_case("c"))
                .map(|(_, value)| value.to_ascii_uppercase())
        })
        .unwrap_or_else(|| "IOS".into());
    [
        "VISIONOS",
        "IOS",
        "ANDROID_VR",
        "TVHTML5",
        "WEB_REMIX",
        "ANDROID",
        "WEB",
    ]
    .into_iter()
    .find(|known| client.starts_with(known))
    .unwrap_or("IOS")
    .to_owned()
}

fn media_headers(client: &str) -> HashMap<String, String> {
    let ua = match client {
        "VISIONOS" => "Mozilla/5.0 (Macintosh; Intel Mac OS X 15_7_3) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/26.0 Safari/605.1.15",
        "IOS" => "com.google.ios.youtube/20.10.4 (iPhone16,2; U; CPU iOS 18_3_2 like Mac OS X;)",
        "ANDROID_VR" => "com.google.android.apps.youtube.vr.oculus/1.65.10 (Linux; U; Android 12L; eureka-user Build/SQ3A.220605.009.A1) gzip",
        "TVHTML5" => "Mozilla/5.0 (SMART-TV; Linux; Tizen 4.0.0.2) AppleWebKit/605.1.15 (KHTML, like Gecko) SamsungBrowser/9.2 TV Safari/605.1.15",
        "WEB_REMIX" | "WEB" => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36",
        "ANDROID" => "com.google.android.youtube/21.26.364 (Linux; U; Android 15; en_US; Pixel 9 Pro; Build/AP4A.250205.002; Cronet/132.0.6834.79) gzip",
        _ => "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/141.0.0.0 Safari/537.36",
    };
    let mut headers = HashMap::from([("User-Agent".into(), ua.into())]);
    if client == "WEB" || client == "TVHTML5" {
        headers.insert("Origin".into(), "https://www.youtube.com".into());
        headers.insert("Referer".into(), "https://www.youtube.com/".into());
    } else if client == "WEB_REMIX" {
        headers.insert("Origin".into(), "https://music.youtube.com".into());
        headers.insert("Referer".into(), "https://music.youtube.com/".into());
    }
    headers
}

pub(crate) fn client_headers_for_stream_url(url: &str) -> HashMap<String, String> {
    let Ok(parsed) = url::Url::parse(url) else {
        return HashMap::new();
    };
    let has_client = parsed
        .query_pairs()
        .any(|(k, v)| k.eq_ignore_ascii_case("c") && !v.trim().is_empty());
    if !has_client {
        return HashMap::new();
    }
    media_headers(&client_tag_for_url(url))
}

const VISITOR_DATA_TTL_MS: u64 = 30 * 60 * 1000;
const VISITOR_DATA_NEGATIVE_TTL_MS: u64 = 30 * 1000;
const DEFAULT_CONSENT_COOKIE: &str = "SOCS=CAI";

fn now_unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_bot_check_message(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let lower = trimmed.to_ascii_lowercase();
    lower.contains("not a bot")
        || lower.contains("recaptcha")
        || lower.contains("human verification")
        || lower.contains("unusual traffic")
        || lower.contains("robot")
}

/// Rejects impossibly small stub payloads (< 12 kbps total, e.g. 127 KB for a 250s track).
fn is_stub_content_length(duration_sec: Option<u64>, content_length: Option<u64>) -> bool {
    let (Some(dur), Some(clen)) = (duration_sec, content_length) else {
        return false;
    };
    dur >= 30 && clen > 0 && clen < dur.saturating_mul(1500)
}

#[derive(Default)]
struct VisitorDataCache {
    country: Option<String>,
    value: Option<String>,
    fetched_at_ms: u64,
}

impl VisitorDataCache {
    fn get(&self, country: &str, now_ms: u64) -> Option<Option<String>> {
        if self.country.as_deref() != Some(country) || self.fetched_at_ms == 0 {
            return None;
        }
        let ttl = if self.value.is_some() {
            VISITOR_DATA_TTL_MS
        } else {
            VISITOR_DATA_NEGATIVE_TTL_MS
        };
        let elapsed = now_ms.checked_sub(self.fetched_at_ms)?;
        if elapsed < ttl {
            Some(self.value.clone())
        } else {
            None
        }
    }

    fn store(&mut self, country: &str, value: Option<String>, now_ms: u64) {
        self.country = Some(country.to_owned());
        self.value = value.filter(|s| !s.trim().is_empty() && s != "null");
        self.fetched_at_ms = now_ms;
    }

    #[allow(dead_code)]
    fn invalidate(&mut self) {
        self.country = None;
        self.value = None;
        self.fetched_at_ms = 0;
    }
}

fn parse_json_u64(v: &Value) -> Option<u64> {
    v.as_u64()
        .or_else(|| v.as_str().and_then(|s| s.parse::<u64>().ok()))
}

const CLIENT_FAILURE_COOLDOWN_MS: u64 = 3 * 60 * 1000;
const GLOBAL_RATE_LIMIT_COOLDOWN_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Copy)]
struct PlayerClientSpec {
    key: &'static str,
    version: &'static str,
    client_id: &'static str,
    supports_cookie: bool,
    requires_po_token: bool,
}

const PLAYER_CLIENTS: &[PlayerClientSpec] = &[
    PlayerClientSpec { key: "VISIONOS", version: "1.02", client_id: "101", supports_cookie: false, requires_po_token: false },
    PlayerClientSpec { key: "IOS", version: "20.10.4", client_id: "5", supports_cookie: false, requires_po_token: false },
    PlayerClientSpec { key: "ANDROID_VR", version: "1.65.10", client_id: "28", supports_cookie: false, requires_po_token: false },
    PlayerClientSpec { key: "ANDROID_MUSIC", version: "8.39.42", client_id: "21", supports_cookie: true, requires_po_token: false },
    PlayerClientSpec { key: "WEB_REMIX", version: "1.20260707.12.00", client_id: "67", supports_cookie: true, requires_po_token: true },
    PlayerClientSpec { key: "TVHTML5", version: "7.20260707.07.00", client_id: "7", supports_cookie: true, requires_po_token: false },
    PlayerClientSpec { key: "ANDROID", version: "21.26.364", client_id: "3", supports_cookie: true, requires_po_token: false },
    PlayerClientSpec { key: "WEB", version: "2.20260708.00.00", client_id: "1", supports_cookie: true, requires_po_token: true },
];

#[allow(dead_code)]
fn is_youtube_media_host(url: &str) -> bool {
    let Some(host) = url::Url::parse(url)
        .ok()
        .and_then(|u| u.host_str().map(|h| h.to_ascii_lowercase()))
    else {
        return false;
    };
    host.ends_with("googlevideo.com") || host.ends_with("youtube.com") || host.ends_with("youtu.be")
}

fn enrich_player_payload(body: &mut Value, po_token: Option<&str>, signature_timestamp: Option<u64>) {
    if let Some(pot) = po_token.map(str::trim).filter(|s| !s.is_empty()) {
        body["serviceIntegrityDimensions"] = serde_json::json!({ "poToken": pot });
    }
    if let Some(sts) = signature_timestamp {
        body["playbackContext"] = serde_json::json!({
            "contentPlaybackContext": {
                "html5Preference": "HTML5_PREF_WANTS",
                "signatureTimestamp": sts,
            }
        });
    }
}

#[derive(Default)]
struct ClientHealth {
    preferred_client: Option<String>,
    cooldown_until_ms: HashMap<String, u64>,
    global_rate_limit_until_ms: u64,
}

impl ClientHealth {
    fn mark_healthy(&mut self, key: &str) {
        self.preferred_client = Some(key.to_owned());
        self.cooldown_until_ms.remove(key);
    }

    fn mark_failed(&mut self, key: &str, now_ms: u64) {
        self.cooldown_until_ms
            .insert(key.to_owned(), now_ms.saturating_add(CLIENT_FAILURE_COOLDOWN_MS));
        if self.preferred_client.as_deref() == Some(key) {
            self.preferred_client = None;
        }
    }

    fn record_global_rate_limit(&mut self, retry_after_secs: Option<u64>, now_ms: u64) {
        let dur_ms = retry_after_secs
            .map(|s| s.saturating_mul(1000))
            .unwrap_or(GLOBAL_RATE_LIMIT_COOLDOWN_MS);
        self.global_rate_limit_until_ms = now_ms.saturating_add(dur_ms);
    }

    fn is_rate_limited(&self, now_ms: u64) -> bool {
        now_ms < self.global_rate_limit_until_ms
    }

    fn is_cooled_down(&self, key: &str, now_ms: u64) -> bool {
        self.cooldown_until_ms
            .get(key)
            .is_some_and(|&until| now_ms < until)
    }
}

fn ordered_clients(
    has_session: bool,
    po_token_available: bool,
    health: &ClientHealth,
    now_ms: u64,
) -> Vec<&'static PlayerClientSpec> {
    let promote = |mut list: Vec<&'static PlayerClientSpec>| {
        if let Some(pref) = health.preferred_client.as_deref() {
            if let Some(pos) = list.iter().position(|c| {
                c.key == pref && (po_token_available || !c.requires_po_token)
            }) {
                let first = list.remove(pos);
                list.insert(0, first);
            }
        }
        list
    };

    if has_session {
        let mut cookie_base: Vec<&'static PlayerClientSpec> = PLAYER_CLIENTS
            .iter()
            .filter(|c| c.supports_cookie)
            .collect();
        if !po_token_available {
            cookie_base.sort_by_key(|c| c.requires_po_token);
        }
        let promoted_cookie = promote(cookie_base);
        let mut active_cookie: Vec<&'static PlayerClientSpec> = promoted_cookie
            .iter()
            .copied()
            .filter(|c| !health.is_cooled_down(c.key, now_ms) && (po_token_available || !c.requires_po_token))
            .collect();
        if active_cookie.is_empty() {
            let fallback = promoted_cookie
                .iter()
                .copied()
                .filter(|c| !c.requires_po_token)
                .min_by_key(|c| health.cooldown_until_ms.get(c.key).copied().unwrap_or(0))
                .or_else(|| {
                    promoted_cookie
                        .iter()
                        .copied()
                        .min_by_key(|c| health.cooldown_until_ms.get(c.key).copied().unwrap_or(0))
                });
            if let Some(fb) = fallback {
                active_cookie.push(fb);
            }
        }
        let active_anon: Vec<&'static PlayerClientSpec> = PLAYER_CLIENTS
            .iter()
            .filter(|c| !c.supports_cookie && !health.is_cooled_down(c.key, now_ms))
            .collect();
        active_cookie.extend(active_anon);
        return active_cookie;
    }

    let mut anon_base: Vec<&'static PlayerClientSpec> = PLAYER_CLIENTS
        .iter()
        .filter(|c| c.key != "ANDROID_MUSIC")
        .collect();
    if !po_token_available {
        anon_base.sort_by_key(|c| c.requires_po_token);
    }
    let promoted = promote(anon_base);
    let active: Vec<&'static PlayerClientSpec> = promoted
        .iter()
        .copied()
        .filter(|c| !health.is_cooled_down(c.key, now_ms) && (po_token_available || !c.requires_po_token))
        .collect();
    if !active.is_empty() {
        return active;
    }
    promoted
        .iter()
        .copied()
        .filter(|c| !c.requires_po_token)
        .min_by_key(|c| health.cooldown_until_ms.get(c.key).copied().unwrap_or(0))
        .or_else(|| {
            promoted
                .iter()
                .copied()
                .min_by_key(|c| health.cooldown_until_ms.get(c.key).copied().unwrap_or(0))
        })
        .into_iter()
        .collect()
}

#[derive(Clone)]
pub struct YouTubeProvider {
    client: reqwest::Client,
    breaker: std::sync::Arc<GlobalBotBreaker>,
    prober: StreamHealthProber,
    decipher_client: std::sync::Arc<tokio::sync::OnceCell<std::sync::Arc<innertube_rs::Innertube>>>,
    visitor_cache: std::sync::Arc<RwLock<VisitorDataCache>>,
    client_health: std::sync::Arc<RwLock<ClientHealth>>,
}
impl YouTubeProvider {
    pub fn new(breaker: std::sync::Arc<GlobalBotBreaker>) -> Self {
        Self {
            client: crate::shared_http_client(),
            breaker,
            prober: StreamHealthProber::default(),
            decipher_client: std::sync::Arc::new(tokio::sync::OnceCell::new()),
            visitor_cache: std::sync::Arc::new(RwLock::new(VisitorDataCache::default())),
            client_health: std::sync::Arc::new(RwLock::new(ClientHealth::default())),
        }
    }

    async fn ensure_visitor_data(&self, country: &str) -> Option<String> {
        if let Some(override_val) = visitor_data_override() {
            return Some(override_val);
        }
        let now_ms = now_unix_ms();
        if let Ok(cache) = self.visitor_cache.read() {
            if let Some(cached) = cache.get(country, now_ms) {
                return cached;
            }
        }
        let fetched = self.fetch_visitor_data(country).await;
        if let Ok(mut cache) = self.visitor_cache.write() {
            cache.store(country, fetched.clone(), now_unix_ms());
        }
        fetched
    }

    async fn fetch_visitor_data(&self, country: &str) -> Option<String> {
        let (client_name, client_version, client_id) = CLIENTS[0];
        let mut client_obj = serde_json::json!({
            "clientName": client_name,
            "clientVersion": client_version,
            "hl": "en",
            "gl": country
        });
        if let Some(map) = client_obj.as_object_mut() {
            map.extend(client_device_fields(client_name));
        }
        let body = serde_json::json!({ "context": { "client": client_obj } });
        let headers = media_headers(client_name);
        let resp = self
            .client
            .post("https://www.youtube.com/youtubei/v1/visitor_id?prettyPrint=false")
            .timeout(std::time::Duration::from_secs(3))
            .header("User-Agent", &headers["User-Agent"])
            .header("Cookie", DEFAULT_CONSENT_COOKIE)
            .header("X-YouTube-Client-Name", client_id)
            .header("X-YouTube-Client-Version", client_version)
            .json(&body)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: Value = resp.json().await.ok()?;
        json["responseContext"]["visitorData"]
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != "null")
            .map(str::to_owned)
    }

    async fn call(
        &self,
        endpoint: &str,
        mut body: Value,
        client: &str,
        version: &str,
        client_id: &str,
        id: &str,
    ) -> Result<Value, ProviderError> {
        crate::dev_log!("YouTube InnerTube request: endpoint={endpoint} client={client}");
        if !body.is_object() {
            body = serde_json::json!({});
        }
        let active_visitor = self.ensure_visitor_data("US").await;
        let active_cookie = cookie_override();
        let mut client_obj = serde_json::json!({
            "clientName": client,
            "clientVersion": version,
            "clientId": client_id,
            "hl": "en",
            "gl": "US"
        });
        if let Some(visitor) = active_visitor.as_deref() {
            client_obj["visitorData"] = Value::String(visitor.to_owned());
        }
        if let Some(map) = client_obj.as_object_mut() {
            map.extend(client_device_fields(client));
        }
        body["context"] = serde_json::json!({ "client": client_obj });
        if !id.is_empty() {
            body["videoId"] = Value::String(id.to_owned());
            body["contentCheckOk"] = Value::Bool(true);
            body["racyCheckOk"] = Value::Bool(true);
        }
        if endpoint == "player" {
            let active_po_token =
                resolve_active_po_token(id, active_visitor.as_deref(), po_token_provider()).await;
            enrich_player_payload(&mut body, active_po_token.as_deref(), None);
        }
        let headers = media_headers(client);
        let host = if client == "WEB_REMIX" {
            "https://music.youtube.com"
        } else {
            "https://www.youtube.com"
        };
        let mut request = self
            .client
            .post(format!("{host}/youtubei/v1/{endpoint}?prettyPrint=false"))
            .header("User-Agent", &headers["User-Agent"])
            .header("X-YouTube-Client-Name", client_id)
            .header("X-YouTube-Client-Version", version)
            .json(&body);
        if endpoint == "player" {
            // Bound per-client InnerTube player calls so a stalled client fails over
            // quickly instead of hanging for the shared 30s read timeout.
            request = request.timeout(std::time::Duration::from_secs(6));
        }
        if let Some(origin) = headers.get("Origin") {
            request = request.header("Origin", origin);
        }
        if let Some(referer) = headers.get("Referer") {
            request = request.header("Referer", referer);
        }
        if let Some(cookie) = active_cookie.as_deref() {
            // Match Android YouTubeInnertubeResolver.kt:680-694: send user auth Cookie +
            // SAPISIDHASH + X-Goog-AuthUser + X-Goog-PageId to all supports_cookie clients
            // (including ANDROID_MUSIC and ANDROID). Only anonymous SOCS cookies are web-only.
            let supports_cookie = PLAYER_CLIENTS
                .iter()
                .find(|s| s.key == client)
                .is_some_and(|s| s.supports_cookie);
            if supports_cookie {
                request = request.header("Cookie", cookie);
                let auth_origin = headers
                    .get("Origin")
                    .map(String::as_str)
                    .unwrap_or("https://www.youtube.com");
                if headers.contains_key("Origin") {
                    request = request.header("X-Origin", auth_origin);
                }
                if let Some(sapisid) = extract_sapisid(cookie) {
                    request = request.header(
                        "Authorization",
                        generate_sapisid_hash(&sapisid, auth_origin),
                    );
                }
                if let Some(auth_user) = auth_user_override()
                    .filter(|u| !u.is_empty() && u.chars().all(|ch| ch.is_ascii_digit()))
                {
                    request = request.header("X-Goog-AuthUser", auth_user);
                }
                if let Some(page_id) = page_id_override()
                    .filter(|p| !p.is_empty() && p != "null" && p != "undefined")
                {
                    request = request.header("X-Goog-PageId", page_id);
                }
            }
        }
        if let Some(visitor) = active_visitor.as_deref() {
            request = request.header("X-Goog-Visitor-Id", visitor);
        }
        Ok(request.send().await?.error_for_status()?.json().await?)
    }

    async fn android_style_probe(
        &self,
        stream: &ResolvedStream,
        client_name: &str,
    ) -> Result<(), ProviderError> {
        let parsed = url::Url::parse(&stream.url)
            .map_err(|error| ProviderError::Response(error.to_string()))?;
        let length = parsed
            .query_pairs()
            .find(|(key, _)| key == "clen")
            .and_then(|(_, value)| value.parse::<u64>().ok());
        let Some(length) = length else { return Ok(()) };
        // Probe both past 1 MiB and near the tail of the file in parallel so GVS URLs
        // that cap out around ~1.1 MiB are rejected in a single RTT before playback starts.
        let probe_futs = deep_probe_offsets(length).into_iter().map(|start| async move {
            let mut last_error = String::new();
            for window in [16 * 1024u64, 4 * 1024, 1024] {
                let end = start.saturating_add(window - 1).min(length - 1);
                let mut request = self
                    .client
                    .get(&stream.url)
                    .timeout(std::time::Duration::from_millis(2_500))
                    .header(reqwest::header::RANGE, format!("bytes={start}-{end}"));
                for (key, value) in &stream.headers {
                    request = request.header(key, value);
                }
                let mut response = request.send().await?;
                if !response.status().is_success()
                    && response.status() != reqwest::StatusCode::PARTIAL_CONTENT
                {
                    last_error = format!("bytes={start}-{end} returned {}", response.status());
                    continue;
                }
                if response.chunk().await?.is_some() {
                    crate::dev_log!(
                        "YouTube deep range probe passed: client={client_name} range={start}-{end}"
                    );
                    return Ok(());
                }
                last_error = format!("bytes={start}-{end} returned no bytes");
            }
            Err(ProviderError::Response(format!(
                "deep media range failed after smaller retries: {last_error}"
            )))
        });
        futures_util::future::try_join_all(probe_futs).await?;
        Ok(())
    }

    async fn resolve_deciphered(
        &self,
        candidate: &TrackCandidate,
        video_id: &str,
    ) -> Result<Option<ResolvedStream>, ProviderError> {
        let client = self
            .decipher_client
            .get_or_try_init(|| async {
                let options = innertube_rs::SessionOptions {
                    client_name: Some("ANDROID".into()),
                    client_version: Some("21.26.364".into()),
                    user_agent: Some(media_headers("ANDROID")["User-Agent"].clone()),
                    lang: Some("en".into()),
                    location: Some("US".into()),
                    ..Default::default()
                };
                innertube_rs::Innertube::with_options(options)
                    .await
                    .map(std::sync::Arc::new)
                    .map_err(|e| {
                        ProviderError::Unavailable(format!("YouTube decipher setup failed: {e}"))
                    })
            })
            .await?;
        crate::dev_log!("YouTube signature/n-token decipher fallback started: video_id={video_id}");
        let info = match client.get_basic_info(video_id, None).await {
            Ok(info) => info,
            Err(error) => {
                crate::dev_log!(
                    "YouTube decipher fallback failed: video_id={video_id} error={error}"
                );
                return Ok(None);
            }
        };
        let Some(data) = info.player_response.streaming_data else {
            return Ok(None);
        };
        // Like the Android resolver, keep several progressive candidates and
        // continue within the client when a signed URL fails its range probe.
        let mut formats: Vec<_> = data
            .adaptive_formats
            .into_iter()
            .chain(data.formats)
            .filter(|format| is_supported_audio_mime(&format.mime_type))
            .collect();
        formats.sort_by_key(|format| std::cmp::Reverse(format.bitrate));
        for format in formats.into_iter().take(6) {
            let url = match innertube_rs::endpoints::player::resolve_stream_url_full(
                &format,
                &client.player.decipherer,
                po_token_override().as_deref().or(info.po_token.as_deref()),
                None,
            ) {
                Ok(url) => url,
                Err(error) => {
                    crate::dev_log!(
                        "YouTube format decipher failed: video_id={video_id} itag={} error={error}",
                        format.itag
                    );
                    continue;
                }
            };
            let actual_client = client_tag_for_url(&url);
            let headers = media_headers(&actual_client);
            let stream = ResolvedStream {
                candidate: candidate.clone(),
                source_kind: SourceKind::YouTube,
                quality: AudioQualityTier::Standard,
                url,
                mime_type: format.mime_type.clone(),
                codec: if format.mime_type.contains("opus") { "opus" } else { "aac" }.into(),
                bitrate: format.audio_bitrate.unwrap_or(format.bitrate as u32),
                duration_sec: (candidate.duration_ms > 0).then_some(candidate.duration_ms / 1000),
                headers,
                ..Default::default()
            };
            if let Err(error) = self.prober.probe(&stream.url, &stream.headers).await {
                crate::dev_log!(
                    "YouTube AAC candidate refused: video_id={video_id} client={actual_client} itag={} error={error}",
                    format.itag
                );
                continue;
            }
            if let Err(error) = self.android_style_probe(&stream, &actual_client).await {
                crate::dev_log!(
                    "YouTube AAC range refused: video_id={video_id} client={actual_client} itag={} error={error}",
                    format.itag
                );
                continue;
            }
            crate::dev_log!(
                "YouTube deciphered stream accepted: video_id={video_id} client={actual_client} itag={} codec={} bitrate={}",
                format.itag,
                stream.codec,
                stream.bitrate
            );
            return Ok(Some(stream));
        }
        Ok(None)
    }
}

fn deep_probe_offsets(length: u64) -> Vec<u64> {
    if length == 0 {
        return Vec::new();
    }
    let mid: u64 = if length > 1_048_576 + 16_384 {
        1_048_576
    } else {
        0
    };
    let tail = length.saturating_sub(16_384);
    if tail > mid.saturating_add(16_384) {
        vec![mid, tail]
    } else {
        vec![mid]
    }
}

fn text_of(v: Option<&Value>) -> Option<String> {
    let val = v?;
    if let Some(s) = val.as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    if let Some(s) = val["simpleText"].as_str() {
        let trimmed = s.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    if let Some(runs) = val["runs"].as_array() {
        let joined: String = runs.iter().filter_map(|r| r["text"].as_str()).collect();
        let trimmed = joined.trim();
        return (!trimmed.is_empty()).then(|| trimmed.to_owned());
    }
    None
}

fn find_string(value: &Value, key: &str) -> Option<String> {
    match value {
        Value::Object(map) => {
            if let Some(found) = map.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                return Some(found.to_owned());
            }
            map.values().find_map(|child| find_string(child, key))
        }
        Value::Array(items) => items.iter().find_map(|child| find_string(child, key)),
        _ => None,
    }
}

fn parse_duration_ms(raw: &str) -> u64 {
    let parts: Vec<u64> = raw
        .trim()
        .split(':')
        .filter_map(|p| p.trim().parse::<u64>().ok())
        .collect();
    let secs = match parts.as_slice() {
        [m, s] => m * 60 + s,
        [h, m, s] => h * 3600 + m * 60 + s,
        _ => return 0,
    };
    secs.saturating_mul(1000)
}

fn parse_views(raw: &str) -> u64 {
    let lower = raw.to_ascii_lowercase();
    let mut num_buf = String::new();
    let mut multiplier: f64 = 1.0;
    let mut chars = lower.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_ascii_digit() || c == '.' {
            num_buf.push(c);
        } else if c == ',' && !num_buf.is_empty() {
            continue;
        } else if !num_buf.is_empty() {
            multiplier = match c {
                'k' => 1_000.0,
                'm' => 1_000_000.0,
                'b' => 1_000_000_000.0,
                _ => 1.0,
            };
            break;
        }
    }
    if num_buf.is_empty() {
        return 0;
    }
    num_buf
        .parse::<f64>()
        .ok()
        .map(|n| (n * multiplier).max(0.0) as u64)
        .unwrap_or(0)
}

fn parse_search_candidates(value: &Value) -> Vec<TrackCandidate> {
    fn walk(
        v: &Value,
        inherited_title: Option<String>,
        inherited_artist: Option<String>,
        inherited_duration_ms: u64,
        inherited_views: u64,
        out: &mut Vec<TrackCandidate>,
    ) {
        match v {
            Value::Object(map) => {
                for renderer_key in ["musicResponsiveListItemRenderer", "musicTwoRowItemRenderer"] {
                    let Some(renderer) = map.get(renderer_key) else { continue };
                    // Parse playable WEB_REMIX tracks directly from flexColumns/title so a parent
                    // musicShelfRenderer title like "Songs" or "Videos" NEVER leaks onto child tracks.
                    if let Some(vid) = find_string(renderer, "videoId") {
                        if vid.len() == 11
                            && vid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
                            && !out.iter().any(|candidate| candidate.provider_id == vid)
                        {
                            let track_title = text_of(renderer.get("title"))
                                .or_else(|| {
                                    text_of(
                                        renderer["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"]
                                            .get("text"),
                                    )
                                });
                            if let Some(track_title) = track_title {
                                let subtitle = text_of(
                                    renderer["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]
                                        .get("text"),
                                )
                                .or_else(|| text_of(renderer.get("subtitle")))
                                .unwrap_or_default();
                                let mut artist = String::new();
                                let mut duration_ms = 0u64;
                                let mut views = 0u64;
                                let mut item_type = "song";
                                for part in subtitle.split(['\u{2022}', '\u{00B7}', '|']).map(str::trim) {
                                    if part.is_empty() {
                                        continue;
                                    }
                                    let lower = part.to_ascii_lowercase();
                                    if lower == "video" {
                                        item_type = "video";
                                        continue;
                                    }
                                    if lower == "song" || lower == "album" || lower == "single" || lower == "ep" {
                                        continue;
                                    }
                                    if lower.contains("view") || lower.contains("play") {
                                        let parsed_v = parse_views(part);
                                        if parsed_v > views {
                                            views = parsed_v;
                                        }
                                        continue;
                                    }
                                    if part.contains(':') && part.chars().all(|c| c.is_ascii_digit() || c == ':') {
                                        let parsed_d = parse_duration_ms(part);
                                        if parsed_d > 0 {
                                            duration_ms = parsed_d;
                                        }
                                        continue;
                                    }
                                    if artist.is_empty() {
                                        artist = part.to_owned();
                                    }
                                }
                                let thumbnail_url = extract_item_thumbnail(renderer)
                                    .or_else(|| Some(format!("https://i.ytimg.com/vi/{vid}/hqdefault.jpg")));
                                out.push(TrackCandidate {
                                    id: vid.clone(),
                                    title: track_title,
                                    artist: if artist.is_empty() { "YouTube".into() } else { artist },
                                    album: String::new(),
                                    duration_ms,
                                    source_kind: SourceKind::YouTube,
                                    provider_id: vid.clone(),
                                    video_id: Some(vid),
                                    thumbnail_url,
                                    views,
                                    item_type: Some(item_type.into()),
                                    ..Default::default()
                                });
                            }
                        }
                        continue;
                    }
                    let Some(browse_id) = renderer["navigationEndpoint"]["browseEndpoint"]["browseId"]
                        .as_str()
                        .map(str::to_owned)
                        .or_else(|| find_string(renderer, "browseId"))
                    else {
                        continue;
                    };
                    let page_type = find_string(renderer, "pageType")
                        .unwrap_or_default()
                        .to_ascii_uppercase();
                    let browse_upper = browse_id.to_ascii_uppercase();
                    let item_type = if page_type.contains("ARTIST") || browse_upper.starts_with("UC") {
                        Some("artist")
                    } else if page_type.contains("ALBUM")
                        || browse_upper.starts_with("MPRE")
                        || browse_upper.starts_with("OLAK")
                    {
                        Some("album")
                    } else if page_type.contains("PLAYLIST")
                        || browse_upper.starts_with("VL")
                        || browse_upper.starts_with("PL")
                        || browse_upper.starts_with("RDCLAK")
                    {
                        Some("playlist")
                    } else {
                        None
                    };
                    let Some(item_type) = item_type else { continue };
                    let title = text_of(renderer.get("title")).or_else(|| {
                        text_of(renderer["flexColumns"][0]["musicResponsiveListItemFlexColumnRenderer"].get("text"))
                    });
                    let Some(title) = title else { continue };
                    let artist = text_of(
                        renderer["flexColumns"][1]["musicResponsiveListItemFlexColumnRenderer"]
                            .get("text"),
                    )
                    .or_else(|| text_of(renderer.get("subtitle")))
                    .unwrap_or_default();
                    let thumbnail_url = extract_item_thumbnail(renderer);
                    if !out.iter().any(|candidate| candidate.provider_id == browse_id) {
                        out.push(TrackCandidate {
                            id: browse_id.clone(),
                            title,
                            artist,
                            album: String::new(),
                            duration_ms: 0,
                            source_kind: SourceKind::YouTube,
                            provider_id: browse_id,
                            video_id: None,
                            thumbnail_url,
                            item_type: Some(item_type.into()),
                            ..Default::default()
                        });
                    }
                }
                let local_title = map
                    .get("videoTitle")
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .or_else(|| text_of(map.get("title")))
                    .or_else(|| {
                        map.get("accessibilityText")
                            .and_then(Value::as_str)
                            .map(|s| s.split(" - ").next().unwrap_or(s).trim().to_owned())
                    });
                let local_artist = text_of(map.get("longBylineText"))
                    .or_else(|| text_of(map.get("shortBylineText")))
                    .or_else(|| text_of(map.get("ownerText")));
                let local_duration_ms = text_of(map.get("lengthText"))
                    .map(|s| parse_duration_ms(&s))
                    .unwrap_or(0);
                let local_views = text_of(map.get("viewCountText"))
                    .or_else(|| text_of(map.get("shortViewCountText")))
                    .map(|s| parse_views(&s))
                    .unwrap_or(0);

                let title = local_title.or(inherited_title);
                let artist = local_artist.or(inherited_artist);
                let duration_ms = if local_duration_ms > 0 {
                    local_duration_ms
                } else {
                    inherited_duration_ms
                };
                let views = if local_views > 0 {
                    local_views
                } else {
                    inherited_views
                };

                if let Some(id) = map
                    .get("videoId")
                    .and_then(Value::as_str)
                    .filter(|id| id.len() == 11)
                {
                    if !out.iter().any(|candidate| candidate.provider_id == id) {
                        let resolved_artist = artist
                            .clone()
                            .filter(|a| !a.trim().is_empty())
                            .unwrap_or_else(|| "YouTube".into());
                        let is_topic = resolved_artist
                            .trim_end()
                            .to_ascii_lowercase()
                            .ends_with("- topic");
                        out.push(TrackCandidate {
                            id: id.into(),
                            title: title.clone().unwrap_or_else(|| "YouTube track".into()),
                            artist: resolved_artist,
                            album: String::new(),
                            duration_ms,
                            source_kind: SourceKind::YouTube,
                            provider_id: id.into(),
                            video_id: Some(id.into()),
                            thumbnail_url: Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")),
                            views,
                            item_type: Some(if is_topic { "song" } else { "video" }.into()),
                            ..Default::default()
                        });
                    }
                }
                for child in map.values() {
                    walk(
                        child,
                        title.clone(),
                        artist.clone(),
                        duration_ms,
                        views,
                        out,
                    );
                }
            }
            Value::Array(items) => {
                for child in items {
                    walk(
                        child,
                        inherited_title.clone(),
                        inherited_artist.clone(),
                        inherited_duration_ms,
                        inherited_views,
                        out,
                    );
                }
            }
            _ => {}
        }
    }
    let mut candidates = Vec::new();
    walk(value, None, None, 0, 0, &mut candidates);
    candidates
}

fn continuation_token(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            if let Some(token) = map
                .get("nextContinuationData")
                .and_then(|data| data["continuation"].as_str())
                .filter(|token| !token.trim().is_empty())
            {
                return Some(token.to_owned());
            }
            map.values().find_map(continuation_token)
        }
        Value::Array(items) => items.iter().find_map(continuation_token),
        _ => None,
    }
}

fn spell_correction(value: &Value) -> Option<String> {
    match value {
        Value::Object(map) => {
            for key in ["didYouMeanRenderer", "showingResultsForRenderer"] {
                if let Some(corrected) = map
                    .get(key)
                    .and_then(|renderer| text_of(renderer.get("correctedQuery")))
                {
                    if !corrected.trim().is_empty() {
                        return Some(corrected.trim().to_owned());
                    }
                }
            }
            map.values().find_map(spell_correction)
        }
        Value::Array(items) => items.iter().find_map(spell_correction),
        _ => None,
    }
}


fn normalize_thumb_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with("//") {
        Some(format!("https:{trimmed}"))
    } else {
        Some(trimmed.to_owned())
    }
}

fn largest_thumbnail(node: &Value) -> Option<String> {
    node.get("thumbnails")
        .and_then(Value::as_array)
        .and_then(|arr| arr.last())
        .and_then(|item| item.get("url"))
        .and_then(Value::as_str)
        .and_then(normalize_thumb_url)
        .or_else(|| {
            node.get("musicThumbnailRenderer")
                .and_then(|r| r.get("thumbnail"))
                .and_then(largest_thumbnail)
        })
        .or_else(|| {
            node.get("croppedSquareThumbnailRenderer")
                .and_then(|r| r.get("thumbnail"))
                .and_then(largest_thumbnail)
        })
}

/// Mirrors MusicService.kt:1742-1745 thumbnail extraction across all YT Music renderers.
fn extract_item_thumbnail(item: &Value) -> Option<String> {
    item.get("thumbnailRenderer")
        .and_then(largest_thumbnail)
        .or_else(|| item.get("thumbnail").and_then(largest_thumbnail))
        .or_else(|| item.get("foregroundThumbnail").and_then(largest_thumbnail))
}

fn join_runs_text(node: Option<&Value>) -> Option<String> {
    let n = node?;
    if let Some(s) = n.get("simpleText").and_then(Value::as_str) {
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    if let Some(runs) = n.get("runs").and_then(Value::as_array) {
        let joined: String = runs
            .iter()
            .filter_map(|r| r.get("text").and_then(Value::as_str))
            .collect();
        let trimmed = joined.trim();
        if !trimmed.is_empty() {
            return Some(trimmed.to_owned());
        }
    }
    text_of(Some(n))
}

fn looks_like_duration(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() || !t.contains(':') {
        return false;
    }
    t.split(':').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()))
}

pub fn normalize_browse_id(browse_id: &str, item_type: Option<&str>) -> String {
    let trimmed = browse_id.trim();
    let upper = trimmed.to_ascii_uppercase();
    let is_playlist = matches!(
        item_type.map(|s| s.to_ascii_lowercase()).as_deref(),
        Some("playlist")
    ) || upper.starts_with("PL")
        || upper.starts_with("RDCLAK");
    if is_playlist && !upper.starts_with("VL") && !upper.starts_with("MPRE") && !upper.starts_with("UC") {
        format!("VL{trimmed}")
    } else {
        trimmed.to_owned()
    }
}

pub fn parse_browse_response(
    value: &Value,
    browse_id: &str,
    item_type: &str,
) -> BrowseEntityDetail {
    let normalized_type = match item_type.to_ascii_lowercase().as_str() {
        "album" | "artist" | "playlist" => item_type.to_ascii_lowercase(),
        _ => {
            let upper = browse_id.to_ascii_uppercase();
            if upper.starts_with("UC") {
                "artist".to_owned()
            } else if upper.starts_with("MPRE") || upper.starts_with("OLAK") {
                "album".to_owned()
            } else {
                "playlist".to_owned()
            }
        }
    };

    fn find_detail_header(v: &Value) -> Option<&Value> {
        match v {
            Value::Object(map) => {
                if let Some(editable) = map.get("musicEditablePlaylistDetailHeaderRenderer") {
                    if let Some(inner) = editable
                        .get("header")
                        .and_then(|h| {
                            h.get("musicDetailHeaderRenderer")
                                .or_else(|| h.get("musicResponsiveHeaderRenderer"))
                        })
                    {
                        return Some(inner);
                    }
                }
                for key in [
                    "musicDetailHeaderRenderer",
                    "musicResponsiveHeaderRenderer",
                    "musicImmersiveHeaderRenderer",
                    "musicVisualHeaderRenderer",
                ] {
                    if let Some(h) = map.get(key) {
                        return Some(h);
                    }
                }
                map.values().find_map(find_detail_header)
            }
            Value::Array(items) => items.iter().find_map(find_detail_header),
            _ => None,
        }
    }

    let detail_header = value
        .get("header")
        .and_then(find_detail_header)
        .or_else(|| find_detail_header(value));

    let title = detail_header
        .and_then(|h| join_runs_text(h.get("title")))
        .or_else(|| {
            value
                .pointer("/microformat/microformatDataRenderer/title")
                .and_then(Value::as_str)
                .map(|s| s.trim_end_matches(" - YouTube Music").trim().to_owned())
                .filter(|s| !s.is_empty())
        })
        .unwrap_or_else(|| browse_id.to_owned());

    let subtitle = detail_header
        .and_then(|h| {
            join_runs_text(h.get("subtitle"))
                .or_else(|| join_runs_text(h.get("straplineTextOne")))
        })
        .unwrap_or_default();

    let description = detail_header
        .and_then(|h| {
            join_runs_text(h.get("description")).or_else(|| {
                h.get("description")
                    .and_then(|d| d.get("musicDescriptionShelfRenderer"))
                    .and_then(|s| join_runs_text(s.get("description")))
            })
        })
        .or_else(|| {
            fn find_desc(v: &Value) -> Option<String> {
                match v {
                    Value::Object(map) => {
                        if let Some(shelf) = map.get("musicDescriptionShelfRenderer") {
                            if let Some(t) = join_runs_text(shelf.get("description")) {
                                return Some(t);
                            }
                        }
                        map.values().find_map(find_desc)
                    }
                    Value::Array(items) => items.iter().find_map(find_desc),
                    _ => None,
                }
            }
            find_desc(value)
        })
        .unwrap_or_default();

    let thumbnail_url = detail_header.and_then(extract_item_thumbnail);

    let default_artist = if normalized_type == "artist" {
        title.clone()
    } else {
        subtitle
            .split('\u{2022}')
            .map(str::trim)
            .find(|part| {
                let low = part.to_ascii_lowercase();
                !part.is_empty()
                    && !matches!(low.as_str(), "album" | "ep" | "single" | "playlist")
                    && !part.chars().all(|c| c.is_ascii_digit())
            })
            .unwrap_or_default()
            .to_owned()
    };
    let default_album = if normalized_type == "album" {
        title.clone()
    } else {
        String::new()
    };

    fn walk_tracks(
        v: &Value,
        default_artist: &str,
        default_album: &str,
        out: &mut Vec<TrackCandidate>,
    ) {
        if out.len() >= 100 {
            return;
        }
        match v {
            Value::Object(map) => {
                if let Some(item) = map.get("musicResponsiveListItemRenderer") {
                    let video_id = item
                        .get("playlistItemData")
                        .and_then(|d| d.get("videoId"))
                        .and_then(Value::as_str)
                        .or_else(|| {
                            item.get("overlay")
                                .and_then(|o| o.get("musicItemThumbnailOverlayRenderer"))
                                .and_then(|o| o.get("content"))
                                .and_then(|c| c.get("musicPlayButtonRenderer"))
                                .and_then(|b| b.get("playNavigationEndpoint"))
                                .and_then(|e| e.get("watchEndpoint"))
                                .and_then(|w| w.get("videoId"))
                                .and_then(Value::as_str)
                        })
                        .or_else(|| {
                            item.get("flexColumns")
                                .and_then(|fc| fc.get(0))
                                .and_then(|c| c.get("musicResponsiveListItemFlexColumnRenderer"))
                                .and_then(|r| r.get("text"))
                                .and_then(|t| t.get("runs"))
                                .and_then(|r| r.get(0))
                                .and_then(|r| r.get("navigationEndpoint"))
                                .and_then(|e| e.get("watchEndpoint"))
                                .and_then(|w| w.get("videoId"))
                                .and_then(Value::as_str)
                        });

                    if let Some(id) = video_id.filter(|id| id.len() == 11) {
                        if !out.iter().any(|t| t.provider_id == id) {
                            let flex = item.get("flexColumns").and_then(Value::as_array);
                            let col_text = |idx: usize| -> Option<String> {
                                flex?.get(idx)
                                    .and_then(|c| c.get("musicResponsiveListItemFlexColumnRenderer"))
                                    .and_then(|r| join_runs_text(r.get("text")))
                            };
                            let track_title = col_text(0)
                                .or_else(|| join_runs_text(item.get("title")))
                                .unwrap_or_else(|| "Unknown Track".to_owned());

                            let mut track_artist = default_artist.to_owned();
                            let mut track_album = default_album.to_owned();
                            let mut duration_ms = 0u64;

                            if let Some(fixed) = item.get("fixedColumns").and_then(Value::as_array) {
                                for fc in fixed {
                                    if let Some(txt) = fc
                                        .get("musicResponsiveListItemFixedColumnRenderer")
                                        .and_then(|r| join_runs_text(r.get("text")))
                                    {
                                        if looks_like_duration(&txt) {
                                            duration_ms = parse_duration_ms(&txt);
                                            break;
                                        }
                                    }
                                }
                            }

                            if let Some(cols) = flex {
                                for (i, col) in cols.iter().enumerate().skip(1) {
                                    let Some(txt) = col
                                        .get("musicResponsiveListItemFlexColumnRenderer")
                                        .and_then(|r| join_runs_text(r.get("text")))
                                    else {
                                        continue;
                                    };
                                    if looks_like_duration(&txt) && duration_ms == 0 {
                                        duration_ms = parse_duration_ms(&txt);
                                    } else if i == 1 && !txt.is_empty() {
                                        let first_part = txt
                                            .split('\u{2022}')
                                            .map(str::trim)
                                            .find(|p| !p.is_empty())
                                            .unwrap_or(&txt);
                                        if !first_part.to_ascii_lowercase().contains("play")
                                            && !first_part.to_ascii_lowercase().contains("view")
                                        {
                                            track_artist = first_part.to_owned();
                                        }
                                    } else if i == 2 && track_album.is_empty() && !txt.is_empty() {
                                        track_album = txt;
                                    }
                                }
                            }

                            if track_artist.is_empty() {
                                track_artist = "YouTube Music".to_owned();
                            }

                            let thumb = item
                                .get("thumbnail")
                                .and_then(largest_thumbnail)
                                .or_else(|| Some(format!("https://i.ytimg.com/vi/{id}/hqdefault.jpg")));

                            out.push(TrackCandidate {
                                id: id.to_owned(),
                                title: track_title,
                                artist: track_artist,
                                album: track_album,
                                duration_ms,
                                source_kind: SourceKind::YouTube,
                                provider_id: id.to_owned(),
                                video_id: Some(id.to_owned()),
                                thumbnail_url: thumb,
                                item_type: Some("song".to_owned()),
                                ..Default::default()
                            });
                        }
                    }
                    return;
                }
                for child in map.values() {
                    walk_tracks(child, default_artist, default_album, out);
                }
            }
            Value::Array(items) => {
                for child in items {
                    walk_tracks(child, default_artist, default_album, out);
                }
            }
            _ => {}
        }
    }

    let mut tracks = Vec::new();
    walk_tracks(value, &default_artist, &default_album, &mut tracks);

    BrowseEntityDetail {
        browse_id: browse_id.to_owned(),
        item_type: normalized_type,
        title,
        subtitle,
        description,
        thumbnail_url,
        tracks,
    }
}

#[async_trait]
impl MusicProvider for YouTubeProvider {
    fn kind(&self) -> SourceKind {
        SourceKind::YouTube
    }
    async fn search(&self, q: &str) -> Result<Vec<TrackCandidate>, ProviderError> {
        Ok(self.search_page(q, None, None).await?.results)
    }
    async fn search_page(
        &self,
        q: &str,
        filter_params: Option<&str>,
        continuation: Option<&str>,
    ) -> Result<SearchPage, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let mut body = if let Some(token) = continuation {
            serde_json::json!({"continuation": token})
        } else {
            serde_json::json!({"query": q})
        };
        if continuation.is_none() {
            if let Some(params) = filter_params {
                body["params"] = Value::String(params.to_owned());
            }
        }
        let response = self
            .call("search", body, name, version, client_id, "")
            .await?;
        let mut results = parse_search_candidates(&response);
        results.truncate(50);
        let top_match = if continuation.is_none() {
            parse_top_match(&response)
        } else {
            None
        };
        let next = continuation_token(&response)
            .filter(|token| continuation != Some(token.as_str()));
        Ok(SearchPage {
            results,
            top_match,
            continuation_token: next,
            spell_correction: spell_correction(&response),
        })
    }
    async fn suggestions(&self, query: &str) -> Result<Vec<String>, ProviderError> {
        Ok(self.search_suggestions_data(query).await?.queries)
    }
    async fn search_suggestions_data(
        &self,
        query: &str,
    ) -> Result<crate::SearchSuggestionsData, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let body = serde_json::json!({ "input": query });
        let response = self
            .call("music/get_search_suggestions", body, name, version, client_id, "")
            .await?;
        Ok(parse_search_suggestions(&response))
    }
    async fn get_mood_and_genres(&self) -> Result<Vec<crate::MoodGenreSection>, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let body = serde_json::json!({ "browseId": "FEmusic_moods_and_genres" });
        let response = self
            .call("browse", body, name, version, client_id, "")
            .await?;
        Ok(parse_mood_and_genres(&response))
    }
    async fn get_mood_genre_artwork(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<Option<String>, ProviderError> {
        static CACHE: OnceLock<RwLock<std::collections::HashMap<String, Option<String>>>> =
            OnceLock::new();
        let cache = CACHE.get_or_init(|| RwLock::new(std::collections::HashMap::new()));
        let key = format!("{}:{}", browse_id, params.unwrap_or_default());
        if let Ok(guard) = cache.read() {
            if let Some(hit) = guard.get(&key) {
                return Ok(hit.clone());
            }
        }
        let (name, version, client_id) = CLIENTS[4];
        let mut body = serde_json::json!({ "browseId": browse_id });
        if let Some(p) = params.filter(|s| !s.is_empty()) {
            body["params"] = Value::String(p.to_owned());
        }
        let response = self
            .call("browse", body, name, version, client_id, "")
            .await?;
        let page = parse_home_page(&response);
        let artwork = page
            .sections
            .into_iter()
            .flat_map(|s| s.items.into_iter())
            .find_map(|item| item.thumbnail_url.filter(|u| !u.trim().is_empty()));
        if let Ok(mut guard) = cache.write() {
            if guard.len() >= 48 {
                guard.clear();
            }
            guard.insert(key, artwork.clone());
        }
        Ok(artwork)
    }
    async fn get_home_page(
        &self,
        params: Option<&str>,
        continuation: Option<&str>,
    ) -> Result<crate::RemoteHomePage, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let mut body = if let Some(token) = continuation.filter(|s| !s.is_empty()) {
            serde_json::json!({ "continuation": token })
        } else {
            serde_json::json!({ "browseId": "FEmusic_home" })
        };
        if continuation.is_none() {
            if let Some(p) = params.filter(|s| !s.is_empty()) {
                body["params"] = Value::String(p.to_owned());
            }
        }
        let response = self
            .call("browse", body, name, version, client_id, "")
            .await?;
        Ok(parse_home_page(&response))
    }
    async fn get_user_playlists(&self) -> Result<Vec<TrackCandidate>, ProviderError> {
        if cookie_override().is_none() {
            return Ok(Vec::new());
        }
        let (name, version, client_id) = CLIENTS[4];
        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for browse_id in ["FEmusic_library_landing", "FEmusic_liked_playlists"] {
            let mut visited = std::collections::HashSet::new();
            let mut cursor: Option<String> = None;
            for _ in 0..6 {
                let body = if let Some(ref token) = cursor {
                    serde_json::json!({ "continuation": token })
                } else {
                    serde_json::json!({ "browseId": browse_id })
                };
                let Ok(response) = self
                    .call("browse", body, name, version, client_id, "")
                    .await
                else {
                    break;
                };
                let page = parse_home_page(&response);
                for section in page.sections {
                    for item in section.items {
                        let raw_id = if !item.provider_id.is_empty() {
                            item.provider_id.as_str()
                        } else {
                            item.id.as_str()
                        };
                        let clean_id = raw_id.strip_prefix("VL").unwrap_or(raw_id).trim();
                        let is_playlist = item.item_type.as_deref() == Some("playlist")
                            || raw_id.starts_with("VL")
                            || raw_id.starts_with("PL")
                            || raw_id.starts_with("RDCLAK");
                        if is_playlist
                            && !clean_id.is_empty()
                            && seen.insert(clean_id.to_owned())
                        {
                            results.push(item);
                        }
                    }
                }
                let next = page.continuation_token.filter(|t| !t.trim().is_empty());
                match next {
                    Some(token) if visited.insert(token.clone()) => cursor = Some(token),
                    _ => break,
                }
            }
        }
        Ok(results)
    }
    async fn browse_category(
        &self,
        browse_id: &str,
        params: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let mut body = serde_json::json!({ "browseId": browse_id });
        if let Some(p) = params.filter(|s| !s.is_empty()) {
            body["params"] = Value::String(p.to_owned());
        }
        let response = self
            .call("browse", body, name, version, client_id, "")
            .await?;
        Ok(parse_browse_response(&response, browse_id, "playlist"))
    }
    async fn browse_entity(
        &self,
        browse_id: &str,
        item_type: Option<&str>,
    ) -> Result<BrowseEntityDetail, ProviderError> {
        let (name, version, client_id) = CLIENTS[4];
        let normalized_id = normalize_browse_id(browse_id, item_type);
        let inferred_type = item_type.unwrap_or_else(|| {
            let upper = normalized_id.to_ascii_uppercase();
            if upper.starts_with("UC") {
                "artist"
            } else if upper.starts_with("MPRE") || upper.starts_with("OLAK") {
                "album"
            } else {
                "playlist"
            }
        });
        let body = serde_json::json!({ "browseId": normalized_id });
        let response = self
            .call("browse", body, name, version, client_id, "")
            .await?;
        Ok(parse_browse_response(&response, browse_id, inferred_type))
    }

    async fn resolve(&self, c: &TrackCandidate) -> Result<Option<ResolvedStream>, ProviderError> {
        if c.source_kind != SourceKind::YouTube {
            return Ok(None);
        }
        if !self.breaker.allow().await {
            return Err(ProviderError::Unavailable("YouTube breaker open".into()));
        }
        let id = if c.provider_id.is_empty() {
            &c.id
        } else {
            &c.provider_id
        };
        if id.len() != 11
            || !id
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
        {
            crate::dev_log!("YouTube skipped non-video ID: {id}");
            return Ok(None);
        }
        let now_ms = now_unix_ms();
        let has_session = cookie_override().is_some();
        let po_token_available = po_token_override().is_some() || po_token_provider().is_some();
        let clients_to_try = if let Ok(health) = self.client_health.read() {
            if health.is_rate_limited(now_ms) {
                return Err(ProviderError::Unavailable(
                    "YouTube rate-limit cooldown active".into(),
                ));
            }
            ordered_clients(has_session, po_token_available, &health, now_ms)
        } else {
            PLAYER_CLIENTS.iter().collect()
        };
        let mut saw_bot_or_limit = false;
        let mut invalidated_visitor = false;
        let mut cookie_session_active = has_session;
        for spec in clients_to_try {
            // Match YouTubeInnertubeResolver.kt:825/906: once a cookie-backed client gets a clear
            // LOGIN_REQUIRED reject, skip remaining stale-cookie clients straight to anonymous ones.
            if !cookie_session_active && has_session && spec.supports_cookie {
                continue;
            }
            let (name, ver, client_id) = (spec.key, spec.version, spec.client_id);
            let v = match self
                .call("player", Value::Null, name, ver, client_id, id)
                .await
            {
                Ok(value) => value,
                Err(error) => {
                    let msg = error.to_string();
                    if msg.contains("429") {
                        if let Ok(mut health) = self.client_health.write() {
                            health.record_global_rate_limit(None, now_unix_ms());
                        }
                        self.breaker
                            .record_failure(c.video_id.as_deref().unwrap_or(id))
                            .await;
                        return Err(ProviderError::Unavailable(
                            "YouTube rate limited (429)".into(),
                        ));
                    }
                    if msg.contains("400") && msg.contains("FAILED_PRECONDITION") && !invalidated_visitor {
                        invalidated_visitor = true;
                        if let Ok(mut cache) = self.visitor_cache.write() {
                            cache.invalidate();
                        }
                    }
                    if msg.contains("401")
                        || msg.contains("403")
                        || is_bot_check_message(&msg)
                    {
                        saw_bot_or_limit = true;
                        if let Ok(mut health) = self.client_health.write() {
                            health.mark_failed(name, now_unix_ms());
                        }
                    }
                    crate::dev_log!(
                        "YouTube player client failed: video_id={id} client={name} error={msg}"
                    );
                    continue;
                }
            };
            let status = v["playabilityStatus"]["status"].as_str();
            let reason = v["playabilityStatus"]["reason"].as_str().unwrap_or("");
            let reason_lower = reason.to_ascii_lowercase();
            let is_bot_or_rate = is_bot_check_message(reason);
            let is_clear_login_reject = status == Some("LOGIN_REQUIRED")
                && !is_bot_or_rate
                && !reason_lower.contains("confirm your age")
                && !reason_lower.contains("age-restricted");
            let is_reload_unplayable = status == Some("UNPLAYABLE")
                && reason_lower.contains("needs to be reloaded");
            if is_clear_login_reject && cookie_session_active && spec.supports_cookie {
                saw_bot_or_limit = true;
                cookie_session_active = false;
                if let Ok(mut health) = self.client_health.write() {
                    health.mark_failed(name, now_unix_ms());
                }
            } else if status == Some("LOGIN_REQUIRED") || is_bot_or_rate || is_reload_unplayable {
                saw_bot_or_limit = true;
                if let Ok(mut health) = self.client_health.write() {
                    health.mark_failed(name, now_unix_ms());
                }
            }
            if status != Some("OK") {
                crate::dev_log!(
                    "YouTube player unplayable: video_id={id} client={name} status={status:?} reason={reason}"
                );
                continue;
            }
            let duration_sec = parse_json_u64(&v["videoDetails"]["lengthSeconds"])
                .filter(|&d| d > 0)
                .or_else(|| {
                    if c.duration_ms > 0 {
                        Some((c.duration_ms / 1000) as u64)
                    } else {
                        None
                    }
                });
            if let Some(fmts) = v["streamingData"]["adaptiveFormats"].as_array() {
                let mut candidates: Vec<&Value> = fmts
                    .iter()
                    .filter(|f| {
                        let Some(stream_url) = f["url"].as_str() else {
                            return false;
                        };
                        if !f["mimeType"].as_str().is_some_and(is_supported_audio_mime) {
                            return false;
                        }
                        let content_length = parse_json_u64(&f["contentLength"]).or_else(|| {
                            url::Url::parse(stream_url).ok().and_then(|u| {
                                u.query_pairs()
                                    .find(|(k, _)| k == "clen")
                                    .and_then(|(_, val)| val.parse::<u64>().ok())
                            })
                        });
                        if is_stub_content_length(duration_sec, content_length) {
                            crate::dev_log!(
                                "YouTube skipped stub format: video_id={id} client={name} dur={duration_sec:?} clen={content_length:?}"
                            );
                            return false;
                        }
                        true
                    })
                    .collect();
                candidates.sort_by_key(|f| std::cmp::Reverse(f["bitrate"].as_u64().unwrap_or(0)));
                for f in candidates.into_iter().take(4) {
                    let mime = f["mimeType"].as_str().unwrap_or("");
                    let codec = if mime.contains("opus") { "opus" } else { "aac" };
                    let stream_url = f["url"].as_str().unwrap();
                    let actual_client = client_tag_for_url(stream_url);
                    let stream = ResolvedStream {
                        candidate: c.clone(),
                        source_kind: SourceKind::YouTube,
                        quality: AudioQualityTier::Standard,
                        url: stream_url.into(),
                        mime_type: mime.into(),
                        codec: codec.into(),
                        bitrate: f["bitrate"].as_u64().unwrap_or(0) as u32,
                        duration_sec: (c.duration_ms > 0).then_some(c.duration_ms / 1000),
                        headers: media_headers(&actual_client),
                        ..Default::default()
                    };
                    let has_clen = url::Url::parse(&stream.url).ok().is_some_and(|u| {
                        u.query_pairs()
                            .any(|(k, v)| k == "clen" && v.parse::<u64>().is_ok())
                    });
                    let probe_result = if has_clen {
                        self.android_style_probe(&stream, &actual_client).await
                    } else {
                        self.prober.probe(&stream.url, &stream.headers).await
                    };
                    match probe_result {
                        Ok(()) => {
                            if let Ok(mut health) = self.client_health.write() {
                                health.mark_healthy(name);
                            }
                            self.breaker.record_success().await;
                            return Ok(Some(stream));
                        }
                        Err(error) => {
                            let msg = error.to_string();
                            if msg.contains("403") || msg.contains("429") {
                                saw_bot_or_limit = true;
                            }
                            crate::dev_log!(
                                "YouTube candidate refused: video_id={id} client={actual_client} error={error}"
                            );
                        }
                    }
                }
            }
        }
        match self.resolve_deciphered(c, id).await {
            Ok(Some(stream)) => {
                self.breaker.record_success().await;
                return Ok(Some(stream));
            }
            Ok(None) => {}
            Err(error) => crate::dev_log!(
                "YouTube decipher fallback unavailable: video_id={id} error={error}"
            ),
        }
        if saw_bot_or_limit {
            self.breaker
                .record_failure(c.video_id.as_deref().unwrap_or(id))
                .await;
        }
        Ok(None)
    }

    async fn get_radio_tracks(
        &self,
        video_id: &str,
        continuation: Option<&str>,
    ) -> Result<SearchPage, ProviderError> {
        let body = if let Some(tok) = continuation.filter(|t| !t.trim().is_empty()) {
            serde_json::json!({ "continuation": tok })
        } else {
            serde_json::json!({
                "videoId": video_id,
                "playlistId": format!("RDAMVM{video_id}"),
                "isAudioOnly": true,
            })
        };
        let json = self
            .call("next", body, "WEB_REMIX", "1.20260707.12.00", "67", "")
            .await?;
        let mut results = Vec::new();
        let mut seen = std::collections::HashSet::new();
        collect_radio_panel_items(&json, &mut results, &mut seen);
        let next_token = self::continuation_token(&json);
        Ok(SearchPage {
            results,
            top_match: None,
            continuation_token: next_token,
            spell_correction: None,
        })
    }
}

fn collect_radio_panel_items(
    value: &Value,
    out: &mut Vec<TrackCandidate>,
    seen: &mut std::collections::HashSet<String>,
) {
    match value {
        Value::Object(map) => {
            if let Some(renderer) = map.get("playlistPanelVideoRenderer") {
                if let Some(vid) = renderer["videoId"].as_str().map(str::trim) {
                    if !vid.is_empty() && seen.insert(vid.to_owned()) {
                        let title = renderer["title"]["runs"]
                            .as_array()
                            .and_then(|runs| runs.first())
                            .and_then(|r| r["text"].as_str())
                            .unwrap_or("Unknown")
                            .trim()
                            .to_owned();
                        let byline_runs = renderer["longBylineText"]["runs"]
                            .as_array()
                            .or_else(|| renderer["shortBylineText"]["runs"].as_array());
                        let mut artists = Vec::new();
                        let mut album = String::new();
                        let mut hit_dot = false;
                        if let Some(runs) = byline_runs {
                            for run in runs {
                                let text = run["text"].as_str().unwrap_or("").trim();
                                if text.is_empty() {
                                    continue;
                                }
                                if text == "•" || text == "·" {
                                    if !artists.is_empty() {
                                        hit_dot = true;
                                    }
                                    continue;
                                }
                                if text == "," || text == "&" {
                                    continue;
                                }
                                let browse_id = run["navigationEndpoint"]["browseEndpoint"]["browseId"]
                                    .as_str()
                                    .unwrap_or("");
                                if browse_id.starts_with("MPRE") || browse_id.starts_with("OLAK") {
                                    if album.is_empty() {
                                        album = text.to_owned();
                                    }
                                } else if !hit_dot {
                                    artists.push(text.to_owned());
                                }
                            }
                        }
                        let artist = if artists.is_empty() {
                            "Unknown Artist".to_owned()
                        } else {
                            artists.join(", ")
                        };
                        let duration_ms = renderer["lengthText"]["runs"]
                            .as_array()
                            .and_then(|runs| runs.first())
                            .and_then(|r| r["text"].as_str())
                            .map(parse_duration_ms)
                            .unwrap_or(0);
                        let thumbnail_url = renderer["thumbnail"]["thumbnails"]
                            .as_array()
                            .and_then(|t| t.last())
                            .and_then(|t| t["url"].as_str())
                            .map(ToOwned::to_owned);
                        out.push(TrackCandidate {
                            id: vid.to_owned(),
                            title,
                            artist,
                            album,
                            duration_ms,
                            source_kind: SourceKind::YouTube,
                            provider_id: vid.to_owned(),
                            video_id: Some(vid.to_owned()),
                            thumbnail_url,
                            views: 0,
                            recency_score: 0.0,
                            item_type: Some("song".into()),
                            artist_id: None,
                            album_id: None,
                            isrc: None,
                            ..Default::default()
                        });
                    }
                }
            }
            for child in map.values() {
                collect_radio_panel_items(child, out, seen);
            }
        }
        Value::Array(arr) => {
            for item in arr {
                collect_radio_panel_items(item, out, seen);
            }
        }
        _ => {}
    }
}

fn parse_subtitle_artist_views_and_type(subtitle: &str) -> (String, u64, &str) {
    let mut artist = String::new();
    let mut views = 0u64;
    let mut item_type = "song";
    for part in subtitle.split(['\u{2022}', '\u{00B7}', '|']).map(str::trim) {
        if part.is_empty() {
            continue;
        }
        let lower = part.to_ascii_lowercase();
        if lower == "video" {
            item_type = "video";
            continue;
        }
        if matches!(lower.as_str(), "song" | "artist" | "album" | "single" | "ep" | "playlist") {
            continue;
        }
        if lower.contains("view") || lower.contains("play") || lower.contains("listener") {
            let parsed_v = parse_views(part);
            if parsed_v > views {
                views = parsed_v;
            }
            continue;
        }
        if part.contains(':') && part.chars().all(|c| c.is_ascii_digit() || c == ':') {
            continue;
        }
        if artist.is_empty() {
            artist = part.to_owned();
        }
    }
    (artist, views, item_type)
}

fn parse_top_match(response: &Value) -> Option<TrackCandidate> {
    let contents = response["contents"]["tabbedSearchResultsRenderer"]["tabs"]
        .as_array()?
        .first()?["tabRenderer"]["content"]["sectionListRenderer"]["contents"]
        .as_array()?;
    for section in contents {
        let Some(card) = section.get("musicCardShelfRenderer") else {
            continue;
        };
        let title = join_runs_text(card.get("title")).unwrap_or_default();
        if title.is_empty() {
            continue;
        }
        let subtitle = join_runs_text(card.get("subtitle")).unwrap_or_default();
        let thumb = extract_item_thumbnail(card);

        let song_video_id = card["onTap"]["watchEndpoint"]["videoId"]
            .as_str()
            .or_else(|| card["title"]["runs"][0]["navigationEndpoint"]["watchEndpoint"]["videoId"].as_str())
            .or_else(|| {
                card["buttons"][0]["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]["videoId"]
                    .as_str()
            })
            .filter(|s| !s.is_empty())
            .map(str::to_owned);

        let browse_endpoint = card["onTap"]
            .get("browseEndpoint")
            .or_else(|| card["title"]["runs"][0]["navigationEndpoint"].get("browseEndpoint"));
        let browse_id = browse_endpoint
            .and_then(|b| b["browseId"].as_str())
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let page_type = browse_endpoint
            .and_then(|b| {
                b["browseEndpointContextSupportedConfigs"]["browseEndpointContextMusicConfig"]["pageType"]
                    .as_str()
            })
            .unwrap_or_default()
            .to_ascii_uppercase();

        let sub_lower = subtitle.to_ascii_lowercase();
        let is_explicit_song = sub_lower.starts_with("song")
            || sub_lower.contains("• song")
            || sub_lower.contains("song •");
        let is_explicit_video = sub_lower.starts_with("video")
            || sub_lower.contains("• video")
            || sub_lower.contains("video •");
        let (clean_artist, parsed_views, _) = parse_subtitle_artist_views_and_type(&subtitle);

        if song_video_id.is_some() || is_explicit_song || is_explicit_video {
            let final_id = song_video_id.or(browse_id).unwrap_or_default();
            if final_id.is_empty() {
                continue;
            }
            return Some(TrackCandidate {
                id: final_id.clone(),
                title,
                artist: if clean_artist.is_empty() {
                    "Song".into()
                } else {
                    clean_artist
                },
                source_kind: SourceKind::YouTube,
                provider_id: final_id.clone(),
                video_id: Some(final_id),
                thumbnail_url: thumb,
                views: parsed_views,
                item_type: Some(if is_explicit_video { "video" } else { "song" }.into()),
                ..Default::default()
            });
        }

        if let Some(bid) = browse_id {
            let upper = bid.to_ascii_uppercase();
            let is_artist = (upper.starts_with("UC") || upper.starts_with("FE"))
                && (page_type.contains("ARTIST") || sub_lower.contains("artist"));
            let is_album = (upper.starts_with("MPRE") || upper.starts_with("OLAK5UY_"))
                && (page_type.contains("ALBUM")
                    || sub_lower.contains("album")
                    || sub_lower.contains("single")
                    || sub_lower.contains("ep"));
            let is_playlist = upper.starts_with("VL") || upper.starts_with("PL");
            let entity_type = if is_artist {
                "artist"
            } else if is_album {
                "album"
            } else if is_playlist {
                "playlist"
            } else {
                "song"
            };
            let artist_name = if is_artist {
                if !clean_artist.is_empty() && !clean_artist.eq_ignore_ascii_case("artist") {
                    clean_artist
                } else {
                    title.clone()
                }
            } else {
                clean_artist
            };
            return Some(TrackCandidate {
                id: bid.clone(),
                title,
                artist: artist_name,
                source_kind: SourceKind::YouTube,
                provider_id: bid.clone(),
                video_id: if entity_type == "song" { Some(bid) } else { None },
                thumbnail_url: thumb,
                views: parsed_views,
                item_type: Some(entity_type.into()),
                ..Default::default()
            });
        }
    }
    None
}

fn parse_search_suggestions(response: &Value) -> crate::SearchSuggestionsData {
    let mut queries = Vec::new();
    let mut entities = Vec::new();
    let Some(contents) = response["contents"].as_array() else {
        return crate::SearchSuggestionsData::default();
    };
    for section in contents {
        let Some(items) = section["searchSuggestionsSectionRenderer"]["contents"].as_array() else {
            continue;
        };
        for item in items {
            if let Some(sr) = item.get("searchSuggestionRenderer") {
                let text = sr["navigationEndpoint"]["searchEndpoint"]["query"]
                    .as_str()
                    .map(str::to_owned)
                    .or_else(|| join_runs_text(sr.get("suggestion")));
                if let Some(q) = text.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()) {
                    if !queries.iter().any(|existing: &String| existing.eq_ignore_ascii_case(&q)) {
                        queries.push(q);
                    }
                }
                continue;
            }
            let Some(m) = item.get("musicResponsiveListItemRenderer") else {
                continue;
            };
            let Some(flex) = m["flexColumns"].as_array() else {
                continue;
            };
            let title = flex
                .first()
                .and_then(|c| join_runs_text(c["musicResponsiveListItemFlexColumnRenderer"].get("text")))
                .unwrap_or_else(|| "Unknown".into());
            let subtitle = flex
                .get(1)
                .and_then(|c| join_runs_text(c["musicResponsiveListItemFlexColumnRenderer"].get("text")))
                .unwrap_or_default();

            let thumb_renderer = &m["thumbnail"]["musicThumbnailRenderer"];
            let is_circle =
                thumb_renderer["thumbnailCrop"].as_str() == Some("MUSIC_THUMBNAIL_CROP_CIRCLE");
            let thumb = extract_item_thumbnail(m);

            let nav = &m["navigationEndpoint"];
            let browse_id = nav["browseEndpoint"]["browseId"].as_str();
            let page_type = nav["browseEndpoint"]["browseEndpointContextSupportedConfigs"]
                ["browseEndpointContextMusicConfig"]["pageType"]
                .as_str()
                .unwrap_or_default();
            let watch_vid = nav["watchEndpoint"]["videoId"].as_str();
            let play_vid = m["overlay"]["musicItemThumbnailOverlayRenderer"]["content"]
                ["musicPlayButtonRenderer"]["playNavigationEndpoint"]["watchEndpoint"]["videoId"]
                .as_str();

            let Some(resolved_id) = watch_vid.or(play_vid).or(browse_id).filter(|s| !s.is_empty()) else {
                continue;
            };
            let upper = resolved_id.to_ascii_uppercase();
            let (clean_artist, parsed_views, sub_type) =
                parse_subtitle_artist_views_and_type(&subtitle);
            let resolved_type = if is_circle
                || page_type == "MUSIC_PAGE_TYPE_ARTIST"
                || upper.starts_with("UC")
                || resolved_id.starts_with("FEmusic_artist")
            {
                "artist"
            } else if upper.starts_with("MPRE") || upper.starts_with("OLAK") {
                "album"
            } else if upper.starts_with("VL") || upper.starts_with("PL") {
                "playlist"
            } else {
                sub_type
            };

            entities.push(TrackCandidate {
                id: resolved_id.to_owned(),
                title,
                artist: clean_artist,
                source_kind: SourceKind::YouTube,
                provider_id: resolved_id.to_owned(),
                video_id: if resolved_type == "song" || resolved_type == "video" {
                    Some(resolved_id.to_owned())
                } else {
                    None
                },
                thumbnail_url: thumb,
                views: parsed_views,
                item_type: Some(resolved_type.into()),
                ..Default::default()
            });
        }
    }
    crate::SearchSuggestionsData { queries, entities }
}

fn parse_mood_and_genres(response: &Value) -> Vec<crate::MoodGenreSection> {
    let Some(section_list) = response["contents"]["singleColumnBrowseResultsRenderer"]["tabs"]
        .as_array()
        .and_then(|tabs| tabs.first())
        .and_then(|tab| tab["tabRenderer"]["content"]["sectionListRenderer"]["contents"].as_array())
    else {
        return Vec::new();
    };
    let mut parsed_sections = Vec::new();
    for section in section_list {
        let Some(grid) = section.get("gridRenderer") else {
            continue;
        };
        let section_title = join_runs_text(grid["header"]["gridHeaderRenderer"].get("title"))
            .unwrap_or_default();
        let Some(items_arr) = grid["items"].as_array() else {
            continue;
        };
        let mut items = Vec::new();
        for item in items_arr {
            let Some(btn) = item.get("musicNavigationButtonRenderer") else {
                continue;
            };
            let endpoint = btn
                .get("clickCommand")
                .and_then(|c| c.get("browseEndpoint"))
                .or_else(|| btn["navigationEndpoint"].get("browseEndpoint"));
            let Some(endpoint) = endpoint else {
                continue;
            };
            let Some(browse_id) = endpoint["browseId"].as_str().filter(|s| !s.is_empty()) else {
                continue;
            };
            let params = endpoint["params"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            let Some(label) = join_runs_text(btn.get("buttonText")).filter(|s| !s.is_empty()) else {
                continue;
            };
            let stripe_color = btn["solid"]["leftStripeColor"].as_u64().or_else(|| {
                btn["solid"]["leftStripeColor"]
                    .as_str()
                    .and_then(|s| s.parse::<u64>().ok())
            });
            let (curated_title, gradient_colors) = curate_mood_genre(&label, stripe_color);
            items.push(crate::MoodGenre {
                title: label,
                curated_title,
                browse_id: browse_id.to_owned(),
                params,
                stripe_color,
                gradient_colors,
                thumbnail_url: None,
            });
        }
        if !section_title.is_empty() && !items.is_empty() {
            parsed_sections.push(crate::MoodGenreSection {
                title: section_title,
                items,
            });
        }
    }

    // Drop shortcut duplicates and 'For you' matching MusicService.kt
    let mut filtered = Vec::new();
    for (idx, section) in parsed_sections.iter().enumerate() {
        if section.title.eq_ignore_ascii_case("For you") {
            continue;
        }
        let later: std::collections::HashSet<(&str, Option<&str>)> = parsed_sections[idx + 1..]
            .iter()
            .flat_map(|s| s.items.iter().map(|i| (i.browse_id.as_str(), i.params.as_deref())))
            .collect();
        let has_shortcut = section
            .items
            .iter()
            .any(|i| later.contains(&(i.browse_id.as_str(), i.params.as_deref())));
        if !has_shortcut {
            filtered.push(section.clone());
        }
    }
    filtered
}

fn curate_mood_genre(title: &str, stripe_color: Option<u64>) -> (String, [u32; 2]) {
    let lower = title.trim().to_ascii_lowercase();
    let rules: &[(&[&str], &str, [u32; 2])] = &[
        (&["chill", "relax", "calm", "unwind"], if lower.contains("chill") { "Chill & Relax" } else { "Relax & Unwind" }, [0xFF007A78, 0xFF00A896]),
        (&["sleep", "bedtime", "night"], "Night & Sleep", [0xFF1E1B4B, 0xFF312E81]),
        (&["workout", "fitness", "gym", "run"], "Workout & Gym", [0xFFE13300, 0xFFFF5722]),
        (&["focus", "study", "work", "reading"], "Focus & Study", [0xFF148A08, 0xFF059669]),
        (&["energ", "boost"], "Pure Energy", [0xFFD97706, 0xFFF59E0B]),
        (&["party", "dance", "club"], "Party & Dance", [0xFF8D67AB, 0xFFC026D3]),
        (&["romance", "love", "date"], "Love & Romance", [0xFFE8115B, 0xFFF43F5E]),
        (&["feel good", "happy", "joy"], "Feel Good", [0xFFF59B23, 0xFFFB923C]),
        (&["sad", "heartbreak", "melanchol"], "Sad & Melancholy", [0xFF506B7B, 0xFF334155]),
        (&["commute", "drive", "road"], "On The Road", [0xFF1E3264, 0xFF2563EB]),
        (&["hip-hop", "hip hop", "rap"], "Hip-Hop & Rap", [0xFFBA5D00, 0xFFD97706]),
        (&["electronic", "edm", "techno", "house"], "Electronic & EDM", [0xFF0066CC, 0xFF0284C7]),
        (&["r&b", "soul"], "R&B & Soul", [0xFF701A75, 0xFF831843]),
        (&["indie", "alternative", "alt"], "Indie & Alt", [0xFF4D7C0F, 0xFF15803D]),
        (&["jazz"], "Smooth Jazz", [0xFF78350F, 0xFF92400E]),
        (&["classical", "orchestr", "piano"], "Classical", [0xFF1E3A8A, 0xFF2563EB]),
        (&["bollywood", "desi", "hindi", "indian"], "Bollywood & Desi", [0xFFC2410C, 0xFFEA580C]),
        (&["punjabi", "bhangra"], "Punjabi Hits", [0xFFD97706, 0xFFF59E0B]),
        (&["devotional", "spiritual", "bhajan", "gospel"], "Spiritual & Divine", [0xFFEA580C, 0xFFF59E0B]),
        (&["gaming", "game"], "Gaming Beats", [0xFF059669, 0xFF10B981]),
        (&["metal"], "Heavy Metal", [0xFF27272A, 0xFF3F3F46]),
        (&["country", "folk", "acoustic"], "Country & Folk", [0xFFB45309, 0xFFD97706]),
        (&["latin", "reggaeton"], "Latin & Reggaeton", [0xFFDC2626, 0xFFEF4444]),
        (&["k-pop", "j-pop"], "K-Pop", [0xFF9D174D, 0xFFBE185D]),
        (&["blues"], "Soulful Blues", [0xFF1E3A8A, 0xFF0284C7]),
        (&["ambient", "atmosphere"], "Ambient & Space", [0xFF312E81, 0xFF4338CA]),
    ];
    for &(needles, curated, colors) in rules {
        if needles.iter().any(|n| lower.contains(n)) {
            return (curated.to_owned(), colors);
        }
    }
    if lower.contains("pop") && !lower.contains("k-pop") && !lower.contains("j-pop") {
        return ("Pop Hits".to_owned(), [0xFFE8115B, 0xFFD946EF]);
    }
    if lower.contains("rock") && !lower.contains("electronic") {
        return ("Rock Classics".to_owned(), [0xFF991B1B, 0xFFB91C1C]);
    }
    let clean_title = title
        .split_whitespace()
        .map(|w| {
            let mut chars = w.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let colors = if let Some(sc) = stripe_color {
        let base = sc as u32;
        let r = (((base >> 16) & 0xFF) as f32 * 0.8) as u32;
        let g = (((base >> 8) & 0xFF) as f32 * 0.8) as u32;
        let b = ((base & 0xFF) as f32 * 0.8) as u32;
        [base, (0xFF << 24) | (r << 16) | (g << 8) | b]
    } else {
        const PALETTES: &[[u32; 2]] = &[
            [0xFF007A78, 0xFF00A896],
            [0xFF8D67AB, 0xFFC026D3],
            [0xFFE8115B, 0xFFF43F5E],
            [0xFFBA5D00, 0xFFD97706],
            [0xFF1E3264, 0xFF2563EB],
            [0xFF148A08, 0xFF059669],
            [0xFFC2410C, 0xFFEA580C],
            [0xFF506B7B, 0xFF334155],
        ];
        let hash = title.bytes().fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(b as usize));
        PALETTES[hash % PALETTES.len()]
    };
    (clean_title, colors)
}

fn parse_home_page(response: &Value) -> crate::RemoteHomePage {
    let mut chips = Vec::new();
    let mut sections = Vec::new();

    let section_list = response["contents"]["singleColumnBrowseResultsRenderer"]["tabs"]
        .as_array()
        .and_then(|t| t.first())
        .and_then(|t| t["tabRenderer"]["content"].get("sectionListRenderer"))
        .or_else(|| response["contents"]["twoColumnBrowseResultsRenderer"]["secondaryContents"].get("sectionListRenderer"))
        .or_else(|| response["continuationContents"].get("sectionListContinuation"));

    if let Some(chip_arr) = section_list
        .and_then(|s| s["header"]["chipCloudRenderer"]["chips"].as_array())
    {
        for chip in chip_arr {
            let Some(cd) = chip.get("chipCloudChipRenderer") else {
                continue;
            };
            let Some(label) = join_runs_text(cd.get("text")).filter(|s| !s.is_empty()) else {
                continue;
            };
            let params = cd["navigationEndpoint"]["browseEndpoint"]["params"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned);
            chips.push(crate::HomeChip { title: label, params });
        }
    }

    let continuation_token = section_list
        .and_then(|s| s["continuations"].as_array())
        .and_then(|c| c.first())
        .and_then(|c| c["nextContinuationData"]["continuation"].as_str())
        .map(str::to_owned)
        .or_else(|| self::continuation_token(response));

    if let Some(contents) = section_list.and_then(|s| s["contents"].as_array()) {
        for (idx, item) in contents.iter().enumerate() {
            let shelf = item
                .get("musicCarouselShelfRenderer")
                .or_else(|| item.get("musicShelfRenderer"))
                .or_else(|| item.get("gridRenderer"));
            let Some(shelf) = shelf else {
                continue;
            };
            let header = shelf["header"]
                .get("musicCarouselShelfBasicHeaderRenderer")
                .or_else(|| shelf["header"].get("musicShelfHeaderRenderer"))
                .or_else(|| shelf["header"].get("gridHeaderRenderer"));
            let title = header
                .and_then(|h| join_runs_text(h.get("title")))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Recommended".to_owned());
            let subtitle = header
                .and_then(|h| join_runs_text(h.get("strapline")))
                .unwrap_or_default();
            let items_val = shelf.get("contents").or_else(|| shelf.get("items"));
            let Some(items_arr) = items_val else {
                continue;
            };
            let parsed_items = parse_search_candidates(items_arr);
            if !parsed_items.is_empty() {
                sections.push(crate::RemoteHomeSection {
                    id: format!("yt_home_{idx}"),
                    title,
                    subtitle,
                    items: parsed_items,
                });
            }
        }
    }

    crate::RemoteHomePage {
        chips,
        sections,
        continuation_token,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_parses_nested_ios_watch_endpoint() {
        let response = serde_json::json!({
            "contents": [{
                "videoCardRenderer": {
                    "accessibilityText": "Straight Up (Music Video) Karan Aujla - 3 minutes",
                    "onTap": { "innertubeCommand": { "watchEndpoint": { "videoId": "78iVnV4HU9Y" } } }
                }
            }]
        });
        let results = parse_search_candidates(&response);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].provider_id, "78iVnV4HU9Y");
        assert_eq!(results[0].title, "Straight Up (Music Video) Karan Aujla");
    }

    #[test]
    fn web_remix_shelf_title_songs_does_not_leak_onto_tracks() {
        let response = serde_json::json!({
            "contents": [{
                "musicShelfRenderer": {
                    "title": { "runs": [{ "text": "Songs" }] },
                    "contents": [{
                        "musicResponsiveListItemRenderer": {
                            "flexColumns": [
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Kangana Tera Ni" }] } } },
                                { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Song \u{2022} Abeer Arora \u{2022} 3:35 \u{2022} 12M plays" }] } } }
                            ],
                            "playlistItemData": { "videoId": "abc12345678" }
                        }
                    }]
                }
            }]
        });
        let results = parse_search_candidates(&response);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].title, "Kangana Tera Ni");
        assert_eq!(results[0].artist, "Abeer Arora");
        assert_eq!(results[0].duration_ms, 215_000);
        assert_eq!(results[0].views, 12_000_000);
        assert_eq!(results[0].item_type.as_deref(), Some("song"));
    }

    #[test]
    fn deep_probe_includes_mid_and_tail_for_large_streams() {
        assert_eq!(deep_probe_offsets(3_500_000), vec![1_048_576, 3_483_616]);
        assert_eq!(deep_probe_offsets(500_000), vec![0, 483_616]);
        assert_eq!(deep_probe_offsets(10_000), vec![0]);
    }

    #[test]
    fn search_extracts_real_artist_duration_views_and_topic_song_type() {
        let response = serde_json::json!({
            "contents": [{
                "videoRenderer": {
                    "videoId": "4NRXx6U8ABQ",
                    "title": { "runs": [{ "text": "Blinding Lights" }] },
                    "ownerText": { "runs": [{ "text": "The Weeknd - Topic" }] },
                    "lengthText": { "simpleText": "3:22" },
                    "viewCountText": { "simpleText": "1,234,567 views" }
                }
            }, {
                "videoRenderer": {
                    "videoId": "fHI8X4OXluQ",
                    "title": { "simpleText": "Blinding Lights (Official Video)" },
                    "shortBylineText": { "runs": [{ "text": "TheWeekndVEVO" }] },
                    "lengthText": { "simpleText": "4:23" },
                    "shortViewCountText": { "simpleText": "890M views" }
                }
            }]
        });
        let results = parse_search_candidates(&response);
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].artist, "The Weeknd - Topic");
        assert_eq!(results[0].duration_ms, 202_000);
        assert_eq!(results[0].views, 1_234_567);
        assert_eq!(results[0].item_type.as_deref(), Some("song"));
        assert_eq!(results[1].artist, "TheWeekndVEVO");
        assert_eq!(results[1].duration_ms, 263_000);
        assert_eq!(results[1].views, 890_000_000);
        assert_eq!(results[1].item_type.as_deref(), Some("video"));
    }

    #[test]
    fn search_parses_browse_entities_and_continuation_metadata() {
        let response = serde_json::json!({
            "contents": [{
                "musicResponsiveListItemRenderer": {
                    "flexColumns": [
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Album Name" }] } } },
                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Artist Name" }] } } }
                    ],
                    "navigationEndpoint": { "browseEndpoint": {
                        "browseId": "MPREb_album",
                        "browseEndpointContextSupportedConfigs": { "browseEndpointContextMusicConfig": { "pageType": "MUSIC_PAGE_TYPE_ALBUM" } }
                    } },
                    "thumbnail": { "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "https://example.com/album.jpg" }] } } }
                }
            }],
            "continuations": [{ "nextContinuationData": { "continuation": "next-page-token" } }],
            "didYouMeanRenderer": { "correctedQuery": { "simpleText": "Correct spelling" } }
        });
        let results = parse_search_candidates(&response);
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].item_type.as_deref(), Some("album"));
        assert_eq!(results[0].title, "Album Name");
        assert_eq!(results[0].artist, "Artist Name");
        assert_eq!(continuation_token(&response).as_deref(), Some("next-page-token"));
        assert_eq!(spell_correction(&response).as_deref(), Some("Correct spelling"));
    }

    #[test]
    fn browse_normalizes_playlist_and_parses_album_artist_playlist() {
        assert_eq!(
            normalize_browse_id("PL12345", Some("playlist")),
            "VLPL12345"
        );
        assert_eq!(
            normalize_browse_id("VLPL12345", Some("playlist")),
            "VLPL12345"
        );
        assert_eq!(
            normalize_browse_id("MPREb_test", Some("album")),
            "MPREb_test"
        );
        assert_eq!(
            normalize_browse_id("UC_artist", Some("artist")),
            "UC_artist"
        );

        let album_json = serde_json::json!({
            "header": {
                "musicDetailHeaderRenderer": {
                    "title": { "runs": [{ "text": "After Hours" }] },
                    "subtitle": { "runs": [{ "text": "Album \u{2022} The Weeknd \u{2022} 2020" }] },
                    "description": { "runs": [{ "text": "Fourth studio album." }] },
                    "thumbnail": { "croppedSquareThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "https://i.ytimg.com/vi/4NRXx6U8ABQ/hqdefault.jpg" }] } } }
                }
            },
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "contents": [{
                                        "musicShelfRenderer": {
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "playlistItemData": { "videoId": "4NRXx6U8ABQ" },
                                                    "flexColumns": [
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Blinding Lights" }] } } },
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "The Weeknd" }] } } }
                                                    ],
                                                    "fixedColumns": [
                                                        { "musicResponsiveListItemFixedColumnRenderer": { "text": { "runs": [{ "text": "3:20" }] } } }
                                                    ]
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let detail = parse_browse_response(&album_json, "MPREb_ah", "album");
        assert_eq!(detail.item_type, "album");
        assert_eq!(detail.title, "After Hours");
        assert_eq!(detail.description, "Fourth studio album.");
        assert_eq!(detail.tracks.len(), 1);
        assert_eq!(detail.tracks[0].title, "Blinding Lights");
        assert_eq!(detail.tracks[0].artist, "The Weeknd");
        assert_eq!(detail.tracks[0].album, "After Hours");
        assert_eq!(detail.tracks[0].duration_ms, 200_000);
        assert_eq!(detail.tracks[0].video_id.as_deref(), Some("4NRXx6U8ABQ"));
    }

    #[test]
    fn curates_mood_categories_and_parses_home_page() {
        let (title, colors) = curate_mood_genre("Workout & Fitness", None);
        assert_eq!(title, "Workout & Gym");
        assert_eq!(colors, [0xFFE13300, 0xFFFF5722]);

        let home_json = serde_json::json!({
            "contents": {
                "singleColumnBrowseResultsRenderer": {
                    "tabs": [{
                        "tabRenderer": {
                            "content": {
                                "sectionListRenderer": {
                                    "header": {
                                        "chipCloudRenderer": {
                                            "chips": [{
                                                "chipCloudChipRenderer": {
                                                    "text": { "runs": [{ "text": "Relax" }] },
                                                    "navigationEndpoint": { "browseEndpoint": { "params": "p_relax" } }
                                                }
                                            }]
                                        }
                                    },
                                    "contents": [{
                                        "musicCarouselShelfRenderer": {
                                            "header": {
                                                "musicCarouselShelfBasicHeaderRenderer": {
                                                    "title": { "runs": [{ "text": "Quick picks" }] },
                                                    "strapline": { "runs": [{ "text": "Start radio" }] }
                                                }
                                            },
                                            "contents": [{
                                                "musicResponsiveListItemRenderer": {
                                                    "flexColumns": [
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "Starboy" }] } } },
                                                        { "musicResponsiveListItemFlexColumnRenderer": { "text": { "runs": [{ "text": "The Weeknd" }] } } }
                                                    ],
                                                    "navigationEndpoint": { "watchEndpoint": { "videoId": "34Na4j8AVgA" } }
                                                }
                                            }]
                                        }
                                    }]
                                }
                            }
                        }
                    }]
                }
            }
        });
        let page = parse_home_page(&home_json);
        assert_eq!(page.chips.len(), 1);
        assert_eq!(page.chips[0].title, "Relax");
        assert_eq!(page.chips[0].params.as_deref(), Some("p_relax"));
        assert_eq!(page.sections.len(), 1);
        assert_eq!(page.sections[0].title, "Quick picks");
        assert_eq!(page.sections[0].items.len(), 1);
        assert_eq!(page.sections[0].items[0].title, "Starboy");
    }

    #[test]
    fn detects_bot_check_messages_case_insensitively() {
        assert!(is_bot_check_message("Sign in to confirm you're not a bot"));
        assert!(is_bot_check_message("Please complete reCAPTCHA"));
        assert!(is_bot_check_message("Human verification required"));
        assert!(is_bot_check_message("Unusual traffic from your computer"));
        assert!(is_bot_check_message("Are you a robot?"));
        assert!(!is_bot_check_message("Video unavailable"));
        assert!(!is_bot_check_message("   "));
    }

    #[test]
    fn rejects_stub_content_lengths_under_12_kbps() {
        assert!(is_stub_content_length(Some(250), Some(127_000)));
        assert!(!is_stub_content_length(Some(250), Some(250 * 1500)));
        assert!(!is_stub_content_length(Some(29), Some(10_000)));
        assert!(!is_stub_content_length(Some(250), Some(0)));
        assert!(!is_stub_content_length(None, Some(10_000)));
        assert!(!is_stub_content_length(Some(250), None));
    }

    #[test]
    fn visitor_data_cache_respects_positive_negative_ttl_and_country() {
        let mut cache = VisitorDataCache::default();
        assert_eq!(cache.get("US", 1_000), None);

        cache.store("US", Some("CgtTestVisitor".into()), 1_000);
        assert_eq!(
            cache.get("US", 1_000 + VISITOR_DATA_TTL_MS - 1),
            Some(Some("CgtTestVisitor".into()))
        );
        assert_eq!(cache.get("US", 1_000 + VISITOR_DATA_TTL_MS), None);
        assert_eq!(cache.get("IN", 2_000), None);

        cache.store("US", None, 5_000);
        assert_eq!(
            cache.get("US", 5_000 + VISITOR_DATA_NEGATIVE_TTL_MS - 1),
            Some(None)
        );
        assert_eq!(cache.get("US", 5_000 + VISITOR_DATA_NEGATIVE_TTL_MS), None);

        cache.store("US", Some("CgtFresh".into()), 10_000);
        cache.invalidate();
        assert_eq!(cache.get("US", 10_500), None);
    }

    #[test]
    fn recognizes_youtube_media_hosts() {
        assert!(is_youtube_media_host("https://rr1---sn-abc.googlevideo.com/videoplayback"));
        assert!(is_youtube_media_host("https://www.youtube.com/watch?v=4NRXx6U8ABQ"));
        assert!(is_youtube_media_host("https://youtu.be/4NRXx6U8ABQ"));
        assert!(!is_youtube_media_host("https://example.com/audio.m4a"));
        assert!(!is_youtube_media_host("not-a-url"));
    }

    #[test]
    fn ordered_clients_prioritizes_tiers_and_respects_cooldowns() {
        let mut health = ClientHealth::default();
        let anon_no_pot: Vec<&str> = ordered_clients(false, false, &health, 10_000)
            .into_iter()
            .map(|c| c.key)
            .collect();
        assert!(!anon_no_pot.contains(&"ANDROID_MUSIC"));
        assert_eq!(anon_no_pot[0], "VISIONOS");
        assert!(!anon_no_pot.contains(&"WEB_REMIX"));
        assert!(!anon_no_pot.contains(&"WEB"));

        health.mark_failed("VISIONOS", 10_000);
        health.mark_healthy("ANDROID_VR");
        let after_rotation: Vec<&str> = ordered_clients(false, false, &health, 11_000)
            .into_iter()
            .map(|c| c.key)
            .collect();
        assert_eq!(after_rotation[0], "ANDROID_VR");
        assert!(!after_rotation.contains(&"VISIONOS"));

        let signed_in: Vec<&str> = ordered_clients(true, true, &health, 11_000)
            .into_iter()
            .map(|c| c.key)
            .collect();
        assert_eq!(signed_in[0], "ANDROID_MUSIC");
        assert!(signed_in.contains(&"WEB_REMIX"));
        assert!(signed_in.contains(&"IOS"));

        health.record_global_rate_limit(Some(60), 1_000);
        assert!(health.is_rate_limited(60_999));
        assert!(!health.is_rate_limited(61_000));
    }

    #[test]
    fn enriches_player_payload_with_po_token_and_signature_timestamp() {
        let mut body = serde_json::json!({});
        enrich_player_payload(&mut body, Some("PoTok123"), Some(20123));
        assert_eq!(body["serviceIntegrityDimensions"]["poToken"], "PoTok123");
        assert_eq!(
            body["playbackContext"]["contentPlaybackContext"]["html5Preference"],
            "HTML5_PREF_WANTS"
        );
        assert_eq!(
            body["playbackContext"]["contentPlaybackContext"]["signatureTimestamp"],
            20123
        );
    }
}
