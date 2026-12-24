use obsidian_audio::{DspSessionState, FlacCacheStats, PlaybackSnapshot};
use obsidian_providers::{NerdStatsSnapshot, ProviderConfig};
use serde::Serialize;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAX_EVENT_BUFFER_SIZE: usize = 400;
const NETWORK_EVENT_COOLDOWN_MS: u64 = 15_000;
const DUPLICATE_EVENT_COOLDOWN_MS: u64 = 500;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticEvent {
    pub timestamp_ms: u64,
    pub level: String,
    pub tag: String,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportedLogResult {
    pub file_name: String,
    pub path: String,
    pub display_location: String,
    pub event_count: usize,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedLogResult {
    pub file_name: String,
    pub path: String,
    pub display_location: String,
    pub event_count: usize,
    pub formatted_report: String,
    pub revealed_in_folder: bool,
}

struct DiagnosticStore {
    started_at: Instant,
    events: VecDeque<DiagnosticEvent>,
    recent_timestamps: HashMap<String, u64>,
}

impl DiagnosticStore {
    fn new() -> Self {
        Self {
            started_at: Instant::now(),
            events: VecDeque::with_capacity(MAX_EVENT_BUFFER_SIZE),
            recent_timestamps: HashMap::new(),
        }
    }
}

fn store() -> &'static Mutex<DiagnosticStore> {
    static STORE: OnceLock<Mutex<DiagnosticStore>> = OnceLock::new();
    STORE.get_or_init(|| Mutex::new(DiagnosticStore::new()))
}

fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn is_network_outage_signature(message: &str) -> bool {
    let lower = message.to_ascii_lowercase();
    lower.contains("dns")
        || lower.contains("timed out")
        || lower.contains("timeout")
        || lower.contains("connection refused")
        || lower.contains("connection reset")
        || lower.contains("failed to connect")
        || lower.contains("network is unreachable")
}

pub fn infer_level(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("panic") || lower.contains("fatal") || lower.contains("terminal error") {
        "ERROR"
    } else if lower.contains("failed")
        || lower.contains("error")
        || lower.contains("rejected")
        || lower.contains("timed out")
        || lower.contains("session required")
        || lower.contains("unavailable")
        || lower.contains("aborted")
    {
        "WARN"
    } else {
        "INFO"
    }
}

/// Redacts sensitive query tokens (`s=`, `token=`, `sp_dc=`, `key=`, `sig=`, `pot=`)
/// and local user profile directory names before storing or exporting log lines.
pub fn redact_sensitive_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'?' || bytes[i] == b'&' {
            out.push(bytes[i] as char);
            i += 1;
            let rest = &input[i..];
            let lower_rest = rest.to_ascii_lowercase();
            let mut matched_key = None;
            for key in [
                "s=",
                "session=",
                "token=",
                "sp_dc=",
                "pot=",
                "sig=",
                "signature=",
                "key=",
                "auth=",
                "cookie=",
            ] {
                if lower_rest.starts_with(key) {
                    matched_key = Some(key.len());
                    break;
                }
            }
            if let Some(klen) = matched_key {
                out.push_str(&input[i..i + klen]);
                i += klen;
                out.push_str("<REDACTED>");
                while i < bytes.len()
                    && !matches!(bytes[i], b'&' | b' ' | b'"' | b'\'' | b')' | b'\n' | b'\r')
                {
                    i += 1;
                }
                continue;
            }
            continue;
        }
        if i + 9 <= bytes.len() {
            let slice = &input[i..];
            let lower = slice.to_ascii_lowercase();
            let prefix_len = if lower.starts_with(":\\\\users\\\\") {
                Some(10)
            } else if lower.starts_with(":\\users\\") || lower.starts_with(":/users/") {
                Some(8)
            } else {
                None
            };
            if let Some(plen) = prefix_len {
                out.push_str(&input[i..i + plen]);
                i += plen;
                out.push_str("<REDACTED>");
                while i < bytes.len()
                    && bytes[i] != b'/'
                    && bytes[i] != b'\\'
                    && !matches!(bytes[i], b' ' | b'"' | b'\'' | b')' | b'\n' | b'\r')
                {
                    i += 1;
                }
                continue;
            }
        }
        if let Some(ch) = input[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

pub fn record_event(level: &str, tag: &str, message: &str) {
    record_event_at(level, tag, message, now_epoch_ms());
}

pub fn record_event_auto(tag: &str, message: &str) {
    let level = infer_level(message);
    record_event_at(level, tag, message, now_epoch_ms());
}

pub fn record_external_event(level: &str, tag: &str, message: &str) {
    let resolved_level = if level.is_empty() {
        infer_level(message)
    } else {
        level
    };
    record_event_at(resolved_level, tag, message, now_epoch_ms());
}

fn record_event_at(level: &str, tag: &str, message: &str, now_ms: u64) {
    let clean_message = redact_sensitive_text(message);
    let signature = format!("{level}|{tag}|{clean_message}");
    let cooldown = if is_network_outage_signature(&clean_message) {
        NETWORK_EVENT_COOLDOWN_MS
    } else {
        DUPLICATE_EVENT_COOLDOWN_MS
    };

    if let Ok(mut guard) = store().lock() {
        if let Some(&prev) = guard.recent_timestamps.get(&signature) {
            if now_ms.saturating_sub(prev) < cooldown {
                return;
            }
        }
        if guard.recent_timestamps.len() >= 128 {
            guard.recent_timestamps.clear();
        }
        guard.recent_timestamps.insert(signature, now_ms);

        guard.events.push_back(DiagnosticEvent {
            timestamp_ms: now_ms,
            level: level.to_owned(),
            tag: tag.to_owned(),
            message: clean_message,
        });

        while guard.events.len() > MAX_EVENT_BUFFER_SIZE {
            if let Some(pos) = guard
                .events
                .iter()
                .position(|ev| ev.level.eq_ignore_ascii_case("INFO"))
            {
                guard.events.remove(pos);
            } else {
                guard.events.pop_front();
            }
        }
    }
}

pub fn get_recorded_events() -> Vec<DiagnosticEvent> {
    store()
        .lock()
        .map(|g| g.events.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn clear_events() {
    if let Ok(mut guard) = store().lock() {
        guard.events.clear();
        guard.recent_timestamps.clear();
    }
}

pub fn uptime_secs() -> u64 {
    store()
        .lock()
        .map(|g| g.started_at.elapsed().as_secs())
        .unwrap_or(0)
}

fn format_duration_secs(total_secs: u64) -> String {
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours}h {minutes}m {secs}s")
    } else if minutes > 0 {
        format!("{minutes}m {secs}s")
    } else {
        format!("{secs}s")
    }
}

fn epoch_secs_to_utc(epoch_secs: u64) -> (i64, u32, u32, u32, u32, u32) {
    let days = (epoch_secs / 86_400) as i64;
    let rem = (epoch_secs % 86_400) as u32;
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u32;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d, hour, minute, second)
}

fn format_utc_datetime(epoch_ms: u64) -> String {
    let (y, m, d, hh, mm, ss) = epoch_secs_to_utc(epoch_ms / 1_000);
    format!("{y:04}-{m:02}-{d:02} {hh:02}:{mm:02}:{ss:02} UTC")
}

fn format_utc_hms_ms(epoch_ms: u64) -> String {
    let (_, _, _, hh, mm, ss) = epoch_secs_to_utc(epoch_ms / 1_000);
    let ms = epoch_ms % 1_000;
    format!("{hh:02}:{mm:02}:{ss:02}.{ms:03}")
}

fn format_file_stamp(epoch_ms: u64) -> String {
    let (y, m, d, hh, mm, ss) = epoch_secs_to_utc(epoch_ms / 1_000);
    format!("{y:04}{m:02}{d:02}_{hh:02}{mm:02}{ss:02}")
}

pub fn format_cache_size_mb(bytes: u64) -> String {
    if bytes == 0 {
        return "0 MB".to_owned();
    }
    let mb = bytes / (1024 * 1024);
    if mb > 0 {
        format!("{mb} MB")
    } else {
        let kb = (bytes / 1024).max(1);
        format!("{:.2} MB ({kb} KB)", bytes as f64 / (1024.0 * 1024.0))
    }
}

pub struct DiagnosticContext<'a> {
    pub app_version: &'a str,
    pub os: &'a str,
    pub data_dir: &'a Path,
    pub opus_supported: bool,
    pub streaming_quality: &'a str,
    pub download_quality: &'a str,
    pub bit_perfect: bool,
    pub provider_config: Option<&'a ProviderConfig>,
    pub providers_enabled: &'a [String],
    pub monochrome_verified: bool,
    pub youtube_logged_in: bool,
    pub spotify_ready: bool,
    pub playlist_count: usize,
    pub history_count: usize,
    pub download_count: usize,
    pub flac_cache: &'a FlacCacheStats,
    pub audio_snapshot: &'a PlaybackSnapshot,
    pub nerd_stats: Option<&'a NerdStatsSnapshot>,
    pub dsp_session: Option<&'a DspSessionState>,
}

pub fn read_last_crash(data_dir: &Path) -> Option<serde_json::Value> {
    let crash_path = data_dir.join("last_crash.json");
    let raw = std::fs::read_to_string(crash_path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub fn build_diagnostic_report(ctx: &DiagnosticContext<'_>) -> (String, usize, bool) {
    let now_ms = now_epoch_ms();
    let events = get_recorded_events();
    let event_count = events.len();
    let last_crash = read_last_crash(ctx.data_dir);
    let has_crash = last_crash.is_some();
    let cpu_cores = std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(1);

    let mut sb = String::with_capacity(8 * 1024);
    sb.push_str("================================================================================\n");
    sb.push_str("              OBSIDIAN DESKTOP ADVANCED DIAGNOSTIC & CRASH REPORT               \n");
    sb.push_str("================================================================================\n");
    sb.push_str(&format!("Report ID        : obs-{now_ms:x}\n"));
    sb.push_str(&format!("Generated        : {}\n", format_utc_datetime(now_ms)));
    sb.push_str(&format!("Session Uptime   : {}\n", format_duration_secs(uptime_secs())));
    sb.push('\n');

    sb.push_str("── [1. SYSTEM & HARDWARE ENVIRONMENT] ──────────────────────────────────────────\n");
    sb.push_str(&format!("Operating System : {}\n", ctx.os));
    sb.push_str(&format!("CPU Logical Cores: {cpu_cores}\n"));
    sb.push_str(&format!(
        "FFmpeg / Opus    : {}\n",
        if ctx.opus_supported { "Available" } else { "Unavailable" }
    ));
    sb.push('\n');

    sb.push_str("── [2. APPLICATION BUILD & STORAGE] ────────────────────────────────────────────\n");
    sb.push_str("Package ID       : netlify.purvaldev.obsidian-desktop\n");
    sb.push_str(&format!("App Version      : v{}\n", ctx.app_version));
    sb.push_str("Android Baseline : Obsidian-Music v3.5.3 (versionCode 17, commit 106237b)\n");
    sb.push_str(&format!(
        "Build Profile    : {}\n",
        if cfg!(debug_assertions) { "Debug" } else { "Release" }
    ));
    sb.push_str(&format!(
        "Data Directory   : {}\n",
        redact_sensitive_text(&ctx.data_dir.display().to_string())
    ));
    sb.push_str(&format!(
        "Library Counts   : {} playlists | {} history entries | {} downloads\n",
        ctx.playlist_count, ctx.history_count, ctx.download_count
    ));
    sb.push_str(&format!(
        "FLAC Cache Size  : {} ({} entries)\n",
        format_cache_size_mb(ctx.flac_cache.total_bytes),
        ctx.flac_cache.entry_count
    ));
    sb.push('\n');

    sb.push_str("── [3. AUDIO ENGINE & LOSSLESS PIPELINE] ───────────────────────────────────────\n");
    sb.push_str(&format!("Playback State   : {:?}\n", ctx.audio_snapshot.state));
    sb.push_str(&format!(
        "Audio Output     : {} Hz / {} ch (Bit-Perfect: {})\n",
        ctx.audio_snapshot.output_sample_rate,
        ctx.audio_snapshot.output_channels,
        ctx.bit_perfect
    ));
    sb.push_str(&format!(
        "Quality Settings : Streaming={} | Download={}\n",
        ctx.streaming_quality, ctx.download_quality
    ));
    sb.push_str(&format!(
        "Enabled Providers: {}\n",
        if ctx.providers_enabled.is_empty() {
            "None".to_owned()
        } else {
            ctx.providers_enabled.join(", ")
        }
    ));
    let addon_set = ctx
        .provider_config
        .and_then(|c| c.addon_url.as_ref())
        .is_some_and(|u| !u.trim().is_empty());
    sb.push_str(&format!(
        "Auth Readiness   : Monochrome={} | YouTube={} | Spotify Canvas={} | Addon={}\n",
        ctx.monochrome_verified, ctx.youtube_logged_in, ctx.spotify_ready, addon_set
    ));
    if let Some(ns) = ctx.nerd_stats {
        let bitrate = ns
            .bitrate_kbps
            .map(|b| format!("{b} kbps"))
            .or_else(|| ns.pcm_data_rate_kbps.map(|b| format!("{b} kbps (PCM)")))
            .unwrap_or_else(|| "Dynamic".to_owned());
        let depth = ns
            .bit_depth
            .map(|d| format!("{d}-bit"))
            .unwrap_or_else(|| if ns.is_lossless { "16-bit".to_owned() } else { "Lossy".to_owned() });
        let sr = ns
            .sample_rate_hz
            .map(|s| format!("{s} Hz"))
            .unwrap_or_else(|| "Unknown".to_owned());
        sb.push_str(&format!(
            "Current Source   : {}\n",
            ns.source_name.as_deref().unwrap_or("Unknown")
        ));
        sb.push_str(&format!(
            "Audio Format/MIME: {} ({})\n",
            ns.mime_type.as_deref().unwrap_or("Unknown"),
            ns.codec.as_deref().unwrap_or("unknown")
        ));
        sb.push_str(&format!("Bitrate / Depth  : {bitrate} / {depth}\n"));
        sb.push_str(&format!("Sample Rate / Ch : {sr} / {} ch\n", ns.channels.unwrap_or(2)));
        sb.push_str(&format!(
            "Lossless / HiRes : lossless={} | hi_res={} | dolby_atmos={}\n",
            ns.is_lossless, ns.is_hi_res, ns.is_dolby_atmos
        ));
    } else {
        sb.push_str("Current Source   : None\n");
    }
    sb.push('\n');

    sb.push_str("── [4. JADOO DSP EQUALIZER STATE] ──────────────────────────────────────────────\n");
    if let Some(dsp) = ctx.dsp_session {
        sb.push_str(&format!("Equalizer Master : {}\n", dsp.master_enabled));
        sb.push_str(&format!("Selected Preset  : {}\n", dsp.selected_preset_name));
        sb.push_str(&format!("Device Type      : {:?}\n", dsp.device_type));
        sb.push_str(&format!(
            "Analog Bass      : {} (Drive: {:.2}, Warmth: {:.2})\n",
            dsp.analog_bass_enabled, dsp.analog_bass_drive, dsp.analog_bass_warmth
        ));
        sb.push_str(&format!("Dynamic Bass     : {}\n", dsp.dbfb_mode));
        sb.push_str(&format!(
            "HDR Dynamics     : {} (Mode: {})\n",
            dsp.hdr_enabled, dsp.hdr_mode
        ));
        sb.push_str(&format!("Surround+ Stage  : {}\n", dsp.surround_mode));
        sb.push_str(&format!(
            "Tube Warmth      : {} (Intensity: {:.2})\n",
            dsp.tube_warmth_enabled, dsp.tube_warmth_intensity
        ));
        sb.push_str(&format!(
            "Mobile Bass      : {} (Intensity: {:.2})\n",
            dsp.mobile_bass_enabled, dsp.mobile_bass_intensity
        ));
        sb.push_str(&format!(
            "Pre / Post Gain  : {:.2} dB / {:.2} dB\n",
            dsp.pre_gain, dsp.post_gain
        ));
        let gains: Vec<String> = dsp.band_gains.iter().map(|g| format!("{g:.1}")).collect();
        sb.push_str(&format!("Band Gains (EQ)  : [{}]\n", gains.join(",")));
    } else {
        sb.push_str("DSP State        : Unavailable\n");
    }
    sb.push('\n');

    sb.push_str("── [5. LAST UNCAUGHT CRASH REPORT] ─────────────────────────────────────────────\n");
    if let Some(crash) = last_crash {
        let ts = crash["timestampMs"].as_u64().unwrap_or(0);
        let thread = crash["thread"].as_str().unwrap_or("unnamed");
        let msg = redact_sensitive_text(crash["message"].as_str().unwrap_or("panic"));
        let loc = redact_sensitive_text(crash["location"].as_str().unwrap_or("unknown"));
        sb.push_str(&format!("Crash Detected At: {}\n", format_utc_datetime(ts)));
        sb.push_str(&format!("Thread Name      : {thread}\n"));
        sb.push_str(&format!("Panic Message    : {msg}\n"));
        sb.push_str(&format!("Source Location  : {loc}\n"));
    } else {
        sb.push_str("Status: No uncaught crashes recorded.\n");
    }
    sb.push('\n');

    sb.push_str(&format!(
        "── [6. IN-APP EVENTS, WARNINGS & GLITCHES TIMELINE ({event_count} events)] ──────────────────\n"
    ));
    if events.is_empty() {
        sb.push_str("No events, warnings, or errors logged in this session yet.\n");
    } else {
        for ev in &events {
            sb.push_str(&format!(
                "[{}] [{}] [{}] {}\n",
                format_utc_hms_ms(ev.timestamp_ms),
                ev.level,
                ev.tag,
                ev.message
            ));
        }
    }
    sb.push('\n');
    sb.push_str("================================================================================\n");
    sb.push_str("                       END OF OBSIDIAN DIAGNOSTIC REPORT                        \n");
    sb.push_str("================================================================================\n");

    (sb, event_count, has_crash)
}

fn resolve_downloads_dir(fallback_data_dir: &Path) -> (PathBuf, bool) {
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let candidate = PathBuf::from(profile).join("Downloads");
        if candidate.exists() || std::fs::create_dir_all(&candidate).is_ok() {
            return (candidate, true);
        }
    }
    #[cfg(not(windows))]
    if let Ok(home) = std::env::var("HOME") {
        let candidate = PathBuf::from(home).join("Downloads");
        if candidate.exists() || std::fs::create_dir_all(&candidate).is_ok() {
            return (candidate, true);
        }
    }
    let fallback = fallback_data_dir.join("logs");
    let _ = std::fs::create_dir_all(&fallback);
    (fallback, false)
}

pub fn export_report_to_downloads(
    report_text: &str,
    fallback_data_dir: &Path,
    event_count: usize,
) -> Result<ExportedLogResult, String> {
    let stamp = format_file_stamp(now_epoch_ms());
    let file_name = format!("Obsidian_Logs_{stamp}.txt");
    let (dir, is_downloads) = resolve_downloads_dir(fallback_data_dir);
    let out_path = dir.join(&file_name);
    std::fs::write(&out_path, report_text)
        .map_err(|e| format!("Failed to write diagnostic log file: {e}"))?;
    let display_location = if is_downloads {
        format!("Downloads/{file_name}")
    } else {
        out_path.display().to_string()
    };
    record_event("INFO", "diagnostics", &format!("Exported diagnostic report to {display_location}"));
    Ok(ExportedLogResult {
        file_name,
        path: out_path.display().to_string(),
        display_location,
        event_count,
    })
}

pub fn reveal_file_in_folder(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let arg = format!("/select,{}", path.display());
        std::process::Command::new("explorer.exe")
            .arg(arg)
            .spawn()
            .is_ok()
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg("-R")
            .arg(path)
            .spawn()
            .is_ok()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Some(parent) = path.parent() {
            std::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .is_ok()
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_and_user_paths() {
        let raw = "/listen/12345?q=lossless&s=secret_tok_99&n=1 C:\\Users\\purval\\Music\\song.flac \"C:\\\\Users\\\\purval\\\\AppData\\\"";
        let clean = redact_sensitive_text(raw);
        assert!(!clean.contains("secret_tok_99"));
        assert!(clean.contains("s=<REDACTED>"));
        assert!(clean.contains("&n=1"));
        assert!(!clean.contains("purval"));
        assert!(clean.contains("C:\\Users\\<REDACTED>\\Music\\song.flac"));
        assert!(clean.contains("C:\\\\Users\\\\<REDACTED>\\\\AppData"));
    }

    #[test]
    fn formats_cache_sizes_like_reference() {
        assert_eq!(format_cache_size_mb(0), "0 MB");
        assert_eq!(format_cache_size_mb(512 * 1024), "0.50 MB (512 KB)");
        assert_eq!(format_cache_size_mb(12 * 1024 * 1024), "12 MB");
    }
}
