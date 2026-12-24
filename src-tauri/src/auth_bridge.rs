use std::{
    collections::HashMap,
    sync::{Arc, RwLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use tokio::sync::{oneshot, Mutex};

const CALLBACK_HOST: &str = "obsidian.auth.local";
const SPOTIFY_WINDOW: &str = "auth-spotify";
const MONOCHROME_WINDOW: &str = "auth-monochrome";
const POTOKEN_WINDOW: &str = "auth-potoken";
const YOUTUBE_LOGIN_WINDOW: &str = "auth-youtube-login";
const YOUTUBE_LOGIN_TIMEOUT_SECS: u64 = 180;
const YOUTUBE_MUSIC_ORIGIN: &str = "https://music.youtube.com";
const YOUTUBE_LOGIN_URL: &str =
    "https://accounts.google.com/ServiceLogin?ltmpl=music&service=youtube&continue=https%3A%2F%2Fmusic.youtube.com%2F";
const YOUTUBE_ACCOUNT_MENU_URL: &str =
    "https://music.youtube.com/youtubei/v1/account/account_menu?prettyPrint=false";
const YOUTUBE_WEB_REMIX_VERSION: &str = "1.20250310.01.00";

const SPOTIFY_DEFAULT_TTL_MS: u64 = 3_600_000;
const POTOKEN_TTL_MS: u64 = 15 * 60_000;
const POTOKEN_MAX_CACHE: usize = 64;
const HARVEST_TIMEOUT_SECS: u64 = 25;
const TURNSTILE_TIMEOUT_SECS: u64 = 90;

const SPOTIFY_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0.0.0 Safari/537.36";
const JNN_API_KEY: &str = "AIzaSyDyT5W0Jh49F30Pqqtyfdf7pDLFKLJoAnw";
const JNN_REQUEST_KEY: &str = "O43z0dpjhgX20SCx4KAo";
const JNN_CREATE_URL: &str = "https://www.youtube.com/api/jnn/v1/Create";
const JNN_GENERATE_IT_URL: &str = "https://www.youtube.com/api/jnn/v1/GenerateIT";
const BOTGUARD_MINT_TIMEOUT_SECS: u64 = 8;
const JNN_EXPIRY_SAFETY_MARGIN_MS: u64 = 10 * 60_000;
const BOTGUARD_USER_AGENT: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/141.0.0.0 Safari/537.36";

fn b64_val(b: u8) -> Option<u8> {
    match b {
        b'A'..=b'Z' => Some(b - b'A'),
        b'a'..=b'z' => Some(b - b'a' + 26),
        b'0'..=b'9' => Some(b - b'0' + 52),
        b'+' | b'-' => Some(62),
        b'/' | b'_' => Some(63),
        _ => None,
    }
}

pub(crate) fn decode_web_safe_base64(input: &str) -> Result<Vec<u8>, String> {
    let trimmed = input.trim().trim_end_matches('=');
    let mut out = Vec::with_capacity(trimmed.len() * 3 / 4);
    let mut buf = 0u32;
    let mut bits = 0u32;
    for b in trimmed.bytes() {
        let Some(val) = b64_val(b) else {
            return Err("Invalid base64 payload".to_owned());
        };
        buf = (buf << 6) | u32::from(val);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    Ok(out)
}

pub(crate) fn encode_web_safe_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = u32::from(*chunk.get(1).unwrap_or(&0));
        let b2 = u32::from(*chunk.get(2).unwrap_or(&0));
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub(crate) fn descramble_jnn_challenge(scrambled: &str) -> Result<String, String> {
    let bytes = decode_web_safe_base64(scrambled)?;
    let shifted: Vec<u8> = bytes.into_iter().map(|b| b.wrapping_add(97)).collect();
    String::from_utf8(shifted).map_err(|e| format!("Invalid UTF-8 in descrambled challenge: {e}"))
}

pub(crate) fn to_js_uint8_array(bytes: &[u8]) -> String {
    let mut out = String::from("new Uint8Array([");
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&b.to_string());
    }
    out.push_str("])");
    out
}

#[allow(dead_code)]
pub(crate) fn encode_po_token_bytes(comma_separated_u8: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    for part in comma_separated_u8.split(',') {
        let val = part
            .trim()
            .parse::<u8>()
            .map_err(|e| format!("Invalid PoToken byte value: {e}"))?;
        bytes.push(val);
    }
    Ok(encode_web_safe_base64(&bytes))
}

fn first_string_in_array(val: Option<&serde_json::Value>) -> Option<String> {
    val?.as_array()?
        .iter()
        .find_map(|v| v.as_str().filter(|s| !s.is_empty()).map(str::to_owned))
}

pub(crate) fn parse_jnn_challenge_payload(raw_body: &str) -> Result<String, String> {
    let root: serde_json::Value =
        serde_json::from_str(raw_body).map_err(|e| format!("Invalid BotGuard JNN JSON: {e}"))?;
    let root_arr = root
        .as_array()
        .ok_or_else(|| "BotGuard JNN response is not a JSON array".to_owned())?;
    let challenge_arr_owned: serde_json::Value;
    let challenge_arr = if let Some(scrambled) = root_arr.get(1).and_then(|v| v.as_str()) {
        let descrambled = descramble_jnn_challenge(scrambled)?;
        challenge_arr_owned = serde_json::from_str(&descrambled)
            .map_err(|e| format!("Invalid descrambled BotGuard challenge JSON: {e}"))?;
        challenge_arr_owned
            .as_array()
            .ok_or_else(|| "Descrambled BotGuard challenge is not an array".to_owned())?
    } else {
        root_arr
            .first()
            .and_then(|v| v.as_array())
            .ok_or_else(|| "BotGuard JNN Create returned an empty challenge payload".to_owned())?
    };

    let get_str = |idx: usize| -> &str {
        challenge_arr
            .get(idx)
            .and_then(|v| v.as_str())
            .unwrap_or("")
    };
    let normalized = serde_json::json!({
        "messageId": get_str(0),
        "interpreter": {
            "safeScript": first_string_in_array(challenge_arr.get(1)),
            "trustedUrl": first_string_in_array(challenge_arr.get(2)),
        },
        "interpreterHash": get_str(3),
        "program": get_str(4),
        "globalName": get_str(5),
        "experimentsBlob": get_str(7),
    });
    serde_json::to_string(&normalized)
        .map_err(|e| format!("Failed to serialize BotGuard JNN challenge: {e}"))
}

#[allow(dead_code)]
pub(crate) fn parse_jnn_integrity_token(raw_body: &str) -> Result<(String, u64), String> {
    let arr: serde_json::Value = serde_json::from_str(raw_body)
        .map_err(|e| format!("Invalid BotGuard GenerateIT JSON: {e}"))?;
    let token_b64 = arr
        .get(0)
        .and_then(|v| v.as_str())
        .ok_or_else(|| "Missing integrity token string".to_owned())?;
    let ttl_sec = arr
        .get(1)
        .and_then(|v| v.as_u64())
        .ok_or_else(|| "Missing integrity token TTL".to_owned())?;
    let bytes = decode_web_safe_base64(token_b64)?;
    Ok((to_js_uint8_array(&bytes), ttl_sec))
}

pub(crate) async fn jnn_post(
    client: &reqwest::Client,
    url: &str,
    json_array_body: &str,
) -> Result<String, String> {
    let resp = client
        .post(url)
        .header("User-Agent", BOTGUARD_USER_AGENT)
        .header("Accept", "application/json")
        .header("Content-Type", "application/json+protobuf")
        .header("x-goog-api-key", JNN_API_KEY)
        .header("x-user-agent", "grpc-web-javascript/0.1")
        .body(json_array_body.to_owned())
        .send()
        .await
        .map_err(|e| format!("BotGuard JNN request failed: {e}"))?;
    let status = resp.status();
    if !status.is_success() {
        return Err(format!("BotGuard JNN returned HTTP {status}"));
    }
    resp.text()
        .await
        .map_err(|e| format!("Failed to read BotGuard JNN response: {e}"))
}

#[allow(dead_code)]
pub(crate) async fn jnn_generate_it(
    client: &reqwest::Client,
    botguard_response: &str,
) -> Result<(String, u64), String> {
    let escaped = serde_json::to_string(botguard_response)
        .map_err(|e| format!("Failed to quote BotGuard response: {e}"))?;
    let body = format!(r#"["{JNN_REQUEST_KEY}", {escaped}]"#);
    let raw = jnn_post(client, JNN_GENERATE_IT_URL, &body).await?;
    parse_jnn_integrity_token(&raw)
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct YouTubeAccountInfo {
    pub name: String,
    pub email: String,
    pub avatar_url: String,
}

#[derive(Clone, Debug)]
pub struct YouTubeLoginCapture {
    pub cookie: String,
    pub visitor_data: Option<String>,
    pub auth_user: Option<String>,
    pub page_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedSpotifyToken {
    pub access_token: String,
    pub expires_at_ms: u64,
    pub client_id: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PoTokenEntry {
    pub token: String,
    pub visitor_data: String,
    pub minted_at_ms: u64,
}

/// Returns false when `exp` parses as an epoch-second timestamp that has already expired
/// (within a 30-second safety margin). Unknown/unparseable expiry strings are treated as valid.
pub fn is_monochrome_expiry_valid(exp: Option<&str>) -> bool {
    let Some(raw) = exp.map(str::trim).filter(|s| !s.is_empty()) else {
        return true;
    };
    let Ok(parsed) = raw.parse::<i64>() else {
        return true;
    };
    if parsed <= 0 {
        return true;
    }
    let exp_sec = if parsed > 10_000_000_000 {
        parsed / 1000
    } else {
        parsed
    };
    let now_sec = (now_ms() / 1000) as i64;
    exp_sec > now_sec + 30
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthBridgeStatus {
    pub spotify_sp_dc_set: bool,
    pub spotify_token_ready: bool,
    pub spotify_token_expires_at_ms: Option<u64>,
    pub spotify_client_token_ready: bool,
    pub monochrome_session_ready: bool,
    pub monochrome_session_expires: Option<String>,
    pub po_token_cached_count: usize,
    pub po_token_manual_set: bool,
    pub youtube_logged_in: bool,
    pub youtube_needs_relogin: bool,
    pub youtube_visitor_data_set: bool,
    pub youtube_auth_user: Option<String>,
    pub youtube_page_id: Option<String>,
    pub youtube_account_name: Option<String>,
    pub youtube_account_email: Option<String>,
    pub youtube_account_avatar_url: Option<String>,
}

#[derive(Clone, Default)]
pub struct AuthBridgeState {
    sp_dc: Arc<RwLock<Option<String>>>,
    spotify_access: Arc<RwLock<Option<CachedSpotifyToken>>>,
    spotify_client_token: Arc<RwLock<Option<(String, u64)>>>,
    spotify_pending: Arc<Mutex<Option<oneshot::Sender<Result<CachedSpotifyToken, String>>>>>,
    monochrome_expires: Arc<RwLock<Option<String>>>,
    youtube_cookie: Arc<RwLock<Option<String>>>,
    youtube_visitor_data: Arc<RwLock<Option<String>>>,
    youtube_auth_user: Arc<RwLock<Option<String>>>,
    youtube_page_id: Arc<RwLock<Option<String>>>,
    youtube_account_name: Arc<RwLock<Option<String>>>,
    youtube_account_email: Arc<RwLock<Option<String>>>,
    youtube_account_avatar_url: Arc<RwLock<Option<String>>>,
    youtube_needs_relogin: Arc<RwLock<bool>>,
    youtube_login_pending: Arc<Mutex<Option<oneshot::Sender<Result<YouTubeLoginCapture, String>>>>>,
    monochrome_pending: Arc<Mutex<Option<oneshot::Sender<Result<String, String>>>>>,
    po_token_cache: Arc<RwLock<HashMap<String, PoTokenEntry>>>,
    manual_po_token: Arc<RwLock<Option<String>>>,
    botguard_session: Arc<Mutex<Option<BotGuardSessionState>>>,
    botguard_ready_tx: Arc<Mutex<Option<oneshot::Sender<Result<(), String>>>>>,
    botguard_mints: Arc<Mutex<HashMap<String, oneshot::Sender<Result<String, String>>>>>,
    botguard_seq: Arc<std::sync::atomic::AtomicU64>,
}

struct BotGuardSessionState {
    visitor_data: String,
    session_po_token: String,
    expires_at_ms: u64,
    is_dead: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedAuthState {
    pub spotify_sp_dc: Option<String>,
    pub monochrome_session: Option<String>,
    pub monochrome_expires: Option<String>,
    pub manual_po_token: Option<String>,
    pub youtube_cookie: Option<String>,
    pub youtube_visitor_data: Option<String>,
    #[serde(default)]
    pub youtube_auth_user: Option<String>,
    #[serde(default)]
    pub youtube_page_id: Option<String>,
    #[serde(default)]
    pub youtube_account_name: Option<String>,
    #[serde(default)]
    pub youtube_account_email: Option<String>,
    #[serde(default)]
    pub youtube_account_avatar_url: Option<String>,
    #[serde(default)]
    pub youtube_needs_relogin: bool,
}

pub fn auth_state_path(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("auth_state.json")
}

pub fn load_persisted_auth(path: &std::path::Path) -> PersistedAuthState {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str::<PersistedAuthState>(&s).ok())
        .unwrap_or_default()
}

pub fn save_persisted_auth(path: &std::path::Path, state: &PersistedAuthState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let payload = serde_json::to_string_pretty(state).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, payload).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn clear_persisted_auth(path: &std::path::Path) {
    let _ = std::fs::remove_file(path);
}
impl AuthBridgeState {
    pub fn spotify_tokens(&self) -> (Option<String>, Option<String>) {
        let now = now_ms();
        let access = self
            .spotify_access
            .read()
            .ok()
            .and_then(|g| g.clone())
            .filter(|t| t.expires_at_ms > now)
            .map(|t| t.access_token);
        let client_token = self
            .spotify_client_token
            .read()
            .ok()
            .and_then(|g| g.clone())
            .filter(|(_, exp)| *exp > now)
            .map(|(tok, _)| tok);
        (access, client_token)
    }

    pub fn status(&self, monochrome_session_present: bool) -> AuthBridgeStatus {
        let now = now_ms();
        let sp_dc_set = self
            .sp_dc
            .read()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|s| !s.trim().is_empty());
        let spotify_token = self
            .spotify_access
            .read()
            .ok()
            .and_then(|g| g.clone())
            .filter(|t| t.expires_at_ms > now + 30_000);
        let client_ready = self
            .spotify_client_token
            .read()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|(_, exp)| exp > now + 30_000);
        let mono_exp = self.monochrome_expires.read().ok().and_then(|g| g.clone());
        let po_count = self
            .po_token_cache
            .read()
            .map(|m| m.values().filter(|v| now.saturating_sub(v.minted_at_ms) < POTOKEN_TTL_MS).count())
            .unwrap_or(0);
        let manual_po = self
            .manual_po_token
            .read()
            .ok()
            .and_then(|g| g.clone())
            .is_some_and(|s| !s.trim().is_empty());

        AuthBridgeStatus {
            youtube_logged_in: self.get_youtube_cookie().as_deref().is_some_and(has_youtube_apisid)
                && !self.is_youtube_needs_relogin(),
            youtube_needs_relogin: self.is_youtube_needs_relogin(),
            youtube_visitor_data_set: self.get_youtube_visitor_data().is_some(),
            youtube_auth_user: self.get_youtube_auth_user(),
            youtube_page_id: self.get_youtube_page_id(),
            youtube_account_name: self.youtube_account_name.read().ok().and_then(|g| g.clone()),
            youtube_account_email: self.youtube_account_email.read().ok().and_then(|g| g.clone()),
            youtube_account_avatar_url: self
                .youtube_account_avatar_url
                .read()
                .ok()
                .and_then(|g| g.clone()),
            spotify_sp_dc_set: sp_dc_set,
            spotify_token_ready: spotify_token.is_some(),
            spotify_token_expires_at_ms: spotify_token.map(|t| t.expires_at_ms),
            spotify_client_token_ready: client_ready,
            monochrome_session_ready: monochrome_session_present
                && is_monochrome_expiry_valid(mono_exp.as_deref()),
            monochrome_session_expires: mono_exp,
            po_token_cached_count: po_count,
            po_token_manual_set: manual_po,
        }
    }

    pub fn set_spotify_sp_dc(&self, sp_dc: Option<String>) {
        let cleaned = sp_dc.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        if let Ok(mut g) = self.sp_dc.write() {
            *g = cleaned;
        }
        if let Ok(mut g) = self.spotify_access.write() {
            *g = None;
        }
        if let Ok(mut g) = self.spotify_client_token.write() {
            *g = None;
        }
    }

    pub fn get_spotify_sp_dc(&self) -> Option<String> {
        self.sp_dc.read().ok().and_then(|g| g.clone())
    }

    pub fn get_cached_spotify_token(&self) -> Option<CachedSpotifyToken> {
        let now = now_ms();
        self.spotify_access
            .read()
            .ok()
            .and_then(|g| g.clone())
            .filter(|t| t.expires_at_ms > now + 30_000)
    }

    pub fn set_monochrome_expires(&self, expires: Option<String>) {
        if let Ok(mut g) = self.monochrome_expires.write() {
            *g = expires;
        }
    }

        pub fn set_manual_po_token(&self, token: Option<String>) {
        let cleaned = token.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty());
        if let Ok(mut g) = self.manual_po_token.write() {
            *g = cleaned.clone();
        }
        obsidian_providers::set_youtube_po_token(cleaned.or_else(|| self.active_po_token()));
    }

        pub fn export_persisted(&self, monochrome_session: Option<String>) -> PersistedAuthState {
        PersistedAuthState {
            spotify_sp_dc: self.get_spotify_sp_dc(),
            monochrome_session,
            monochrome_expires: self.monochrome_expires.read().ok().and_then(|g| g.clone()),
            manual_po_token: self.manual_po_token.read().ok().and_then(|g| g.clone()),
            youtube_cookie: self.get_youtube_cookie(),
            youtube_visitor_data: self.get_youtube_visitor_data(),
            youtube_auth_user: self.get_youtube_auth_user(),
            youtube_page_id: self.get_youtube_page_id(),
            youtube_account_name: self.youtube_account_name.read().ok().and_then(|g| g.clone()),
            youtube_account_email: self.youtube_account_email.read().ok().and_then(|g| g.clone()),
            youtube_account_avatar_url: self
                .youtube_account_avatar_url
                .read()
                .ok()
                .and_then(|g| g.clone()),
            youtube_needs_relogin: self.is_youtube_needs_relogin(),
        }
    }

    pub fn restore_persisted(&self, saved: &PersistedAuthState) {
        self.set_spotify_sp_dc(saved.spotify_sp_dc.clone());
        self.set_monochrome_expires(saved.monochrome_expires.clone());
        self.set_manual_po_token(saved.manual_po_token.clone());
        obsidian_providers::set_youtube_po_token(saved.manual_po_token.clone());
        let needs_relogin = saved.youtube_needs_relogin
            || saved
                .youtube_cookie
                .as_deref()
                .is_some_and(|c| !c.trim().is_empty() && !has_youtube_apisid(c));
        self.set_youtube_session_full(
            saved.youtube_cookie.clone(),
            saved.youtube_visitor_data.clone(),
            saved.youtube_auth_user.clone(),
            saved.youtube_page_id.clone(),
            saved.youtube_account_name.clone(),
            saved.youtube_account_email.clone(),
            saved.youtube_account_avatar_url.clone(),
            needs_relogin,
        );
    }

    pub fn active_po_token(&self) -> Option<String> {
        if let Some(manual) = self.manual_po_token.read().ok().and_then(|g| g.clone()) {
            return Some(manual);
        }
        let now = now_ms();
        self.po_token_cache
            .read()
            .ok()
            .and_then(|cache| {
                cache
                    .values()
                    .filter(|v| now.saturating_sub(v.minted_at_ms) < POTOKEN_TTL_MS)
                    .max_by_key(|v| v.minted_at_ms)
                    .map(|v| v.token.clone())
            })
    }
    pub fn clear_all(&self) {
        self.set_spotify_sp_dc(None);
        self.set_monochrome_expires(None);
        self.set_manual_po_token(None);
        if let Ok(mut g) = self.po_token_cache.write() {
            g.clear();
        }
        obsidian_providers::set_youtube_po_token(None);
        self.clear_youtube_session();
    }

    pub fn clear_youtube_session(&self) {
        self.set_youtube_session_full(None, None, None, None, None, None, None, false);
    }

    /// Clears any cached YouTube/Google WebView2 session cookies and closes the login window.
    /// Runs off the main UI thread so WebView2's synchronous cookie APIs cannot deadlock Tauri.
    pub fn clear_youtube_webview_data(app: &AppHandle) {
        let app_handle = app.clone();
        std::thread::spawn(move || {
            if let Some(w) = app_handle.get_webview_window(YOUTUBE_LOGIN_WINDOW) {
                let _ = w.clear_all_browsing_data();
                let _ = w.close();
            }
            const TARGET_ORIGINS: &[&str] = &[
                "https://music.youtube.com/",
                "https://www.youtube.com/",
                "https://youtube.com/",
                "https://accounts.google.com/",
                "https://google.com/",
            ];
            for (label, w) in app_handle.webview_windows() {
                if label == YOUTUBE_LOGIN_WINDOW {
                    continue;
                }
                for origin in TARGET_ORIGINS {
                    if let Ok(url) = origin.parse::<tauri::Url>() {
                        if let Ok(cookies) = w.cookies_for_url(url) {
                            for cookie in cookies {
                                let _ = w.delete_cookie(cookie);
                            }
                        }
                    }
                }
            }
        });
    }

    pub fn set_youtube_needs_relogin(&self, expired: bool) {
        if let Ok(mut g) = self.youtube_needs_relogin.write() {
            *g = expired;
        }
        if expired {
            obsidian_providers::set_youtube_cookie(None);
            obsidian_providers::set_youtube_auth_user(None);
            obsidian_providers::set_youtube_page_id(None);
        } else {
            obsidian_providers::set_youtube_cookie(self.get_youtube_cookie());
            obsidian_providers::set_youtube_auth_user(self.get_youtube_auth_user());
            obsidian_providers::set_youtube_page_id(self.get_youtube_page_id());
        }
    }

    pub fn is_youtube_needs_relogin(&self) -> bool {
        self.youtube_needs_relogin.read().ok().map(|g| *g).unwrap_or(false)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn set_youtube_session_full(
        &self,
        cookie: Option<String>,
        visitor_data: Option<String>,
        auth_user: Option<String>,
        page_id: Option<String>,
        account_name: Option<String>,
        account_email: Option<String>,
        account_avatar_url: Option<String>,
        needs_relogin: bool,
    ) {
        let clean = |opt: Option<String>| {
            opt.map(|v| v.trim().to_owned())
                .filter(|v| !v.is_empty() && v != "null")
        };
        let cleaned_cookie = cookie.map(|c| c.trim().to_owned()).filter(|c| !c.is_empty());
        let cleaned_visitor = clean(visitor_data);
        let cleaned_auth_user = clean(auth_user);
        let cleaned_page_id = clean(page_id);
        let cleaned_name = clean(account_name);
        let cleaned_email = clean(account_email);
        let cleaned_avatar = clean(account_avatar_url);

        if let Ok(mut g) = self.youtube_cookie.write() {
            *g = cleaned_cookie.clone();
        }
        if let Ok(mut g) = self.youtube_visitor_data.write() {
            *g = cleaned_visitor.clone();
        }
        if let Ok(mut g) = self.youtube_auth_user.write() {
            *g = cleaned_auth_user.clone();
        }
        if let Ok(mut g) = self.youtube_page_id.write() {
            *g = cleaned_page_id.clone();
        }
        if let Ok(mut g) = self.youtube_account_name.write() {
            *g = cleaned_name;
        }
        if let Ok(mut g) = self.youtube_account_email.write() {
            *g = cleaned_email;
        }
        if let Ok(mut g) = self.youtube_account_avatar_url.write() {
            *g = cleaned_avatar;
        }
        if let Ok(mut g) = self.youtube_needs_relogin.write() {
            *g = needs_relogin;
        }

        if needs_relogin {
            obsidian_providers::set_youtube_cookie(None);
            obsidian_providers::set_youtube_auth_user(None);
            obsidian_providers::set_youtube_page_id(None);
        } else {
            obsidian_providers::set_youtube_cookie(cleaned_cookie);
            obsidian_providers::set_youtube_auth_user(cleaned_auth_user);
            obsidian_providers::set_youtube_page_id(cleaned_page_id);
        }
        obsidian_providers::set_youtube_visitor_data(cleaned_visitor);
    }

    #[allow(dead_code)]
    pub fn set_youtube_session(&self, cookie: Option<String>, visitor_data: Option<String>) {
        self.set_youtube_session_full(
            cookie,
            visitor_data,
            self.get_youtube_auth_user(),
            self.get_youtube_page_id(),
            self.youtube_account_name.read().ok().and_then(|g| g.clone()),
            self.youtube_account_email.read().ok().and_then(|g| g.clone()),
            self.youtube_account_avatar_url.read().ok().and_then(|g| g.clone()),
            false,
        );
    }

    pub fn get_youtube_cookie(&self) -> Option<String> {
        self.youtube_cookie.read().ok().and_then(|g| g.clone())
    }

    pub fn get_youtube_visitor_data(&self) -> Option<String> {
        self.youtube_visitor_data.read().ok().and_then(|g| g.clone())
    }

    pub fn get_youtube_auth_user(&self) -> Option<String> {
        self.youtube_auth_user.read().ok().and_then(|g| g.clone())
    }

    pub fn get_youtube_page_id(&self) -> Option<String> {
        self.youtube_page_id.read().ok().and_then(|g| g.clone())
    }

    /// Re-queries YouTube Music `account/account_menu` with the stored cookie and SAPISIDHASH
    /// (mirrors Android `UserAccountManager.refreshAccountDetails()`).
    pub async fn refresh_youtube_account(&self) -> Result<bool, String> {
        let Some(cookie) = self.get_youtube_cookie() else {
            return Ok(false);
        };
        if !has_youtube_apisid(&cookie) {
            self.set_youtube_needs_relogin(true);
            return Err("Cookie missing SAPISID auth token; please sign in again".to_owned());
        }
        let auth_user = self.get_youtube_auth_user();
        let page_id = self.get_youtube_page_id();
        let visitor_data = self.get_youtube_visitor_data();

        match fetch_youtube_account_menu(
            &cookie,
            auth_user.as_deref(),
            page_id.as_deref(),
            visitor_data.as_deref(),
        )
        .await
        {
            AccountMenuResult::Ok(info) => {
                self.set_youtube_session_full(
                    Some(cookie),
                    visitor_data,
                    auth_user,
                    page_id,
                    Some(info.name),
                    Some(info.email),
                    Some(info.avatar_url),
                    false,
                );
                Ok(true)
            }
            AccountMenuResult::SignedOut => {
                self.set_youtube_needs_relogin(true);
                Ok(false)
            }
            AccountMenuResult::NetworkError(e) => Err(e),
        }
    }

    /// Opens an isolated WebView2 window for Google / YouTube Music sign-in (mirrors Android
    /// `YouTubeLoginDialog.kt`). Captures cookie + `ytcfg` (`LOGGED_IN`, `VISITOR_DATA`,
    /// `SESSION_INDEX`, `DELEGATED_SESSION_ID`), then queries `account/account_menu` to populate
    /// name, email/handle, and avatar URL.
    pub async fn login_youtube_music(&self, app: &AppHandle) -> Result<YouTubeLoginCapture, String> {
        if let Some(existing) = app.get_webview_window(YOUTUBE_LOGIN_WINDOW) {
            let _ = existing.close();
        }
        let (tx, rx) = oneshot::channel();
        {
            let mut slot = self.youtube_login_pending.lock().await;
            *slot = Some(tx);
        }

        let probe_script = r#"
(function() {
  if (window.__obsidianYtLoginInstalled) return;
  window.__obsidianYtLoginInstalled = true;
  var sent = false;
  var check = function() {
    try {
      if (sent || location.hostname !== 'music.youtube.com') return;
      var cookie = document.cookie || '';
      if (!/(?:^|;\s*)(?:__Secure-3PAPISID|__Secure-1PAPISID|SAPISID)=/.test(cookie)) return;
      if (!window.ytcfg || typeof window.ytcfg.get !== 'function') return;
      var loggedIn = !!window.ytcfg.get('LOGGED_IN');
      if (!loggedIn) return;
      var get = function(k) {
        var v = window.ytcfg.get(k);
        return (v === undefined || v === null || v === '') ? '' : String(v);
      };
      sent = true;
      var u = 'https://obsidian.auth.local/youtube-login' +
        '?cookie=' + encodeURIComponent(cookie) +
        '&visitor=' + encodeURIComponent(get('VISITOR_DATA')) +
        '&authUser=' + encodeURIComponent(get('SESSION_INDEX')) +
        '&pageId=' + encodeURIComponent(get('DELEGATED_SESSION_ID'));
      location.href = u;
    } catch (_) {}
  };
  setInterval(check, 1200);
})();
"#;

        let url: tauri::Url = YOUTUBE_LOGIN_URL
            .parse()
            .map_err(|e| format!("Invalid YouTube login URL: {e}"))?;
        let pending = Arc::clone(&self.youtube_login_pending);

        WebviewWindowBuilder::new(app, YOUTUBE_LOGIN_WINDOW, WebviewUrl::External(url))
            .title("Sign in to YouTube Music")
            .inner_size(480.0, 680.0)
            .incognito(true)
            .initialization_script(probe_script)
            .on_navigation(move |nav_url| {
                if nav_url.host_str() == Some(CALLBACK_HOST)
                    && nav_url.path() == "/youtube-login"
                {
                    let mut cookie = None;
                    let mut visitor = None;
                    let mut auth_user = None;
                    let mut page_id = None;
                    for (k, v) in nav_url.query_pairs() {
                        let owned = v.into_owned();
                        if owned.is_empty() || owned == "null" {
                            continue;
                        }
                        match k.as_ref() {
                            "cookie" => cookie = Some(owned),
                            "visitor" => visitor = Some(owned),
                            "authUser" => auth_user = Some(owned),
                            "pageId" => page_id = Some(owned),
                            _ => {}
                        }
                    }
                    if let Some(c) = cookie.filter(|c| has_youtube_apisid(c)) {
                        let capture = YouTubeLoginCapture {
                            cookie: c,
                            visitor_data: visitor,
                            auth_user,
                            page_id,
                        };
                        if let Ok(mut guard) = pending.try_lock() {
                            if let Some(sender) = guard.take() {
                                let _ = sender.send(Ok(capture));
                            }
                        }
                    }
                    return false;
                }
                true
            })
            .build()
            .map_err(|e| format!("Failed to open YouTube login WebView2: {e}"))?;

        let result = tokio::time::timeout(Duration::from_secs(YOUTUBE_LOGIN_TIMEOUT_SECS), rx).await;
        // Read full native WebView2 cookie jar (including HttpOnly SID/SSID/HSID/__Secure-*PSID cookies)
        // BEFORE closing the login window, matching Android CookieManager.getCookie().
        let native_cookie_header = app.get_webview_window(YOUTUBE_LOGIN_WINDOW).and_then(|w| {
            let music_url: tauri::Url = format!("{YOUTUBE_MUSIC_ORIGIN}/").parse().ok()?;
            let cookies = w.cookies_for_url(music_url).ok()?;
            if cookies.is_empty() {
                return None;
            }
            let joined = cookies
                .iter()
                .map(|c| format!("{}={}", c.name(), c.value()))
                .collect::<Vec<_>>()
                .join("; ");
            (!joined.is_empty()).then_some(joined)
        });
        if let Some(w) = app.get_webview_window(YOUTUBE_LOGIN_WINDOW) {
            let _ = w.close();
        }
        let mut capture = match result {
            Ok(Ok(Ok(cap))) => cap,
            Ok(Ok(Err(e))) => return Err(e),
            Ok(Err(_)) => return Err("YouTube login bridge channel closed".to_owned()),
            Err(_) => {
                let _ = self.youtube_login_pending.lock().await.take();
                return Err("YouTube login timed out (you can also paste a music.youtube.com Cookie header)".to_owned());
            }
        };
        if let Some(native) = native_cookie_header.as_deref() {
            capture.cookie = merge_cookie_headers(native, &capture.cookie);
        }

        // Fetch account profile (name, email/handle, avatarUrl) via SAPISIDHASH-signed account_menu
        let (name, email, avatar) = match fetch_youtube_account_menu(
            &capture.cookie,
            capture.auth_user.as_deref(),
            capture.page_id.as_deref(),
            capture.visitor_data.as_deref(),
        )
        .await
        {
            AccountMenuResult::Ok(info) => (info.name, info.email, info.avatar_url),
            _ => ("YouTube User".to_owned(), String::new(), String::new()),
        };

        self.set_youtube_session_full(
            Some(capture.cookie.clone()),
            capture.visitor_data.clone(),
            capture.auth_user.clone(),
            capture.page_id.clone(),
            Some(name),
            Some(email),
            Some(avatar),
            false,
        );

        Ok(capture)
    }

    pub async fn harvest_spotify_token(&self, app: &AppHandle) -> Result<CachedSpotifyToken, String> {
        if let Some(hit) = self.get_cached_spotify_token() {
            return Ok(hit);
        }
        let sp_dc = self
            .get_spotify_sp_dc()
            .ok_or_else(|| "Spotify sp_dc cookie is not configured".to_owned())?;

        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.spotify_pending.lock().await;
            *pending = Some(tx);
        }

        if let Some(existing) = app.get_webview_window(SPOTIFY_WINDOW) {
            let _ = existing.close();
        }

        let escaped_cookie = serde_json::to_string(&sp_dc).map_err(|e| e.to_string())?;
        let init_script = format!(
            r#"(function () {{
  if (window.__obsidianSpotifyAuthHook) return;
  window.__obsidianSpotifyAuthHook = true;
  var cookieVal = {escaped_cookie};
  try {{
    if (location.hostname.indexOf("spotify.com") !== -1 && cookieVal) {{
      document.cookie = "sp_dc=" + cookieVal + "; Domain=.spotify.com; Path=/; Secure";
    }}
  }} catch (e) {{}}
  var report = function (body) {{
    try {{
      var obj = JSON.parse(body);
      if (obj && obj.accessToken && !obj.isAnonymous) {{
        location.href = "https://{CALLBACK_HOST}/spotify?payload=" + encodeURIComponent(body);
      }}
    }} catch (e) {{}}
  }};
  var isToken = function (u) {{
    try {{ return String(u).indexOf("/api/token") !== -1; }} catch (e) {{ return false; }}
  }};
  var origFetch = window.fetch;
  if (origFetch) {{
    window.fetch = function (input) {{
      var url = (input && input.url) ? input.url : input;
      var resPromise = origFetch.apply(this, arguments);
      if (isToken(url)) {{
        resPromise.then(function (r) {{ r.clone().text().then(report).catch(function () {{}}); }}).catch(function () {{}});
      }}
      return resPromise;
    }};
  }}
  var origOpen = XMLHttpRequest.prototype.open;
  XMLHttpRequest.prototype.open = function (_m, u) {{ this.__obsUrl = u; return origOpen.apply(this, arguments); }};
  var origSend = XMLHttpRequest.prototype.send;
  XMLHttpRequest.prototype.send = function () {{
    var xhr = this;
    try {{
      xhr.addEventListener("load", function () {{
        if (isToken(xhr.__obsUrl)) {{ try {{ report(xhr.responseText); }} catch (e) {{}} }}
      }});
    }} catch (e) {{}}
    return origSend.apply(this, arguments);
  }};
}})();"#
        );

        let state_cb = self.clone();
        let target_url: url::Url = "https://open.spotify.com/"
            .parse()
            .map_err(|e| format!("Invalid Spotify URL: {e}"))?;

        let _win = WebviewWindowBuilder::new(app, SPOTIFY_WINDOW, WebviewUrl::External(target_url))
            .title("Spotify Auth Bridge")
            .inner_size(800.0, 600.0)
            .visible(false)
            .skip_taskbar(true)
            .user_agent(SPOTIFY_UA)
            .initialization_script(&init_script)
            .on_navigation(move |nav_url| {
                if nav_url.host_str() == Some(CALLBACK_HOST) && nav_url.path() == "/spotify" {
                    if let Some((_, payload)) = nav_url.query_pairs().find(|(k, _)| k == "payload") {
                        if let Ok(parsed) = parse_spotify_payload(&payload) {
                            let st = state_cb.clone();
                            tauri::async_runtime::spawn(async move {
                                if let Ok(mut g) = st.spotify_access.write() {
                                    *g = Some(parsed.clone());
                                }
                                if let Some(tx) = st.spotify_pending.lock().await.take() {
                                    let _ = tx.send(Ok(parsed));
                                }
                            });
                        }
                    }
                    return false;
                }
                true
            })
            .build()
            .map_err(|e| format!("Failed to create Spotify WebView2 auth bridge: {e}"))?;

        let result = tokio::time::timeout(Duration::from_secs(HARVEST_TIMEOUT_SECS), rx).await;
        if let Some(w) = app.get_webview_window(SPOTIFY_WINDOW) {
            let _ = w.close();
        }
        match result {
            Ok(Ok(Ok(tok))) => Ok(tok),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) => Err("Spotify auth bridge channel closed".to_owned()),
            Err(_) => {
                let _ = self.spotify_pending.lock().await.take();
                Err("Spotify token harvest timed out".to_owned())
            }
        }
    }

    pub async fn mint_spotify_client_token(&self) -> Result<String, String> {
        let now = now_ms();
        if let Ok(g) = self.spotify_client_token.read() {
            if let Some((tok, exp)) = g.as_ref() {
                if *exp > now + 30_000 {
                    return Ok(tok.clone());
                }
            }
        }
        let access = self
            .get_cached_spotify_token()
            .ok_or_else(|| "Harvest Spotify access token first".to_owned())?;
        let client_id = access
            .client_id
            .ok_or_else(|| "Spotify access token payload did not include clientId".to_owned())?;

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|e| e.to_string())?;

        let body = serde_json::json!({
            "client_data": {
                "client_version": "1.2.48.405.gf2c48e6f",
                "client_id": client_id,
                "js_sdk_data": {
                    "device_brand": "unknown",
                    "device_model": "unknown",
                    "os": "windows",
                    "os_version": "11",
                    "device_id": format!("obsidian-{now}"),
                    "device_type": "computer"
                }
            }
        });

        let resp: serde_json::Value = client
            .post("https://clienttoken.spotify.com/v1/clienttoken")
            .header("Accept", "application/json")
            .header("User-Agent", SPOTIFY_UA)
            .json(&body)
            .send()
            .await
            .map_err(|e| format!("Spotify clienttoken request failed: {e}"))?
            .error_for_status()
            .map_err(|e| format!("Spotify clienttoken HTTP error: {e}"))?
            .json()
            .await
            .map_err(|e| format!("Spotify clienttoken JSON error: {e}"))?;

        if resp["response_type"].as_str() != Some("RESPONSE_GRANTED_TOKEN_RESPONSE") {
            return Err("Spotify clienttoken request was rejected".to_owned());
        }
        let token = resp["granted_token"]["token"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(|| "Missing granted_token.token".to_owned())?
            .to_owned();
        let ttl_secs = resp["granted_token"]["expires_after_seconds"]
            .as_u64()
            .unwrap_or(3_600);
        if let Ok(mut g) = self.spotify_client_token.write() {
            *g = Some((token.clone(), now + ttl_secs.saturating_mul(1_000)));
        }
        Ok(token)
    }

    pub async fn solve_monochrome_turnstile(
        &self,
        app: &AppHandle,
        interactive: bool,
    ) -> Result<String, String> {
        let (tx, rx) = oneshot::channel();
        {
            let mut pending = self.monochrome_pending.lock().await;
            *pending = Some(tx);
        }

        if let Some(existing) = app.get_webview_window(MONOCHROME_WINDOW) {
            let _ = existing.close();
        }
        let state_cb = self.clone();
        let challenge_url: url::Url = format!("https://{}/challenge", "monochrome.st")
            .parse()
            .map_err(|e| format!("Invalid Monochrome challenge URL: {e}"))?;
        let bridge_js = format!(
            r#"(function () {{
  if (window.top !== window.self) return;
  if (location.hostname !== "monochrome.st") return;
  if (window.__obsidianMonoBridge) return;
  window.__obsidianMonoBridge = true;
  var sent = false;
  var callbackBase = "https://{CALLBACK_HOST}/turnstile?";
  try {{
    console.log("[MonochromeBridge] init", location.href);
  }} catch (_) {{}}
  function deliver(query) {{
    if (sent) return;
    sent = true;
    location.href = callbackBase + query;
  }}
  function deliverToken(tok, source) {{
    if (!tok) return false;
    var s = String(tok).trim();
    if (s.length < 20) return false;
    try {{ console.log("[MonochromeBridge] token via", source, "len=" + s.length); }} catch (_) {{}}
    deliver("token=" + encodeURIComponent(s));
    return true;
  }}
  window.addEventListener("message", function (e) {{
    try {{
      var data = e.data;
      if (!data || data.type !== "monochrome-challenge") return;
      console.log("[MonochromeBridge] msg", data.state, data.token ? "(token)" : "");
      if (data.state === "done" && data.token) {{
        deliverToken(data.token, "postMessage");
      }} else if (data.state === "error") {{
        deliver("error=" + encodeURIComponent(String(data.message || "Verification failed, please try again.")));
      }}
    }} catch (_) {{}}
  }}, true);
  var poll = setInterval(function () {{
    if (sent) {{ clearInterval(poll); return; }}
    try {{
      if (window.turnstile && typeof window.turnstile.getResponse === "function") {{
        var tr = window.turnstile.getResponse();
        if (deliverToken(tr, "turnstile.getResponse")) {{
          clearInterval(poll);
          return;
        }}
      }}
    }} catch (_) {{}}
    try {{
      var el = document.querySelector('input[name="cf-turnstile-response"], textarea[name="cf-turnstile-response"]');
      if (el && el.value && deliverToken(el.value, "cf-turnstile-response")) {{
        clearInterval(poll);
        return;
      }}
    }} catch (_) {{}}
  }}, 250);
}})();"#
        );

        let _win = WebviewWindowBuilder::new(
            app,
            MONOCHROME_WINDOW,
            WebviewUrl::External(challenge_url),
        )
        .initialization_script(&bridge_js)
        .title("Monochrome Verification")
        .inner_size(480.0, 320.0)
        .visible(interactive)
        .skip_taskbar(!interactive)
        .on_navigation(move |nav_url| {
            if nav_url.host_str() == Some(CALLBACK_HOST) && nav_url.path() == "/turnstile" {
                let token_opt = nav_url
                    .query_pairs()
                    .find(|(k, _)| k == "token")
                    .map(|(_, v)| v.into_owned());
                let error_opt = nav_url
                    .query_pairs()
                    .find(|(k, _)| k == "error")
                    .map(|(_, v)| v.into_owned());
                let st = state_cb.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(tx) = st.monochrome_pending.lock().await.take() {
                        if let Some(tok) = token_opt {
                            let _ = tx.send(Ok(tok));
                        } else {
                            let _ = tx.send(Err(error_opt.unwrap_or_else(|| {
                                "Verification failed, please try again.".to_owned()
                            })));
                        }
                    }
                });
                return false;
            }
            true
        })
        .build()
        .map_err(|e| format!("Failed to open Monochrome Turnstile WebView2 window: {e}"))?;

        let result = tokio::time::timeout(Duration::from_secs(TURNSTILE_TIMEOUT_SECS), rx).await;
        if let Some(w) = app.get_webview_window(MONOCHROME_WINDOW) {
            let _ = w.close();
        }
        match result {
            Ok(Ok(Ok(tok))) => Ok(tok),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) => Err("Turnstile bridge channel closed".to_owned()),
            Err(_) => {
                let _ = self.monochrome_pending.lock().await.take();
                Err("Monochrome Turnstile verification timed out".to_owned())
            }
        }
    }

    async fn ensure_warm_botguard_session(
        &self,
        app: &AppHandle,
        visitor: &str,
    ) -> Result<(String, bool), String> {
        let now = now_ms();
        {
            let guard = self.botguard_session.lock().await;
            if let Some(session) = guard.as_ref() {
                if is_botguard_session_reusable(session, visitor, now)
                    && app.get_webview_window(POTOKEN_WINDOW).is_some()
                {
                    return Ok((session.session_po_token.clone(), false));
                }
            }
        }

        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(12))
            .build()
            .map_err(|e| e.to_string())?;
        let jnn_body = jnn_post(&client, JNN_CREATE_URL, &format!(r#"["{JNN_REQUEST_KEY}"]"#)).await?;
        let jnn_challenge_json = parse_jnn_challenge_payload(&jnn_body)?;

        let (ready_tx, ready_rx) = oneshot::channel();
        {
            let mut slot = self.botguard_ready_tx.lock().await;
            *slot = Some(ready_tx);
        }

        if let Some(existing) = app.get_webview_window(POTOKEN_WINDOW) {
            let _ = existing.close();
        }

        let harness_html = botguard_harness_html(&jnn_challenge_json);
        let init_script = format!(
            "document.open();document.write({});document.close();",
            serde_json::to_string(&harness_html).map_err(|e| e.to_string())?
        );

        let state_cb = self.clone();
        let app_cb = app.clone();
        let target_url: url::Url = "https://www.youtube.com/"
            .parse()
            .map_err(|e| format!("Invalid YouTube URL: {e}"))?;

        let win = WebviewWindowBuilder::new(app, POTOKEN_WINDOW, WebviewUrl::External(target_url))
            .title("BotGuard PoToken Bridge")
            .inner_size(640.0, 480.0)
            .visible(false)
            .skip_taskbar(true)
            .initialization_script(&init_script)
            .on_navigation(move |nav_url| {
                if nav_url.host_str() != Some(CALLBACK_HOST) {
                    return true;
                }
                let path = nav_url.path();
                if path == "/botguard/snapshot" {
                    let response_str = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "data")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    let st = state_cb.clone();
                    let app_inner = app_cb.clone();
                    let http = client.clone();
                    tauri::async_runtime::spawn(async move {
                        match jnn_generate_it(&http, &response_str).await {
                            Ok((u8_literal, ttl_sec)) => {
                                let safe_ttl_ms = (ttl_sec.saturating_mul(1000))
                                    .saturating_sub(JNN_EXPIRY_SAFETY_MARGIN_MS)
                                    .max(60_000);
                                if let Some(guard) = st.botguard_session.lock().await.as_mut() {
                                    guard.expires_at_ms = now_ms().saturating_add(safe_ttl_ms);
                                }
                                let eval_js = format!(
                                    r#"(function(){{try{{var tokenBytes={u8_literal};obsidianBuildMinter(window.__obsSignalOutput,tokenBytes).then(function(){{location.href="https://{CALLBACK_HOST}/botguard/ready";}}).catch(function(err){{location.href="https://{CALLBACK_HOST}/botguard/init-err?msg="+encodeURIComponent(String(err));}});}}catch(e){{location.href="https://{CALLBACK_HOST}/botguard/init-err?msg="+encodeURIComponent(String(e));}}}})();"#
                                );
                                if let Some(w) = app_inner.get_webview_window(POTOKEN_WINDOW) {
                                    let _ = w.eval(&eval_js);
                                }
                            }
                            Err(err) => {
                                if let Some(tx) = st.botguard_ready_tx.lock().await.take() {
                                    let _ = tx.send(Err(err));
                                }
                            }
                        }
                    });
                    return false;
                }
                if path == "/botguard/ready" {
                    let st = state_cb.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(tx) = st.botguard_ready_tx.lock().await.take() {
                            let _ = tx.send(Ok(()));
                        }
                    });
                    return false;
                }
                if path == "/botguard/init-err" {
                    let msg = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "msg")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_else(|| "BotGuard init error".to_owned());
                    let st = state_cb.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(s) = st.botguard_session.lock().await.as_mut() {
                            s.is_dead = true;
                        }
                        if let Some(tx) = st.botguard_ready_tx.lock().await.take() {
                            let _ = tx.send(Err(msg));
                        }
                    });
                    return false;
                }
                if path == "/botguard/mint-ok" {
                    let key = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "key")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    let raw = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "data")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    let st = state_cb.clone();
                    tauri::async_runtime::spawn(async move {
                        let res = encode_po_token_bytes(&raw);
                        if let Some(tx) = st.botguard_mints.lock().await.remove(&key) {
                            let _ = tx.send(res);
                        }
                    });
                    return false;
                }
                if path == "/botguard/mint-err" {
                    let key = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "key")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_default();
                    let msg = nav_url
                        .query_pairs()
                        .find(|(k, _)| k == "msg")
                        .map(|(_, v)| v.into_owned())
                        .unwrap_or_else(|| "BotGuard mint error".to_owned());
                    let st = state_cb.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(tx) = st.botguard_mints.lock().await.remove(&key) {
                            let _ = tx.send(Err(msg));
                        }
                    });
                    return false;
                }
                true
            })
            .build()
            .map_err(|e| format!("Failed to create PoToken WebView2 auth bridge: {e}"))?;

        {
            let mut guard = self.botguard_session.lock().await;
            *guard = Some(BotGuardSessionState {
                visitor_data: visitor.to_owned(),
                session_po_token: String::new(),
                expires_at_ms: now_ms().saturating_add(POTOKEN_TTL_MS),
                is_dead: false,
            });
        }

        match tokio::time::timeout(Duration::from_secs(HARVEST_TIMEOUT_SECS), ready_rx).await {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => {
                let _ = win.close();
                if let Some(s) = self.botguard_session.lock().await.as_mut() {
                    s.is_dead = true;
                }
                return Err(e);
            }
            Ok(Err(_)) => {
                let _ = win.close();
                return Err("BotGuard init channel closed".to_owned());
            }
            Err(_) => {
                let _ = self.botguard_ready_tx.lock().await.take();
                let _ = win.close();
                if let Some(s) = self.botguard_session.lock().await.as_mut() {
                    s.is_dead = true;
                }
                return Err("BotGuard session init timed out".to_owned());
            }
        }

        let session_pot = match self.mint_token_on_warm_window(app, visitor).await {
            Ok(tok) => tok,
            Err(e) => {
                let _ = win.close();
                if let Some(s) = self.botguard_session.lock().await.as_mut() {
                    s.is_dead = true;
                }
                return Err(e);
            }
        };
        if let Some(s) = self.botguard_session.lock().await.as_mut() {
            s.session_po_token = session_pot.clone();
        }
        Ok((session_pot, true))
    }

    async fn mint_token_on_warm_window(
        &self,
        app: &AppHandle,
        identifier: &str,
    ) -> Result<String, String> {
        let win = app
            .get_webview_window(POTOKEN_WINDOW)
            .ok_or_else(|| "BotGuard session window is not open".to_owned())?;
        let req_key = self
            .botguard_seq
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed)
            .to_string();
        let (tx, rx) = oneshot::channel();
        self.botguard_mints
            .lock()
            .await
            .insert(req_key.clone(), tx);
        let u8_id = to_js_uint8_array(identifier.as_bytes());
        let eval_js = format!(
            r#"(function(){{var key="{req_key}";try{{obsidianMintToken({u8_id}).then(function(u8){{location.href="https://{CALLBACK_HOST}/botguard/mint-ok?key="+encodeURIComponent(key)+"&data="+encodeURIComponent(u8.join(","));}}).catch(function(err){{location.href="https://{CALLBACK_HOST}/botguard/mint-err?key="+encodeURIComponent(key)+"&msg="+encodeURIComponent(String(err));}});}}catch(e){{location.href="https://{CALLBACK_HOST}/botguard/mint-err?key="+encodeURIComponent(key)+"&msg="+encodeURIComponent(String(e));}}}})();"#
        );
        win.eval(&eval_js)
            .map_err(|e| format!("Failed to evaluate BotGuard minter JS: {e}"))?;
        match tokio::time::timeout(Duration::from_secs(BOTGUARD_MINT_TIMEOUT_SECS), rx).await {
            Ok(Ok(Ok(tok))) => Ok(tok),
            Ok(Ok(Err(e))) => Err(e),
            Ok(Err(_)) => Err("BotGuard mint channel closed".to_owned()),
            Err(_) => {
                self.botguard_mints.lock().await.remove(&req_key);
                if let Some(s) = self.botguard_session.lock().await.as_mut() {
                    s.is_dead = true;
                }
                Err("BotGuard mint timed out".to_owned())
            }
        }
    }

    pub async fn mint_po_token_pair(
        &self,
        app: &AppHandle,
        video_id: &str,
        visitor_data: &str,
    ) -> Result<obsidian_providers::PoTokenPair, String> {
        let visitor = visitor_data.trim();
        if visitor.is_empty() {
            return Err("Missing visitorData for PoToken mint".to_owned());
        }
        let target_id = if video_id.trim().is_empty() {
            visitor
        } else {
            video_id.trim()
        };
        if let Some(manual) = self.manual_po_token.read().ok().and_then(|g| g.clone()) {
            return Ok(obsidian_providers::PoTokenPair {
                visitor_data: visitor.to_owned(),
                session_po_token: manual.clone(),
                content_po_token: manual,
            });
        }
        let cache_key = format!("{visitor}|{target_id}");
        let now = now_ms();
        if let Ok(cache) = self.po_token_cache.read() {
            if let Some(hit) = cache.get(&cache_key) {
                if now.saturating_sub(hit.minted_at_ms) < POTOKEN_TTL_MS {
                    return Ok(obsidian_providers::PoTokenPair {
                        visitor_data: visitor.to_owned(),
                        session_po_token: hit.token.clone(),
                        content_po_token: hit.token.clone(),
                    });
                }
            }
        }

        let (session_pot, recreated) = self.ensure_warm_botguard_session(app, visitor).await?;
        let content_pot = if target_id == visitor {
            session_pot.clone()
        } else {
            match self.mint_token_on_warm_window(app, target_id).await {
                Ok(tok) => tok,
                Err(_) if !recreated => {
                    if let Some(s) = self.botguard_session.lock().await.as_mut() {
                        s.is_dead = true;
                    }
                    let (new_session_pot, _) =
                        self.ensure_warm_botguard_session(app, visitor).await?;
                    if target_id == visitor {
                        new_session_pot
                    } else {
                        self.mint_token_on_warm_window(app, target_id).await?
                    }
                }
                Err(e) => return Err(e),
            }
        };

        if let Ok(mut cache) = self.po_token_cache.write() {
            if cache.len() >= POTOKEN_MAX_CACHE {
                cache.clear();
            }
            cache.insert(
                cache_key,
                PoTokenEntry {
                    token: content_pot.clone(),
                    visitor_data: visitor.to_owned(),
                    minted_at_ms: now_ms(),
                },
            );
        }
        obsidian_providers::set_youtube_po_token(Some(session_pot.clone()));
        Ok(obsidian_providers::PoTokenPair {
            visitor_data: visitor.to_owned(),
            session_po_token: session_pot,
            content_po_token: content_pot,
        })
    }

    pub async fn mint_po_token(
        &self,
        app: &AppHandle,
        visitor_data: &str,
    ) -> Result<String, String> {
        let pair = self
            .mint_po_token_pair(app, visitor_data, visitor_data)
            .await?;
        Ok(pair.session_po_token)
    }
}

pub struct DesktopPoTokenProvider {
    app: AppHandle,
    auth: AuthBridgeState,
}

impl DesktopPoTokenProvider {
    pub fn new(app: AppHandle, auth: AuthBridgeState) -> Self {
        Self { app, auth }
    }
}

impl obsidian_providers::PoTokenProvider for DesktopPoTokenProvider {
    fn get_po_token<'a>(
        &'a self,
        video_id: &'a str,
        visitor_data: &'a str,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Option<obsidian_providers::PoTokenPair>> + Send + 'a>,
    > {
        Box::pin(async move {
            self.auth
                .mint_po_token_pair(&self.app, video_id, visitor_data)
                .await
                .ok()
        })
    }
}

fn is_botguard_session_reusable(
    session: &BotGuardSessionState,
    visitor: &str,
    now_ms: u64,
) -> bool {
    !session.is_dead
        && !session.session_po_token.is_empty()
        && session.visitor_data == visitor
        && now_ms < session.expires_at_ms
}

fn botguard_harness_html(challenge_json: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><script>
var __obsMinterFn = null;
var __obsChallenge = {challenge_json};

function obsidianInitBotGuard(challenge) {{
  var code = challenge && challenge.interpreter && challenge.interpreter.safeScript;
  if (!code) {{
    return Promise.reject(new Error("Missing BotGuard VM interpreter script"));
  }}
  new Function(code)();
  var vm = window[challenge.globalName];
  if (!vm || typeof vm.a !== "function") {{
    return Promise.reject(new Error("BotGuard VM entry not found"));
  }}
  var signalOutput = [];
  return new Promise(function(resolve, reject) {{
    var snapshotFn = null;
    try {{
      vm.a(challenge.program, function(asyncSnapshot) {{
        snapshotFn = asyncSnapshot;
      }}, true, undefined, function() {{}}, [[], []]);
    }} catch (e) {{
      reject(e);
      return;
    }}
    var ticks = 0;
    var timer = setInterval(function() {{
      if (snapshotFn) {{
        clearInterval(timer);
        try {{
          snapshotFn(function(response) {{
            resolve({{ signalOutput: signalOutput, botguardResponse: response }});
          }}, [undefined, undefined, signalOutput, undefined]);
        }} catch (err) {{
          reject(err);
        }}
      }} else if (++ticks > 8000) {{
        clearInterval(timer);
        reject(new Error("Timed out waiting for BotGuard snapshot callback"));
      }}
    }}, 1);
  }});
}}

async function obsidianBuildMinter(signalOutput, integrityBytes) {{
  var factory = signalOutput && signalOutput[0];
  if (typeof factory !== "function") {{
    throw new Error("Missing PoToken minter factory");
  }}
  var res = factory(integrityBytes);
  var minter = (res && typeof res.then === "function") ? await res : res;
  if (typeof minter !== "function") {{
    throw new Error("Invalid PoToken minter callback");
  }}
  __obsMinterFn = minter;
}}

async function obsidianMintToken(identifierBytes) {{
  if (typeof __obsMinterFn !== "function") {{
    throw new Error("PoToken minter is not initialized");
  }}
  var out = __obsMinterFn(identifierBytes);
  var bytes = (out && typeof out.then === "function") ? await out : out;
  if (!(bytes instanceof Uint8Array)) {{
    throw new Error("PoToken minter returned non-Uint8Array");
  }}
  return bytes;
}}

window.addEventListener("DOMContentLoaded", function() {{
  try {{
    obsidianInitBotGuard(__obsChallenge).then(function(res) {{
      window.__obsSignalOutput = res.signalOutput;
      location.href = "https://{CALLBACK_HOST}/botguard/snapshot?data=" + encodeURIComponent(String(res.botguardResponse));
    }}).catch(function(err) {{
      location.href = "https://{CALLBACK_HOST}/botguard/init-err?msg=" + encodeURIComponent(String(err));
    }});
  }} catch (e) {{
    location.href = "https://{CALLBACK_HOST}/botguard/init-err?msg=" + encodeURIComponent(String(e));
  }}
}});
</script></head><body></body></html>"#
    )
}

fn parse_spotify_payload(payload: &str) -> Result<CachedSpotifyToken, String> {
    let root: serde_json::Value =
        serde_json::from_str(payload).map_err(|e| format!("Invalid Spotify payload JSON: {e}"))?;
    if root["isAnonymous"].as_bool().unwrap_or(false) {
        return Err("Spotify returned an anonymous token".to_owned());
    }
    let access_token = root["accessToken"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .ok_or_else(|| "Missing accessToken".to_owned())?
        .to_owned();
    let now = now_ms();
    let expires_at_ms = root["accessTokenExpirationTimestampMs"]
        .as_u64()
        .filter(|&ts| ts > now)
        .unwrap_or(now + SPOTIFY_DEFAULT_TTL_MS);
    let client_id = root["clientId"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Ok(CachedSpotifyToken {
        access_token,
        expires_at_ms,
        client_id,
    })
}


pub enum AccountMenuResult {
    Ok(YouTubeAccountInfo),
    SignedOut,
    NetworkError(String),
}

/// Calls YouTube Music `account/account_menu` signed with `SAPISIDHASH` (mirrors Android
/// `YouTubeLoginDialog.kt:fetchAndSaveAccount` and `UserAccountManager.kt:refreshAccountDetails`).
pub async fn fetch_youtube_account_menu(
    cookie: &str,
    auth_user: Option<&str>,
    page_id: Option<&str>,
    visitor_data: Option<&str>,
) -> AccountMenuResult {
    let client = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(20))
        .build()
    {
        Ok(c) => c,
        Err(e) => return AccountMenuResult::NetworkError(e.to_string()),
    };

    let mut client_obj = serde_json::json!({
        "clientName": "WEB_REMIX",
        "clientVersion": YOUTUBE_WEB_REMIX_VERSION,
        "hl": "en",
        "gl": "US"
    });
    if let Some(v) = visitor_data.map(str::trim).filter(|s| !s.is_empty() && *s != "null") {
        client_obj["visitorData"] = serde_json::Value::String(v.to_owned());
    }
    let body = serde_json::json!({
        "context": {
            "client": client_obj,
            "user": { "lockedSafetyMode": false },
            "request": { "useSsl": true }
        }
    });

    let mut req = client
        .post(YOUTUBE_ACCOUNT_MENU_URL)
        .header("User-Agent", SPOTIFY_UA)
        .header("X-Origin", YOUTUBE_MUSIC_ORIGIN)
        .header("Origin", YOUTUBE_MUSIC_ORIGIN)
        .header("Referer", format!("{YOUTUBE_MUSIC_ORIGIN}/"))
        .header("X-YouTube-Client-Name", "67")
        .header("X-YouTube-Client-Version", YOUTUBE_WEB_REMIX_VERSION)
        .header("Cookie", cookie)
        .json(&body);

    if let Some(sapisid) = obsidian_providers::extract_youtube_sapisid(cookie) {
        req = req.header(
            "Authorization",
            obsidian_providers::generate_youtube_sapisid_hash(&sapisid, YOUTUBE_MUSIC_ORIGIN),
        );
    }
    if let Some(u) = auth_user.map(str::trim).filter(|s| !s.is_empty() && *s != "null") {
        req = req.header("X-Goog-AuthUser", u);
    }
    if let Some(p) = page_id.map(str::trim).filter(|s| !s.is_empty() && *s != "null") {
        req = req.header("X-Goog-PageId", p);
    }
    if let Some(v) = visitor_data.map(str::trim).filter(|s| !s.is_empty() && *s != "null") {
        req = req.header("X-Goog-Visitor-Id", v);
    }

    let resp = match req.send().await {
        Ok(r) => r,
        Err(e) => return AccountMenuResult::NetworkError(format!("account_menu request failed: {e}")),
    };
    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return AccountMenuResult::SignedOut;
    }
    let text = match resp.text().await {
        Ok(t) => t,
        Err(e) => return AccountMenuResult::NetworkError(format!("account_menu body error: {e}")),
    };
    if status.is_success() && !text.trim().is_empty() {
        if let Some(info) = parse_account_menu_json(&text) {
            return AccountMenuResult::Ok(info);
        }
        // HTTP 200 JSON without activeAccountHeaderRenderer means the server treated the session as signed out.
        if serde_json::from_str::<serde_json::Value>(&text).is_ok() {
            return AccountMenuResult::SignedOut;
        }
    }
    AccountMenuResult::NetworkError(format!("account_menu returned HTTP {status}"))
}

/// Merges two `Cookie` headers, preferring values from `primary` (e.g. native WebView2 jar with
/// HttpOnly cookies) and appending any keys only present in `fallback` (e.g. `document.cookie`).
pub fn merge_cookie_headers(primary: &str, fallback: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for source in [primary, fallback] {
        for part in source.split(';') {
            let trimmed = part.trim();
            if let Some((k, v)) = trimmed.split_once('=') {
                let key = k.trim();
                let val = v.trim();
                if !key.is_empty() && !val.is_empty() && seen.insert(key.to_owned()) {
                    out.push(format!("{key}={val}"));
                }
            }
        }
    }
    out.join("; ")
}

pub fn has_youtube_apisid(cookie: &str) -> bool {
    extract_youtube_sapisid(cookie).is_some()
}

pub fn extract_youtube_sapisid(cookie: &str) -> Option<String> {
    obsidian_providers::extract_youtube_sapisid(cookie)
}

/// Parses YouTube Music `account_menu` JSON for `activeAccountHeaderRenderer` (mirrors Android
/// `UserAccountManager.parseAccountMenuJson`).
pub fn parse_account_menu_json(json_str: &str) -> Option<YouTubeAccountInfo> {
    if json_str.trim().is_empty() {
        return None;
    }
    let root: serde_json::Value = serde_json::from_str(json_str).ok()?;
    let header = find_active_account_header(&root)?;
    let name = extract_runs_text(header.get("accountName"));
    if name.is_empty() {
        return None;
    }
    let mut email = extract_runs_text(header.get("email"));
    if email.is_empty() {
        email = header
            .get("email")
            .and_then(|v| v.get("simpleText"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
    }
    if email.is_empty() {
        email = extract_runs_text(header.get("channelHandle"));
    }
    if email.is_empty() {
        email = header
            .get("channelHandle")
            .and_then(|v| v.get("simpleText"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_owned();
    }
    let avatar_url = extract_account_thumbnail(header.get("accountPhoto"));
    Some(YouTubeAccountInfo {
        name,
        email,
        avatar_url,
    })
}

fn find_active_account_header(val: &serde_json::Value) -> Option<&serde_json::Value> {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(found) = map.get("activeAccountHeaderRenderer") {
                return Some(found);
            }
            for child in map.values() {
                if let Some(found) = find_active_account_header(child) {
                    return Some(found);
                }
            }
            None
        }
        serde_json::Value::Array(arr) => {
            for item in arr {
                if let Some(found) = find_active_account_header(item) {
                    return Some(found);
                }
            }
            None
        }
        _ => None,
    }
}

fn extract_runs_text(obj: Option<&serde_json::Value>) -> String {
    let Some(obj) = obj else {
        return String::new();
    };
    if let Some(runs) = obj.get("runs").and_then(|v| v.as_array()) {
        let mut out = String::new();
        for run in runs {
            if let Some(t) = run.get("text").and_then(|v| v.as_str()) {
                out.push_str(t);
            }
        }
        let trimmed = out.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    obj.get("simpleText")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_owned()
}

fn extract_account_thumbnail(account_photo: Option<&serde_json::Value>) -> String {
    let Some(thumbs) = account_photo
        .and_then(|v| v.get("thumbnails"))
        .and_then(|v| v.as_array())
    else {
        return String::new();
    };
    let mut best_url = "";
    let mut max_width = 0u64;
    for thumb in thumbs {
        let url = thumb.get("url").and_then(|v| v.as_str()).unwrap_or("");
        let width = thumb.get("width").and_then(|v| v.as_u64()).unwrap_or(0);
        if width >= max_width && !url.trim().is_empty() {
            max_width = width;
            best_url = url.trim();
        }
    }
    if best_url.is_empty() {
        if let Some(first) = thumbs.first().and_then(|v| v.get("url")).and_then(|v| v.as_str()) {
            best_url = first.trim();
        }
    }
    if let Some(stripped) = best_url.strip_prefix("//") {
        format!("https://{stripped}")
    } else {
        best_url.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_spotify_token_and_rejects_anonymous() {
        let ok = parse_spotify_payload(
            r#"{"accessToken":"tok123","isAnonymous":false,"clientId":"cid99"}"#,
        )
        .expect("valid payload");
        assert_eq!(ok.access_token, "tok123");
        assert_eq!(ok.client_id.as_deref(), Some("cid99"));
        assert!(parse_spotify_payload(r#"{"accessToken":"anon","isAnonymous":true}"#).is_err());
    }

    #[test]
    fn extracts_youtube_sapisid_from_cookie_header() {
        assert!(!has_youtube_apisid("PREF=tz=UTC; CONSENT=YES+1"));
        assert_eq!(
            extract_youtube_sapisid("PREF=tz=UTC; SAPISID=abc123/def; __Secure-3PAPISID=xyz"),
            Some("abc123/def".to_owned())
        );
        assert!(has_youtube_apisid("__Secure-1PAPISID=tok_value"));
    }

    #[test]
    fn parses_nested_youtube_account_menu_json_and_handle_fallback() {
        let sample = r#"{
            "actions": [{
                "openPopupAction": {
                    "popup": {
                        "multiPageMenuRenderer": {
                            "header": {
                                "activeAccountHeaderRenderer": {
                                    "accountName": {"runs": [{"text": "Sample"}, {"text": " User"}]},
                                    "channelHandle": {"simpleText": "@sample"},
                                    "accountPhoto": {
                                        "thumbnails": [
                                            {"url": "//example.com/small.jpg", "width": 88},
                                            {"url": "//example.com/large.jpg", "width": 176}
                                        ]
                                    }
                                }
                            }
                        }
                    }
                }
            }]
        }"#;
        let parsed = parse_account_menu_json(sample).expect("parsed account menu");
        assert_eq!(parsed.name, "Sample User");
        assert_eq!(parsed.email, "@sample");
        assert_eq!(parsed.avatar_url, "https://example.com/large.jpg");
        assert!(parse_account_menu_json(r#"{"actions":[]}"#).is_none());
    }

    #[test]
    fn persisted_auth_state_round_trips_and_clears() {
        let path = std::env::temp_dir().join("obsidian_test_auth_state.json");
        let sample = PersistedAuthState {
            youtube_cookie: Some("SAPISID=abc123".to_owned()),
            youtube_visitor_data: Some("Cgt123".to_owned()),
            youtube_auth_user: Some("0".to_owned()),
            youtube_page_id: Some("1029384756".to_owned()),
            youtube_account_name: Some("Sample".to_owned()),
            youtube_account_email: Some("sample@example.com".to_owned()),
            youtube_account_avatar_url: Some("https://example.com/a.jpg".to_owned()),
            youtube_needs_relogin: false,
            spotify_sp_dc: Some("spdc-abc".to_owned()),
            monochrome_session: Some("mono-xyz".to_owned()),
            monochrome_expires: Some("2026-12-31T00:00:00Z".to_owned()),
            manual_po_token: Some("pot-999".to_owned()),
        };
        save_persisted_auth(&path, &sample).expect("save auth state");
        let loaded = load_persisted_auth(&path);
        assert_eq!(loaded, sample);
        clear_persisted_auth(&path);
        assert_eq!(load_persisted_auth(&path), PersistedAuthState::default());
    }

    #[test]
    fn jnn_challenge_codec_descrambles_and_parses_both_forms() {
        let raw_arr = r#"["msg-1",["safe-js"],["bg-script-url"],"hash-abc","prog-xyz","globalFn","","exp-blob"]"#;
        let scrambled_bytes: Vec<u8> = raw_arr.bytes().map(|b| b.wrapping_sub(97)).collect();
        let scrambled_b64 = encode_web_safe_base64(&scrambled_bytes);
        assert_eq!(
            descramble_jnn_challenge(&scrambled_b64).expect("descramble"),
            raw_arr
        );

        let wrapped = serde_json::json!([null, scrambled_b64]).to_string();
        let parsed: serde_json::Value =
            serde_json::from_str(&parse_jnn_challenge_payload(&wrapped).expect("parse wrapped"))
                .expect("valid json");
        assert_eq!(parsed["messageId"], "msg-1");
        assert_eq!(parsed["interpreter"]["safeScript"], "safe-js");
        assert_eq!(parsed["interpreter"]["trustedUrl"], "bg-script-url");
        assert_eq!(parsed["interpreterHash"], "hash-abc");
        assert_eq!(parsed["program"], "prog-xyz");
        assert_eq!(parsed["globalName"], "globalFn");
        assert_eq!(parsed["experimentsBlob"], "exp-blob");

        let direct = format!("[{raw_arr}]");
        let parsed_direct: serde_json::Value =
            serde_json::from_str(&parse_jnn_challenge_payload(&direct).expect("parse direct"))
                .expect("valid json");
        assert_eq!(parsed_direct, parsed);
    }

    #[test]
    fn jnn_integrity_token_and_po_token_bytes_round_trip() {
        let token_b64 = encode_web_safe_base64(&[1, 2, 255]);
        let payload = serde_json::json!([token_b64, 43200]).to_string();
        let (u8_lit, ttl) = parse_jnn_integrity_token(&payload).expect("parse integrity token");
        assert_eq!(u8_lit, "new Uint8Array([1,2,255])");
        assert_eq!(ttl, 43200);

        let encoded = encode_po_token_bytes("1, 2, 255").expect("encode po token");
        assert_eq!(decode_web_safe_base64(&encoded).expect("decode"), vec![1, 2, 255]);
    }
}
