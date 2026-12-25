mod artwork;
mod auth_bridge;
mod diagnostics;
use obsidian_audio::{
    compute_iso226_contour_db, detect_spatial_capabilities, evaluate_output_policy_status,
    extract_http_status, extract_retry_after_ms, format_terminal_playback_error,
    is_confirmed_unavailable_error, should_force_fresh_on_playback_error,
    download_remote_bounded_with, flac_probe_format, flac_verify_file,
    is_opus_decoder_available, list_output_devices, plan_transition, sanitize_band_gains,
    synthesize_analysis, AudioEngine, AudioOutputDeviceInfo, AutomixPerformanceMode,
    decode_dsp_backup, encode_dsp_backup, AudioOutputMode, AudioOutputPolicyStatus,
    CrossfadeMode, DbfbMode, DspBackup, DspDeviceType, DspSessionState, EqBandConfig,
    EqFilterType, FlacCacheManager, FlacCacheStats, FlacStreamInfo, FlacVerifyReport, HdrMode,
    JadooDspSettings, SavedEqPreset, PlaybackFallback, PlaybackSnapshot, PlaybackState,
    PlanRequest, SpatialSoundCapabilities, StreamRetryState, SurroundMode, TrackAnalysis,
    TrackAnalyzer, TransitionTrackInfo, DEFAULT_PEQ_FREQUENCIES_HZ, EQ_BAND_COUNT,
};
use obsidian_db::{
    generate_entry_id, load_checkpoint, load_progress, normalize_artist, sanitize_art_url,
    save_checkpoint, save_progress, Database, DownloadRecord, DownloadStatus, HistoryEntry,
    ListeningOutcome, Playlist, PlaylistTrack, PreviousAction, QueueManager, QueueSourceType,
    RecommendationProfile, RecommendationTrack, RepeatMode, SavedQueue, SavedQueueEntry,
    SearchHistoryEntry, TrackInput,
};
use obsidian_providers::providers::addon::classify_container_magic;
use obsidian_providers::providers::MonochromeProvider;
use obsidian_providers::{
    fetch_spotify_canvas_url, parse_spotify_target, parse_youtube_playlist_id, scrape_spotify,
    select_best_youtube_match,
    BrowseEntityDetail, ImportReconciliation, ScrapedSpotifyResult,
};
use obsidian_providers::{
    shared_http_client, AudioQuality, AudioQualityTier, Cooldowns, DownloadQuality,
    GlobalBotBreaker, ProviderConfig, QualityUpgrade, ResolvedStream, SearchPage,
    SourceCapabilities, SourceConfig, SourceHealth, SourceKind, SourceRegistry, SourceResolver,
    StreamContainer, TrackCandidate,
};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::WebviewWindowBuilder,
    WebviewUrl, WebviewWindow,
};

const MAIN_WINDOW: &str = "main";

#[cfg(debug_assertions)]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        let __msg = format!($($arg)*);
        eprintln!("[obsidian-dev][tauri] {__msg}");
        crate::diagnostics::record_event_auto("tauri", &__msg);
    }};
}
#[cfg(not(debug_assertions))]
macro_rules! dev_log {
    ($($arg:tt)*) => {{
        let __msg = format!($($arg)*);
        crate::diagnostics::record_event_auto("tauri", &__msg);
    }};
}

#[cfg(windows)]
mod media_controls {
    use obsidian_audio::{AudioEngine, PlaybackState};
    use smtc_tokio::{WindowsMediaEvent, WindowsMediaManager};
    use std::{path::Path, sync::mpsc, thread, time::Duration};
    use tauri::AppHandle;

    struct TrackMeta {
        title: String,
        artist: String,
        album: String,
        art_url: Option<String>,
    }

    enum Update {
        Metadata(TrackMeta),
        Status(PlaybackState),
        Position(u64),
    }

    /// Publishes this app as a Windows media session and routes OS transport actions to audio.
    pub struct MediaControls(mpsc::Sender<Update>);

    impl MediaControls {
        pub fn start(audio: AudioEngine, app: AppHandle) -> Result<Self, String> {
            let (updates, update_rx) = mpsc::channel();
            thread::Builder::new()
                .name("obsidian-windows-media".into())
                .spawn(move || {
                    let manager = match WindowsMediaManager::new() {
                        Ok(manager) => manager,
                        Err(error) => {
                            eprintln!("Windows media controls unavailable: {error}");
                            return;
                        }
                    };
                    let Some(mut events) = manager.take_event_rx() else {
                        return;
                    };
                    let runtime = match tokio::runtime::Builder::new_current_thread()
                        .enable_time()
                        .build()
                    {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            eprintln!("Unable to start Windows media event loop: {error}");
                            return;
                        }
                    };
                    runtime.block_on(async move {
                        let mut ticker = tokio::time::interval(Duration::from_secs(1));
                        let mut current_meta: Option<TrackMeta> = None;
                        let mut published_duration = 0;
                        let mut published_key: Option<(String, String)> = None;
                        loop {
                            tokio::select! {
                                event = events.recv() => match event {
                                    Some(WindowsMediaEvent::Play) => { dev_log!("Windows media play action"); let _ = audio.resume(); }
                                    Some(WindowsMediaEvent::Pause) => { dev_log!("Windows media pause action"); let _ = audio.pause(); }
                                    Some(WindowsMediaEvent::Stop) => { dev_log!("Windows media stop action"); let _ = audio.stop(); }
                                    Some(WindowsMediaEvent::SetPosition(ms)) => { dev_log!("Windows media seek action: position_ms={ms}"); let _ = audio.seek(ms); }
                                    Some(WindowsMediaEvent::Next) => {
                                        dev_log!("Windows media next action");
                                        let handle = app.clone();
                                        tauri::async_runtime::spawn(async move {
                                            if let Err(err) = crate::navigate_next(&handle, false).await {
                                                dev_log!("Windows media next failed: {err}");
                                            }
                                        });
                                    }
                                    Some(WindowsMediaEvent::Previous) => {
                                        dev_log!("Windows media previous action");
                                        let handle = app.clone();
                                        tauri::async_runtime::spawn(async move {
                                            if let Err(err) = crate::navigate_previous(&handle).await {
                                                dev_log!("Windows media previous failed: {err}");
                                            }
                                        });
                                    }
                                    None => break,
                                },
                                _ = ticker.tick() => {
                                    while let Ok(update) = update_rx.try_recv() {
                                        match update {
                                            Update::Metadata(meta) => current_meta = Some(meta),
                                            Update::Status(state) => {
                                                if state == PlaybackState::Idle { manager.set_stopped(); }
                                                else { manager.set_playback_status(state == PlaybackState::Playing); }
                                            }
                                            Update::Position(position) => manager.set_position(position),
                                        }
                                    }
                                    let snapshot = audio.snapshot();
                                    manager.set_position(snapshot.position_ms);
                                    if snapshot.state == PlaybackState::Idle {
                                        manager.set_stopped();
                                    } else {
                                        manager.set_playback_status(snapshot.state == PlaybackState::Playing);
                                    }
                                    if let (Some(meta), Some(track)) = (&current_meta, &snapshot.track) {
                                        let key = (meta.title.clone(), meta.artist.clone());
                                        if published_duration != track.duration_ms || published_key.as_ref() != Some(&key) {
                                            published_duration = track.duration_ms;
                                            published_key = Some(key);
                                            let artists = if meta.artist.trim().is_empty() {
                                                vec!["Basalt Music".to_string()]
                                            } else {
                                                vec![meta.artist.clone()]
                                            };
                                            manager.set_metadata(
                                                &meta.title,
                                                &artists,
                                                &meta.album,
                                                published_duration,
                                                meta.art_url.clone(),
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    });
                })
                .map_err(|error| format!("Unable to start Windows media controls: {error}"))?;
            Ok(Self(updates))
        }

        pub fn loaded(&self, path: &str) {
            let title = Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Local audio")
                .to_owned();
            self.loaded_meta(&title, "Local", "Local Files", None);
        }
        pub fn loaded_meta(
            &self,
            title: &str,
            artist: &str,
            album: &str,
            art_url: Option<String>,
        ) {
            let _ = self.0.send(Update::Metadata(TrackMeta {
                title: title.to_owned(),
                artist: artist.to_owned(),
                album: album.to_owned(),
                art_url,
            }));
            let _ = self.0.send(Update::Status(PlaybackState::Playing));
        }
        pub fn status(&self, state: PlaybackState) {
            let _ = self.0.send(Update::Status(state));
        }
        pub fn position(&self, ms: u64) {
            let _ = self.0.send(Update::Position(ms));
        }
    }
}

#[cfg(not(windows))]
mod media_controls {
    use obsidian_audio::{AudioEngine, PlaybackState};
    use tauri::AppHandle;
    pub struct MediaControls;
    impl MediaControls {
        pub fn start(_: AudioEngine, _: AppHandle) -> Result<Self, String> {
            Ok(Self)
        }
        pub fn loaded(&self, _: &str) {}
        pub fn loaded_meta(&self, _: &str, _: &str, _: &str, _: Option<String>) {}
        pub fn status(&self, _: PlaybackState) {}
        pub fn position(&self, _: u64) {}
    }
}

use media_controls::MediaControls;

struct ExitGuard(AtomicBool);

struct QueueState {
    manager: RwLock<QueueManager>,
    last_prev_click: Mutex<Option<std::time::Instant>>,
    radio_fetching: AtomicBool,
}

#[derive(Default)]
struct TransitionScheduler {
    active_pair: Mutex<Option<String>>,
    prepared_pair: Mutex<Option<String>>,
    preparing_pair: Mutex<Option<String>>,
}

/// Mirrors `reference-android` `CrossfadeEngine.effectiveHotSwapReserveMs`.
/// Prevents late lossless hot-swaps from stealing the standby deck right before
/// an AutoMix/Crossfade or gapless transition window.
fn effective_hot_swap_reserve_ms(cfg: &PlaybackSettings) -> u64 {
    if cfg.automix_enabled {
        cfg.crossfade_ms.clamp(1_000, 15_000).saturating_add(8_000).max(20_000)
    } else {
        12_000
    }
}

fn parse_crossfade_style(name: &str) -> obsidian_audio::TransitionStyle {
    match name.trim().to_ascii_lowercase().as_str() {
        "dj_sweep" | "sweep" => obsidian_audio::TransitionStyle::DjSweep,
        "dj_bass_handoff" | "bass_handoff" => obsidian_audio::TransitionStyle::DjBassHandoff,
        "gapless" => obsidian_audio::TransitionStyle::Gapless,
        _ => obsidian_audio::TransitionStyle::EqualPower,
    }
}

impl QueueState {
    fn new(manager: QueueManager) -> Self {
        Self {
            manager: RwLock::new(manager),
            last_prev_click: Mutex::new(None),
            radio_fetching: AtomicBool::new(false),
        }
    }
}

fn default_crossfade_ms() -> u64 {
    6_000
}

fn default_crossfade_style() -> String {
    "equal_power".to_owned()
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PlaybackSettings {
    automix_enabled: bool,
    dynamic_analysis: bool,
    skip_silence: bool,
    bit_perfect: bool,
    #[serde(default = "default_crossfade_ms")]
    crossfade_ms: u64,
    #[serde(default = "default_crossfade_style")]
    crossfade_style: String,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            automix_enabled: true,
            dynamic_analysis: true,
            skip_silence: false,
            bit_perfect: false,
            crossfade_ms: default_crossfade_ms(),
            crossfade_style: default_crossfade_style(),
        }
    }
}

struct PlaybackSettingsState(RwLock<PlaybackSettings>);
impl Default for PlaybackSettingsState {
    fn default() -> Self {
        Self(RwLock::new(PlaybackSettings::default()))
    }
}

fn default_streaming_quality() -> String {
    "hi_res".to_owned()
}

fn default_download_quality_name() -> String {
    "lossless".to_owned()
}

fn default_native_lossless_quality() -> String {
    "auto".to_owned()
}

fn default_automix_performance() -> String {
    "balanced".to_owned()
}

fn default_output_precision() -> String {
    "auto".to_owned()
}

fn default_true() -> bool {
    true
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PersistedAppSettings {
    #[serde(default = "default_streaming_quality")]
    streaming_quality: String,
    #[serde(default = "default_download_quality_name")]
    download_quality: String,
    #[serde(default = "default_native_lossless_quality")]
    native_lossless_quality: String,
    #[serde(default)]
    download_location: Option<String>,
    #[serde(default = "default_true")]
    automix_enabled: bool,
    #[serde(default = "default_true")]
    dynamic_analysis: bool,
    #[serde(default = "default_automix_performance")]
    automix_performance: String,
    #[serde(default = "default_crossfade_ms")]
    crossfade_ms: u64,
    #[serde(default = "default_crossfade_style")]
    crossfade_style: String,
    #[serde(default)]
    skip_silence: bool,
    #[serde(default)]
    spatial_enabled: bool,
    #[serde(default)]
    dolby_atmos: bool,
    #[serde(default)]
    bit_perfect: bool,
    #[serde(default = "default_output_precision")]
    output_precision: String,
    #[serde(default)]
    ui_json: Option<serde_json::Value>,
}

impl Default for PersistedAppSettings {
    fn default() -> Self {
        Self {
            streaming_quality: default_streaming_quality(),
            download_quality: default_download_quality_name(),
            native_lossless_quality: default_native_lossless_quality(),
            download_location: None,
            automix_enabled: true,
            dynamic_analysis: true,
            automix_performance: default_automix_performance(),
            crossfade_ms: default_crossfade_ms(),
            crossfade_style: default_crossfade_style(),
            skip_silence: false,
            spatial_enabled: false,
            dolby_atmos: false,
            bit_perfect: false,
            output_precision: default_output_precision(),
            ui_json: None,
        }
    }
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSettingsResponse {
    settings: PersistedAppSettings,
    effective_download_dir: String,
    default_download_dir: String,
}

struct AppSettingsState(RwLock<PersistedAppSettings>);

fn app_settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("app_settings.json")
}

fn load_persisted_app_settings(path: &Path) -> PersistedAppSettings {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<PersistedAppSettings>(&raw).ok())
        .unwrap_or_default()
}

fn save_persisted_app_settings(path: &Path, settings: &PersistedAppSettings) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(settings)
        .map_err(|e| format!("Failed to serialize app settings: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("Failed to write app settings tmp: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Failed to commit app settings: {e}"))
}

fn resolve_effective_downloads_dir(custom: Option<&str>, db: &Database) -> PathBuf {
    if let Some(raw) = custom.map(str::trim).filter(|s| !s.is_empty()) {
        let candidate = PathBuf::from(raw);
        if std::fs::create_dir_all(&candidate).is_ok() {
            return candidate;
        }
    }
    let fallback = db.downloads_dir();
    let _ = std::fs::create_dir_all(&fallback);
    fallback
}

fn apply_app_settings_to_runtime(
    settings: &PersistedAppSettings,
    audio: &AudioEngine,
    quality: Option<&QualitySettingsState>,
    analyzer: Option<&TrackAnalyzer>,
    playback: Option<&PlaybackSettingsState>,
) {
    audio.set_skip_silence(settings.skip_silence && !settings.bit_perfect);
    audio.set_dsp_bypass(settings.bit_perfect);
    audio.set_spatial_audio(settings.spatial_enabled);
    let target_mode = if settings.bit_perfect {
        AudioOutputMode::WasapiExclusive
    } else {
        AudioOutputMode::Shared
    };
    if audio.output_mode() != target_mode {
        if let Err(error) = audio.set_output_mode(target_mode) {
            dev_log!("persisted bit-perfect output mode switch unavailable: {error}");
        }
    }
    if let Some(q) = quality {
        if let Ok(mut guard) = q.streaming_quality.write() {
            *guard = AudioQuality::from_name(&settings.streaming_quality);
        }
        if let Ok(mut guard) = q.download_quality.write() {
            *guard = DownloadQuality::from_name(&settings.download_quality);
        }
        q.upgrade.on_settings_changed();
    }
    if let Some(a) = analyzer {
        a.set_performance_mode(AutomixPerformanceMode::from_name(&settings.automix_performance));
    }
    if let Some(p) = playback {
        if let Ok(mut guard) = p.0.write() {
            *guard = PlaybackSettings {
                automix_enabled: settings.automix_enabled,
                dynamic_analysis: settings.dynamic_analysis,
                skip_silence: settings.skip_silence,
                bit_perfect: settings.bit_perfect,
                crossfade_ms: settings.crossfade_ms,
                crossfade_style: settings.crossfade_style.clone(),
            };
        }
    }
}

#[derive(Default)]
struct ActiveDownloads(Mutex<HashMap<String, Arc<AtomicBool>>>);

struct ProviderState {
    registry: Arc<SourceRegistry>,
    resolver: RwLock<Arc<SourceResolver>>,
    config: RwLock<ProviderConfig>,
    breaker: Arc<GlobalBotBreaker>,
    cooldowns: Arc<Cooldowns>,
    config_ready: Arc<tokio::sync::Notify>,
    config_initialized: AtomicBool,
}

struct QualitySettingsState {
    streaming_quality: RwLock<AudioQuality>,
    download_quality: RwLock<DownloadQuality>,
    upgrade: Arc<QualityUpgrade>,
}

impl Default for QualitySettingsState {
    fn default() -> Self {
        Self {
            streaming_quality: RwLock::new(AudioQuality::MonochromeLossless),
            download_quality: RwLock::new(DownloadQuality::Lossless),
            upgrade: Arc::new(QualityUpgrade::new()),
        }
    }
}

#[derive(Clone, serde::Serialize)]
struct QualityUpgradedPayload {
    cache_key: String,
    source_kind: SourceKind,
    quality: AudioQualityTier,
    codec: String,
    resume_position_ms: u64,
}

#[tauri::command]
fn get_audio_quality(state: State<'_, QualitySettingsState>) -> AudioQuality {
    state
        .streaming_quality
        .read()
        .map(|g| *g)
        .unwrap_or_default()
}

fn should_reload_active_on_quality_change(
    prev: AudioQuality,
    next: AudioQuality,
    playing_tier: AudioQualityTier,
    playing_source: SourceKind,
) -> bool {
    if prev == next {
        return false;
    }
    if next == AudioQuality::MonochromeLossless
        && playing_tier == AudioQualityTier::HiResLossless
        && playing_source == SourceKind::Monochrome
    {
        return false;
    }
    if next == AudioQuality::Lossless
        && matches!(
            playing_tier,
            AudioQualityTier::Lossless | AudioQualityTier::HiResLossless
        )
        && playing_source != SourceKind::Monochrome
    {
        return false;
    }
    true
}

fn is_already_original_youtube(direct_youtube: bool, source_kind: SourceKind) -> bool {
    direct_youtube && source_kind == SourceKind::YouTube
}

#[tauri::command]
fn set_audio_quality(
    app: AppHandle,
    quality: String,
    state: State<'_, QualitySettingsState>,
    providers: State<'_, ProviderState>,
) -> AudioQuality {
    let parsed = AudioQuality::from_name(&quality);
    let prev = if let Ok(mut guard) = state.streaming_quality.write() {
        let old = *guard;
        *guard = parsed;
        old
    } else {
        AudioQuality::default()
    };
    state.upgrade.set_source_fingerprint(format!("{parsed:?}"));
    state.upgrade.on_settings_changed();
    dev_log!("IPC set_audio_quality prev={prev:?} quality={parsed:?}");

    let active_snapshot = app.try_state::<ActiveStreamState>().and_then(|st| {
        let seq = st.play_request_seq.load(Ordering::Acquire);
        let guard = st.active.lock().ok()?;
        let active = guard.as_ref()?;
        if !should_reload_active_on_quality_change(
            prev,
            parsed,
            active.stream.quality,
            active.source_kind,
        ) {
            return None;
        }
        Some((
            active.candidate.clone(),
            active.cache_key.clone(),
            active.last_position_ms,
            active.direct_youtube,
            seq,
        ))
    });

    if let Some((candidate, cache_key, last_pos, direct_youtube, req_seq)) = active_snapshot {
        state.upgrade.forget(&cache_key);
        let resolver = providers.resolver.read().ok().map(|g| Arc::clone(&*g));
        let up_mgr = Arc::clone(&state.upgrade);
        if let Some(resolver) = resolver {
            let app_clone = app.clone();
            tauri::async_runtime::spawn(async move {
                resolver.invalidate_cached_stream(&cache_key).await;
                let resolved = resolver
                    .resolve_for_quality(
                        &candidate,
                        parsed,
                        !direct_youtube && parsed.is_lossless(),
                        direct_youtube,
                    )
                    .await;
                handle_monochrome_session_required(&app_clone, &resolver);
                let still_current = app_clone
                    .try_state::<ActiveStreamState>()
                    .filter(|st| st.is_current_play_seq(req_seq))
                    .and_then(|st| {
                        st.active
                            .lock()
                            .ok()
                            .and_then(|g| g.as_ref().map(|a| a.cache_key == cache_key))
                    })
                    .unwrap_or(false);
                if !still_current {
                    return;
                }
                if let Ok(new_stream) = resolved {
                    if let Some(audio) = app_clone.try_state::<AudioEngine>() {
                        let live_pos = audio.snapshot().position_ms.max(last_pos);
                        let audio_clone = (*audio).clone();
                        let swap_url = new_stream.url.clone();
                        let swap_headers = new_stream.headers.clone();
                        let swap_res = tokio::task::spawn_blocking(move || {
                            audio_clone.hot_swap_url(swap_url, swap_headers)
                        })
                        .await
                        .map_err(|e| format!("quality hot-swap task failed: {e}"))
                        .and_then(|inner| inner);
                        let applied_pos = match swap_res {
                            Ok(aligned_ms) => Ok(aligned_ms.max(live_pos)),
                            Err(err) if err.contains("aborted") => Err(err),
                            Err(_) => {
                                let start_ms = if live_pos > 1_500 { live_pos } else { 0 };
                                audio
                                    .play_url_for_track(
                                        new_stream.url.clone(),
                                        new_stream.headers.clone(),
                                        start_ms,
                                        Some(candidate_video_id(&candidate)),
                                    )
                                    .map(|()| live_pos)
                            }
                        };
                        if let Ok(resume_pos) = applied_pos {
                            up_mgr.confirm_upgrade_applied(&cache_key, new_stream.quality, parsed);
                            record_nerd_stats_remote(&app_clone, &new_stream);
                            if let Some(st) = app_clone.try_state::<ActiveStreamState>() {
                                if let Ok(mut g) = st.active.lock() {
                                    if let Some(ref mut active) = *g {
                                        if active.cache_key == cache_key {
                                            active.stream = new_stream.clone();
                                            active.url = new_stream.url.clone();
                                            active.source_kind = new_stream.source_kind;
                                            active.last_position_ms = resume_pos;
                                        }
                                    }
                                }
                            }
                            let _ = app_clone.emit(
                                "quality-upgraded",
                                QualityUpgradedPayload {
                                    cache_key: cache_key.clone(),
                                    source_kind: new_stream.source_kind,
                                    quality: new_stream.quality,
                                    codec: new_stream.codec.clone(),
                                    resume_position_ms: resume_pos,
                                },
                            );
                            dev_log!(
                                "Live quality switch applied: key={cache_key} target={parsed:?} source={:?} quality={:?}",
                                new_stream.source_kind,
                                new_stream.quality
                            );
                        }
                    }
                }
            });
        }
    }

    parsed
}

#[tauri::command]
fn get_download_quality(state: State<'_, QualitySettingsState>) -> DownloadQuality {
    state
        .download_quality
        .read()
        .map(|g| *g)
        .unwrap_or_default()
}

#[tauri::command]
fn set_download_quality(quality: String, state: State<'_, QualitySettingsState>) -> DownloadQuality {
    let parsed = DownloadQuality::from_name(&quality);
    if let Ok(mut guard) = state.download_quality.write() {
        *guard = parsed;
    }
    dev_log!("IPC set_download_quality quality={parsed:?}");
    parsed
}

const BUFFERING_WATCHDOG_TIMEOUT_MS: u64 = 14_000;
const STREAM_RESOLVE_TIMEOUT_MS: u64 = 20_000;

#[derive(Clone, serde::Serialize)]
struct PlaybackErrorPayload {
    cache_key: String,
    message: String,
    confirmed_unavailable: bool,
}
const MAX_BUFFERING_STALLS: u8 = 2;
const MAX_CONSECUTIVE_TRACK_ERRORS: u8 = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BufferingStallAction {
    None,
    FallbackToYouTube,
    RefreshStream,
}

fn select_buffering_stall_action(is_alternative: bool, stall_count: u8) -> BufferingStallAction {
    if stall_count >= MAX_BUFFERING_STALLS {
        return BufferingStallAction::None;
    }
    if is_alternative {
        BufferingStallAction::FallbackToYouTube
    } else {
        BufferingStallAction::RefreshStream
    }
}

fn should_advance_on_terminal_error(consecutive_errors: u8, has_next: bool) -> bool {
    consecutive_errors < MAX_CONSECUTIVE_TRACK_ERRORS && has_next
}

#[derive(Clone)]
struct ActiveStream {
    candidate: TrackCandidate,
    stream: ResolvedStream,
    cache_key: String,
    url: String,
    source_kind: SourceKind,
    direct_youtube: bool,
    last_error_handled: Option<String>,
    last_position_ms: u64,
    stable_since: Option<std::time::Instant>,
    buffering_since: Option<std::time::Instant>,
    stall_count: u8,
}

struct ActiveStreamState {
    retry_state: Mutex<StreamRetryState>,
    active: Mutex<Option<ActiveStream>>,
    recovering: AtomicBool,
    play_request_seq: std::sync::atomic::AtomicU64,
    consecutive_track_errors: std::sync::atomic::AtomicU8,
}

impl ActiveStreamState {
    fn next_play_seq(&self) -> u64 {
        self.recovering.store(false, Ordering::Release);
        self.play_request_seq
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn current_play_seq(&self) -> u64 {
        self.play_request_seq.load(Ordering::Acquire)
    }

    fn is_current_play_seq(&self, seq: u64) -> bool {
        self.play_request_seq.load(Ordering::Acquire) == seq
    }
}

impl Default for ActiveStreamState {
    fn default() -> Self {
        Self {
            retry_state: Mutex::new(StreamRetryState::new()),
            active: Mutex::new(None),
            recovering: AtomicBool::new(false),
            play_request_seq: std::sync::atomic::AtomicU64::new(0),
            consecutive_track_errors: std::sync::atomic::AtomicU8::new(0),
        }
    }
}

#[derive(Clone, serde::Serialize)]
struct StreamFallbackPayload {
    cache_key: String,
    attempt: u32,
    direct_youtube: bool,
    source_kind: SourceKind,
    resume_position_ms: u64,
    reason: String,
}

fn should_fallback_for_preview_duration(
    is_alternative: bool,
    duration_ms: u64,
    expected_duration_ms: u64,
) -> bool {
    if !is_alternative || !(1..=45_000).contains(&duration_ms) {
        return false;
    }
    let expected_sec = expected_duration_ms / 1000;
    expected_sec > 45 || expected_sec == 0
}

fn maybe_trigger_stream_fallback(app: &AppHandle, snap: &PlaybackSnapshot) {
    let Some(active_state) = app.try_state::<ActiveStreamState>() else {
        return;
    };
    if let Some(err) = snap.error.as_deref() {
        if err.eq_ignore_ascii_case("Download cancelled") {
            return;
        }
        let active_key = active_state
            .active
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|a| a.cache_key.clone()));
        if let Some(ref key) = active_key {
            if active_state
                .retry_state
                .lock()
                .map(|mut retry| retry.is_exhausted(Some(key)))
                .unwrap_or(false)
            {
                return;
            }
        }
        let _ = trigger_stream_fallback_inner(app.clone(), err.to_owned(), snap.position_ms, false, false);
        return;
    }
    if snap.state == PlaybackState::Playing {
        let mut stable_ms = None;
        let mut preview_fallback_reason = None;
        let mut stall_reason = None;
        let mut is_advancing = false;
        if let Ok(mut guard) = active_state.active.lock() {
            if let Some(ref mut active) = *guard {
                let is_alternative = active.source_kind != SourceKind::YouTube
                    && !active.direct_youtube
                    && !PlaybackFallback::should_skip_fallback(Some(&active.cache_key), &active.url);
                if should_fallback_for_preview_duration(
                    is_alternative,
                    snap.duration_ms,
                    active.candidate.duration_ms,
                ) {
                    preview_fallback_reason = Some(format!(
                        "Alternative source served preview duration ({}ms); falling back to YouTube",
                        snap.duration_ms
                    ));
                } else if snap.position_ms != active.last_position_ms {
                    is_advancing = true;
                    active.last_position_ms = snap.position_ms;
                    active.buffering_since = None;
                    active.stall_count = 0;
                    let since = active
                        .stable_since
                        .get_or_insert_with(std::time::Instant::now);
                    stable_ms = Some(since.elapsed().as_millis() as u64);
                } else {
                    active.stable_since = None;
                    let since = active
                        .buffering_since
                        .get_or_insert_with(std::time::Instant::now);
                    if since.elapsed().as_millis() as u64 >= BUFFERING_WATCHDOG_TIMEOUT_MS {
                        let action =
                            select_buffering_stall_action(is_alternative, active.stall_count);
                        active.buffering_since = None;
                        match action {
                            BufferingStallAction::FallbackToYouTube => {
                                active.stall_count = active.stall_count.saturating_add(1);
                                stall_reason = Some(
                                    "Playback stalled >14s on alternative source; falling back to YouTube"
                                        .to_owned(),
                                );
                            }
                            BufferingStallAction::RefreshStream => {
                                active.stall_count = active.stall_count.saturating_add(1);
                                stall_reason =
                                    Some("Playback stalled >14s; refreshing stream".to_owned());
                            }
                            BufferingStallAction::None => {}
                        }
                    }
                }
            }
        }
        if let Some(reason) = preview_fallback_reason {
            let _ = trigger_stream_fallback_inner(app.clone(), reason, snap.position_ms, true, false);
            return;
        }
        if let Some(reason) = stall_reason {
            let _ = trigger_stream_fallback_inner(app.clone(), reason, snap.position_ms, true, false);
            return;
        }
        if is_advancing {
            active_state
                .consecutive_track_errors
                .store(0, Ordering::Release);
        }
        if let Some(ms) = stable_ms {
            if let Ok(mut retry) = active_state.retry_state.lock() {
                retry.on_playback_stable(ms);
            }
        }
    } else if let Ok(mut guard) = active_state.active.lock() {
        if let Some(ref mut active) = *guard {
            active.stable_since = None;
            active.buffering_since = None;
        }
    }
}

fn trigger_stream_fallback_inner(
    app: AppHandle,
    err_msg: String,
    position_ms: u64,
    force_fresh_on_error: bool,
    manual_upgrade: bool,
) -> bool {
    let Some(active_state) = app.try_state::<ActiveStreamState>() else {
        return false;
    };
    if active_state.recovering.load(Ordering::Acquire) {
        return false;
    }
    let fallback_seq = active_state.current_play_seq();
    let snapshot = {
        let Ok(mut guard) = active_state.active.lock() else {
            return false;
        };
        let Some(ref mut active) = *guard else {
            return false;
        };
        if PlaybackFallback::should_skip_fallback(Some(&active.cache_key), &active.url) {
            return false;
        }
        if !force_fresh_on_error && active.last_error_handled.as_deref() == Some(err_msg.as_str()) {
            return false;
        }
        active.last_error_handled = Some(err_msg.clone());
        active.stable_since = None;
        active.clone()
    };

    let http_status = extract_http_status(&err_msg);
    let retry_after_ms = extract_retry_after_ms(&err_msg, http_status);
    let force_fresh_classified =
        force_fresh_on_error || should_force_fresh_on_playback_error(&err_msg, http_status);
    let confirmed_unavailable = is_confirmed_unavailable_error(&err_msg, http_status, false);
    let allow_client_rotation = snapshot.source_kind == SourceKind::YouTube;
    let decision = {
        let Ok(mut retry) = active_state.retry_state.lock() else {
            return false;
        };
        if confirmed_unavailable {
            retry.mark_exhausted(Some(&snapshot.cache_key));
            obsidian_audio::StreamRetryDecision {
                should_retry: false,
                attempt: retry.consecutive_errors(),
                force_fresh: true,
                backoff_ms: 0,
                just_exhausted: true,
            }
        } else {
            let decision = retry.on_error(
                Some(&snapshot.cache_key),
                force_fresh_classified,
                http_status,
                retry_after_ms,
                allow_client_rotation,
            );
            if !decision.should_retry {
                retry.mark_exhausted(Some(&snapshot.cache_key));
            }
            decision
        }
    };
    if !decision.should_retry {
        StreamContainer::clear(&snapshot.cache_key);
        let user_message = format_terminal_playback_error(&err_msg, http_status, false);
        dev_log!(
            "StreamFallback exhausted: key={} attempt={} http={http_status:?} confirmed_unavailable={confirmed_unavailable} retry_after_ms={retry_after_ms} err={err_msg}",
            snapshot.cache_key,
            decision.attempt
        );
        let _ = app.emit(
            "playback-error",
            PlaybackErrorPayload {
                cache_key: snapshot.cache_key.clone(),
                message: user_message,
                confirmed_unavailable,
            },
        );
        let has_next = app
            .try_state::<QueueState>()
            .and_then(|q| q.manager.read().ok().map(|m| m.peek_next().is_some()))
            .unwrap_or(false);
        let prev_errors = active_state
            .consecutive_track_errors
            .load(Ordering::Acquire);
        if should_advance_on_terminal_error(prev_errors, has_next) {
            active_state
                .consecutive_track_errors
                .fetch_add(1, Ordering::AcqRel);
            let advance_app = app.clone();
            tauri::async_runtime::spawn(async move {
                if advance_app
                    .try_state::<ActiveStreamState>()
                    .is_some_and(|s| !s.is_current_play_seq(fallback_seq))
                {
                    return;
                }
                if let Err(err) = navigate_next(&advance_app, true).await {
                    dev_log!("terminal error auto-advance failed: {err}");
                }
            });
        } else {
            if let Some(audio) = app.try_state::<AudioEngine>() {
                let _ = audio.pause();
            }
            if let Some(media) = app.try_state::<MediaControls>() {
                media.status(PlaybackState::Paused);
            }
        }
        return false;
    }

    if active_state
        .recovering
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return false;
    }

    let raw_resume = position_ms.max(snapshot.last_position_ms);
    let duration_cap = app
        .try_state::<AudioEngine>()
        .and_then(|audio| audio.snapshot().track.map(|t| t.duration_ms))
        .filter(|&d| d > 0);
    let resume_pos = match duration_cap {
        Some(dur) if raw_resume >= dur.saturating_sub(2_000) => 0,
        _ => raw_resume,
    };
    let direct_youtube = if manual_upgrade {
        false
    } else {
        snapshot.direct_youtube
            || snapshot.source_kind != SourceKind::YouTube
            || decision.attempt >= 2
    };
    let force_fresh = decision.force_fresh || force_fresh_on_error;

    dev_log!(
        "StreamFallback triggered: key={} attempt={} direct_yt={direct_youtube} force_fresh={force_fresh} backoff_ms={} resume_ms={resume_pos} err={err_msg}",
        snapshot.cache_key,
        decision.attempt,
        decision.backoff_ms
    );

    tauri::async_runtime::spawn(async move {
        let resolver_opt = app
            .try_state::<ProviderState>()
            .and_then(|p| p.resolver.read().ok().map(|g| Arc::clone(&*g)));
        let Some(resolver) = resolver_opt else {
            if let Some(st) = app.try_state::<ActiveStreamState>() {
                st.recovering.store(false, Ordering::Release);
            }
            return;
        };

        // 1. Invalidate cached URL in stream_cache and record cooldown for real errors.
        resolver.invalidate_cached_stream(&snapshot.cache_key).await;
        if let Some(status) = http_status {
            resolver.cooldowns.record_http(&snapshot.url, status).await;
        }
        if !manual_upgrade || http_status.is_some() {
            resolver.cooldowns.record_url_failure(&snapshot.url).await;
        }

        // 2. Backoff before re-resolving.
        if decision.backoff_ms > 0 {
            tokio::time::sleep(std::time::Duration::from_millis(decision.backoff_ms)).await;
        }

        if app
            .try_state::<ActiveStreamState>()
            .is_some_and(|st| !st.is_current_play_seq(fallback_seq))
        {
            dev_log!(
                "StreamFallback discarded (superseded before resolve): key={}",
                snapshot.cache_key
            );
            return;
        }

        // 3. Resolve next provider/client (forcing direct YouTube fallback when appropriate).
        let resolved = resolver
            .resolve_with_options(&snapshot.candidate, force_fresh, direct_youtube)
            .await;
        handle_monochrome_session_required(&app, &resolver);
        if app
            .try_state::<ActiveStreamState>()
            .is_some_and(|st| !st.is_current_play_seq(fallback_seq))
        {
            dev_log!(
                "StreamFallback discarded (superseded after resolve): key={}",
                snapshot.cache_key
            );
            return;
        }
        match resolved {
            Ok(new_stream) => {
                if let Some(audio) = app.try_state::<AudioEngine>() {
                    let start_ms = if resume_pos > 1_500 { resume_pos } else { 0 };
                    match audio.play_url_for_track(
                        new_stream.url.clone(),
                        new_stream.headers.clone(),
                        start_ms,
                        Some(candidate_video_id(&snapshot.candidate)),
                    ) {
                        Ok(()) => {
                            record_nerd_stats_remote(&app, &new_stream);
                            if let Some(st) = app.try_state::<ActiveStreamState>() {
                                if let Ok(mut guard) = st.active.lock() {
                                    *guard = Some(ActiveStream {
                                        candidate: snapshot.candidate.clone(),
                                        stream: new_stream.clone(),
                                        cache_key: snapshot.cache_key.clone(),
                                        url: new_stream.url.clone(),
                                        source_kind: new_stream.source_kind,
                                        direct_youtube,
                                        last_error_handled: None,
                                        last_position_ms: resume_pos,
                                        stable_since: None,
                                        buffering_since: None,
                                        stall_count: 0,
                                    });
                                }
                            }
                            let _ = app.emit(
                                "stream-fallback",
                                StreamFallbackPayload {
                                    cache_key: snapshot.cache_key.clone(),
                                    attempt: decision.attempt,
                                    direct_youtube,
                                    source_kind: new_stream.source_kind,
                                    resume_position_ms: resume_pos,
                                    reason: err_msg,
                                },
                            );
                            dev_log!(
                                "StreamFallback succeeded: key={} source={:?} direct_yt={direct_youtube} resume_ms={resume_pos}",
                                snapshot.cache_key,
                                new_stream.source_kind
                            );
                        }
                        Err(play_err) => {
                            dev_log!(
                                "StreamFallback play_url failed: key={} err={play_err}",
                                snapshot.cache_key
                            );
                        }
                    }
                }
            }
            Err(resolve_err) => {
                dev_log!(
                    "StreamFallback resolve failed: key={} direct_yt={direct_youtube} err={resolve_err}",
                    snapshot.cache_key
                );
            }
        }

        if let Some(st) = app.try_state::<ActiveStreamState>() {
            if st.is_current_play_seq(fallback_seq) {
                st.recovering.store(false, Ordering::Release);
            }
        }
    });

    true
}

#[derive(Clone, serde::Serialize)]
struct DownloadProgressPayload {
    video_id: String,
    progress: f32,
    status: DownloadStatus,
    local_file_path: Option<String>,
    error: Option<String>,
}

#[derive(Clone, serde::Serialize)]
struct PlaylistTrackView {
    #[serde(flatten)]
    track: PlaylistTrack,
    source: String,
}

fn candidate_video_id(candidate: &TrackCandidate) -> String {
    candidate
        .video_id
        .as_deref()
        .filter(|s| !s.is_empty())
        .or_else(|| (!candidate.provider_id.is_empty()).then_some(candidate.provider_id.as_str()))
        .unwrap_or(&candidate.id)
        .to_owned()
}

fn sanitize_filename(id: &str) -> String {
    let clean: String = id
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else {
                '_'
            }
        })
        .collect();
    if clean.is_empty() {
        "track".to_owned()
    } else {
        clean
    }
}

fn extension_for_stream(stream: &ResolvedStream) -> &'static str {
    let mime = stream.mime_type.to_ascii_lowercase();
    let codec = stream.codec.to_ascii_lowercase();
    if mime.contains("flac") || codec.contains("flac") {
        "flac"
    } else if mime.contains("mp4") || codec.contains("aac") {
        "m4a"
    } else if mime.contains("mpeg") || codec.contains("mp3") {
        "mp3"
    } else if mime.contains("ogg") || codec.contains("opus") {
        "ogg"
    } else if mime.contains("wav") {
        "wav"
    } else {
        "m4a"
    }
}

fn infer_local_stream_meta(path: &Path) -> (AudioQualityTier, &'static str, &'static str) {
    if let Ok(mut file) = std::fs::File::open(path) {
        let mut head = [0u8; 64];
        if let Ok(n) = file.read(&mut head) {
            if let Some(meta) = classify_container_magic(&head[..n]) {
                return meta;
            }
        }
    }
    match path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "flac" => (AudioQualityTier::Lossless, "audio/flac", "flac"),
        "mp3" => (AudioQualityTier::High, "audio/mpeg", "mp3"),
        "ogg" | "opus" => (AudioQualityTier::Standard, "audio/ogg", "opus"),
        "wav" => (AudioQualityTier::Lossless, "audio/wav", "pcm"),
        _ => (AudioQualityTier::High, "audio/mp4", "aac"),
    }
}

fn source_kind_label(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Addon => "addon",
        SourceKind::Monochrome => "monochrome",
        SourceKind::JioSaavn => "jio_saavn",
        SourceKind::YouTube => "you_tube",
    }
}

fn persist_queue_snapshot(db: &Database, queue_state: &QueueState, position_ms: Option<u64>) {
    let (snapshot, progress) = {
        let Ok(mut guard) = queue_state.manager.write() else {
            return;
        };
        if let Some(pos) = position_ms {
            guard.set_position_ms(pos);
        }
        (guard.snapshot(), guard.progress())
    };
    if let Err(error) = save_checkpoint(db.queue_checkpoint_path(), &snapshot) {
        dev_log!("failed to save queue checkpoint: {error}");
    }
    if let Some(progress) = progress {
        if let Err(error) = save_progress(db.queue_progress_path(), &progress) {
            dev_log!("failed to save queue progress: {error}");
        }
    }
}

fn persist_queue_progress(db: &Database, queue_state: &QueueState, position_ms: u64) {
    let progress = {
        let Ok(mut guard) = queue_state.manager.write() else {
            return;
        };
        guard.set_position_ms(position_ms);
        guard.progress()
    };
    if let Some(progress) = progress {
        if let Err(error) = save_progress(db.queue_progress_path(), &progress) {
            dev_log!("failed to save queue progress: {error}");
        }
    }
}

fn parse_source_kind(raw: &str) -> SourceKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "addon" => SourceKind::Addon,
        "monochrome" => SourceKind::Monochrome,
        "jio_saavn" | "jiosaavn" => SourceKind::JioSaavn,
        _ => SourceKind::YouTube,
    }
}

fn entry_to_candidate(entry: &SavedQueueEntry) -> TrackCandidate {
    TrackCandidate {
        id: entry.id.clone(),
        title: entry.title.clone(),
        artist: entry.artist.clone(),
        album: entry.album.clone().unwrap_or_default(),
        duration_ms: entry.duration_seconds.max(0) as u64 * 1_000,
        source_kind: parse_source_kind(&entry.source_kind),
        provider_id: if entry.provider_id.is_empty() {
            entry.id.clone()
        } else {
            entry.provider_id.clone()
        },
        video_id: entry.video_id.clone().or_else(|| Some(entry.id.clone())),
        thumbnail_url: (!entry.art.is_empty()).then(|| entry.art.clone()),
        album_id: entry.album_id.clone(),
        artist_id: entry.artist_id.clone(),
        ..Default::default()
    }
}

fn emit_queue_updated(app: &AppHandle, snapshot: &SavedQueue) {
    let _ = app.emit("queue-updated", snapshot);
}

fn record_nerd_stats_remote(app: &AppHandle, stream: &ResolvedStream) {
    let stats = app.state::<obsidian_providers::NerdStatsState>();
    let container = stream
        .mime_type
        .split('/')
        .nth(1)
        .and_then(|s| s.split(';').next())
        .map(|s| s.trim().to_owned());
    let claimed = stream.claimed_format();
    let media_id = app
        .try_state::<ActiveStreamState>()
        .and_then(|st| st.active.lock().ok().and_then(|g| g.as_ref().map(|a| a.cache_key.clone())));
    if let Some(ref id) = media_id {
        StreamContainer::served(id, &stream.url);
        StreamContainer::record_alternative(id, stream.source_kind != SourceKind::YouTube);
    }
    stats.record(obsidian_providers::NerdStatsSnapshot {
        media_id,
        source_name: Some(source_kind_label(stream.source_kind).to_owned()),
        mime_type: (!stream.mime_type.is_empty()).then(|| stream.mime_type.clone()),
        container,
        codec: (!stream.codec.is_empty()).then(|| stream.codec.clone()),
        bitrate_kbps: claimed.kbps,
        sample_rate_hz: claimed.sample_rate_hz,
        channels: claimed.channels,
        bit_depth: claimed.bit_depth,
        claimed: Some(claimed),
        playback_label: format!("{:?}", stream.quality),
        ..Default::default()
    });
}

fn record_nerd_stats_local(app: &AppHandle, path: &Path, source_name: &str, label: &str) {
    let (_, mime, codec) = infer_local_stream_meta(path);
    let path_str = path.to_string_lossy().into_owned();
    let container = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase());
    let inferred_lossless_codec = obsidian_providers::lossless_codec_from_uri(&path_str);
    let is_lossless = obsidian_providers::is_lossless_mime(mime) || inferred_lossless_codec.is_some();
    let effective_codec = inferred_lossless_codec.unwrap_or(codec);
    let stats = app.state::<obsidian_providers::NerdStatsState>();
    stats.set_active_media_id(Some(&path_str));
    stats.record_playback_state(label);
    stats.record(obsidian_providers::NerdStatsSnapshot {
        media_id: Some(path_str),
        source_name: Some(source_name.to_owned()),
        mime_type: Some(mime.to_owned()),
        container,
        codec: Some(effective_codec.to_owned()),
        claimed: Some(obsidian_providers::ClaimedStreamFormat {
            codec: Some(effective_codec.to_owned()),
            is_lossless,
            ..Default::default()
        }),
        playback_label: label.to_owned(),
        ..Default::default()
    });
}

fn reset_transition_scheduler(app: &AppHandle) {
    if let Some(scheduler) = app.try_state::<TransitionScheduler>() {
        if let Ok(mut slot) = scheduler.active_pair.lock() {
            *slot = None;
        }
        if let Ok(mut slot) = scheduler.prepared_pair.lock() {
            *slot = None;
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InitialStreamPlan {
    UsePrewarmed,
    FastStartThenUpgrade,
    DirectFullResolve,
}

fn select_initial_stream_plan(
    cached_upgrade: Option<&ResolvedStream>,
    candidate_source: SourceKind,
    target_quality: AudioQuality,
) -> InitialStreamPlan {
    if let Some(upgraded) = cached_upgrade {
        if upgraded.quality <= target_quality.max_tier() {
            return InitialStreamPlan::UsePrewarmed;
        }
    }
    if target_quality.is_lossless() && candidate_source != SourceKind::Monochrome {
        InitialStreamPlan::FastStartThenUpgrade
    } else {
        InitialStreamPlan::DirectFullResolve
    }
}

async fn resolve_stream_with_upgrade_plan(
    app: &AppHandle,
    resolver: &Arc<SourceResolver>,
    candidate: &TrackCandidate,
    cache_key: &str,
    target_quality: AudioQuality,
    upgrade_mgr: &Arc<QualityUpgrade>,
) -> Result<(ResolvedStream, bool), String> {
    let cached_upgrade = upgrade_mgr
        .forced_stream(cache_key)
        .filter(|s| !StreamContainer::is_manifest(&s.url));
    let plan = select_initial_stream_plan(
        cached_upgrade.as_ref(),
        candidate.source_kind,
        target_quality,
    );
    let work = async move {
        let result: Result<(ResolvedStream, bool), String> = match plan {
            InitialStreamPlan::UsePrewarmed => {
                let upgraded = cached_upgrade.expect("UsePrewarmed requires cached_upgrade");
                upgrade_mgr.mark_served_directly(cache_key, upgraded.clone());
                dev_log!(
                    "QualityUpgrade consuming prewarmed stream directly: key={cache_key} source={:?} quality={:?}",
                    upgraded.source_kind,
                    upgraded.quality
                );
                Ok((upgraded, false))
            }
            InitialStreamPlan::FastStartThenUpgrade => {
                upgrade_mgr.prepare_fresh_playback_attempt(cache_key);
                match resolver
                    .resolve_for_quality(candidate, target_quality, false, true)
                    .await
                {
                    Ok(fast) => {
                        handle_monochrome_session_required(app, resolver);
                        Ok((fast, true))
                    }
                    Err(_) => {
                        let resolved = resolver
                            .resolve_for_quality(candidate, target_quality, false, false)
                            .await;
                        handle_monochrome_session_required(app, resolver);
                        Ok((resolved.map_err(|e| e.to_string())?, false))
                    }
                }
            }
            InitialStreamPlan::DirectFullResolve => {
                if cached_upgrade.is_none() {
                    upgrade_mgr.prepare_fresh_playback_attempt(cache_key);
                }
                let resolved = resolver
                    .resolve_for_quality(candidate, target_quality, false, false)
                    .await;
                handle_monochrome_session_required(app, resolver);
                Ok((resolved.map_err(|e| e.to_string())?, false))
            }
        };
        match result {
            Ok((stream, should_upgrade)) => {
                if let Some(mime) = StreamContainer::manifest_mime_of(&stream.url) {
                    let reopened = StreamContainer::marked_for_manifest_reopen(&stream.url, mime);
                    dev_log!(
                        "StreamContainer blocked manifest before progressive AudioEngine: key={cache_key} mime={mime} marked={reopened}"
                    );
                    return Err(format!(
                        "Unsupported HLS/DASH manifest stream ({mime}) for progressive desktop playback"
                    ));
                }
                StreamContainer::served(cache_key, &stream.url);
                StreamContainer::record_alternative(
                    cache_key,
                    stream.source_kind != SourceKind::YouTube,
                );
                Ok((stream, should_upgrade))
            }
            Err(e) => Err(e),
        }
    };
    tokio::time::timeout(
        std::time::Duration::from_millis(STREAM_RESOLVE_TIMEOUT_MS),
        work,
    )
    .await
    .unwrap_or_else(|_| {
        dev_log!("Stream resolution timed out after {STREAM_RESOLVE_TIMEOUT_MS}ms for {cache_key}");
        Err(format!(
            "Stream resolution timed out after {STREAM_RESOLVE_TIMEOUT_MS}ms for {cache_key}"
        ))
    })
}

fn active_upgrade_window_ids(queue: &QueueManager) -> std::collections::HashSet<String> {
    let mut ids = std::collections::HashSet::with_capacity(4);
    let Some(cur) = queue.current_index() else {
        return ids;
    };
    let indices = [
        Some(cur),
        cur.checked_sub(1),
        (cur + 1 < queue.len()).then_some(cur + 1),
        (cur + 2 < queue.len()).then_some(cur + 2),
    ];
    for idx in indices.into_iter().flatten() {
        if let Some(entry) = queue.entry_at(idx) {
            if !entry.id.is_empty() {
                ids.insert(entry.id.clone());
            }
        }
    }
    ids
}

#[allow(clippy::too_many_arguments)]
fn spawn_background_quality_upgrade(
    app: &AppHandle,
    resolver: Arc<SourceResolver>,
    upgrade_mgr: Arc<QualityUpgrade>,
    candidate: TrackCandidate,
    initial_stream: ResolvedStream,
    cache_key: String,
    target_quality: AudioQuality,
    req_seq: u64,
    started_fast: bool,
) {
    if let Some(shelved) = upgrade_mgr.shelved_for(&cache_key) {
        if StreamContainer::last_served_url(&cache_key).as_deref() == Some(shelved.url.as_str()) {
            upgrade_mgr.mark_served_directly(&cache_key, shelved);
            return;
        }
    }
    let wants_dolby = app
        .try_state::<AppSettingsState>()
        .and_then(|s| s.0.read().ok().map(|g| g.dolby_atmos))
        .unwrap_or(false);
    let eligible = if started_fast {
        upgrade_mgr.should_probe_upgrade_with_dolby(
            &cache_key,
            &initial_stream,
            target_quality,
            wants_dolby,
        )
    } else {
        upgrade_mgr.adopt_unresolved(&cache_key, &initial_stream, target_quality, wants_dolby)
    };
    if !eligible {
        return;
    }
    if !upgrade_mgr.begin_probe(&cache_key) {
        return;
    }
    if let Some(stats) = app.try_state::<obsidian_providers::NerdStatsState>() {
        stats.on_lossless_race_start(&cache_key);
    }
    let up_app = app.clone();
    let task_mgr = Arc::clone(&upgrade_mgr);
    let task_key = cache_key.clone();
    let handle = tauri::async_runtime::spawn(async move {
        let mut res = resolver
            .upgrade_for(&candidate, &initial_stream, target_quality, wants_dolby)
            .await;
        handle_monochrome_session_required(&up_app, &resolver);
        // Two-stage lossless follow-up: if first upgrade is lossy (e.g. 320 kbps) while
        // lossless/Atmos was requested, try upgrading directly to lossless in one clean swap.
        if let Some(ref intermediate) = res {
            if QualityUpgrade::needs_lossless_follow_up(intermediate, target_quality, wants_dolby) {
                if let Some(lossless) = resolver
                    .upgrade_for(&candidate, intermediate, target_quality, wants_dolby)
                    .await
                {
                    if obsidian_providers::worth_swapping(
                        &lossless,
                        intermediate,
                        wants_dolby,
                        target_quality.is_lossless(),
                    ) && obsidian_providers::same_recording_as(
                        lossless.effective_duration_sec(),
                        initial_stream.effective_duration_sec(),
                    ) {
                        res = Some(lossless);
                    }
                }
            }
        }
        match res {
            Some(better)
                if obsidian_providers::worth_swapping(
                    &better,
                    &initial_stream,
                    wants_dolby,
                    target_quality.is_lossless(),
                ) && obsidian_providers::same_recording_as(
                    better.effective_duration_sec(),
                    initial_stream.effective_duration_sec(),
                ) =>
            {
                task_mgr.finish_probe(&task_key, Some(better.clone()));
                let apply_token = task_mgr.begin_applying(&task_key);
                let still_current = up_app
                    .try_state::<ActiveStreamState>()
                    .filter(|st| st.is_current_play_seq(req_seq))
                    .and_then(|st| {
                        st.active.lock().ok().and_then(|g| {
                            g.as_ref()
                                .filter(|a| a.cache_key == task_key)
                                .map(|a| a.last_position_ms)
                        })
                    });
                if let Some(last_pos) = still_current {
                    if let Some(audio) = up_app.try_state::<AudioEngine>() {
                        let playback_cfg = up_app
                            .try_state::<PlaybackSettingsState>()
                            .and_then(|s| s.0.read().ok().map(|g| g.clone()))
                            .unwrap_or_default();
                        let snap = audio.snapshot();
                        let reserve_ms = effective_hot_swap_reserve_ms(&playback_cfg);
                        if snap.state == PlaybackState::Paused {
                            dev_log!(
                                "QualityUpgrade hot-swap deferred while paused: key={task_key}; keeping shelved"
                            );
                        } else if snap.duration_ms > 0
                            && snap.duration_ms.saturating_sub(snap.position_ms) < reserve_ms
                        {
                            task_mgr.force(&task_key, better.clone());
                            task_mgr.unshelve(&task_key);
                            dev_log!(
                                "QualityUpgrade hot-swap yielded to preserve transition window: key={task_key} remaining_ms={} reserve_ms={reserve_ms}",
                                snap.duration_ms.saturating_sub(snap.position_ms)
                            );
                        } else {
                            task_mgr.begin_audition(&task_key);
                            let audio_clone = (*audio).clone();
                            let swap_url = better.url.clone();
                            let swap_headers = better.headers.clone();
                            let swap_result = tokio::task::spawn_blocking(move || {
                                audio_clone.hot_swap_url(swap_url, swap_headers)
                            })
                            .await
                            .map_err(|e| format!("hot-swap task failed: {e}"))
                            .and_then(|inner| inner);
                            task_mgr.end_audition(&task_key);
                            match swap_result {
                                Ok(aligned_ms) => {
                                    let resume_pos = aligned_ms.max(last_pos);
                                    task_mgr.confirm_upgrade_applied(
                                        &task_key,
                                        better.quality,
                                        target_quality,
                                    );
                                    record_nerd_stats_remote(&up_app, &better);
                                    if let Some(st) = up_app.try_state::<ActiveStreamState>() {
                                        if let Ok(mut g) = st.active.lock() {
                                            if let Some(ref mut active) = *g {
                                                if active.cache_key == task_key {
                                                    active.stream = better.clone();
                                                    active.url = better.url.clone();
                                                    active.source_kind = better.source_kind;
                                                    active.last_position_ms = resume_pos;
                                                }
                                            }
                                        }
                                    }
                                    let _ = up_app.emit(
                                        "quality-upgraded",
                                        QualityUpgradedPayload {
                                            cache_key: task_key.clone(),
                                            source_kind: better.source_kind,
                                            quality: better.quality,
                                            codec: better.codec.clone(),
                                            resume_position_ms: resume_pos,
                                        },
                                    );
                                    dev_log!(
                                        "QualityUpgrade seamless hot-swap complete: key={task_key} {:?} -> {:?} aligned_ms={aligned_ms}",
                                        initial_stream.quality,
                                        better.quality
                                    );
                                }
                                Err(err) => {
                                    if err.contains("aborted") || err.contains("skipped") {
                                        task_mgr.unshelve(&task_key);
                                    } else {
                                        task_mgr.clear_unapplied_upgrade(&task_key, &better.url);
                                        resolver.cooldowns.record_url_failure(&better.url).await;
                                        if !task_mgr.try_consume_auto_retry(&task_key) {
                                            task_mgr.refuse(&task_key);
                                        }
                                    }
                                    dev_log!(
                                        "QualityUpgrade hot-swap failed: key={task_key} url={} err={err}",
                                        better.url
                                    );
                                }
                            }
                        }
                    }
                }
                task_mgr.end_applying(&task_key, Some(apply_token));
                if !task_mgr.is_scanning_or_applying(&task_key) {
                    if let Some(stats) = up_app.try_state::<obsidian_providers::NerdStatsState>() {
                        stats.on_lossless_race_end(&task_key);
                    }
                }
            }
            _ => {
                task_mgr.finish_probe(&task_key, None);
                if !task_mgr.is_scanning_or_applying(&task_key) {
                    if let Some(stats) = up_app.try_state::<obsidian_providers::NerdStatsState>() {
                        stats.on_lossless_race_end(&task_key);
                    }
                }
            }
        }
    });
    upgrade_mgr.register_running_task(&cache_key, handle.inner().abort_handle());
}

async fn play_queue_entry(app: &AppHandle, entry: &SavedQueueEntry) -> Result<(), String> {
    let audio = app.state::<AudioEngine>();
    let media = app.state::<MediaControls>();
    let db = app.state::<Database>();
    let queue = app.state::<QueueState>();
    let req_seq = app
        .try_state::<ActiveStreamState>()
        .map(|s| s.next_play_seq())
        .unwrap_or(0);
    reset_transition_scheduler(app);
    // Stop outgoing audio and update metadata immediately on track switch
    // so the previous track never keeps playing while the next resolves.
    let _ = audio.stop();
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        active_state.recovering.store(false, Ordering::Release);
        if let Ok(mut active) = active_state.active.lock() {
            *active = None;
        }
    }
    media.loaded_meta(
        &entry.title,
        if entry.artist.is_empty() { "Unknown Artist" } else { &entry.artist },
        entry.album.as_deref().unwrap_or("Basalt Music"),
        (!entry.art.is_empty()).then(|| entry.art.clone()),
    );

    if entry.source_kind == "local" && Path::new(&entry.provider_id).is_file() {
        audio.play_file(entry.provider_id.clone())?;
        record_nerd_stats_local(app, Path::new(&entry.provider_id), "local", "Local File");
        let _ = db.record_play(&entry.provider_id, &entry.title, &entry.artist, &entry.art, "local");
        persist_queue_snapshot(&db, &queue, Some(0));
        return Ok(());
    }

    let candidate = entry_to_candidate(entry);
    let video_id = candidate_video_id(&candidate);
    if let Ok(Some(record)) = db.get_completed_download(&video_id) {
        if let Some(local_path) = record.local_file_path {
            if Path::new(&local_path).is_file() {
                let art_url = record
                    .local_artwork_path
                    .filter(|p| Path::new(p).is_file())
                    .or_else(|| candidate.thumbnail_url.clone());
                record_nerd_stats_local(app, Path::new(&local_path), "offline", "Offline Cache");
                audio.play_file(local_path)?;
                media.loaded_meta(
                    &candidate.title,
                    &candidate.artist,
                    if candidate.album.is_empty() {
                        "Offline Library"
                    } else {
                        &candidate.album
                    },
                    art_url,
                );
                let _ = db.record_play(
                    &video_id,
                    &candidate.title,
                    &candidate.artist,
                    &entry.art,
                    source_kind_label(candidate.source_kind),
                );
                persist_queue_snapshot(&db, &queue, Some(0));
                return Ok(());
            }
        }
    }

    let resolver = {
        let providers = app.state::<ProviderState>();
        let guard = providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?;
        Arc::clone(&*guard)
    };
    let (target_quality, upgrade_mgr) = app
        .try_state::<QualitySettingsState>()
        .map(|qs| {
            let q = qs
                .streaming_quality
                .read()
                .map(|g| *g)
                .unwrap_or_default();
            (q, Arc::clone(&qs.upgrade))
        })
        .unwrap_or_else(|| (AudioQuality::MonochromeLossless, Arc::new(QualityUpgrade::new())));
    let cache_key = SourceResolver::cache_key_for(&candidate);
    if let Some(stats) = app.try_state::<obsidian_providers::NerdStatsState>() {
        stats.set_active_media_id(Some(&cache_key));
        stats.record_playback_state("Resolving");
    }
    upgrade_mgr.prepare_fresh_playback_attempt(&cache_key);
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        if let Ok(mut retry) = active_state.retry_state.lock() {
            retry.on_user_play_requested(Some(&cache_key));
            retry.on_track_changed(Some(&cache_key));
        }
    }
    let (stream, started_fast) = resolve_stream_with_upgrade_plan(
        app,
        &resolver,
        &candidate,
        &cache_key,
        target_quality,
        &upgrade_mgr,
    )
    .await?;
    if app
        .try_state::<ActiveStreamState>()
        .is_some_and(|s| !s.is_current_play_seq(req_seq))
    {
        dev_log!("discarding superseded play_queue_entry for {:?}", candidate.title);
        return Ok(());
    }
    record_nerd_stats_remote(app, &stream);
    audio.play_url_for_track(
        stream.url.clone(),
        stream.headers.clone(),
        0,
        Some(candidate_video_id(&candidate)),
    )?;
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        active_state.recovering.store(false, Ordering::Release);
        if let Ok(mut active) = active_state.active.lock() {
            *active = Some(ActiveStream {
                candidate: candidate.clone(),
                stream: stream.clone(),
                cache_key: cache_key.clone(),
                url: stream.url.clone(),
                source_kind: stream.source_kind,
                direct_youtube: false,
                last_error_handled: None,
                last_position_ms: 0,
                stable_since: None,
                buffering_since: None,
                stall_count: 0,
            });
        }
    }
    if let Some(queue_state) = app.try_state::<QueueState>() {
        if let Ok(mgr) = queue_state.manager.read() {
            let mut keep = active_upgrade_window_ids(&mgr);
            keep.insert(cache_key.clone());
            upgrade_mgr.cancel_stale_searches(&keep);
        }
    }
    spawn_background_quality_upgrade(
        app,
        Arc::clone(&resolver),
        Arc::clone(&upgrade_mgr),
        candidate.clone(),
        stream.clone(),
        cache_key,
        target_quality,
        req_seq,
        started_fast,
    );
    media.loaded_meta(
        &candidate.title,
        &candidate.artist,
        if candidate.album.is_empty() {
            source_kind_label(stream.source_kind)
        } else {
            &candidate.album
        },
        candidate.thumbnail_url.clone(),
    );
    let _ = db.record_play(
        &video_id,
        &candidate.title,
        &candidate.artist,
        &entry.art,
        source_kind_label(stream.source_kind),
    );
    persist_queue_snapshot(&db, &queue, Some(0));
    let prewarm_app = app.clone();
    tauri::async_runtime::spawn(async move {
        prewarm_next_track(&prewarm_app).await;
    });
    Ok(())
}

async fn resume_saved_playback(app: AppHandle) {
    // Wait briefly for the frontend's initial set_provider_config IPC so Addon/JioSaavn/session
    // settings are active before attempting to resolve the saved queue entry.
    {
        let providers = app.state::<ProviderState>();
        if !providers.config_initialized.load(Ordering::Acquire) {
            let notify = Arc::clone(&providers.config_ready);
            let _ = tokio::time::timeout(
                std::time::Duration::from_millis(2_500),
                notify.notified(),
            )
            .await;
        }
    }
    let entry = {
        let queue = app.state::<QueueState>();
        let Ok(manager) = queue.manager.read() else {
            dev_log!("startup resume skipped: queue state unavailable");
            return;
        };
        let snapshot = manager.snapshot();
        let Some(index) = snapshot.index_of_entry(snapshot.current_entry.as_deref()) else {
            return;
        };
        (snapshot.entries[index].clone(), snapshot.position_ms)
    };

    let (entry, position_ms) = entry;
    if let Err(error) = play_queue_entry(&app, &entry).await {
        dev_log!("startup resume failed to open {:?}: {error}", entry.title);
        return;
    }
    if position_ms == 0 {
        dev_log!("startup resume opened {:?} at start", entry.title);
        return;
    }

    let audio = app.state::<AudioEngine>();
    // play_url hands decoding to a worker; wait briefly for duration metadata before
    // applying the saved position so the seek is clamped against the loaded track.
    for _ in 0..100 {
        let duration_ms = audio.snapshot().duration_ms;
        if duration_ms > 0 {
            let target_ms = position_ms.min(duration_ms.saturating_sub(1_000));
            if let Err(error) = audio.seek(target_ms) {
                dev_log!("startup resume seek failed: {error}");
            } else {
                persist_queue_progress(
                    &app.state::<Database>(),
                    &app.state::<QueueState>(),
                    target_ms,
                );
                dev_log!("startup resume restored position_ms={target_ms}");
            }
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    dev_log!("startup resume opened {:?} but duration was unavailable; position not restored", entry.title);
}

async fn fill_radio_queue(app: &AppHandle) -> Result<usize, String> {
    let queue = app.state::<QueueState>();
    if queue
        .radio_fetching
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .is_err()
    {
        return Ok(0);
    }

    let result = async {
        let (snapshot, feedback, continuation_token, needs_more) = {
            let guard = queue.manager.read().map_err(|_| "queue state unavailable")?;
            let snapshot = guard.snapshot();
            let current = guard.current_index().unwrap_or(0);
            let needs_more = guard.is_radio_mode()
                && snapshot.entries.len().saturating_sub(current + 1) < 2;
            (
                snapshot,
                guard.feedback_entries(),
                guard.continuation_token().map(ToOwned::to_owned),
                needs_more,
            )
        };
        if !needs_more {
            return Ok(0);
        }
        let Some(seed) = snapshot
            .entries
            .iter()
            .rev()
            .find(|entry| !entry.artist.trim().is_empty() || !entry.title.trim().is_empty())
        else {
            return Ok(0);
        };

        let resolver = {
            let providers = app.state::<ProviderState>();
            let guard = providers
                .resolver
                .read()
                .map_err(|_| "provider state unavailable")?;
            Arc::clone(&*guard)
        };
        let seed_vid = seed
            .video_id
            .as_deref()
            .or(Some(seed.provider_id.as_str()));
        let radio_page = resolver
            .get_radio_tracks(
                seed_vid,
                &seed.title,
                &seed.artist,
                continuation_token.as_deref(),
            )
            .await;
        let next_continuation = radio_page.continuation_token;
        let candidates = radio_page.results;
        let source: Vec<RecommendationTrack> = snapshot
            .entries
            .iter()
            .map(|entry| RecommendationTrack {
                id: entry
                    .video_id
                    .clone()
                    .unwrap_or_else(|| entry.id.clone()),
                title: entry.title.clone(),
                artist: entry.artist.clone(),
                album: entry.album.clone(),
                language: entry.language.clone(),
                genre: None,
            })
            .collect();
        let profile = RecommendationProfile::new(&source);
        let avoid_ids: std::collections::HashSet<String> = snapshot
            .entries
            .iter()
            .flat_map(|entry| {
                [
                    Some(entry.id.clone()),
                    entry.provider_id.clone().into(),
                    entry.video_id.clone(),
                ]
                .into_iter()
                .flatten()
            })
            .collect();
        let mut affinity = HashMap::new();
        for (_, artist, score) in feedback {
            *affinity.entry(normalize_artist(&artist)).or_insert(0) += score;
        }
        let recommendation_tracks: Vec<RecommendationTrack> = candidates
            .iter()
            .map(|candidate| RecommendationTrack {
                id: candidate_video_id(candidate),
                title: candidate.title.clone(),
                artist: candidate.artist.clone(),
                album: (!candidate.album.is_empty()).then(|| candidate.album.clone()),
                language: None,
                genre: None,
            })
            .collect();
        let ranked_ids = profile.rank(&recommendation_tracks, 12, &affinity, &avoid_ids, 2);
        let mut seen = std::collections::HashSet::new();
        let entries: Vec<SavedQueueEntry> = ranked_ids
            .iter()
            .filter_map(|id| {
                let candidate = candidates
                    .iter()
                    .find(|candidate| candidate_video_id(candidate) == *id)?;
                if !seen.insert(id.clone()) {
                    return None;
                }
                Some(make_saved_entry(
                    candidate,
                    source_kind_label(candidate.source_kind),
                    Some(id.clone()),
                    -1,
                    false,
                    false,
                ))
            })
            .collect();
        if entries.is_empty() {
            return Ok(0);
        }
        let (added, updated) = {
            let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
            guard.set_continuation_token(next_continuation);
            let added = guard.append_radio_entries(entries);
            (added, guard.snapshot())
        };
        if added > 0 {
            let db = app.state::<Database>();
            persist_queue_snapshot(&db, &queue, None);
            emit_queue_updated(app, &updated);
        }
        Ok(added)
    }
    .await;
    queue.radio_fetching.store(false, Ordering::Release);
    result
}

async fn prewarm_next_track(app: &AppHandle) {
    // Mirror reference-android: pause background prewarms while GlobalBotBreaker is open.
    if let Some(providers) = app.try_state::<ProviderState>() {
        if providers.breaker.remaining_ms().await > 0 {
            return;
        }
    }
    let next_entry = {
        let queue = app.state::<QueueState>();
        let Ok(manager) = queue.manager.read() else { return };
        if manager.repeat_mode() == RepeatMode::One {
            return;
        }
        let snapshot = manager.snapshot();
        let Some(index) = snapshot.index_of_entry(snapshot.current_entry.as_deref()) else { return };
        snapshot.entries.get(index + 1).cloned().or_else(|| {
            (manager.repeat_mode() == RepeatMode::All)
                .then(|| snapshot.entries.first().cloned())
                .flatten()
        })
    };
    let Some(entry) = next_entry else { return };
    if entry.source_kind == "local" && Path::new(&entry.provider_id).is_file() {
        return;
    }
    let candidate = entry_to_candidate(&entry);
    let video_id = candidate_video_id(&candidate);
    let db = app.state::<Database>();
    if let Ok(Some(record)) = db.get_completed_download(&video_id) {
        if record.local_file_path.as_deref().is_some_and(|p| Path::new(p).is_file()) {
            return;
        }
    }
    let resolver = {
        let providers = app.state::<ProviderState>();
        let Ok(guard) = providers.resolver.read() else { return };
        Arc::clone(&*guard)
    };
    // 1. Prewarm fast/standard stream cache (mirrors AudioStreamRepository.prewarm).
    resolver.prewarm(&candidate).await;

    // 2. Mirror QualityUpgrade.prewarmNext: prewarm the lossless stream for the next
    //    track in background so it starts or enters AutoMix standby at lossless directly.
    let (target_quality, upgrade_mgr) = app
        .try_state::<QualitySettingsState>()
        .map(|qs| {
            let q = qs.streaming_quality.read().map(|g| *g).unwrap_or_default();
            (q, Arc::clone(&qs.upgrade))
        })
        .unwrap_or_else(|| (AudioQuality::MonochromeLossless, Arc::new(QualityUpgrade::new())));
    if !target_quality.is_lossless() || candidate.source_kind == SourceKind::Monochrome {
        return;
    }
    let cache_key = SourceResolver::cache_key_for(&candidate);
    if upgrade_mgr.forced_stream(&cache_key).is_some() || upgrade_mgr.has_recent_verdict(&cache_key) {
        return;
    }
    if !upgrade_mgr.begin_probe(&cache_key) {
        return;
    }
    let prewarm_res = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        resolver.resolve_for_quality(&candidate, target_quality, false, false),
    )
    .await;
    handle_monochrome_session_required(app, &resolver);
    match prewarm_res {
        Ok(Ok(stream)) if stream.quality > AudioQualityTier::Standard => {
            dev_log!(
                "QualityUpgrade prewarmed next lossless stream: key={cache_key} quality={:?} source={:?}",
                stream.quality,
                stream.source_kind
            );
            upgrade_mgr.finish_probe(&cache_key, Some(stream));
        }
        _ => {
            upgrade_mgr.finish_probe(&cache_key, None);
        }
    }
}

async fn navigate_next(app: &AppHandle, auto_transition: bool) -> Result<Option<SavedQueueEntry>, String> {
    // Manual-skip crossfade: when AutoMix is enabled and the standby deck is already
    // pre-buffered for the next track, perform a snappy crossfade instead of hard-reloading.
    if !auto_transition {
        let playback_cfg = app
            .state::<PlaybackSettingsState>()
            .0
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        let audio = app.state::<AudioEngine>();
        let playback = audio.snapshot();
        if playback_cfg.automix_enabled
            && playback.state == obsidian_audio::PlaybackState::Playing
            && playback.standby_ready
            && !playback.crossfading
        {
            let matched_pair = {
                let queue = app.state::<QueueState>();
                let guard = queue.manager.read().ok();
                guard.and_then(|manager| {
                    let snap = manager.snapshot();
                    let idx = snap.index_of_entry(snap.current_entry.as_deref())?;
                    let curr = snap.entries.get(idx)?;
                    let upcoming = snap.entries.get(idx + 1).or_else(|| {
                        (manager.repeat_mode() == RepeatMode::All)
                            .then(|| snap.entries.first())
                            .flatten()
                    })?;
                    let pair = format!("{}:{}", curr.entry, upcoming.entry);
                    let sched = app.state::<TransitionScheduler>();
                    let prepared = sched.prepared_pair.lock().ok().and_then(|p| p.clone());
                    (prepared.as_deref() == Some(&pair)).then_some(pair)
                })
            };
            if let Some(pair) = matched_pair {
                let style = parse_crossfade_style(&playback_cfg.crossfade_style);
                let fade_ms = playback_cfg.crossfade_ms.clamp(1_200, 4_000);
                if audio.trigger_crossfade(style, fade_ms).is_ok() {
                    let (next, snapshot) = {
                        let queue = app.state::<QueueState>();
                        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
                        let next = guard.advance_next(false);
                        (next, guard.snapshot())
                    };
                    if let Some(ref entry) = next {
                        let next_id = entry.video_id.as_deref().unwrap_or(&entry.id);
                        app.state::<MediaControls>().loaded_meta(
                            &entry.title,
                            if entry.artist.is_empty() { "Unknown Artist" } else { &entry.artist },
                            entry.album.as_deref().unwrap_or("Basalt Music"),
                            (!entry.art.is_empty()).then(|| entry.art.clone()),
                        );
                        let db = app.state::<Database>();
                        let _ = db.record_play(
                            next_id,
                            &entry.title,
                            &entry.artist,
                            &entry.art,
                            if entry.source_kind.is_empty() { "crossfade" } else { &entry.source_kind },
                        );
                        persist_queue_snapshot(&db, &app.state::<QueueState>(), Some(0));
                    }
                    emit_queue_updated(app, &snapshot);
                    let sched = app.state::<TransitionScheduler>();
                    if let Ok(mut slot) = sched.active_pair.lock() { *slot = Some(pair); }
                    if let Ok(mut slot) = sched.prepared_pair.lock() { *slot = None; }
                    if let Ok(mut slot) = sched.preparing_pair.lock() { *slot = None; }
                    let refill_app = app.clone();
                    tauri::async_runtime::spawn(async move {
                        if let Err(error) = fill_radio_queue(&refill_app).await {
                            dev_log!("radio refill after manual crossfade failed: {error}");
                        }
                        prewarm_next_track(&refill_app).await;
                    });
                    return Ok(next);
                }
            }
        }
    }

    let (next, snapshot) = {
        let queue = app.state::<QueueState>();
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        let next = guard.advance_next(auto_transition);
        (next, guard.snapshot())
    };
    // Emit immediately so dock/player switch name & artwork without waiting for network.
    emit_queue_updated(app, &snapshot);
    if let Some(ref entry) = next {
        play_queue_entry(app, entry).await?;
    } else if let Err(error) = fill_radio_queue(app).await {
        dev_log!("radio continuation lookup failed: {error}");
    } else {
        let (refilled, refilled_snap) = {
            let queue = app.state::<QueueState>();
            let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
            let next = guard.advance_next(auto_transition);
            (next, guard.snapshot())
        };
        emit_queue_updated(app, &refilled_snap);
        if let Some(ref entry) = refilled {
            play_queue_entry(app, entry).await?;
        }
        return Ok(refilled);
    }
    let refill_app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = fill_radio_queue(&refill_app).await {
            dev_log!("radio refill after skip failed: {error}");
        }
    });
    Ok(next)
}

async fn navigate_previous(app: &AppHandle) -> Result<Option<SavedQueueEntry>, String> {
    let queue = app.state::<QueueState>();
    let rapid = {
        let now = std::time::Instant::now();
        let mut last = queue
            .last_prev_click
            .lock()
            .map_err(|_| "queue state unavailable")?;
        let rapid = last.is_some_and(|prev| now.duration_since(prev) < std::time::Duration::from_millis(1200));
        *last = Some(now);
        rapid
    };
    let pos_ms = app.state::<AudioEngine>().snapshot().position_ms;
    let (action, snapshot) = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        let action = guard.advance_previous(pos_ms, rapid);
        (action, guard.snapshot())
    };
    emit_queue_updated(app, &snapshot);
    let result = match action {
        PreviousAction::Restart => {
            app.state::<AudioEngine>().seek(0)?;
            persist_queue_progress(&app.state::<Database>(), &queue, 0);
            None
        }
        PreviousAction::Play(entry) => {
            play_queue_entry(app, &entry).await?;
            Some(entry)
        }
        PreviousAction::None => None,
    };
    Ok(result)
}

fn make_saved_entry(
    candidate: &TrackCandidate,
    source_kind: &str,
    video_id: Option<String>,
    rank: i32,
    downloaded: bool,
    manual: bool,
) -> SavedQueueEntry {
    let art = candidate
        .thumbnail_url
        .as_deref()
        .map(sanitize_art_url)
        .unwrap_or_default();
    SavedQueueEntry {
        entry: generate_entry_id(),
        id: candidate.id.clone(),
        title: candidate.title.clone(),
        artist: candidate.artist.clone(),
        art,
        rank,
        video: false,
        downloaded,
        manual,
        album: (!candidate.album.is_empty()).then(|| candidate.album.clone()),
        language: None,
        duration_seconds: (candidate.duration_ms / 1_000) as i32,
        album_id: None,
        artist_id: None,
        source_kind: source_kind.to_owned(),
        provider_id: candidate.provider_id.clone(),
        video_id,
    }
}

fn make_resolver(
    registry: &SourceRegistry,
    config: &ProviderConfig,
    breaker: Arc<GlobalBotBreaker>,
    cooldowns: Arc<Cooldowns>,
) -> Arc<SourceResolver> {
    let providers = registry.active_for_playback(Arc::clone(&breaker), config.monochrome_session.clone());
    Arc::new(SourceResolver::with_state(providers, breaker, cooldowns))
}

fn make_download_resolver(
    registry: &SourceRegistry,
    config: &ProviderConfig,
    breaker: Arc<GlobalBotBreaker>,
    cooldowns: Arc<Cooldowns>,
    dl_quality: DownloadQuality,
) -> Arc<SourceResolver> {
    let allow_monochrome_downloads = dl_quality == DownloadQuality::MonochromeLossless;
    let providers = registry.active_for_downloads(
        Arc::clone(&breaker),
        config.monochrome_session.clone(),
        allow_monochrome_downloads,
    );
    Arc::new(SourceResolver::with_state(providers, breaker, cooldowns))
}

/// Mirrors `MonochromeSource.kt`: when Monochrome rejects playback with HTTP 401 / SESSION_REQUIRED,
/// clear the stale session token from runtime + persisted `auth_state.json` and notify the UI to
/// re-verify Turnstile under Profile -> Native Lossless.
fn handle_monochrome_session_required(app: &AppHandle, resolver: &SourceResolver) {
    if !resolver.take_monochrome_session_required() {
        return;
    }
    let mut cleared_existing = false;
    if let Some(providers) = app.try_state::<ProviderState>() {
        let updated_config = providers.config.write().ok().and_then(|mut cfg| {
            if cfg.monochrome_session.is_some() {
                cfg.monochrome_session = None;
                cleared_existing = true;
                Some(cfg.clone())
            } else {
                None
            }
        });
        if let Some(config) = updated_config {
            if let Ok(mut res_guard) = providers.resolver.write() {
                *res_guard = make_resolver(
                    &providers.registry,
                    &config,
                    Arc::clone(&providers.breaker),
                    Arc::clone(&providers.cooldowns),
                );
            }
        }
    }
    if let Some(auth) = app.try_state::<auth_bridge::AuthBridgeState>() {
        auth.set_monochrome_expires(None);
        if cleared_existing {
            if let Some(db) = app.try_state::<Database>() {
                let _ = auth_bridge::save_persisted_auth(
                    &auth_bridge::auth_state_path(db.data_dir()),
                    &auth.export_persisted(None),
                );
            }
        }
    }
    diagnostics::record_event(
        "WARN",
        "providers",
        if cleared_existing {
            "Monochrome session expired/rejected (HTTP 401) — cleared saved session; re-verify under Profile -> Native Lossless"
        } else {
            "Monochrome session required (HTTP 401) — verify under Profile -> Native Lossless for FLAC lossless"
        },
    );
    let _ = app.emit("monochrome-session-required", ());
}

#[tauri::command]
async fn search_tracks(
    query: String,
    filter: Option<String>,
    continuation_token: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<SearchPage, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(SearchPage::default());
    }
    dev_log!("IPC search_tracks query_chars={}", trimmed.chars().count());
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    let filter_params = match filter.as_deref().map(str::to_ascii_uppercase).as_deref() {
        Some("SONGS") => Some("EgWKAQIIAWoKEAkQChAFEAMQBA=="),
        Some("VIDEOS") => Some("EgWKAQIQAWoKEAkQChAFEAMQBA=="),
        Some("ALBUMS") => Some("EgWKAQIYAWoKEAkQChAFEAMQBA=="),
        Some("ARTISTS") => Some("EgWKAQIgAWoKEAkQChAFEAMQBA=="),
        Some("PLAYLISTS") => Some("EgWKAQIoAWoKEAkQChAFEAMQBA=="),
        _ => None,
    };
    let page = resolver
        .search_page(trimmed, filter_params, continuation_token.as_deref())
        .await;
    dev_log!("IPC search_tracks completed results={}", page.results.len());
    Ok(page)
}

#[tauri::command]
async fn browse_entity(
    browse_id: String,
    item_type: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<BrowseEntityDetail, String> {
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    resolver
        .browse_entity(&browse_id, item_type.as_deref())
        .await
        .map_err(|e| e.to_string())
}


#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct PlaylistImportResult {
    playlist_id: i64,
    playlist_name: String,
    reconciliation: ImportReconciliation,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CanvasFetchResponse {
    url: Option<String>,
    needs_auth: bool,
    reason: Option<String>,
}

#[tauri::command]
async fn fetch_spotify_canvas(
    app: AppHandle,
    title: String,
    artist: String,
    album: Option<String>,
    auth_bridge: State<'_, auth_bridge::AuthBridgeState>,
) -> Result<CanvasFetchResponse, String> {
    let (mut access_opt, mut client_opt) = auth_bridge.spotify_tokens();
    if access_opt.is_none() {
        if auth_bridge.get_spotify_sp_dc().is_some() {
            dev_log!("Spotify Canvas: auto-harvesting token from saved sp_dc");
            match auth_bridge.harvest_spotify_token(&app).await {
                Ok(tok) => {
                    access_opt = Some(tok.access_token);
                    if let Ok(ct) = auth_bridge.mint_spotify_client_token().await {
                        client_opt = Some(ct);
                    }
                }
                Err(e) => {
                    dev_log!("Spotify Canvas: auto-harvest failed: {e}");
                    return Ok(CanvasFetchResponse {
                        url: None,
                        needs_auth: true,
                        reason: Some(format!("Spotify session refresh needed: {e}")),
                    });
                }
            }
        } else {
            return Ok(CanvasFetchResponse {
                url: None,
                needs_auth: true,
                reason: Some("Link Spotify sp_dc in Sources & Sync → Auth Bridge to enable Canvas.".to_owned()),
            });
        }
    } else if client_opt.is_none() {
        if let Ok(ct) = auth_bridge.mint_spotify_client_token().await {
            client_opt = Some(ct);
        }
    }

    let access = access_opt.unwrap_or_default();
    match fetch_spotify_canvas_url(&title, &artist, album.as_deref(), &access, client_opt.as_deref()).await {
        Ok(Some(url)) => {
            dev_log!("Spotify Canvas resolved for \"{title}\"");
            Ok(CanvasFetchResponse {
                url: Some(url),
                needs_auth: false,
                reason: None,
            })
        }
        Ok(None) => Ok(CanvasFetchResponse {
            url: None,
            needs_auth: false,
            reason: Some("No Spotify Canvas available for this track.".to_owned()),
        }),
        Err(e) => {
            dev_log!("Spotify Canvas lookup error for \"{title}\": {e}");
            Ok(CanvasFetchResponse {
                url: None,
                needs_auth: false,
                reason: Some(e.to_string()),
            })
        }
    }
}

#[tauri::command]
async fn preview_spotify_import(url: String) -> Result<ScrapedSpotifyResult, String> {
    let target = parse_spotify_target(&url)
        .ok_or_else(|| "Enter a valid Spotify playlist, album, or track URL/URI.".to_owned())?;
    scrape_spotify(&target).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn import_spotify_playlist(
    url: String,
    playlist_name: Option<String>,
    target_playlist_id: Option<i64>,
    db: State<'_, Database>,
    providers: State<'_, ProviderState>,
) -> Result<PlaylistImportResult, String> {
    let target = parse_spotify_target(&url)
        .ok_or_else(|| "Enter a valid Spotify playlist, album, or track URL/URI.".to_owned())?;
    let scraped = scrape_spotify(&target).await.map_err(|e| e.to_string())?;
    let final_name = playlist_name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| scraped.title.clone());
    let playlist = if let Some(existing_id) = target_playlist_id {
        db.list_playlists()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.id == existing_id)
            .ok_or_else(|| format!("Playlist {existing_id} not found"))?
    } else {
        db.create_playlist(&final_name).map_err(|e| e.to_string())?
    };
    let existing_tracks = db
        .get_playlist_tracks(playlist.id)
        .map_err(|e| e.to_string())?;
    let mut seen_ids: std::collections::HashSet<String> = existing_tracks
        .into_iter()
        .map(|t| t.video_id)
        .collect();

    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );

    let mut rec = ImportReconciliation {
        source: scraped.tracks.len(),
        ..Default::default()
    };

    for track in &scraped.tracks {
        rec.processed += 1;
        let query = if track.artist.trim().is_empty() {
            track.title.clone()
        } else {
            format!("{} {}", track.title, track.artist)
        };
        let page = resolver.search_page(&query, Some("SONGS"), None).await;
        let matched = select_best_youtube_match(track, page.results);
        let Some(candidate) = matched else {
            rec.unresolved += 1;
            continue;
        };
        let vid = candidate_video_id(&candidate);
        if !seen_ids.insert(vid.clone()) {
            rec.already_existing += 1;
            continue;
        }
        let input = TrackInput {
            video_id: vid,
            title: candidate.title,
            artist: candidate.artist,
            thumbnail_url: candidate.thumbnail_url.unwrap_or_default(),
            source: source_kind_label(candidate.source_kind).to_owned(),
        };
        match db.add_track_to_playlist(playlist.id, &input) {
            Ok(()) => rec.imported += 1,
            Err(_) => rec.failed += 1,
        }
    }

    rec.final_playlist_count = db
        .get_playlist_tracks(playlist.id)
        .ok()
        .map(|v| v.len());

    dev_log!("{}", rec.summary_line("SPOTIFY_IMPORT_SUMMARY"));
    Ok(PlaylistImportResult {
        playlist_id: playlist.id,
        playlist_name: playlist.name,
        reconciliation: rec,
    })
}

#[tauri::command]
async fn import_youtube_playlist(
    browse_id_or_url: String,
    playlist_name: Option<String>,
    target_playlist_id: Option<i64>,
    db: State<'_, Database>,
    providers: State<'_, ProviderState>,
) -> Result<PlaylistImportResult, String> {
    let raw_id = parse_youtube_playlist_id(&browse_id_or_url)
        .ok_or_else(|| "Enter a valid YouTube Music playlist URL or playlist ID.".to_owned())?;
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    let detail = resolver
        .browse_entity(&raw_id, Some("playlist"))
        .await
        .map_err(|e| e.to_string())?;
    let final_name = playlist_name
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| detail.title.clone());
    let playlist = if let Some(existing_id) = target_playlist_id {
        db.list_playlists()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|p| p.id == existing_id)
            .ok_or_else(|| format!("Playlist {existing_id} not found"))?
    } else {
        db.create_playlist(&final_name).map_err(|e| e.to_string())?
    };
    let existing_tracks = db
        .get_playlist_tracks(playlist.id)
        .map_err(|e| e.to_string())?;
    let mut seen_ids: std::collections::HashSet<String> = existing_tracks
        .into_iter()
        .map(|t| t.video_id)
        .collect();

    let mut rec = ImportReconciliation {
        source: detail.tracks.len(),
        ..Default::default()
    };

    for candidate in detail.tracks {
        rec.processed += 1;
        let vid = candidate_video_id(&candidate);
        if vid.trim().is_empty() {
            rec.unavailable += 1;
            continue;
        }
        if !seen_ids.insert(vid.clone()) {
            rec.already_existing += 1;
            continue;
        }
        let input = TrackInput {
            video_id: vid,
            title: candidate.title,
            artist: candidate.artist,
            thumbnail_url: candidate.thumbnail_url.unwrap_or_default(),
            source: source_kind_label(candidate.source_kind).to_owned(),
        };
        match db.add_track_to_playlist(playlist.id, &input) {
            Ok(()) => rec.imported += 1,
            Err(_) => rec.failed += 1,
        }
    }

    rec.final_playlist_count = db
        .get_playlist_tracks(playlist.id)
        .ok()
        .map(|v| v.len());

    dev_log!("{}", rec.summary_line("YT_IMPORT_SUMMARY"));
    Ok(PlaylistImportResult {
        playlist_id: playlist.id,
        playlist_name: playlist.name,
        reconciliation: rec,
    })
}


#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct HomeShelf {
    id: String,
    title: String,
    subtitle: String,
    tracks: Vec<HistoryEntry>,
}

#[tauri::command]
async fn get_home_shelves(
    db: State<'_, Database>,
) -> Result<Vec<HomeShelf>, String> {
    let history = db.get_recent_history(40).map_err(|e| e.to_string())?;
    let mut shelves = Vec::new();
    if !history.is_empty() {
        let recent: Vec<HistoryEntry> = history.iter().take(12).cloned().collect();
        shelves.push(HomeShelf {
            id: "recent".to_owned(),
            title: "Jump back in".to_owned(),
            subtitle: "Recently played".to_owned(),
            tracks: recent,
        });
        let mut heavy = history;
        heavy.sort_by(|a, b| b.play_count.cmp(&a.play_count).then_with(|| b.timestamp_ms.cmp(&a.timestamp_ms)));
        let top: Vec<HistoryEntry> = heavy.into_iter().take(12).collect();
        shelves.push(HomeShelf {
            id: "heavy_rotation".to_owned(),
            title: "On repeat".to_owned(),
            subtitle: "Most played in your library".to_owned(),
            tracks: top,
        });
    }
    Ok(shelves)
}

#[tauri::command]
async fn get_remote_home_page(
    params: Option<String>,
    continuation: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<obsidian_providers::RemoteHomePage, String> {
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    Ok(resolver
        .get_home_page(params.as_deref(), continuation.as_deref())
        .await)
}

#[tauri::command]
async fn get_youtube_library_playlists(
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
) -> Result<Vec<obsidian_providers::TrackCandidate>, String> {
    if !auth.status(false).youtube_logged_in {
        return Ok(Vec::new());
    }
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    Ok(resolver.get_user_playlists().await)
}

#[tauri::command]
async fn write_audio_file_tags(
    file_path: String,
    title: String,
    artist: String,
    album: Option<String>,
    year: Option<String>,
    track_number: Option<String>,
) -> Result<(), String> {
    let meta = obsidian_audio::AudioMetadata {
        title,
        artist,
        album: album.unwrap_or_default(),
        year,
        track_number,
    };
    tokio::task::spawn_blocking(move || {
        obsidian_audio::write_audio_tags(std::path::Path::new(&file_path), &meta)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn scan_local_music_folder(
    folder_path: String,
    max_files: Option<usize>,
) -> Result<Vec<obsidian_audio::LocalAudioEntry>, String> {
    let trimmed = folder_path.trim().to_owned();
    if trimmed.is_empty() {
        return Err("Folder path cannot be empty.".to_owned());
    }
    let limit = max_files.unwrap_or(500).clamp(1, 5_000);
    tokio::task::spawn_blocking(move || {
        obsidian_audio::scan_local_folder(std::path::Path::new(&trimmed), limit)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_search_suggestions(
    query: String,
    providers: State<'_, ProviderState>,
) -> Result<obsidian_providers::SearchSuggestionsData, String> {
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return Ok(obsidian_providers::SearchSuggestionsData::default());
    }
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    Ok(resolver.search_suggestions_data(trimmed).await)
}

#[tauri::command]
async fn get_mood_and_genres(
    providers: State<'_, ProviderState>,
) -> Result<Vec<obsidian_providers::MoodGenreSection>, String> {
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    Ok(resolver.get_mood_and_genres().await)
}

#[tauri::command]
async fn get_mood_genre_artwork(
    browse_id: String,
    params: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<Option<String>, String> {
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    Ok(resolver
        .get_mood_genre_artwork(&browse_id, params.as_deref())
        .await)
}

#[tauri::command]
async fn browse_category(
    browse_id: String,
    params: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<BrowseEntityDetail, String> {
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    resolver
        .browse_category(&browse_id, params.as_deref())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn resolve_and_play(
    app: AppHandle,
    candidate: TrackCandidate,
    providers: State<'_, ProviderState>,
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<ResolvedStream, String> {
    dev_log!(
        "IPC resolve_and_play source={:?} title={:?}",
        candidate.source_kind,
        candidate.title
    );
    let req_seq = app
        .try_state::<ActiveStreamState>()
        .map(|s| s.next_play_seq())
        .unwrap_or(0);
    let video_id = candidate_video_id(&candidate);
    let thumb = candidate.thumbnail_url.clone().unwrap_or_default();
    reset_transition_scheduler(&app);
    // Stop outgoing audio and update queue/media metadata immediately so the UI
    // and OS media controls reflect the newly tapped track while resolving.
    let _ = audio.stop();
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        active_state.recovering.store(false, Ordering::Release);
        if let Ok(mut active) = active_state.active.lock() {
            *active = None;
        }
    }
    media.loaded_meta(
        &candidate.title,
        &candidate.artist,
        if candidate.album.is_empty() {
            source_kind_label(candidate.source_kind)
        } else {
            &candidate.album
        },
        candidate.thumbnail_url.clone(),
    );
    if let Ok(mut guard) = queue.manager.write() {
        let entry = make_saved_entry(
            &candidate,
            source_kind_label(candidate.source_kind),
            Some(video_id.clone()),
            0,
            true,
            false,
        );
        guard.play_single(entry);
        emit_queue_updated(&app, &guard.snapshot());
    }

    // Offline-first playback: if a completed download exists on disk, play directly
    // and preserve its real format/quality/source metadata.
    if let Ok(Some(record)) = db.get_completed_download(&video_id) {
        if let Some(local_path) = record.local_file_path {
            let file_path = Path::new(&local_path);
            if file_path.is_file() {
                let (quality, mime_type, codec) = infer_local_stream_meta(file_path);
                let art_url = record
                    .local_artwork_path
                    .filter(|p| Path::new(p).is_file())
                    .or_else(|| candidate.thumbnail_url.clone());
                dev_log!(
                    "offline-first hit: video_id={video_id} codec={codec} quality={quality:?}"
                );
                record_nerd_stats_local(&app, file_path, "offline", "Offline Cache");
                if let Some(active_state) = app.try_state::<ActiveStreamState>() {
                    if let Ok(mut active) = active_state.active.lock() {
                        *active = None;
                    }
                }
                audio.play_file(local_path.clone())?;
                media.loaded_meta(
                    &candidate.title,
                    &candidate.artist,
                    if candidate.album.is_empty() {
                        "Offline Library"
                    } else {
                        &candidate.album
                    },
                    art_url,
                );
                let _ = db.record_play(
                    &video_id,
                    &candidate.title,
                    &candidate.artist,
                    &thumb,
                    source_kind_label(candidate.source_kind),
                );
                if let Ok(mut guard) = queue.manager.write() {
                    let entry = make_saved_entry(
                        &candidate,
                        source_kind_label(candidate.source_kind),
                        Some(video_id.clone()),
                        0,
                        true,
                        false,
                    );
                    guard.play_single(entry);
                    emit_queue_updated(&app, &guard.snapshot());
                }
                persist_queue_snapshot(&db, &queue, Some(0));
                let radio_app = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = fill_radio_queue(&radio_app).await {
                        dev_log!("radio recommendations after offline play failed: {error}");
                    }
                    prewarm_next_track(&radio_app).await;
                });
                return Ok(ResolvedStream {
                    source_kind: candidate.source_kind,
                    quality,
                    candidate,
                    url: local_path,
                    mime_type: mime_type.into(),
                    codec: codec.into(),
                    bitrate: 0,
                    headers: Default::default(),
                    ..Default::default()
                });
            }
        }
    }

    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    let cache_key = SourceResolver::cache_key_for(&candidate);
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        if let Ok(mut retry) = active_state.retry_state.lock() {
            retry.on_user_play_requested(Some(&cache_key));
            retry.on_track_changed(Some(&cache_key));
        }
    }
    let (target_quality, upgrade_mgr) = app
        .try_state::<QualitySettingsState>()
        .map(|qs| {
            let q = qs
                .streaming_quality
                .read()
                .map(|g| *g)
                .unwrap_or_default();
            (q, Arc::clone(&qs.upgrade))
        })
        .unwrap_or_else(|| (AudioQuality::MonochromeLossless, Arc::new(QualityUpgrade::new())));
    if let Some(stats) = app.try_state::<obsidian_providers::NerdStatsState>() {
        stats.set_active_media_id(Some(&cache_key));
        stats.record_playback_state("Resolving");
    }
    upgrade_mgr.prepare_fresh_playback_attempt(&cache_key);

    let (stream, started_fast) = resolve_stream_with_upgrade_plan(
        &app,
        &resolver,
        &candidate,
        &cache_key,
        target_quality,
        &upgrade_mgr,
    )
    .await?;
    if app
        .try_state::<ActiveStreamState>()
        .is_some_and(|s| !s.is_current_play_seq(req_seq))
    {
        dev_log!("discarding superseded resolve_and_play for {:?}", candidate.title);
        return Ok(stream);
    }
    record_nerd_stats_remote(&app, &stream);
    audio.play_url_for_track(
        stream.url.clone(),
        stream.headers.clone(),
        0,
        Some(candidate_video_id(&candidate)),
    )?;
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        active_state.recovering.store(false, Ordering::Release);
        if let Ok(mut active) = active_state.active.lock() {
            *active = Some(ActiveStream {
                candidate: candidate.clone(),
                stream: stream.clone(),
                cache_key: cache_key.clone(),
                url: stream.url.clone(),
                source_kind: stream.source_kind,
                direct_youtube: false,
                last_error_handled: None,
                last_position_ms: 0,
                stable_since: None,
                buffering_since: None,
                stall_count: 0,
            });
        }
    }
    spawn_background_quality_upgrade(
        &app,
        Arc::clone(&resolver),
        Arc::clone(&upgrade_mgr),
        candidate.clone(),
        stream.clone(),
        cache_key,
        target_quality,
        req_seq,
        started_fast,
    );
    media.loaded_meta(
        &candidate.title,
        &candidate.artist,
        if candidate.album.is_empty() {
            source_kind_label(stream.source_kind)
        } else {
            &candidate.album
        },
        candidate.thumbnail_url.clone(),
    );
    let _ = db.record_play(
        &video_id,
        &candidate.title,
        &candidate.artist,
        &thumb,
        source_kind_label(stream.source_kind),
    );
    if let Ok(mut guard) = queue.manager.write() {
        let entry = make_saved_entry(
            &candidate,
            source_kind_label(stream.source_kind),
            Some(video_id),
            0,
            false,
            false,
        );
        guard.play_single(entry);
        emit_queue_updated(&app, &guard.snapshot());
    }
    persist_queue_snapshot(&db, &queue, Some(0));
    let radio_app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Err(error) = fill_radio_queue(&radio_app).await {
            dev_log!("radio recommendations after resolve_and_play failed: {error}");
        }
        prewarm_next_track(&radio_app).await;
    });
    dev_log!(
        "IPC remote playback queued source={:?} quality={:?} codec={}",
        stream.source_kind,
        stream.quality,
        stream.codec
    );
    Ok(stream)
}

#[tauri::command]
async fn queue_remote_next(
    candidate: TrackCandidate,
    providers: State<'_, ProviderState>,
    audio: State<'_, AudioEngine>,
    queue: State<'_, QueueState>,
    db: State<'_, Database>,
) -> Result<ResolvedStream, String> {
    dev_log!(
        "IPC queue_remote_next source={:?} title={:?}",
        candidate.source_kind,
        candidate.title
    );
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    let stream = resolver
        .resolve(&candidate)
        .await
        .map_err(|e| e.to_string())?;
    audio.queue_next_url(stream.url.clone(), stream.headers.clone())?;
    if let Ok(mut guard) = queue.manager.write() {
        let entry = make_saved_entry(
            &candidate,
            source_kind_label(stream.source_kind),
            Some(candidate_video_id(&candidate)),
            -1,
            false,
            true,
        );
        guard.add_to_queue_next(entry);
    }
    persist_queue_snapshot(&db, &queue, Some(audio.snapshot().position_ms));
    dev_log!(
        "IPC remote standby deck queued source={:?} quality={:?}",
        stream.source_kind,
        stream.quality
    );
    Ok(stream)
}

// --- Library, History & Offline Downloads IPC ---

#[tauri::command]
fn get_playlists(db: State<'_, Database>) -> Result<Vec<Playlist>, String> {
    db.list_playlists().map_err(|e| e.to_string())
}

#[tauri::command]
fn create_playlist(name: String, db: State<'_, Database>) -> Result<Playlist, String> {
    if name.trim().is_empty() {
        return Err("Playlist name cannot be empty".to_owned());
    }
    db.create_playlist(&name).map_err(|e| e.to_string())
}

fn owned_cover_path(data_dir: &Path, playlist_id: i64, raw_path: &str) -> Option<PathBuf> {
    let trimmed = raw_path.trim();
    if trimmed.is_empty() || playlist_id <= 0 {
        return None;
    }
    let covers_dir = std::fs::canonicalize(data_dir.join("playlist_covers")).ok()?;
    let candidate = Path::new(trimmed);
    let canonical = std::fs::canonicalize(candidate).ok()?;
    if !canonical.starts_with(&covers_dir) {
        return None;
    }
    let name = canonical.file_name()?.to_str()?;
    let prefix = format!("cover_{playlist_id}_");
    if name.starts_with(&prefix) {
        Some(canonical)
    } else {
        None
    }
}

fn delete_owned_cover(data_dir: &Path, playlist_id: i64, raw_path: Option<&str>) -> bool {
    let Some(raw) = raw_path else {
        return false;
    };
    let Some(path) = owned_cover_path(data_dir, playlist_id, raw) else {
        return false;
    };
    std::fs::remove_file(path).is_ok()
}

#[tauri::command]
fn delete_playlist(playlist_id: i64, db: State<'_, Database>) -> Result<bool, String> {
    let prev_cover = db
        .get_playlist(playlist_id)
        .ok()
        .flatten()
        .and_then(|p| p.custom_cover_uri);
    let deleted = db.delete_playlist(playlist_id).map_err(|e| e.to_string())?;
    if deleted {
        let _ = delete_owned_cover(db.data_dir(), playlist_id, prev_cover.as_deref());
    }
    Ok(deleted)
}

#[tauri::command]
fn rename_playlist(
    playlist_id: i64,
    new_name: String,
    db: State<'_, Database>,
) -> Result<bool, String> {
    if new_name.trim().is_empty() {
        return Err("Playlist name cannot be empty".to_owned());
    }
    db.rename_playlist(playlist_id, &new_name)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn update_playlist_details(
    playlist_id: i64,
    new_name: String,
    custom_cover_uri: Option<String>,
    reset_cover: bool,
    db: State<'_, Database>,
) -> Result<bool, String> {
    if new_name.trim().is_empty() {
        return Err("Playlist name cannot be empty".to_owned());
    }
    let prev_cover = if reset_cover {
        db.get_playlist(playlist_id)
            .ok()
            .flatten()
            .and_then(|p| p.custom_cover_uri)
    } else {
        None
    };
    let updated = db
        .update_playlist_details(
            playlist_id,
            &new_name,
            custom_cover_uri.as_deref(),
            reset_cover,
        )
        .map_err(|e| e.to_string())?;
    if updated && reset_cover {
        let _ = delete_owned_cover(db.data_dir(), playlist_id, prev_cover.as_deref());
    }
    Ok(updated)
}

#[tauri::command]
fn touch_playlist_played(
    playlist_id: i64,
    db: State<'_, Database>,
) -> Result<(), String> {
    db.touch_playlist_played(playlist_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn toggle_like(track: TrackInput, db: State<'_, Database>) -> Result<bool, String> {
    db.toggle_liked_song(&track).map_err(|e| e.to_string())
}

#[tauri::command]
fn get_playlist_tracks(
    playlist_id: i64,
    db: State<'_, Database>,
) -> Result<Vec<PlaylistTrackView>, String> {
    let tracks = db
        .get_playlist_tracks(playlist_id)
        .map_err(|e| e.to_string())?;
    let ids: Vec<String> = tracks.iter().map(|t| t.video_id.clone()).collect();
    let sources = db.get_last_sources(&ids).unwrap_or_default();
    Ok(tracks
        .into_iter()
        .map(|track| {
            let source = sources
                .get(&track.video_id)
                .cloned()
                .filter(|s| !s.is_empty() && s != "offline" && s != "local")
                .unwrap_or_else(|| {
                    if track.video_id.starts_with("x:")
                        || ((17..=20).contains(&track.video_id.len())
                            && track.video_id.chars().all(|c| c.is_ascii_digit()))
                    {
                        "monochrome".to_owned()
                    } else {
                        "you_tube".to_owned()
                    }
                });
            PlaylistTrackView { track, source }
        })
        .collect())
}

#[tauri::command]
fn add_to_playlist(
    playlist_id: i64,
    track: TrackInput,
    db: State<'_, Database>,
) -> Result<(), String> {
    db.add_track_to_playlist(playlist_id, &track)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_from_playlist(
    playlist_id: i64,
    video_id: String,
    db: State<'_, Database>,
) -> Result<bool, String> {
    db.remove_track_from_playlist(playlist_id, &video_id)
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_history(limit: Option<usize>, db: State<'_, Database>) -> Result<Vec<HistoryEntry>, String> {
    db.get_recent_history(limit.unwrap_or(50))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn clear_history(db: State<'_, Database>) -> Result<usize, String> {
    db.clear_history().map_err(|e| e.to_string())
}

#[tauri::command]
fn add_search_history(
    video_id: String,
    title: String,
    uploader: String,
    thumbnail_url: Option<String>,
    db: State<'_, Database>,
) -> Result<(), String> {
    db.add_search_history(
        &video_id,
        &title,
        &uploader,
        thumbnail_url.as_deref().unwrap_or_default(),
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn get_search_history(
    limit: Option<usize>,
    db: State<'_, Database>,
) -> Result<Vec<SearchHistoryEntry>, String> {
    db.get_search_history(limit.unwrap_or(20))
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn remove_search_history(video_id: String, db: State<'_, Database>) -> Result<bool, String> {
    db.remove_search_history(&video_id)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn clear_search_history(db: State<'_, Database>) -> Result<usize, String> {
    db.clear_search_history()
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn cache_track_analysis(analysis: TrackAnalysis, db: State<'_, Database>) -> Result<(), String> {
    let track_id = analysis.track_id.trim();
    if track_id.is_empty() || !analysis.is_usable() {
        return Err("analysis must have a track id and usable BPM data".to_owned());
    }
    let payload = serde_json::to_string(&analysis).map_err(|error| error.to_string())?;
    db.save_track_analysis(track_id, &payload)
        .map_err(|error| error.to_string())
}

#[tauri::command]
fn get_cached_track_analysis(
    track_id: String,
    db: State<'_, Database>,
) -> Result<Option<TrackAnalysis>, String> {
    let Some(payload) = db
        .get_track_analysis(track_id.trim())
        .map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let analysis: TrackAnalysis =
        serde_json::from_str(&payload).map_err(|error| error.to_string())?;
    if analysis.track_id != track_id.trim() || !analysis.is_usable() {
        return Ok(None);
    }
    Ok(Some(analysis))
}


#[derive(Default)]
struct SleepTimerState {
    generation: std::sync::atomic::AtomicU64,
    ends_at_ms: std::sync::atomic::AtomicU64,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SleepTimerStatus {
    active: bool,
    remaining_seconds: u64,
    ends_at_ms: Option<u64>,
}

fn unix_now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}


#[tauri::command]
fn get_nerd_stats(
    stats: State<'_, obsidian_providers::NerdStatsState>,
    audio: State<'_, AudioEngine>,
) -> obsidian_providers::NerdStatsSnapshot {
    let snap = audio.snapshot();
    if let Some(track) = snap.track.as_ref() {
        stats.update_decoded_format(
            track.sample_rate,
            track.channels as u16,
            track.bits_per_sample as u16,
            "Symphonia",
        );
    }
    stats.current()
}

#[tauri::command]
fn get_sleep_timer_status(timer: State<'_, SleepTimerState>) -> SleepTimerStatus {
    let end = timer.ends_at_ms.load(Ordering::Acquire);
    let now = unix_now_ms();
    if end > now {
        SleepTimerStatus {
            active: true,
            remaining_seconds: (end - now).div_ceil(1000),
            ends_at_ms: Some(end),
        }
    } else {
        SleepTimerStatus {
            active: false,
            remaining_seconds: 0,
            ends_at_ms: None,
        }
    }
}

#[tauri::command]
fn set_sleep_timer(
    minutes: u32,
    app: AppHandle,
    timer: State<'_, SleepTimerState>,
) -> SleepTimerStatus {
    let gen = timer.generation.fetch_add(1, Ordering::AcqRel) + 1;
    if minutes == 0 {
        timer.ends_at_ms.store(0, Ordering::Release);
        dev_log!("sleep timer cancelled");
        return SleepTimerStatus {
            active: false,
            remaining_seconds: 0,
            ends_at_ms: None,
        };
    }
    let clamped = minutes.min(720);
    let duration = std::time::Duration::from_secs(u64::from(clamped) * 60);
    let end_ms = unix_now_ms().saturating_add(duration.as_millis() as u64);
    timer.ends_at_ms.store(end_ms, Ordering::Release);
    dev_log!("sleep timer set: minutes={clamped} gen={gen}");

    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(duration).await;
        let state = app.state::<SleepTimerState>();
        if state.generation.load(Ordering::Acquire) != gen {
            return;
        }
        state.ends_at_ms.store(0, Ordering::Release);
        let audio = app.state::<AudioEngine>();
        let _ = audio.pause();
        dev_log!("sleep timer expired: pausing playback");
        let _ = app.emit("sleep-timer-expired", ());
    });

    SleepTimerStatus {
        active: true,
        remaining_seconds: duration.as_secs(),
        ends_at_ms: Some(end_ms),
    }
}

fn spawn_background_analysis(
    db: Database,
    audio: AudioEngine,
    analyzer: std::sync::Arc<TrackAnalyzer>,
    track_id: String,
    file_path: String,
    apply_normalization: bool,
) {
    spawn_background_analysis_with_guard(
        db,
        audio,
        analyzer,
        track_id,
        file_path,
        apply_normalization,
        None,
    );
}

fn spawn_background_analysis_with_guard(
    db: Database,
    audio: AudioEngine,
    analyzer: std::sync::Arc<TrackAnalyzer>,
    track_id: String,
    file_path: String,
    apply_normalization: bool,
    temp_guard: Option<Arc<obsidian_audio::TempFileCleanup>>,
) {
    let tid = track_id.trim().to_owned();
    if tid.is_empty() || file_path.trim().is_empty() {
        return;
    }
    // Check in-memory LRU cache first.
    if let Some(cached) = analyzer.get_cached(&tid, 0) {
        if cached.integrated_lufs.is_some() {
            if apply_normalization {
                audio.set_normalization_gain(cached.effective_normalization_gain());
            }
            return;
        }
    }
    // Check if real DSP analysis (has integrated_lufs) is already cached in DB.
    if let Ok(Some(raw)) = db.get_track_analysis(&tid) {
        if let Ok(existing) = serde_json::from_str::<TrackAnalysis>(&raw) {
            if existing.integrated_lufs.is_some() {
                analyzer.register(&tid, existing.clone());
                if apply_normalization {
                    audio.set_normalization_gain(existing.effective_normalization_gain());
                }
                return;
            }
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        let _keep_alive = temp_guard;
        match analyzer.analyze_and_cache(&tid, &file_path) {
            Ok(Some(analysis)) => {
                if let Ok(payload) = serde_json::to_string(&analysis) {
                    let _ = db.save_track_analysis(&tid, &payload);
                }
                let gain = analysis.effective_normalization_gain();
                if apply_normalization {
                    audio.set_normalization_gain(gain);
                }
                dev_log!(
                    "background TrackAnalyzer complete: id={tid} mode={:?} bpm={:.1} lufs={:?} gain={gain:.3}",
                    analyzer.performance_mode(),
                    analysis.bpm,
                    analysis.integrated_lufs
                );
            }
            Ok(None) => {
                dev_log!("background TrackAnalyzer deduplicated: id={tid} already running");
            }
            Err(e) => {
                dev_log!("background TrackAnalyzer skipped: id={tid} err={e}");
            }
        }
    });
}

fn load_or_synthesize_analysis(db: &Database, track_id: &str, duration_ms: i64) -> Option<TrackAnalysis> {
    let id = track_id.trim();
    if id.is_empty() {
        return None;
    }
    let duration_sec = (duration_ms.max(0) as f64) / 1_000.0;
    if let Ok(Some(payload)) = db.get_track_analysis(id) {
        if let Ok(cached) = serde_json::from_str::<TrackAnalysis>(&payload) {
            let duration_matches = duration_sec <= 0.0
                || cached.duration <= 0.0
                || (cached.duration - duration_sec).abs() <= 5.0;
            if cached.track_id == id && cached.is_usable() && duration_matches {
                return Some(cached);
            }
        }
    }
    if duration_ms <= 0 {
        return None;
    }
    let synthesized = synthesize_analysis(id, duration_ms);
    if synthesized.is_usable() {
        if let Ok(payload) = serde_json::to_string(&synthesized) {
            let _ = db.save_track_analysis(id, &payload);
        }
        return Some(synthesized);
    }
    None
}

#[derive(Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct CrossfadeProgressPayload {
    is_crossfading: bool,
    progress: f32,
    is_automix: bool,
}

async fn prepare_standby_entry(
    app: &AppHandle,
    entry: &SavedQueueEntry,
    cue_ms: Option<u64>,
    playback_rate: f64,
) -> Result<(), String> {
    let audio = app.state::<AudioEngine>();
    let db = app.state::<Database>();

    if entry.source_kind == "local" && Path::new(&entry.provider_id).is_file() {
        return audio.queue_next_file_with_plan(entry.provider_id.clone(), cue_ms, playback_rate);
    }

    let candidate = entry_to_candidate(entry);
    let video_id = candidate_video_id(&candidate);
    if let Ok(Some(record)) = db.get_completed_download(&video_id) {
        if let Some(local_path) = record.local_file_path {
            if Path::new(&local_path).is_file() {
                return audio.queue_next_file_with_plan(local_path, cue_ms, playback_rate);
            }
        }
    }

    let cache_key = SourceResolver::cache_key_for(&candidate);
    let (target_quality, upgrade_mgr) = app
        .try_state::<QualitySettingsState>()
        .map(|qs| {
            let q = qs.streaming_quality.read().map(|g| *g).unwrap_or_default();
            (q, Arc::clone(&qs.upgrade))
        })
        .unwrap_or_else(|| (AudioQuality::MonochromeLossless, Arc::new(QualityUpgrade::new())));

    // Reuse prewarmed lossless stream immediately if available (zero re-resolve).
    if let Some(upgraded) = upgrade_mgr.forced_stream(&cache_key) {
        if upgraded.quality <= target_quality.max_tier() {
            return audio.queue_next_url_with_plan(
                upgraded.url,
                upgraded.headers,
                cue_ms,
                playback_rate,
                Some(video_id),
            );
        }
    }

    let resolver = {
        let providers = app.state::<ProviderState>();
        let guard = providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?;
        Arc::clone(&*guard)
    };
    let first = resolver
        .resolve_for_quality(&candidate, target_quality, false, false)
        .await;
    handle_monochrome_session_required(&app, &resolver);
    let stream = match first {
        Ok(s) => s,
        Err(_) => resolver
            .resolve_for_quality(&candidate, target_quality, false, true)
            .await
            .map_err(|e| e.to_string())?,
    };
    audio.queue_next_url_with_plan(
        stream.url,
        stream.headers,
        cue_ms,
        playback_rate,
        Some(video_id),
    )
}

async fn transition_scheduler_loop(app: AppHandle) {
    let mut last_standby_promotions = app.state::<AudioEngine>().snapshot().standby_promotions;
    let mut last_track_completions = app.state::<AudioEngine>().snapshot().track_completions;
    let mut was_crossfading = false;
    loop {
        let tick_ms = if was_crossfading { 80 } else { 400 };
        tokio::time::sleep(std::time::Duration::from_millis(tick_ms)).await;
        let audio = app.state::<AudioEngine>();
        let playback = audio.snapshot();
        maybe_trigger_stream_fallback(&app, &playback);
        if playback.crossfading {
            was_crossfading = true;
            let _ = app.emit(
                "crossfade-progress",
                CrossfadeProgressPayload {
                    is_crossfading: true,
                    progress: playback.crossfade_progress,
                    is_automix: playback.crossfade_is_automix,
                },
            );
        } else if was_crossfading {
            was_crossfading = false;
            let _ = app.emit(
                "crossfade-progress",
                CrossfadeProgressPayload {
                    is_crossfading: false,
                    progress: 1.0,
                    is_automix: false,
                },
            );
        }
        if playback.standby_promotions != last_standby_promotions {
            last_standby_promotions = playback.standby_promotions;
            let queue = app.state::<QueueState>();
            let db = app.state::<Database>();
            let advanced = {
                let Ok(mut manager) = queue.manager.write() else { continue };
                let next = manager.advance_next(true);
                (next, manager.snapshot())
            };
            if let (Some(next), snapshot) = advanced {
                let next_id = next.video_id.as_deref().unwrap_or(&next.id);
                app.state::<MediaControls>().loaded_meta(
                    &next.title,
                    if next.artist.is_empty() { "Unknown Artist" } else { &next.artist },
                    next.album.as_deref().unwrap_or("Basalt Music"),
                    (!next.art.is_empty()).then(|| next.art.clone()),
                );
                let _ = db.record_play(
                    next_id,
                    &next.title,
                    &next.artist,
                    &next.art,
                    if next.source_kind.is_empty() { "gapless" } else { &next.source_kind },
                );
                persist_queue_snapshot(&db, &queue, Some(0));
                emit_queue_updated(&app, &snapshot);
                let scheduler = app.state::<TransitionScheduler>();
                if let Ok(mut slot) = scheduler.active_pair.lock() { *slot = None; }
                if let Ok(mut slot) = scheduler.prepared_pair.lock() { *slot = None; }
                if let Ok(mut slot) = scheduler.preparing_pair.lock() { *slot = None; }
                let refill_handle = app.clone();
                tauri::async_runtime::spawn(async move {
                    if let Err(error) = fill_radio_queue(&refill_handle).await {
                        dev_log!("post-gapless radio refill failed: {error}");
                    }
                    prewarm_next_track(&refill_handle).await;
                });
            }
        }
        if playback.track_completions != last_track_completions {
            last_track_completions = playback.track_completions;
            let scheduler = app.state::<TransitionScheduler>();
            if let Ok(mut slot) = scheduler.active_pair.lock() { *slot = None; }
            if let Ok(mut slot) = scheduler.prepared_pair.lock() { *slot = None; }
            if let Ok(mut slot) = scheduler.preparing_pair.lock() { *slot = None; }
            if let Err(error) = navigate_next(&app, true).await {
                dev_log!("auto-advance on track end failed: {error}");
            }
            continue;
        }
        if playback.state != obsidian_audio::PlaybackState::Playing {
            continue;
        }
        let queue = app.state::<QueueState>();
        let (current, next) = {
            let Ok(manager) = queue.manager.read() else { continue };
            if manager.repeat_mode() == RepeatMode::One {
                continue;
            }
            let snapshot = manager.snapshot();
            let Some(index) = snapshot.index_of_entry(snapshot.current_entry.as_deref()) else { continue };
            let next = snapshot.entries.get(index + 1).cloned().or_else(|| {
                (manager.repeat_mode() == RepeatMode::All)
                    .then(|| snapshot.entries.first().cloned())
                    .flatten()
            });
            let Some(next) = next else { continue };
            (snapshot.entries[index].clone(), next)
        };
        let pair = format!("{}:{}", current.entry, next.entry);
        let scheduler = app.state::<TransitionScheduler>();
        if scheduler.active_pair.lock().ok().and_then(|p| p.clone()).as_deref() == Some(&pair) {
            continue;
        }
        let db = app.state::<Database>();
        let current_id = current.video_id.as_deref().unwrap_or(&current.id);
        let next_id = next.video_id.as_deref().unwrap_or(&next.id);
        let current_duration_ms = (playback.duration_ms as i64)
            .max(current.duration_seconds.max(0) as i64 * 1_000);
        let next_duration_ms = (next.duration_seconds.max(0) as i64 * 1_000).max(180_000);
        let (Some(current_analysis), Some(next_analysis)) = (
            load_or_synthesize_analysis(&db, current_id, current_duration_ms),
            load_or_synthesize_analysis(&db, next_id, next_duration_ms),
        ) else {
            continue;
        };
        let track_info = |entry: &SavedQueueEntry| TransitionTrackInfo {
            id: entry.video_id.clone().unwrap_or_else(|| entry.id.clone()),
            duration_ms: entry.duration_seconds.max(0) as i64 * 1_000,
            title: entry.title.clone(),
            artist: entry.artist.clone(),
            album: entry.album.clone().unwrap_or_default(),
            album_id: entry.album_id.clone().unwrap_or_default(),
        };
        let current_info = track_info(&current);
        let next_info = track_info(&next);
        let playback_cfg = app
            .state::<PlaybackSettingsState>()
            .0
            .read()
            .map(|g| g.clone())
            .unwrap_or_default();
        // Even when AutoMix is disabled, prepare the standby deck ~15s before track end
        // so the audio engine performs a true gapless EOF handoff.
        if !playback_cfg.automix_enabled {
            let remaining_ms = playback.duration_ms.saturating_sub(playback.position_ms);
            let prepared = scheduler.prepared_pair.lock().ok().and_then(|p| p.clone());
            let preparing = scheduler.preparing_pair.lock().ok().and_then(|p| p.clone());
            if playback.duration_ms > 0
                && remaining_ms <= 15_000
                && prepared.as_deref() != Some(&pair)
                && preparing.as_deref() != Some(&pair)
            {
                if let Ok(mut slot) = scheduler.preparing_pair.lock() {
                    *slot = Some(pair.clone());
                }
                let prep_app = app.clone();
                let prep_next = next.clone();
                let prep_pair = pair.clone();
                tauri::async_runtime::spawn(async move {
                    let res = prepare_standby_entry(&prep_app, &prep_next, Some(0), 1.0).await;
                    let sched = prep_app.state::<TransitionScheduler>();
                    if let Ok(mut slot) = sched.preparing_pair.lock() {
                        if slot.as_deref() == Some(&prep_pair) {
                            *slot = None;
                        }
                    }
                    match res {
                        Ok(()) => {
                            if let Ok(mut slot) = sched.prepared_pair.lock() {
                                *slot = Some(prep_pair);
                            }
                        }
                        Err(error) => {
                            dev_log!("gapless standby preparation failed: {error}");
                        }
                    }
                });
            }
            continue;
        }
        let crossfade_mode = if playback_cfg.dynamic_analysis {
            CrossfadeMode::Smart
        } else {
            CrossfadeMode::Standard
        };
        let fade_seconds = (playback_cfg.crossfade_ms.clamp(1_000, 15_000) as f64) / 1_000.0;
        let duration = (playback.duration_ms as f64 / 1_000.0).max(current_analysis.duration);
        let plan = plan_transition(PlanRequest {
            analysis: &current_analysis,
            next_analysis: &next_analysis,
            current_track: Some(&current_info),
            next_track: Some(&next_info),
            current_time: playback.position_ms as f64 / 1_000.0,
            duration,
            fade_seconds,
            min_fade_seconds: 1.0,
            mode: crossfade_mode,
            album_sequential: current.album_id.is_some() && current.album_id == next.album_id,
            advanced: true,
        });
        if plan.blocked {
            continue;
        }
        let prepared = scheduler.prepared_pair.lock().ok().and_then(|p| p.clone());
        let preparing = scheduler.preparing_pair.lock().ok().and_then(|p| p.clone());
        if prepared.as_deref() != Some(&pair)
            && preparing.as_deref() != Some(&pair)
            && playback.position_ms as f64 / 1_000.0 >= (plan.transition_start - 25.0).max(0.0)
        {
            if let Ok(mut slot) = scheduler.preparing_pair.lock() {
                *slot = Some(pair.clone());
            }
            let cue_ms = if playback_cfg.dynamic_analysis && plan.incoming_cue_time > 0.05 {
                Some((plan.incoming_cue_time * 1_000.0).round() as u64)
            } else {
                None
            };
            let playback_rate = if playback_cfg.dynamic_analysis {
                plan.incoming_playback_rate
            } else {
                1.0
            };
            let prep_app = app.clone();
            let prep_next = next.clone();
            let prep_pair = pair.clone();
            tauri::async_runtime::spawn(async move {
                let res =
                    prepare_standby_entry(&prep_app, &prep_next, cue_ms, playback_rate).await;
                let sched = prep_app.state::<TransitionScheduler>();
                if let Ok(mut slot) = sched.preparing_pair.lock() {
                    if slot.as_deref() == Some(&prep_pair) {
                        *slot = None;
                    }
                }
                match res {
                    Ok(()) => {
                        if let Ok(mut slot) = sched.prepared_pair.lock() {
                            *slot = Some(prep_pair);
                        }
                    }
                    Err(error) => {
                        dev_log!("automix standby preparation failed: {error}");
                    }
                }
            });
        }
        if plan.should_start
            && playback.standby_ready
            && scheduler.prepared_pair.lock().ok().and_then(|p| p.clone()).as_deref() == Some(&pair)
        {
            let style_override = if playback_cfg.dynamic_analysis {
                None
            } else {
                Some(parse_crossfade_style(&playback_cfg.crossfade_style))
            };
            if let Err(error) = audio.trigger_crossfade_plan(
                &plan,
                style_override,
                plan.fade_ms().max(1) as u64,
                playback_cfg.dynamic_analysis,
            ) {
                dev_log!("automix trigger failed: {error}");
                continue;
            }
            let media = app.state::<MediaControls>();
            media.loaded_meta(
                &next.title,
                if next.artist.is_empty() { "Unknown Artist" } else { &next.artist },
                next.album.as_deref().unwrap_or("Basalt Music"),
                (!next.art.is_empty()).then(|| next.art.clone()),
            );
            let _ = db.record_play(
                next_id,
                &next.title,
                &next.artist,
                &next.art,
                if next.source_kind.is_empty() { "automix" } else { &next.source_kind },
            );
            let updated = {
                let Ok(mut manager) = queue.manager.write() else { continue };
                manager.advance_next(true);
                manager.snapshot()
            };
            persist_queue_snapshot(&db, &queue, Some(0));
            emit_queue_updated(&app, &updated);
            if let Ok(mut slot) = scheduler.active_pair.lock() {
                *slot = Some(pair);
            }
            let refill_handle = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Err(error) = fill_radio_queue(&refill_handle).await {
                    dev_log!("post-automix radio refill failed: {error}");
                }
            });
        }
    }
}

#[tauri::command]
fn get_saved_queue(queue: State<'_, QueueState>) -> Result<SavedQueue, String> {
    Ok(queue
        .manager
        .read()
        .map_err(|_| "queue state unavailable")?
        .snapshot())
}

#[tauri::command]
async fn play_queue(
    app: AppHandle,
    candidates: Vec<TrackCandidate>,
    start_index: usize,
    source_type: Option<String>,
    source_id: Option<String>,
    shuffle: Option<bool>,
    selected_row: Option<bool>,
) -> Result<SavedQueue, String> {
    let entries: Vec<SavedQueueEntry> = candidates
        .iter()
        .enumerate()
        .map(|(i, c)| {
            make_saved_entry(
                c,
                source_kind_label(c.source_kind),
                Some(candidate_video_id(c)),
                i as i32,
                false,
                false,
            )
        })
        .collect();
    let kind = source_type
        .as_deref()
        .map(QueueSourceType::parse_loose)
        .unwrap_or(QueueSourceType::Playlist);
    let (head, snapshot) = {
        let queue = app.state::<QueueState>();
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        let head = guard.play_collection(
            entries,
            start_index,
            kind,
            source_id,
            shuffle.unwrap_or(false),
            selected_row.unwrap_or(false),
        );
        (head, guard.snapshot())
    };
    // Emit queue update before awaiting network resolution so name & artwork update immediately.
    emit_queue_updated(&app, &snapshot);
    if let Some(entry) = head {
        play_queue_entry(&app, &entry).await?;
    }
    Ok(snapshot)
}

#[tauri::command]
async fn start_radio(app: AppHandle, candidate: TrackCandidate) -> Result<SavedQueue, String> {
    play_queue(
        app.clone(),
        vec![candidate],
        0,
        Some("search".to_owned()),
        None,
        Some(false),
        Some(true),
    )
    .await?;
    if let Err(error) = fill_radio_queue(&app).await {
        dev_log!("initial radio recommendations failed: {error}");
    }
    let queue = app.state::<QueueState>();
    let snapshot = queue
        .manager
        .read()
        .map_err(|_| "queue state unavailable")?
        .snapshot();
    Ok(snapshot)
}

#[tauri::command]
async fn skip_next(app: AppHandle) -> Result<Option<SavedQueueEntry>, String> {
    navigate_next(&app, false).await
}

#[tauri::command]
async fn skip_previous(app: AppHandle) -> Result<Option<SavedQueueEntry>, String> {
    navigate_previous(&app).await
}

#[tauri::command]
fn add_to_queue(
    app: AppHandle,
    candidate: TrackCandidate,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let entry = make_saved_entry(
        &candidate,
        source_kind_label(candidate.source_kind),
        Some(candidate_video_id(&candidate)),
        -1,
        false,
        true,
    );
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.add_to_queue(entry);
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
fn add_to_queue_next(
    app: AppHandle,
    candidate: TrackCandidate,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let entry = make_saved_entry(
        &candidate,
        source_kind_label(candidate.source_kind),
        Some(candidate_video_id(&candidate)),
        -1,
        false,
        true,
    );
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.add_to_queue_next(entry);
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
fn remove_queue_item(
    app: AppHandle,
    index: usize,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.remove_item(index);
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
fn move_queue_item(
    app: AppHandle,
    from_index: usize,
    to_index: usize,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.move_item(from_index, to_index);
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
async fn jump_to_queue_item(
    app: AppHandle,
    index: usize,
) -> Result<Option<SavedQueueEntry>, String> {
    let (target, snapshot) = {
        let queue = app.state::<QueueState>();
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        let target = guard.jump_to(index);
        (target, guard.snapshot())
    };
    if let Some(ref entry) = target {
        play_queue_entry(&app, entry).await?;
    }
    emit_queue_updated(&app, &snapshot);
    Ok(target)
}

#[tauri::command]
fn toggle_shuffle(
    app: AppHandle,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(1);
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.shuffle_upcoming(seed);
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
fn toggle_repeat(
    app: AppHandle,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<SavedQueue, String> {
    let snapshot = {
        let mut guard = queue.manager.write().map_err(|_| "queue state unavailable")?;
        guard.toggle_repeat_mode();
        guard.snapshot()
    };
    persist_queue_snapshot(&db, &queue, None);
    emit_queue_updated(&app, &snapshot);
    Ok(snapshot)
}

#[tauri::command]
fn list_downloads(db: State<'_, Database>) -> Result<Vec<DownloadRecord>, String> {
    db.list_downloads().map_err(|e| e.to_string())
}

#[tauri::command]
fn delete_download(
    video_id: String,
    db: State<'_, Database>,
    active: State<'_, ActiveDownloads>,
) -> Result<bool, String> {
    if let Ok(mut map) = active.0.lock() {
        if let Some(flag) = map.remove(&video_id) {
            flag.store(true, Ordering::Relaxed);
        }
    }
    let (local_path, art_path) = db
        .delete_download_paths(&video_id)
        .map_err(|e| e.to_string())?;
    if let Some(art) = art_path {
        let _ = std::fs::remove_file(art);
    }
    if let Some(path) = local_path {
        let _ = std::fs::remove_file(path);
        Ok(true)
    } else {
        Ok(false)
    }
}

#[tauri::command]
fn cancel_download(
    video_id: String,
    app: AppHandle,
    db: State<'_, Database>,
    active: State<'_, ActiveDownloads>,
) -> Result<bool, String> {
    let cancelled = if let Ok(mut map) = active.0.lock() {
        if let Some(flag) = map.remove(&video_id) {
            flag.store(true, Ordering::Relaxed);
            true
        } else {
            false
        }
    } else {
        false
    };
    if cancelled {
        let _ = db.delete_download(&video_id);
        emit_download_progress(
            &app,
            &video_id,
            0.0,
            DownloadStatus::Failed,
            None,
            Some("Download cancelled".to_owned()),
        );
    }
    Ok(cancelled)
}

fn emit_download_progress(
    app: &AppHandle,
    video_id: &str,
    progress: f32,
    status: DownloadStatus,
    local_file_path: Option<String>,
    error: Option<String>,
) {
    let _ = app.emit(
        "download-progress",
        DownloadProgressPayload {
            video_id: video_id.to_owned(),
            progress,
            status,
            local_file_path,
            error,
        },
    );
}

async fn save_artwork_if_available(
    downloads_dir: &Path,
    video_id: &str,
    thumbnail_url: Option<&str>,
) -> Option<String> {
    let url = thumbnail_url?.trim();
    if url.is_empty() {
        return None;
    }
    let response = shared_http_client()
        .get(url)
        .timeout(std::time::Duration::from_secs(15))
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let bytes = response.bytes().await.ok()?;
    if bytes.is_empty() {
        return None;
    }
    let ext = if bytes.starts_with(b"\x89PNG") {
        "png"
    } else if bytes.starts_with(b"RIFF") {
        "webp"
    } else {
        "jpg"
    };
    let art_path = downloads_dir.join(format!("{}.{ext}", sanitize_filename(video_id)));
    tokio::fs::create_dir_all(downloads_dir).await.ok()?;
    tokio::fs::write(&art_path, &bytes).await.ok()?;
    Some(art_path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn start_download(
    candidate: TrackCandidate,
    quality: Option<String>,
    app: AppHandle,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
    active: State<'_, ActiveDownloads>,
    quality_state: State<'_, QualitySettingsState>,
) -> Result<(), String> {
    let dl_quality = quality
        .as_deref()
        .map(DownloadQuality::from_name)
        .unwrap_or_else(|| {
            quality_state
                .download_quality
                .read()
                .map(|g| *g)
                .unwrap_or_default()
        });
    let video_id = candidate_video_id(&candidate);
    let cancel_flag = Arc::new(AtomicBool::new(false));
    {
        let mut map = active
            .0
            .lock()
            .map_err(|_| "download state unavailable")?;
        if map.contains_key(&video_id) {
            return Err("Download is already in progress".to_owned());
        }
        map.insert(video_id.clone(), Arc::clone(&cancel_flag));
    }

    let cfg_snapshot = providers
        .config
        .read()
        .map_err(|_| "provider config unavailable")?
        .clone();
    let resolver = make_download_resolver(
        &providers.registry,
        &cfg_snapshot,
        Arc::clone(&providers.breaker),
        Arc::clone(&providers.cooldowns),
        dl_quality,
    );
    let db = db.inner().clone();
    let thumb = candidate.thumbnail_url.clone().unwrap_or_default();
    db.upsert_download(
        &video_id,
        &candidate.title,
        &candidate.artist,
        &thumb,
        None,
        0.0,
        DownloadStatus::Pending,
    )
    .map_err(|e| {
        if let Ok(mut map) = active.0.lock() {
            map.remove(&video_id);
        }
        e.to_string()
    })?;
    emit_download_progress(&app, &video_id, 0.0, DownloadStatus::Pending, None, None);

    static DOWNLOAD_SEMAPHORE: std::sync::OnceLock<Arc<tokio::sync::Semaphore>> =
        std::sync::OnceLock::new();
    let dl_sem = Arc::clone(DOWNLOAD_SEMAPHORE.get_or_init(|| Arc::new(tokio::sync::Semaphore::new(3))));
    tauri::async_runtime::spawn(async move {
        let Ok(_permit) = dl_sem.acquire_owned().await else { return };
        let _ = db.update_download_progress(&video_id, 0.01, DownloadStatus::Downloading, None);
        emit_download_progress(
            &app,
            &video_id,
            0.01,
            DownloadStatus::Downloading,
            None,
            None,
        );
        let dl_res = resolver
            .resolve_for_quality(&candidate, dl_quality.to_audio_quality(), false, false)
            .await;
        handle_monochrome_session_required(&app, &resolver);
        let stream = match dl_res {
            Ok(s) => s,
            Err(error) => {
                let msg = error.to_string();
                let _ = db.update_download_progress(&video_id, 0.0, DownloadStatus::Failed, None);
                emit_download_progress(
                    &app,
                    &video_id,
                    0.0,
                    DownloadStatus::Failed,
                    None,
                    Some(msg),
                );
                if let Ok(mut map) = app.state::<ActiveDownloads>().0.lock() {
                    if map
                        .get(&video_id)
                        .is_some_and(|current| Arc::ptr_eq(current, &cancel_flag))
                    {
                        map.remove(&video_id);
                    }
                }
                return;
            }
        };
        let ext = extension_for_stream(&stream);
        let custom_dir = app
            .try_state::<AppSettingsState>()
            .and_then(|s| s.0.read().ok().and_then(|g| g.download_location.clone()));
        let downloads_dir = resolve_effective_downloads_dir(custom_dir.as_deref(), &db);
        if let Err(err) = check_storage_headroom(&downloads_dir, 0) {
            let _ = db.update_download_progress(&video_id, 0.0, DownloadStatus::Failed, None);
            emit_download_progress(
                &app,
                &video_id,
                0.0,
                DownloadStatus::Failed,
                None,
                Some(err),
            );
            if let Ok(mut map) = app.state::<ActiveDownloads>().0.lock() {
                if map
                    .get(&video_id)
                    .is_some_and(|current| Arc::ptr_eq(current, &cancel_flag))
                {
                    map.remove(&video_id);
                }
            }
            return;
        }
        let target: PathBuf =
            downloads_dir.join(format!("{}.{ext}", sanitize_filename(&video_id)));
        let part_path = target.with_extension("part");

        let url = stream.url.clone();
        let headers = stream.headers.clone();
        let dl_app = app.clone();
        let dl_db = db.clone();
        let dl_vid = video_id.clone();
        let dl_cancel = Arc::clone(&cancel_flag);
        let tag_title = candidate.title.clone();
        let tag_artist = candidate.artist.clone();
        let tag_album = candidate.album.clone();
        let download_result = tokio::task::spawn_blocking(move || {
            let mut last_reported = -1.0f32;
            download_remote_bounded_with(
                &url,
                &headers,
                &part_path,
                Some(&dl_cancel),
                |current, total| {
                    if let Some(total) = total.filter(|t| *t > 0) {
                        let p = (current as f32 / total as f32).clamp(0.0, 0.99);
                        if p - last_reported >= 0.05 {
                            last_reported = p;
                            let _ = dl_db.update_download_progress(
                                &dl_vid,
                                p,
                                DownloadStatus::Downloading,
                                None,
                            );
                            emit_download_progress(
                                &dl_app,
                                &dl_vid,
                                p,
                                DownloadStatus::Downloading,
                                None,
                                None,
                            );
                        }
                    }
                },
            )
            .and_then(|bytes| {
                if ext == "flac" {
                    match flac_verify_file(&part_path) {
                        Ok(report) if report.valid => {
                            dev_log!("FLAC download verified: frames={} samples={} sr={}Hz {}bit {}ch", report.frames_verified, report.samples_decoded, report.info.sample_rate, report.info.bits_per_sample, report.info.channels);
                        }
                        Ok(report) => {
                            let _ = std::fs::remove_file(&part_path);
                            let reason = report.error.unwrap_or_else(|| "integrity check failed".to_owned());
                            return Err(format!("Downloaded FLAC failed verification: {reason}"));
                        }
                        Err(e) => {
                            let _ = std::fs::remove_file(&part_path);
                            return Err(format!("Downloaded FLAC probe failed: {e}"));
                        }
                    }
                }
                std::fs::rename(&part_path, &target)
                    .map_err(|e| format!("Unable to finalize download: {e}"))?;
                if matches!(ext, "flac" | "mp3") {
                    let meta = obsidian_audio::AudioMetadata {
                        title: tag_title,
                        artist: tag_artist,
                        album: tag_album,
                        year: None,
                        track_number: None,
                    };
                    if let Err(err) = obsidian_audio::write_audio_tags(&target, &meta) {
                        dev_log!("offline download tag write skipped: video_id={dl_vid} err={err}");
                    }
                }
                Ok(bytes)
            })
        })
        .await
        .map_err(|e| format!("Download worker panicked: {e}"))
        .and_then(|r| r);

        if let Ok(mut map) = app.state::<ActiveDownloads>().0.lock() {
            if map
                .get(&video_id)
                .is_some_and(|current| Arc::ptr_eq(current, &cancel_flag))
            {
                map.remove(&video_id);
            }
        }

        match download_result {
            Ok(bytes) => {
                let target_path =
                    downloads_dir.join(format!("{}.{ext}", sanitize_filename(&video_id)));
                let path_str = target_path.to_string_lossy().into_owned();
                if let Some(art_path) = save_artwork_if_available(
                    &downloads_dir,
                    &video_id,
                    candidate.thumbnail_url.as_deref(),
                )
                .await
                {
                    let _ = db.set_download_artwork(&video_id, &art_path);
                }
                dev_log!("offline download completed: video_id={video_id} bytes={bytes}");
                let _ = db.update_download_progress(
                    &video_id,
                    1.0,
                    DownloadStatus::Completed,
                    Some(&path_str),
                );
                spawn_background_analysis(
                    db.clone(),
                    app.state::<AudioEngine>().inner().clone(),
                    app.state::<std::sync::Arc<TrackAnalyzer>>().inner().clone(),
                    video_id.clone(),
                    path_str.clone(),
                    false,
                );
                emit_download_progress(
                    &app,
                    &video_id,
                    1.0,
                    DownloadStatus::Completed,
                    Some(path_str),
                    None,
                );
            }
            Err(error) => {
                if error.eq_ignore_ascii_case("Download cancelled") {
                    dev_log!("offline download cancelled: video_id={video_id}");
                    let _ = db.delete_download(&video_id);
                } else {
                    dev_log!("offline download failed: video_id={video_id} error={error}");
                    let _ = db.update_download_progress(&video_id, 0.0, DownloadStatus::Failed, None);
                }
                emit_download_progress(
                    &app,
                    &video_id,
                    0.0,
                    DownloadStatus::Failed,
                    None,
                    Some(error),
                );
            }
        }
    });
    Ok(())
}


const MIN_STORAGE_HEADROOM_BYTES: u64 = 128 * 1024 * 1024;

#[cfg(windows)]
fn available_disk_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = dir
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut free_available = 0u64;
    let ok = unsafe {
        GetDiskFreeSpaceExW(
            wide.as_ptr(),
            &mut free_available,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok != 0 {
        Some(free_available)
    } else {
        None
    }
}

#[cfg(not(windows))]
fn available_disk_bytes(_dir: &Path) -> Option<u64> {
    None
}

fn check_storage_headroom(dir: &Path, expected_bytes: u64) -> Result<(), String> {
    let required = MIN_STORAGE_HEADROOM_BYTES.saturating_add(expected_bytes);
    if let Some(available) = available_disk_bytes(dir) {
        if available < required {
            return Err(format!(
                "Insufficient disk space: {:.1} MB free, need at least {:.1} MB",
                available as f64 / (1024.0 * 1024.0),
                required as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    Ok(())
}

fn install_panic_hook(data_dir: PathBuf) {
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let timestamp_ms = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let message = if let Some(s) = info.payload().downcast_ref::<&str>() {
            (*s).to_owned()
        } else if let Some(s) = info.payload().downcast_ref::<String>() {
            s.clone()
        } else {
            "panic".to_owned()
        };
        let location = info
            .location()
            .map(|loc| format!("{}:{}:{}", loc.file(), loc.line(), loc.column()))
            .unwrap_or_default();
        let thread = std::thread::current()
            .name()
            .unwrap_or("unnamed")
            .to_owned();
        let report = serde_json::json!({
            "timestampMs": timestamp_ms,
            "message": message,
            "location": location,
            "thread": thread,
        });
        let crash_path = data_dir.join("last_crash.json");
        let _ = std::fs::write(&crash_path, report.to_string());
        prev(info);
    }));
}

#[tauri::command]
async fn test_webdav_library(url: String, username: String, password: String) -> Result<String, String> {
    obsidian_providers::test_webdav(&url, &username, &password).await
}

#[tauri::command]
async fn test_smb_library(host: String, share: String) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || obsidian_providers::test_smb(&host, &share))
        .await
        .map_err(|e| format!("SMB probe worker failed: {e}"))?
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceEntryView {
    config: SourceConfig,
    display_name: String,
    capabilities: SourceCapabilities,
    health: Option<SourceHealth>,
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SourceProbeResult {
    health: SourceHealth,
    capabilities: SourceCapabilities,
}

fn rebuild_resolver_from_registry(providers: &ProviderState) -> Result<(), String> {
    let mono_session = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone());
    let synced = providers.registry.to_provider_config(mono_session);
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = synced.clone();
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(
        &providers.registry,
        &synced,
        Arc::clone(&providers.breaker),
        Arc::clone(&providers.cooldowns),
    );
    Ok(())
}

#[tauri::command]
async fn test_addon_server_cmd(url: String) -> Result<String, String> {
    obsidian_providers::test_addon_server(&url).await
}

#[tauri::command]
fn list_sources(providers: State<'_, ProviderState>) -> Result<Vec<SourceEntryView>, String> {
    let has_mono_session = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    let out = providers
        .registry
        .configs()
        .into_iter()
        .map(|cfg| {
            let health = providers.registry.current_runtime_health(&cfg);
            let capabilities =
                providers
                    .registry
                    .capabilities_for(&cfg, health.as_ref(), has_mono_session);
            let display_name = cfg.display_name();
            SourceEntryView {
                config: cfg,
                display_name,
                capabilities,
                health,
            }
        })
        .collect();
    Ok(out)
}

#[tauri::command]
async fn add_addon_source(
    url: String,
    label: Option<String>,
    providers: State<'_, ProviderState>,
) -> Result<SourceConfig, String> {
    if let Some(dup) = providers.registry.duplicate_of(&url, None) {
        return Err(format!("Addon already configured as '{}'", dup.display_name()));
    }
    let mut cfg = SourceRegistry::identify(&url, None).await?;
    if let Some(custom_label) = label.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        cfg.label = custom_label.to_owned();
    }
    if !providers.registry.add(cfg.clone()) {
        return Err("Failed to add addon source".to_owned());
    }
    rebuild_resolver_from_registry(&providers)?;
    Ok(cfg)
}

#[tauri::command]
fn update_addon_source(
    config: SourceConfig,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    if !providers.registry.update(config) {
        return Err("Source not found".to_owned());
    }
    rebuild_resolver_from_registry(&providers)
}

#[tauri::command]
fn remove_addon_source(
    id: String,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    if !providers.registry.remove_addon(&id) {
        return Err("Addon source not found".to_owned());
    }
    rebuild_resolver_from_registry(&providers)
}

#[tauri::command]
fn reorder_addon_sources(
    ordered_ids: Vec<String>,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    providers.registry.reorder_addons(&ordered_ids);
    rebuild_resolver_from_registry(&providers)
}

#[tauri::command]
fn toggle_source_enabled(
    id: String,
    enabled: bool,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    providers.registry.toggle_source(&id, enabled);
    rebuild_resolver_from_registry(&providers)
}

#[tauri::command]
async fn probe_source_candidate(
    config: SourceConfig,
    deep_verify_stream: Option<bool>,
    providers: State<'_, ProviderState>,
) -> Result<SourceProbeResult, String> {
    let has_mono_session = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    let (health, capabilities) = providers
        .registry
        .probe_candidate_with_capabilities(
            &config,
            deep_verify_stream.unwrap_or(false),
            has_mono_session,
        )
        .await;
    let _ = rebuild_resolver_from_registry(&providers);
    Ok(SourceProbeResult {
        health,
        capabilities,
    })
}

#[tauri::command]
fn set_provider_config(
    mut config: ProviderConfig,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    let incoming_session = config
        .monochrome_session
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    if incoming_session.is_none() {
        config.monochrome_session = providers
            .config
            .read()
            .ok()
            .and_then(|c| c.monochrome_session.clone())
            .filter(|s| !s.trim().is_empty());
    } else {
        config.monochrome_session = incoming_session;
    }
    // Mirrors SourceRegistry.kt: YouTube fallback is always guaranteed enabled.
    config.enable_youtube = true;
    providers.registry.sync_from_provider_config(&config);
    let synced = providers
        .registry
        .to_provider_config(config.monochrome_session.clone());
    dev_log!(
        "IPC provider config: monochrome={} jiosaavn={} youtube={} addons={} monochrome_session={}",
        synced.enable_monochrome,
        synced.enable_jiosaavn,
        synced.enable_youtube,
        synced.addons.len(),
        synced.monochrome_session.is_some()
    );
    let addon_hosts: Vec<String> = synced
        .addons
        .iter()
        .filter_map(|a| url::Url::parse(&a.base_url).ok())
        .filter_map(|u| u.host_str().map(str::to_owned))
        .collect();
    if !addon_hosts.is_empty() {
        let cooldowns = Arc::clone(&providers.cooldowns);
        tauri::async_runtime::spawn(async move {
            for host in addon_hosts {
                cooldowns.clear_host_cooldown(&host).await;
            }
        });
    }
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = synced.clone();
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(
        &providers.registry,
        &synced,
        Arc::clone(&providers.breaker),
        Arc::clone(&providers.cooldowns),
    );
    providers.config_initialized.store(true, Ordering::Release);
    providers.config_ready.notify_waiters();
    Ok(())
}

#[tauri::command]
async fn refresh_monochrome_session(
    token: String,
    db: State<'_, Database>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
) -> Result<String, String> {
    dev_log!("IPC Monochrome session refresh requested");
    let mono = MonochromeProvider::new(None);
    let (session, _) = mono.refresh_session(&token).await.map_err(|e| {
        dev_log!("Monochrome session refresh failed: {e}");
        e.to_string()
    })?;
    let mut config = providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")?
        .clone();
    config.monochrome_session = Some(session.clone());
    providers.cooldowns.clear_host_cooldown(concat!("mono", "chrome.st")).await;
    providers.cooldowns.clear_host_cooldown(concat!("ti", "dal.com")).await;
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(
        &providers.registry,
        &config,
        Arc::clone(&providers.breaker),
        Arc::clone(&providers.cooldowns),
    );
    providers.config_initialized.store(true, Ordering::Release);
    providers.config_ready.notify_waiters();
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = config;
    let _ = auth_bridge::save_persisted_auth(
        &auth_bridge::auth_state_path(db.data_dir()),
        &auth.export_persisted(Some(session.clone())),
    );
    dev_log!("Monochrome session refreshed, persisted, and provider resolver rebuilt");
    Ok(session)
}

fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        dev_log!("reusing existing main window");
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Basalt Music")
        .inner_size(1120.0, 720.0)
        .min_inner_size(760.0, 520.0)
        .background_color(tauri::webview::Color(5, 5, 7, 255))
        .center()
        .decorations(false)
        .resizable(true)
        .build()?;
    dev_log!("main window created");

    let window_for_events = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            dev_log!("window close requested; destroying WebView and keeping tray process");
            api.prevent_close();
            let _ = window_for_events.destroy();
        }
    });

    Ok(window)
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        if window.is_minimized().unwrap_or(false) || !window.is_visible().unwrap_or(true) {
            dev_log!("tray requested restore of minimized/hidden main window");
            let _ = window.unminimize();
            let _ = window.show();
            let _ = window.set_focus();
        } else {
            dev_log!("tray requested main window hide/destroy");
            let _ = window.destroy();
        }
    } else {
        dev_log!("tray requested main window show/create");
        if let Ok(window) = create_main_window(app) {
            let _ = window.show();
            let _ = window.set_focus();
        }
    }
}

fn show_main_window(app: &AppHandle) {
    if let Ok(window) = create_main_window(app) {
        dev_log!("showing and focusing main window");
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn release_main_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        dev_log!("UI requested window release to tray");
        let _ = window.destroy();
    }
}

#[tauri::command]
fn log_dev_event(event: String) {
    dev_log!("UI event: {event}");
}

#[tauri::command]
fn play_file(
    path: String,
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
    analyzer: State<'_, std::sync::Arc<TrackAnalyzer>>,
) -> Result<(), String> {
    dev_log!("IPC play_file path={path}");
    audio.play_file(path.clone())?;
    media.loaded(&path);
    spawn_background_analysis(
        db.inner().clone(),
        audio.inner().clone(),
        analyzer.inner().clone(),
        path.clone(),
        path.clone(),
        true,
    );
    let title = Path::new(&path)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Local audio")
        .to_owned();
    let _ = db.record_play(&path, &title, "Local", "", "local");
    if let Ok(mut guard) = queue.manager.write() {
        let entry = SavedQueueEntry {
            entry: generate_entry_id(),
            id: path.clone(),
            title,
            artist: "Local".to_owned(),
            art: String::new(),
            rank: 0,
            video: false,
            downloaded: true,
            manual: false,
            album: Some("Local Files".to_owned()),
            language: None,
            duration_seconds: 0,
            album_id: None,
            artist_id: None,
            source_kind: "local".to_owned(),
            provider_id: path,
            video_id: None,
        };
        guard.play_collection(
            vec![entry],
            0,
            QueueSourceType::Folder,
            None,
            false,
            true,
        );
    }
    persist_queue_snapshot(&db, &queue, Some(0));
    Ok(())
}

#[tauri::command]
fn pause(
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
    db: State<'_, Database>,
    queue: State<'_, QueueState>,
) -> Result<(), String> {
    dev_log!("IPC pause");
    audio.pause()?;
    media.status(obsidian_audio::PlaybackState::Paused);
    persist_queue_progress(&db, &queue, audio.snapshot().position_ms);
    Ok(())
}

#[tauri::command]
fn resume(
    app: AppHandle,
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
) -> Result<(), String> {
    dev_log!("IPC resume");
    if let Some(active_state) = app.try_state::<ActiveStreamState>() {
        active_state
            .consecutive_track_errors
            .store(0, Ordering::Release);
        let exhausted_resume = {
            let active_key = active_state
                .active
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|a| (a.cache_key.clone(), a.last_position_ms)));
            if let Some((key, last_pos)) = active_key {
                let was_exhausted = active_state
                    .retry_state
                    .lock()
                    .map(|mut retry| retry.on_user_play_requested(Some(&key)))
                    .unwrap_or(false);
                if was_exhausted {
                    if let Ok(mut guard) = active_state.active.lock() {
                        if let Some(ref mut active) = *guard {
                            if active.cache_key == key {
                                active.last_error_handled = None;
                                active.stall_count = 0;
                            }
                        }
                    }
                    Some(audio.snapshot().position_ms.max(last_pos))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some(pos_ms) = exhausted_resume {
            let _ = trigger_stream_fallback_inner(
                app.clone(),
                "User resumed exhausted track".to_owned(),
                pos_ms,
                true,
                false,
            );
            media.status(obsidian_audio::PlaybackState::Playing);
            return Ok(());
        }
    }
    audio.resume()?;
    media.status(obsidian_audio::PlaybackState::Playing);
    Ok(())
}

#[tauri::command]
fn stop(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    dev_log!("IPC stop");
    audio.stop()?;
    media.status(obsidian_audio::PlaybackState::Idle);
    Ok(())
}

#[tauri::command]
fn seek(
    position_ms: u64,
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
    queue: State<'_, QueueState>,
) -> Result<(), String> {
    dev_log!("IPC seek position_ms={position_ms}");
    let prev_pos_ms = audio.snapshot().position_ms;
    audio.seek(position_ms)?;
    media.position(position_ms);
    if prev_pos_ms <= 30_000 {
        if let Ok(mut mgr) = queue.manager.write() {
            if let Some(entry) = mgr.current_entry() {
                let id = entry.id.clone();
                let artist = entry.artist.clone();
                mgr.record_listening_outcome(&id, &artist, prev_pos_ms, ListeningOutcome::EarlySeek);
            }
        }
    }
    Ok(())
}

#[tauri::command]
fn set_volume(volume: f32, audio: State<'_, AudioEngine>) {
    dev_log!("IPC volume={volume}");
    audio.set_volume(volume);
}

#[tauri::command]
fn get_playback_state(app: AppHandle, audio: State<'_, AudioEngine>) -> PlaybackSnapshot {
    let snap = audio.snapshot();
    maybe_trigger_stream_fallback(&app, &snap);
    snap
}

#[tauri::command]
async fn manual_upgrade_current_track(
    app: AppHandle,
    audio: State<'_, AudioEngine>,
    providers: State<'_, ProviderState>,
    quality_state: State<'_, QualitySettingsState>,
) -> Result<bool, String> {
    let (candidate, playing_stream, cache_key, last_pos, req_seq) = {
        let Some(active_state) = app.try_state::<ActiveStreamState>() else {
            return Ok(false);
        };
        let seq = active_state.play_request_seq.load(Ordering::Acquire);
        let mut guard = active_state.active.lock().map_err(|e| e.to_string())?;
        let Some(active) = guard.as_mut() else {
            return Ok(false);
        };
        active.direct_youtube = false;
        (
            active.candidate.clone(),
            active.stream.clone(),
            active.cache_key.clone(),
            active.last_position_ms,
            seq,
        )
    };
    let target_quality = quality_state
        .streaming_quality
        .read()
        .map(|g| *g)
        .unwrap_or_default();
    if !target_quality.is_lossless() {
        return Ok(false);
    }
    let wants_dolby = app
        .try_state::<AppSettingsState>()
        .and_then(|s| s.0.read().ok().map(|g| g.dolby_atmos))
        .unwrap_or(false);
    let resolver = providers
        .resolver
        .read()
        .map(|g| Arc::clone(&*g))
        .map_err(|e| e.to_string())?;
    let up_mgr = Arc::clone(&quality_state.upgrade);
    up_mgr.ask_by_hand(&cache_key);
    up_mgr.clear_unapplied_upgrade(&cache_key, &playing_stream.url);
    resolver.invalidate_cached_stream(&cache_key).await;
    if !up_mgr.begin_probe(&cache_key) {
        return Ok(false);
    }
    if let Some(stats) = app.try_state::<obsidian_providers::NerdStatsState>() {
        stats.on_lossless_race_start(&cache_key);
    }
    let resolved = resolver
        .upgrade_for(&candidate, &playing_stream, target_quality, wants_dolby)
        .await;
    handle_monochrome_session_required(&app, &resolver);
    let res = match resolved {
        Some(better)
            if obsidian_providers::worth_swapping(
                &better,
                &playing_stream,
                wants_dolby,
                target_quality.is_lossless(),
            ) && obsidian_providers::same_recording_as(
                better.effective_duration_sec(),
                playing_stream.effective_duration_sec(),
            ) =>
        {
            up_mgr.finish_probe(&cache_key, Some(better.clone()));
            let still_current = app
                .try_state::<ActiveStreamState>()
                .filter(|st| st.is_current_play_seq(req_seq))
                .and_then(|st| {
                    st.active
                        .lock()
                        .ok()
                        .and_then(|g| g.as_ref().map(|a| a.cache_key == cache_key))
                })
                .unwrap_or(false);
            if !still_current {
                Ok(false)
            } else {
                let apply_token = up_mgr.begin_applying(&cache_key);
                up_mgr.begin_audition(&cache_key);
                let audio_clone = (*audio).clone();
                let swap_url = better.url.clone();
                let swap_headers = better.headers.clone();
                let swap_result = tokio::task::spawn_blocking(move || {
                    audio_clone.hot_swap_url(swap_url, swap_headers)
                })
                .await
                .map_err(|e| format!("hot-swap task failed: {e}"))
                .and_then(|inner| inner);
                up_mgr.end_audition(&cache_key);
                up_mgr.end_applying(&cache_key, Some(apply_token));
                match swap_result {
                    Ok(aligned_ms) => {
                        let resume_pos = aligned_ms.max(last_pos);
                        up_mgr.confirm_upgrade_applied(&cache_key, better.quality, target_quality);
                        record_nerd_stats_remote(&app, &better);
                        if let Some(st) = app.try_state::<ActiveStreamState>() {
                            if let Ok(mut g) = st.active.lock() {
                                if let Some(ref mut active) = *g {
                                    if active.cache_key == cache_key {
                                        active.stream = better.clone();
                                        active.url = better.url.clone();
                                        active.source_kind = better.source_kind;
                                        active.direct_youtube = false;
                                        active.last_position_ms = resume_pos;
                                    }
                                }
                            }
                        }
                        let _ = app.emit(
                            "quality-upgraded",
                            QualityUpgradedPayload {
                                cache_key: cache_key.clone(),
                                source_kind: better.source_kind,
                                quality: better.quality,
                                codec: better.codec.clone(),
                                resume_position_ms: resume_pos,
                            },
                        );
                        Ok(true)
                    }
                    Err(err) => {
                        if err.contains("aborted") || err.contains("skipped") {
                            up_mgr.unshelve(&cache_key);
                        } else {
                            up_mgr.clear_unapplied_upgrade(&cache_key, &better.url);
                            up_mgr.refuse(&cache_key);
                        }
                        Err(err)
                    }
                }
            }
        }
        Some(rejected) => {
            dev_log!(
                "manual upgrade skipped (not worth swapping or duration mismatch): key={cache_key} source={:?} quality={:?}",
                rejected.source_kind,
                rejected.quality
            );
            up_mgr.finish_probe(&cache_key, None);
            Ok(false)
        }
        None => {
            up_mgr.finish_probe(&cache_key, None);
            Ok(false)
        }
    };
    if let Some(stats) = app.try_state::<obsidian_providers::NerdStatsState>() {
        stats.on_lossless_race_end(&cache_key);
    }
    res
}

#[tauri::command]
async fn revert_to_original_audio(
    app: AppHandle,
    audio: State<'_, AudioEngine>,
    providers: State<'_, ProviderState>,
    quality_state: State<'_, QualitySettingsState>,
) -> Result<bool, String> {
    let (candidate, cache_key, last_pos, req_seq) = {
        let Some(active_state) = app.try_state::<ActiveStreamState>() else {
            return Ok(false);
        };
        let seq = active_state.play_request_seq.load(Ordering::Acquire);
        let guard = active_state.active.lock().map_err(|e| e.to_string())?;
        let Some(active) = guard.as_ref() else {
            return Ok(false);
        };
        if is_already_original_youtube(active.direct_youtube, active.source_kind) {
            return Ok(false);
        }
        (
            active.candidate.clone(),
            active.cache_key.clone(),
            active.last_position_ms,
            seq,
        )
    };
    let live_pos = audio.snapshot().position_ms.max(last_pos);
    let up_mgr = Arc::clone(&quality_state.upgrade);
    up_mgr.forget(&cache_key);
    up_mgr.refuse(&cache_key);

    let resolver = providers
        .resolver
        .read()
        .map(|g| Arc::clone(&*g))
        .map_err(|e| e.to_string())?;
    resolver.invalidate_cached_stream(&cache_key).await;

    let target_quality = quality_state
        .streaming_quality
        .read()
        .map(|g| *g)
        .unwrap_or_default();
    let yt_stream = resolver
        .resolve_for_quality(&candidate, target_quality, false, true)
        .await
        .map_err(|e| e.to_string())?;

    let still_current = app
        .try_state::<ActiveStreamState>()
        .filter(|st| st.is_current_play_seq(req_seq))
        .and_then(|st| {
            st.active
                .lock()
                .ok()
                .and_then(|g| g.as_ref().map(|a| a.cache_key == cache_key))
        })
        .unwrap_or(false);
    if !still_current {
        return Ok(false);
    }

    let audio_clone = (*audio).clone();
    let swap_url = yt_stream.url.clone();
    let swap_headers = yt_stream.headers.clone();
    let swap_result = tokio::task::spawn_blocking(move || {
        audio_clone.hot_swap_url(swap_url, swap_headers)
    })
    .await
    .map_err(|e| format!("original-audio hot-swap task failed: {e}"))
    .and_then(|inner| inner);

    let resume_pos = match swap_result {
        Ok(aligned_ms) => aligned_ms.max(live_pos),
        Err(err) if err.contains("aborted") => return Ok(false),
        Err(err) => {
            dev_log!("revert_to_original_audio hot-swap failed ({err}), falling back to position-preserving play_url_for_track");
            let start_ms = if live_pos > 1_500 { live_pos } else { 0 };
            audio.play_url_for_track(
                yt_stream.url.clone(),
                yt_stream.headers.clone(),
                start_ms,
                Some(candidate_video_id(&candidate)),
            )?;
            live_pos
        }
    };

    record_nerd_stats_remote(&app, &yt_stream);
    if let Some(st) = app.try_state::<ActiveStreamState>() {
        if let Ok(mut g) = st.active.lock() {
            if let Some(ref mut active) = *g {
                if active.cache_key == cache_key {
                    active.stream = yt_stream.clone();
                    active.url = yt_stream.url.clone();
                    active.source_kind = yt_stream.source_kind;
                    active.direct_youtube = true;
                    active.last_error_handled = None;
                    active.last_position_ms = resume_pos;
                }
            }
        }
    }
    let _ = app.emit(
        "stream-fallback",
        StreamFallbackPayload {
            cache_key: cache_key.clone(),
            attempt: 0,
            direct_youtube: true,
            source_kind: yt_stream.source_kind,
            resume_position_ms: resume_pos,
            reason: "original_audio".to_string(),
        },
    );
    Ok(true)
}

#[tauri::command]
async fn recover_playback_stream(
    app: AppHandle,
    audio: State<'_, AudioEngine>,
    force_direct_youtube: Option<bool>,
) -> Result<bool, String> {
    let snap = audio.snapshot();
    let want_direct_yt = force_direct_youtube.unwrap_or(false);
    let active_state = app.state::<ActiveStreamState>();
    let cache_key = if let Ok(mut guard) = active_state.active.lock() {
        if let Some(ref mut active) = *guard {
            active.direct_youtube = want_direct_yt;
            active.last_error_handled = None;
            Some(active.cache_key.clone())
        } else {
            None
        }
    } else {
        None
    };
    if !want_direct_yt {
        if let Ok(mut retry) = active_state.retry_state.lock() {
            retry.on_track_changed(cache_key.as_deref());
        }
    }
    let triggered = trigger_stream_fallback_inner(
        app.clone(),
        snap.error.clone().unwrap_or_else(|| "manual recovery".to_owned()),
        snap.position_ms,
        true,
        !want_direct_yt,
    );
    Ok(triggered)
}

#[tauri::command]
fn queue_next_file(path: String, audio: State<'_, AudioEngine>) -> Result<(), String> {
    dev_log!("IPC queue_next_file path={path}");
    audio.queue_next_file(path)
}

#[tauri::command]
fn set_playback_settings(
    settings: PlaybackSettings,
    state: State<'_, PlaybackSettingsState>,
    audio: State<'_, AudioEngine>,
) -> Result<(), String> {
    audio.set_skip_silence(settings.skip_silence && !settings.bit_perfect);
    audio.set_dsp_bypass(settings.bit_perfect);
    let target_mode = if settings.bit_perfect {
        AudioOutputMode::WasapiExclusive
    } else {
        AudioOutputMode::Shared
    };
    if audio.output_mode() != target_mode {
        if let Err(error) = audio.set_output_mode(target_mode) {
            dev_log!("bit-perfect output mode switch unavailable: {error}");
        }
    }
    let mut guard = state
        .0
        .write()
        .map_err(|_| "playback settings state unavailable")?;
    *guard = settings;
    Ok(())
}

#[derive(serde::Serialize)]
struct AudioLevels {
    rms: f32,
    bass: f32,
    mid: f32,
    beat: f32,
}

#[tauri::command]
fn get_audio_levels(audio: State<'_, AudioEngine>) -> AudioLevels {
    let (rms, bass, mid, beat) = audio.audio_levels();
    AudioLevels { rms, bass, mid, beat }
}

#[tauri::command]
fn trigger_crossfade(
    style: obsidian_audio::TransitionStyle,
    duration_ms: u64,
    audio: State<'_, AudioEngine>,
) -> Result<(), String> {
    dev_log!("IPC trigger_crossfade style={style:?} duration_ms={duration_ms}");
    audio.trigger_crossfade(style, duration_ms)
}

#[tauri::command]
fn set_spatial_audio(enabled: bool, audio: State<'_, AudioEngine>) {
    dev_log!("IPC spatial_audio enabled={enabled}");
    audio.set_spatial_audio(enabled);
}

#[tauri::command]
fn set_eq_enabled(enabled: bool, audio: State<'_, AudioEngine>) {
    dev_log!("IPC eq_enabled enabled={enabled}");
    audio.set_eq_enabled(enabled);
}

#[tauri::command]
fn set_eq_band(
    index: usize,
    band: obsidian_audio::EqBandConfig,
    audio: State<'_, AudioEngine>,
) -> Result<(), String> {
    dev_log!("IPC set_eq_band index={index} config={band:?}");
    audio.set_eq_band(index, band)
}

#[tauri::command]
fn reset_eq(audio: State<'_, AudioEngine>) {
    dev_log!("IPC reset_eq");
    audio.reset_eq();
}

#[tauri::command]
fn set_normalization_gain(gain: f32, audio: State<'_, AudioEngine>) {
    dev_log!("IPC set_normalization_gain gain={gain}");
    audio.set_normalization_gain(gain);
}

#[tauri::command]
fn set_jadoo_dsp_settings(settings: JadooDspSettings, audio: State<'_, AudioEngine>) {
    dev_log!("IPC set_jadoo_dsp_settings surround={:?}", settings.surround_mode);
    audio.set_jadoo_dsp_settings(settings);
}

#[tauri::command]
fn get_jadoo_dsp_settings(audio: State<'_, AudioEngine>) -> JadooDspSettings {
    audio.jadoo_dsp_settings()
}

#[tauri::command]
fn compute_iso226_contour(
    current_phon: f32,
    reference_phon: f32,
    driver_extension: f32,
    amount: f32,
) -> [f32; 15] {
    compute_iso226_contour_db(current_phon, reference_phon, driver_extension, amount)
}

#[tauri::command]
fn get_automix_performance_mode(
    analyzer: State<'_, std::sync::Arc<TrackAnalyzer>>,
) -> AutomixPerformanceMode {
    analyzer.performance_mode()
}

#[tauri::command]
fn set_automix_performance_mode(
    analyzer: State<'_, std::sync::Arc<TrackAnalyzer>>,
    mode: String,
) -> AutomixPerformanceMode {
    let parsed = AutomixPerformanceMode::from_name(&mode);
    analyzer.set_performance_mode(parsed);
    dev_log!("IPC set_automix_performance_mode mode={parsed:?}");
    parsed
}

#[tauri::command]
async fn analyze_track_file(
    track_id: String,
    path: String,
    db: State<'_, Database>,
    audio: State<'_, AudioEngine>,
    analyzer: State<'_, std::sync::Arc<TrackAnalyzer>>,
    apply_normalization: Option<bool>,
) -> Result<TrackAnalysis, String> {
    let tid = track_id.trim().to_owned();
    if tid.is_empty() {
        return Err("track_id must not be empty".to_owned());
    }
    let tid_bg = tid.clone();
    let path_bg = path.clone();
    let analyzer_bg = analyzer.inner().clone();
    let analysis = tauri::async_runtime::spawn_blocking(move || {
        analyzer_bg.analyze_and_cache(&tid_bg, &path_bg)
    })
    .await
    .map_err(|e| format!("Analysis worker failed: {e}"))??
    .ok_or_else(|| "Track analysis is already in progress".to_owned())?;
    if let Ok(payload) = serde_json::to_string(&analysis) {
        let _ = db.save_track_analysis(&tid, &payload);
    }
    if apply_normalization.unwrap_or(false) {
        audio.set_normalization_gain(analysis.effective_normalization_gain());
    }
    Ok(analysis)
}

#[tauri::command]
fn probe_flac_file(path: String) -> Result<FlacStreamInfo, String> {
    flac_probe_format(path)
}

#[tauri::command]
async fn verify_flac_file(path: String) -> Result<FlacVerifyReport, String> {
    tauri::async_runtime::spawn_blocking(move || flac_verify_file(path))
        .await
        .map_err(|e| format!("FLAC verification worker failed: {e}"))?
}

#[tauri::command]
async fn transcode_download_to_flac(
    video_id: String,
    source_path: String,
    bits_per_sample: u8,
    db: State<'_, Database>,
) -> Result<String, String> {
    let src = PathBuf::from(&source_path);
    let target = src.with_extension("flac");
    let target_clone = target.clone();
    let _info = tauri::async_runtime::spawn_blocking(move || {
        obsidian_audio::transcode_to_flac(&src, &target_clone, bits_per_sample)
    })
    .await
    .map_err(|e| format!("FLAC transcode worker failed: {e}"))??;
    let out_str = target.to_string_lossy().into_owned();
    let _ = db.update_download_progress(&video_id, 1.0, DownloadStatus::Completed, Some(&out_str));
    Ok(out_str)
}

#[tauri::command]
fn get_flac_cache_stats(cache: State<'_, FlacCacheManager>) -> FlacCacheStats {
    cache.stats()
}

#[tauri::command]
fn clear_flac_cache(cache: State<'_, FlacCacheManager>) -> usize {
    cache.clear()
}

#[tauri::command]
fn trim_flac_cache(cache: State<'_, FlacCacheManager>) -> usize {
    cache.trim()
}

#[tauri::command]
fn get_audio_output_devices() -> Vec<AudioOutputDeviceInfo> {
    list_output_devices()
}

#[tauri::command]
fn get_audio_output_mode(audio: State<'_, AudioEngine>) -> AudioOutputMode {
    audio.output_mode()
}

#[tauri::command]
fn set_audio_output_mode(
    mode: AudioOutputMode,
    audio: State<'_, AudioEngine>,
) -> Result<AudioOutputMode, String> {
    dev_log!("IPC set_audio_output_mode mode={mode:?}");
    audio.set_output_mode(mode)
}

#[tauri::command]
fn get_spatial_sound_capabilities() -> SpatialSoundCapabilities {
    detect_spatial_capabilities()
}

#[tauri::command]
fn get_audio_output_policy_status(audio: State<'_, AudioEngine>) -> AudioOutputPolicyStatus {
    let snap = audio.snapshot();
    let src_sr = snap.track.as_ref().map(|t| t.sample_rate);
    let src_bits = snap.track.as_ref().map(|t| t.bits_per_sample as u8);
    let out_sr = (snap.output_sample_rate > 0).then_some(snap.output_sample_rate);
    evaluate_output_policy_status(audio.output_mode(), src_sr, src_bits, out_sr)
}

#[tauri::command]
fn get_app_settings(
    state: State<'_, AppSettingsState>,
    db: State<'_, Database>,
) -> Result<AppSettingsResponse, String> {
    let settings = state
        .0
        .read()
        .map_err(|_| "app settings state unavailable".to_owned())?
        .clone();
    let effective = resolve_effective_downloads_dir(settings.download_location.as_deref(), &db);
    Ok(AppSettingsResponse {
        settings,
        effective_download_dir: effective.to_string_lossy().into_owned(),
        default_download_dir: db.downloads_dir().to_string_lossy().into_owned(),
    })
}

#[tauri::command]
fn save_app_settings(
    mut settings: PersistedAppSettings,
    state: State<'_, AppSettingsState>,
    db: State<'_, Database>,
    audio: State<'_, AudioEngine>,
    quality: State<'_, QualitySettingsState>,
    analyzer: State<'_, std::sync::Arc<TrackAnalyzer>>,
    playback: State<'_, PlaybackSettingsState>,
) -> Result<AppSettingsResponse, String> {
    if let Some(ref raw) = settings.download_location {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            settings.download_location = None;
        } else {
            let candidate = PathBuf::from(trimmed);
            std::fs::create_dir_all(&candidate)
                .map_err(|e| format!("Invalid download folder '{trimmed}': {e}"))?;
            settings.download_location = Some(candidate.to_string_lossy().into_owned());
        }
    }
    save_persisted_app_settings(&app_settings_path(db.data_dir()), &settings)?;
    apply_app_settings_to_runtime(
        &settings,
        audio.inner(),
        Some(quality.inner()),
        Some(analyzer.inner().as_ref()),
        Some(playback.inner()),
    );
    if let Ok(mut guard) = state.0.write() {
        *guard = settings.clone();
    }
    let effective = resolve_effective_downloads_dir(settings.download_location.as_deref(), &db);
    dev_log!(
        "IPC save_app_settings quality={} dl={} bit_perfect={} spatial={} dir={}",
        settings.streaming_quality,
        settings.download_quality,
        settings.bit_perfect,
        settings.spatial_enabled,
        effective.display()
    );
    Ok(AppSettingsResponse {
        settings,
        effective_download_dir: effective.to_string_lossy().into_owned(),
        default_download_dir: db.downloads_dir().to_string_lossy().into_owned(),
    })
}

#[tauri::command]
fn open_downloads_folder(
    state: State<'_, AppSettingsState>,
    db: State<'_, Database>,
) -> Result<String, String> {
    let custom = state
        .0
        .read()
        .ok()
        .and_then(|g| g.download_location.clone());
    let dir = resolve_effective_downloads_dir(custom.as_deref(), &db);
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&dir)
            .spawn()
            .map_err(|e| format!("Failed to open File Explorer: {e}"))?;
    }
    Ok(dir.to_string_lossy().into_owned())
}

#[tauri::command]
fn open_folder_in_explorer(path: String) -> Result<(), String> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err("Path cannot be empty".to_owned());
    }
    let target = PathBuf::from(trimmed);
    if !target.exists() {
        return Err(format!("Path does not exist: {trimmed}"));
    }
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        if target.is_file() {
            cmd.arg(format!("/select,{}", target.display()));
        } else {
            cmd.arg(&target);
        }
        cmd.spawn()
            .map_err(|e| format!("Failed to open File Explorer: {e}"))?;
    }
    Ok(())
}

struct LocalFoldersState(RwLock<Vec<String>>);

fn local_folders_path(data_dir: &Path) -> PathBuf {
    data_dir.join("local_folders.json")
}

fn load_local_folders(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .unwrap_or_default()
}

fn save_local_folders(path: &Path, folders: &[String]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = serde_json::to_string_pretty(folders)
        .map_err(|e| format!("Failed to serialize local folders: {e}"))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("Failed to write local folders tmp: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Failed to commit local folders: {e}"))
}

#[derive(Clone, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SavedLocalFolderSummary {
    path: String,
    name: String,
    track_count: usize,
    total_bytes: u64,
    exists: bool,
    is_saved: bool,
}

fn default_windows_music_dir() -> Option<PathBuf> {
    std::env::var_os("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Music"))
        .filter(|p| p.is_dir())
}

fn collect_local_folder_summaries(saved: Vec<String>) -> Vec<SavedLocalFolderSummary> {
    let mut out = Vec::new();
    let mut seen_lower = std::collections::HashSet::new();

    for raw in saved {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_ascii_lowercase();
        if !seen_lower.insert(key) {
            continue;
        }
        let pb = PathBuf::from(trimmed);
        let name = pb
            .file_name()
            .and_then(|s| s.to_str())
            .filter(|s| !s.is_empty())
            .unwrap_or(trimmed)
            .to_owned();
        let exists = pb.is_dir();
        let (track_count, total_bytes) = if exists {
            let entries = obsidian_audio::scan_local_folder(&pb, 2_000);
            let bytes = entries.iter().map(|e| e.file_size_bytes).sum();
            (entries.len(), bytes)
        } else {
            (0, 0)
        };
        out.push(SavedLocalFolderSummary {
            path: trimmed.to_owned(),
            name,
            track_count,
            total_bytes,
            exists,
            is_saved: true,
        });
    }

    if let Some(music_dir) = default_windows_music_dir() {
        let music_str = music_dir.to_string_lossy().into_owned();
        if seen_lower.insert(music_str.to_ascii_lowercase()) {
            let entries = obsidian_audio::scan_local_folder(&music_dir, 2_000);
            let bytes = entries.iter().map(|e| e.file_size_bytes).sum();
            out.push(SavedLocalFolderSummary {
                path: music_str,
                name: "Music (Windows Default)".to_owned(),
                track_count: entries.len(),
                total_bytes: bytes,
                exists: true,
                is_saved: false,
            });
        }
    }

    out
}

#[tauri::command]
async fn list_local_music_folders(
    state: State<'_, LocalFoldersState>,
) -> Result<Vec<SavedLocalFolderSummary>, String> {
    let saved = state
        .0
        .read()
        .map_err(|_| "local folders state unavailable".to_owned())?
        .clone();
    tokio::task::spawn_blocking(move || collect_local_folder_summaries(saved))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_local_music_folder(
    folder_path: String,
    state: State<'_, LocalFoldersState>,
    db: State<'_, Database>,
) -> Result<Vec<SavedLocalFolderSummary>, String> {
    let trimmed = folder_path.trim().to_owned();
    if trimmed.is_empty() {
        return Err("Folder path cannot be empty".to_owned());
    }
    let pb = PathBuf::from(&trimmed);
    if !pb.is_dir() {
        return Err(format!("Folder not found: {trimmed}"));
    }
    let canonical = pb.to_string_lossy().into_owned();
    let updated = {
        let mut guard = state
            .0
            .write()
            .map_err(|_| "local folders state unavailable".to_owned())?;
        if !guard
            .iter()
            .any(|existing| existing.eq_ignore_ascii_case(&canonical))
        {
            guard.push(canonical);
        }
        guard.clone()
    };
    save_local_folders(&local_folders_path(db.data_dir()), &updated)?;
    tokio::task::spawn_blocking(move || collect_local_folder_summaries(updated))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_local_music_folder(
    folder_path: String,
    state: State<'_, LocalFoldersState>,
    db: State<'_, Database>,
) -> Result<Vec<SavedLocalFolderSummary>, String> {
    let trimmed = folder_path.trim();
    let updated = {
        let mut guard = state
            .0
            .write()
            .map_err(|_| "local folders state unavailable".to_owned())?;
        guard.retain(|existing| !existing.eq_ignore_ascii_case(trimmed));
        guard.clone()
    };
    save_local_folders(&local_folders_path(db.data_dir()), &updated)?;
    tokio::task::spawn_blocking(move || collect_local_folder_summaries(updated))
        .await
        .map_err(|e| e.to_string())
}

struct DspProfilesState(RwLock<DspBackup>);

fn dsp_profiles_path(data_dir: &Path) -> PathBuf {
    data_dir.join("dsp_profiles.json")
}

fn load_dsp_profiles(path: &Path) -> DspBackup {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|raw| decode_dsp_backup(&raw).ok())
        .unwrap_or_default()
}

fn save_dsp_profiles(path: &Path, backup: &DspBackup) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let json = encode_dsp_backup(&backup.session_state, &backup.eq_presets)?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json).map_err(|e| format!("Failed to write DSP profiles tmp: {e}"))?;
    std::fs::rename(&tmp, path).map_err(|e| format!("Failed to commit DSP profiles: {e}"))
}

fn parse_surround_mode_str(raw: &str) -> SurroundMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "traditional" => SurroundMode::Traditional,
        "front" => SurroundMode::Front,
        "wide" => SurroundMode::Wide,
        _ => SurroundMode::Off,
    }
}

fn parse_dbfb_mode_str(raw: &str) -> DbfbMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "normal" => DbfbMode::Normal,
        "high" => DbfbMode::High,
        _ => DbfbMode::Off,
    }
}

fn parse_hdr_mode_str(raw: &str) -> HdrMode {
    match raw.trim().to_ascii_lowercase().as_str() {
        "restoration" => HdrMode::Restoration,
        _ => HdrMode::Pure,
    }
}

fn apply_dsp_session_to_engine(session: &DspSessionState, audio: &AudioEngine) {
    audio.set_eq_enabled(session.master_enabled);
    let gains = sanitize_band_gains(&session.band_gains);
    for i in 0..EQ_BAND_COUNT {
        let user_gain = gains.get(i).copied().unwrap_or(0.0);
        let device_corr = session
            .device_type
            .correction_db(i, session.device_quality_tier);
        let total_db = (user_gain + device_corr).clamp(-15.0, 15.0);
        let _ = audio.set_eq_band(
            i,
            EqBandConfig {
                filter_type: EqFilterType::Peaking,
                frequency_hz: DEFAULT_PEQ_FREQUENCIES_HZ[i],
                gain_db: total_db,
                q: 1.4,
                enabled: total_db.abs() > 0.01,
            },
        );
    }
    let current = audio.jadoo_dsp_settings();
    let jadoo = JadooDspSettings {
        surround_mode: parse_surround_mode_str(&session.surround_mode),
        loudness_contour_enabled: session.loudness_enabled,
        current_phon: current.current_phon,
        reference_phon: session.loudness_reference_phon,
        loudness_amount: session.loudness_amount,
        driver_extension: current.driver_extension,
        sbc_enabled: session.sbc_mode_enabled,
        mbc_enabled: session.hdr_enabled,
        analog_bass_enabled: session.analog_bass_enabled,
        pultec_freq_index: session.analog_bass_pultec_freq_index.min(3) as u8,
        pultec_boost: session.analog_bass_pultec_boost,
        pultec_cut: session.analog_bass_pultec_cut,
        tube_drive: session.analog_bass_drive,
        tube_warmth: session.analog_bass_warmth,
        tube_drift: session.analog_bass_drift,
        dbfb_mode: parse_dbfb_mode_str(&session.dbfb_mode),
        hdr_mode: parse_hdr_mode_str(&session.hdr_mode),
    };
    audio.set_jadoo_dsp_settings(jadoo);
    let total_gain_db = (session.pre_gain + session.post_gain).clamp(-12.0, 12.0);
    let linear_gain = 10.0_f32.powf(total_gain_db / 20.0);
    audio.set_normalization_gain(linear_gain);
}

#[derive(Clone, Debug, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct DspSessionSavePayload {
    master_enabled: bool,
    band_gains: Vec<f32>,
    selected_preset_name: String,
    #[serde(default)]
    pre_gain: f32,
    #[serde(default)]
    post_gain: f32,
    device_type: DspDeviceType,
    device_quality_tier: f32,
    jadoo: JadooDspSettings,
    #[serde(default)]
    norm_gain: Option<f32>,
}

#[tauri::command]
fn get_dsp_profiles(
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
) -> Result<DspBackup, String> {
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    guard.session_state.apply_jadoo(&audio.jadoo_dsp_settings());
    Ok(guard.clone())
}

#[tauri::command]
fn save_dsp_session_state(
    payload: DspSessionSavePayload,
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
    db: State<'_, Database>,
) -> Result<DspBackup, String> {
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    guard.session_state.master_enabled = payload.master_enabled;
    guard.session_state.band_gains = sanitize_band_gains(&payload.band_gains);
    guard.session_state.selected_preset_name = payload.selected_preset_name;
    guard.session_state.pre_gain = payload.pre_gain.clamp(-12.0, 12.0);
    guard.session_state.post_gain = payload.post_gain.clamp(-12.0, 12.0);
    guard.session_state.device_type = payload.device_type;
    guard.session_state.device_quality_tier = payload.device_quality_tier.clamp(0.0, 1.0);
    guard.session_state.hdr_enabled = payload.jadoo.mbc_enabled;
    guard.session_state.apply_jadoo(&payload.jadoo);

    audio.set_eq_enabled(guard.session_state.master_enabled);
    for i in 0..EQ_BAND_COUNT {
        let user_gain = guard.session_state.band_gains.get(i).copied().unwrap_or(0.0);
        let device_corr = guard
            .session_state
            .device_type
            .correction_db(i, guard.session_state.device_quality_tier);
        let total_db = (user_gain + device_corr).clamp(-15.0, 15.0);
        let _ = audio.set_eq_band(
            i,
            EqBandConfig {
                filter_type: EqFilterType::Peaking,
                frequency_hz: DEFAULT_PEQ_FREQUENCIES_HZ[i],
                gain_db: total_db,
                q: 1.4,
                enabled: total_db.abs() > 0.01,
            },
        );
    }
    audio.set_jadoo_dsp_settings(payload.jadoo);
    if let Some(norm) = payload.norm_gain {
        audio.set_normalization_gain(norm.clamp(0.25, 3.0));
    } else {
        let total_gain_db = (guard.session_state.pre_gain + guard.session_state.post_gain).clamp(-12.0, 12.0);
        audio.set_normalization_gain(10.0_f32.powf(total_gain_db / 20.0));
    }
    save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard)?;
    Ok(guard.clone())
}

#[tauri::command]
fn set_dsp_device_profile(
    device_type: DspDeviceType,
    quality_tier: f32,
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
    db: State<'_, Database>,
) -> Result<DspBackup, String> {
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    guard.session_state.device_type = device_type;
    guard.session_state.device_quality_tier = quality_tier.clamp(0.0, 1.0);
    apply_dsp_session_to_engine(&guard.session_state, audio.inner());
    save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard)?;
    Ok(guard.clone())
}

#[tauri::command]
fn save_eq_preset(
    name: String,
    gains: Vec<f32>,
    profiles: State<'_, DspProfilesState>,
    db: State<'_, Database>,
) -> Result<DspBackup, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Preset name cannot be empty".to_owned());
    }
    let preset = SavedEqPreset {
        name: trimmed.to_owned(),
        gains,
        pre_gain_db: 0.0,
        post_gain_db: 0.0,
    }
    .sanitized();
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    if let Some(existing) = guard
        .eq_presets
        .iter_mut()
        .find(|p| p.name.eq_ignore_ascii_case(trimmed))
    {
        *existing = preset;
    } else {
        guard.eq_presets.push(preset);
    }
    guard.session_state.selected_preset_name = trimmed.to_owned();
    save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard)?;
    Ok(guard.clone())
}

#[tauri::command]
fn delete_eq_preset(
    name: String,
    profiles: State<'_, DspProfilesState>,
    db: State<'_, Database>,
) -> Result<DspBackup, String> {
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    guard
        .eq_presets
        .retain(|p| !p.name.eq_ignore_ascii_case(name.trim()));
    if guard
        .session_state
        .selected_preset_name
        .eq_ignore_ascii_case(name.trim())
    {
        guard.session_state.selected_preset_name.clear();
    }
    save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard)?;
    Ok(guard.clone())
}

#[tauri::command]
fn export_dsp_backup_json(
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
) -> Result<String, String> {
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    guard.session_state.apply_jadoo(&audio.jadoo_dsp_settings());
    encode_dsp_backup(&guard.session_state, &guard.eq_presets)
}

#[tauri::command]
fn import_dsp_backup_json(
    raw: String,
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
    db: State<'_, Database>,
) -> Result<DspBackup, String> {
    let decoded = decode_dsp_backup(&raw)?;
    let mut guard = profiles
        .0
        .write()
        .map_err(|_| "DSP profiles state unavailable".to_owned())?;
    *guard = decoded.clone();
    apply_dsp_session_to_engine(&guard.session_state, audio.inner());
    save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard)?;
    Ok(decoded)
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppBackupPlaylist {
    name: String,
    #[serde(default)]
    is_liked_songs: bool,
    #[serde(default)]
    tracks: Vec<TrackInput>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct AppBackupPayload {
    version: u32,
    app_version: String,
    exported_at_ms: u64,
    #[serde(default)]
    playlists: Vec<AppBackupPlaylist>,
    #[serde(default)]
    history: Vec<HistoryEntry>,
    #[serde(default)]
    search_history: Vec<SearchHistoryEntry>,
    #[serde(default)]
    dsp_backup_json: Option<String>,
    #[serde(default)]
    settings: Option<serde_json::Value>,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct AppBackupImportSummary {
    playlists_restored: usize,
    tracks_restored: usize,
    dsp_restored: bool,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct DiagnosticsReport {
    app_version: String,
    os: String,
    data_dir: String,
    opus_supported: bool,
    providers_enabled: Vec<String>,
    auth: auth_bridge::AuthBridgeStatus,
    playlist_count: usize,
    history_count: usize,
    download_count: usize,
    flac_cache: FlacCacheStats,
    output_sample_rate: u32,
    output_channels: usize,
    event_count: usize,
    has_crash_report: bool,
    formatted_report: String,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateCheckResult {
    current_version: String,
    latest_version: String,
    release_name: String,
    release_notes: String,
    release_url: String,
    published_at: String,
    update_available: bool,
    /// One of: "update_available", "up_to_date", "ahead_of_release", "no_releases"
    status: String,
}

#[tauri::command]
fn export_app_backup(
    settings_json: Option<String>,
    db: State<'_, Database>,
    profiles: State<'_, DspProfilesState>,
    audio: State<'_, AudioEngine>,
) -> Result<String, String> {
    let playlists = db.list_playlists().map_err(|e| e.to_string())?;
    let mut backup_playlists = Vec::with_capacity(playlists.len());
    for pl in playlists {
        let tracks = db.get_playlist_tracks(pl.id).unwrap_or_default();
        let track_inputs = tracks
            .into_iter()
            .map(|t| TrackInput {
                video_id: t.video_id,
                title: t.title,
                artist: t.artist,
                thumbnail_url: t.thumbnail_url,
                source: String::new(),
            })
            .collect();
        backup_playlists.push(AppBackupPlaylist {
            name: pl.name,
            is_liked_songs: pl.is_liked_songs,
            tracks: track_inputs,
        });
    }
    let history = db.get_recent_history(500).unwrap_or_default();
    let search_history = db.get_search_history(100).unwrap_or_default();
    let dsp_backup_json = profiles.0.write().ok().and_then(|mut guard| {
        guard.session_state.apply_jadoo(&audio.jadoo_dsp_settings());
        encode_dsp_backup(&guard.session_state, &guard.eq_presets).ok()
    });
    let settings = settings_json
        .as_deref()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(s).ok());
    let exported_at_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let payload = AppBackupPayload {
        version: 2,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        exported_at_ms,
        playlists: backup_playlists,
        history,
        search_history,
        dsp_backup_json,
        settings,
    };
    serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())
}

#[tauri::command]
fn import_app_backup(
    raw: String,
    db: State<'_, Database>,
    profiles: State<'_, DspProfilesState>,
) -> Result<AppBackupImportSummary, String> {
    let parsed: AppBackupPayload =
        serde_json::from_str(&raw).map_err(|e| format!("Invalid backup JSON: {e}"))?;
    let existing = db.list_playlists().unwrap_or_default();
    let mut playlists_restored = 0usize;
    let mut tracks_restored = 0usize;
    for pl in parsed.playlists {
        let target_id = if pl.is_liked_songs {
            existing
                .iter()
                .find(|p| p.is_liked_songs)
                .map(|p| p.id)
        } else {
            existing
                .iter()
                .find(|p| !p.is_liked_songs && p.name.eq_ignore_ascii_case(&pl.name))
                .map(|p| p.id)
        };
        let playlist_id = match target_id {
            Some(id) => id,
            None => {
                if pl.name.trim().is_empty() {
                    continue;
                }
                db.create_playlist(&pl.name).map_err(|e| e.to_string())?.id
            }
        };
        playlists_restored += 1;
        for track in pl.tracks {
            if db.add_track_to_playlist(playlist_id, &track).is_ok() {
                tracks_restored += 1;
            }
        }
    }
    let mut dsp_restored = false;
    if let Some(dsp_raw) = parsed.dsp_backup_json {
        if let Ok(decoded) = decode_dsp_backup(&dsp_raw) {
            if let Ok(mut guard) = profiles.0.write() {
                *guard = decoded;
                let _ = save_dsp_profiles(&dsp_profiles_path(db.data_dir()), &guard);
                dsp_restored = true;
            }
        }
    }
    Ok(AppBackupImportSummary {
        playlists_restored,
        tracks_restored,
        dsp_restored,
    })
}

fn build_diagnostics_report_for_app(app: &AppHandle) -> Result<DiagnosticsReport, String> {
    let db = app.state::<Database>();
    let providers = app.state::<ProviderState>();
    let auth = app.state::<auth_bridge::AuthBridgeState>();
    let cache = app.state::<FlacCacheManager>();
    let audio = app.state::<AudioEngine>();

    let cfg = providers.config.read().ok().map(|c| c.clone());
    let mut providers_enabled = Vec::new();
    let mono_ready = cfg
        .as_ref()
        .and_then(|c| c.monochrome_session.as_ref())
        .is_some_and(|s| !s.trim().is_empty());
    if let Some(ref c) = cfg {
        if c.enable_monochrome {
            providers_enabled.push("Monochrome".to_owned());
        }
        if c.enable_jiosaavn {
            providers_enabled.push("JioSaavn".to_owned());
        }
        if c.enable_youtube {
            providers_enabled.push("YouTube".to_owned());
        }
        if c.addon_url.as_ref().is_some_and(|u| !u.trim().is_empty()) {
            providers_enabled.push("Custom Addon".to_owned());
        }
    }
    let auth_status = auth.status(mono_ready);
    let playlist_count = db.list_playlists().map(|v| v.len()).unwrap_or(0);
    let history_count = db.get_recent_history(1000).map(|v| v.len()).unwrap_or(0);
    let download_count = db.list_downloads().map(|v| v.len()).unwrap_or(0);
    let flac_cache = cache.stats();
    let snap = audio.snapshot();
    let app_version = env!("CARGO_PKG_VERSION").to_owned();
    let os = format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH);
    let data_dir = db.data_dir().display().to_string();
    let opus_supported = is_opus_decoder_available();
    let app_settings = app
        .try_state::<AppSettingsState>()
        .and_then(|s| s.0.read().ok().map(|g| g.clone()))
        .unwrap_or_default();
    let nerd_stats = app
        .try_state::<obsidian_providers::NerdStatsState>()
        .map(|s| s.current());
    let dsp_session = app
        .try_state::<DspProfilesState>()
        .and_then(|s| s.0.read().ok().map(|g| g.session_state.clone()));

    let (formatted_report, event_count, has_crash_report) = diagnostics::build_diagnostic_report(
        &diagnostics::DiagnosticContext {
            app_version: &app_version,
            os: &os,
            data_dir: db.data_dir(),
            opus_supported,
            streaming_quality: &app_settings.streaming_quality,
            download_quality: &app_settings.download_quality,
            bit_perfect: app_settings.bit_perfect,
            provider_config: cfg.as_ref(),
            providers_enabled: &providers_enabled,
            monochrome_verified: auth_status.monochrome_session_ready,
            youtube_logged_in: auth_status.youtube_logged_in,
            spotify_ready: auth_status.spotify_token_ready,
            playlist_count,
            history_count,
            download_count,
            flac_cache: &flac_cache,
            audio_snapshot: &snap,
            nerd_stats: nerd_stats.as_ref(),
            dsp_session: dsp_session.as_ref(),
        },
    );

    Ok(DiagnosticsReport {
        app_version,
        os,
        data_dir,
        opus_supported,
        providers_enabled,
        auth: auth_status,
        playlist_count,
        history_count,
        download_count,
        flac_cache,
        output_sample_rate: snap.output_sample_rate,
        output_channels: snap.output_channels,
        event_count,
        has_crash_report,
        formatted_report,
    })
}

#[tauri::command]
fn get_diagnostics_report(app: AppHandle) -> Result<DiagnosticsReport, String> {
    build_diagnostics_report_for_app(&app)
}

#[tauri::command]
fn export_diagnostics_to_downloads(
    app: AppHandle,
) -> Result<diagnostics::ExportedLogResult, String> {
    let report = build_diagnostics_report_for_app(&app)?;
    let db = app.state::<Database>();
    diagnostics::export_report_to_downloads(
        &report.formatted_report,
        db.data_dir(),
        report.event_count,
    )
}

#[tauri::command]
fn share_diagnostics_log(app: AppHandle) -> Result<diagnostics::SharedLogResult, String> {
    let report = build_diagnostics_report_for_app(&app)?;
    let db = app.state::<Database>();
    let exported = diagnostics::export_report_to_downloads(
        &report.formatted_report,
        db.data_dir(),
        report.event_count,
    )?;
    let revealed_in_folder = diagnostics::reveal_file_in_folder(Path::new(&exported.path));
    Ok(diagnostics::SharedLogResult {
        file_name: exported.file_name,
        path: exported.path,
        display_location: exported.display_location,
        event_count: exported.event_count,
        formatted_report: report.formatted_report,
        revealed_in_folder,
    })
}

#[tauri::command]
fn clear_diagnostic_logs() -> Result<(), String> {
    diagnostics::clear_events();
    Ok(())
}

const GITHUB_REPO_OWNER: &str = "purval26";
const GITHUB_REPO_NAME: &str = "basalt-music";

fn parse_semver_tuple(v: &str) -> Option<(u64, u64, u64)> {
    let clean = v.trim().trim_start_matches('v').split('-').next()?;
    let mut parts = clean.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

fn validate_external_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("URL is empty".to_owned());
    }
    let parsed = url::Url::parse(trimmed).map_err(|e| format!("Invalid URL: {e}"))?;
    match parsed.scheme() {
        "https" | "http" => Ok(parsed.to_string()),
        other => Err(format!("Unsupported URL scheme: {other}")),
    }
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let safe_url = validate_external_url(&url)?;
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", &safe_url])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(&safe_url)
            .spawn()
            .map_err(|e| format!("Failed to open browser: {e}"))?;
        return Ok(());
    }
}

#[tauri::command]
async fn check_github_update() -> Result<UpdateCheckResult, String> {
    let current_version = env!("CARGO_PKG_VERSION").to_owned();
    let repo_url = format!("https://github.com/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}");
    let releases_page = format!("{repo_url}/releases");
    let api_host = ["https", "://", "api.", "github.com"].concat();
    let endpoint = format!("{api_host}/repos/{GITHUB_REPO_OWNER}/{GITHUB_REPO_NAME}/releases/latest");
    let client = shared_http_client();
    let resp = client
        .get(&endpoint)
        .header("User-Agent", format!("Basalt-Music/{current_version}"))
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|_| "Could not reach GitHub. Check your internet connection and try again.".to_owned())?;
    let status_code = resp.status().as_u16();
    if status_code == 404 {
        return Ok(UpdateCheckResult {
            current_version: current_version.clone(),
            latest_version: current_version,
            release_name: "No releases published yet".to_owned(),
            release_notes: String::new(),
            release_url: releases_page,
            published_at: String::new(),
            update_available: false,
            status: "no_releases".to_owned(),
        });
    }
    if status_code == 403 || status_code == 429 {
        return Err("GitHub API rate limit reached. Please try again in a few minutes.".to_owned());
    }
    if !resp.status().is_success() {
        return Err(format!("GitHub Releases API returned HTTP {status_code}"));
    }
    let body: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Failed to parse GitHub release response: {e}"))?;
    let raw_tag = body
        .get("tag_name")
        .and_then(|v| v.as_str())
        .unwrap_or("unknown");
    let latest_version = raw_tag.trim().trim_start_matches('v').to_owned();
    let release_name = body
        .get("name")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| format!("Basalt Music v{latest_version}"));
    let published_at = body
        .get("published_at")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let release_url = body
        .get("html_url")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .unwrap_or(releases_page);
    let release_notes = body
        .get("body")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .unwrap_or("")
        .to_owned();
    let (update_available, status) = match (
        parse_semver_tuple(&latest_version),
        parse_semver_tuple(&current_version),
    ) {
        (Some(latest), Some(curr)) if latest > curr => (true, "update_available".to_owned()),
        (Some(latest), Some(curr)) if latest < curr => (false, "ahead_of_release".to_owned()),
        (Some(_), Some(_)) => (false, "up_to_date".to_owned()),
        _ if latest_version != "unknown" && latest_version != current_version => {
            (true, "update_available".to_owned())
        }
        _ => (false, "up_to_date".to_owned()),
    };
    Ok(UpdateCheckResult {
        current_version,
        latest_version,
        release_name,
        release_notes,
        release_url,
        published_at,
        update_available,
        status,
    })
}

#[tauri::command]
fn is_opus_supported() -> bool {
    is_opus_decoder_available()
}

#[tauri::command]
fn get_auth_bridge_status(
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
) -> auth_bridge::AuthBridgeStatus {
    let mono_ready = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    auth.status(mono_ready)
}

#[tauri::command]
fn set_spotify_sp_dc(
    sp_dc: Option<String>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> auth_bridge::AuthBridgeStatus {
    auth.set_spotify_sp_dc(sp_dc);
    let mono_sess = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono_sess));
    let mono_ready = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    auth.status(mono_ready)
}

#[tauri::command]
async fn harvest_spotify_token(
    app: AppHandle,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let _ = auth.harvest_spotify_token(&app).await?;
    let _ = auth.mint_spotify_client_token().await;
    let mono_ready = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    Ok(auth.status(mono_ready))
}

async fn exchange_and_store_monochrome_token(
    turnstile_token: &str,
    auth: &auth_bridge::AuthBridgeState,
    providers: &ProviderState,
    db: &Database,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let mono = MonochromeProvider::new(None);
    let (session, expires) = mono
        .refresh_session(turnstile_token)
        .await
        .map_err(|e| e.to_string())?;
    let mut config = providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")?
        .clone();
    config.monochrome_session = Some(session);
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(
        &providers.registry,
        &config,
        Arc::clone(&providers.breaker),
        Arc::clone(&providers.cooldowns),
    );
    providers.config_initialized.store(true, Ordering::Release);
    providers.config_ready.notify_waiters();
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = config;
    auth.set_monochrome_expires(expires);
    let mono_sess = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(
        &auth_bridge::auth_state_path(db.data_dir()),
        &auth.export_persisted(mono_sess),
    );
    Ok(auth.status(true))
}

#[tauri::command]
async fn exchange_monochrome_token(
    token: String,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let trimmed = token.trim();
    if trimmed.is_empty() {
        return Err("Missing Monochrome verification token".to_owned());
    }
    exchange_and_store_monochrome_token(trimmed, &auth, &providers, &db).await
}

#[tauri::command]
async fn solve_monochrome_turnstile(
    app: AppHandle,
    interactive: Option<bool>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let turnstile_token = auth
        .solve_monochrome_turnstile(&app, interactive.unwrap_or(true))
        .await?;
    exchange_and_store_monochrome_token(&turnstile_token, &auth, &providers, &db).await
}

#[tauri::command]
fn set_manual_po_token(
    token: Option<String>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> auth_bridge::AuthBridgeStatus {
    auth.set_manual_po_token(token);
    let mono_sess = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono_sess));
    let mono_ready = providers
        .config
        .read()
        .ok()
        .and_then(|c| c.monochrome_session.clone())
        .is_some_and(|s| !s.trim().is_empty());
    auth.status(mono_ready)
}

#[tauri::command]
async fn mint_youtube_po_token(
    app: AppHandle,
    visitor_data: Option<String>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
) -> Result<usize, String> {
    let _ = auth
        .mint_po_token(&app, visitor_data.as_deref().unwrap_or(""))
        .await?;
    Ok(auth.status(false).po_token_cached_count)
}

#[tauri::command]
async fn login_youtube_music(
    app: AppHandle,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    auth.login_youtube_music(&app).await?;
    let mono = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono.clone()));
    Ok(auth.status(mono.is_some()))
}

#[tauri::command]
async fn set_youtube_cookie(
    cookie: String,
    visitor_data: Option<String>,
    auth_user: Option<String>,
    page_id: Option<String>,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let trimmed = cookie.trim().to_owned();
    if !trimmed.is_empty() && !auth_bridge::has_youtube_apisid(&trimmed) {
        return Err("Cookie must include SAPISID, __Secure-3PAPISID, or __Secure-1PAPISID".to_owned());
    }
    if trimmed.is_empty() {
        auth.clear_youtube_session();
    } else {
        let (name, email, avatar) = match auth_bridge::fetch_youtube_account_menu(
            &trimmed,
            auth_user.as_deref(),
            page_id.as_deref(),
            visitor_data.as_deref(),
        )
        .await
        {
            auth_bridge::AccountMenuResult::Ok(info) => (info.name, info.email, info.avatar_url),
            auth_bridge::AccountMenuResult::SignedOut => {
                return Err("YouTube rejected this cookie (signed out or expired)".to_owned());
            }
            _ => ("YouTube User".to_owned(), String::new(), String::new()),
        };
        auth.set_youtube_session_full(
            Some(trimmed),
            visitor_data,
            auth_user,
            page_id,
            Some(name),
            Some(email),
            Some(avatar),
            false,
        );
    }
    let mono = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono.clone()));
    Ok(auth.status(mono.is_some()))
}

#[tauri::command]
async fn refresh_youtube_account(
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    let _ = auth.refresh_youtube_account().await?;
    let mono = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono.clone()));
    Ok(auth.status(mono.is_some()))
}

#[tauri::command]
async fn sign_out_youtube_music(
    app: tauri::AppHandle,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    auth.clear_youtube_session();
    auth_bridge::AuthBridgeState::clear_youtube_webview_data(&app);
    let mono = providers.config.read().ok().and_then(|c| c.monochrome_session.clone());
    let _ = auth_bridge::save_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()), &auth.export_persisted(mono.clone()));
    Ok(auth.status(mono.is_some()))
}

#[tauri::command]
async fn clear_auth_bridges(
    app: tauri::AppHandle,
    auth: State<'_, auth_bridge::AuthBridgeState>,
    providers: State<'_, ProviderState>,
    db: State<'_, Database>,
) -> Result<auth_bridge::AuthBridgeStatus, String> {
    auth.clear_all();
    auth_bridge::AuthBridgeState::clear_youtube_webview_data(&app);
    auth_bridge::clear_persisted_auth(&auth_bridge::auth_state_path(db.data_dir()));
    let updated_config = providers.config.write().ok().map(|mut cfg| {
        cfg.monochrome_session = None;
        cfg.clone()
    });
    if let Some(config) = updated_config {
        if let Ok(mut resolver) = providers.resolver.write() {
            *resolver = make_resolver(
                &providers.registry,
                &config,
                Arc::clone(&providers.breaker),
                Arc::clone(&providers.cooldowns),
            );
        }
    }
    Ok(auth.status(false))
}



#[tauri::command]
async fn fetch_lyrics(
    request: obsidian_lyrics::LyricsRequest,
) -> Result<Option<obsidian_lyrics::LyricsResult>, String> {
    dev_log!(
        "IPC fetch_lyrics title={:?} artist={:?} duration_ms={}",
        request.title,
        request.artist,
        request.duration_ms
    );
    Ok(obsidian_lyrics::LyricsRepository::lyrics(request).await)
}

#[tauri::command]
async fn fetch_lyrics_from_source(
    source: obsidian_lyrics::LyricsSource,
    video_id: String,
    title: String,
    artist: String,
    duration_ms: i64,
    album: Option<String>,
    isrc: Option<String>,
) -> Result<Option<obsidian_lyrics::LyricsResult>, String> {
    dev_log!(
        "IPC fetch_lyrics_from_source source={source:?} title={title:?} artist={artist:?}"
    );
    Ok(obsidian_lyrics::LyricsRepository::fetch_specific(
        source,
        &video_id,
        &title,
        &artist,
        duration_ms,
        album.as_deref(),
        isrc.as_deref(),
    )
    .await)
}

#[tauri::command]
async fn fetch_studio_artwork(
    title: String,
    artist: String,
    album: Option<String>,
    duration_sec: Option<i64>,
) -> Result<Option<String>, String> {
    dev_log!("IPC fetch_studio_artwork title={title:?} artist={artist:?}");
    Ok(artwork::fetch_studio_artwork_url(
        &title,
        &artist,
        album.as_deref().unwrap_or(""),
        duration_sec,
    )
    .await)
}

#[tauri::command]
fn get_translation_languages() -> Vec<obsidian_lyrics::TranslationLanguage> {
    obsidian_lyrics::TRANSLATION_LANGUAGES.to_vec()
}

#[tauri::command]
async fn translate_lyrics(
    translator: tauri::State<'_, obsidian_lyrics::LyricsTranslator>,
    lines: Vec<obsidian_lyrics::LyricLine>,
    target_language: String,
) -> Result<obsidian_lyrics::TranslationResult, String> {
    dev_log!(
        "IPC translate_lyrics lines={} target={target_language}",
        lines.len()
    );
    Ok(translator.translate(&lines, &target_language).await)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    #[cfg(target_os = "windows")]
    {
        // Prevent Edge WebView2 Tracking Prevention from blocking third-party
        // storage/cookies required by Cloudflare Turnstile inside the Monochrome iframe.
        let key = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
        let flag = "--disable-features=msTrackingPrevention";
        let existing = std::env::var(key).unwrap_or_default();
        if !existing.contains("msTrackingPrevention") {
            let next = if existing.trim().is_empty() {
                flag.to_owned()
            } else {
                format!("{existing} {flag}")
            };
            std::env::set_var(key, next);
        }
    }

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .manage(ExitGuard(AtomicBool::new(false)))
        .manage(auth_bridge::AuthBridgeState::default())
        .manage(obsidian_lyrics::LyricsTranslator::new())
        .manage(std::sync::Arc::new(TrackAnalyzer::new()))
        .manage(ActiveStreamState::default())
        .manage(QualitySettingsState::default())
        .invoke_handler(tauri::generate_handler![
            release_main_window,
            log_dev_event,
            play_file,
            pause,
            resume,
            stop,
            seek,
            set_volume,
            get_playback_state,
            get_audio_levels,
            queue_next_file,
            trigger_crossfade,
            set_playback_settings,
            set_spatial_audio,
            set_eq_enabled,
            set_eq_band,
            reset_eq,
            set_normalization_gain,
            set_jadoo_dsp_settings,
            get_jadoo_dsp_settings,
            compute_iso226_contour,
            get_automix_performance_mode,
            set_automix_performance_mode,
            get_audio_quality,
            set_audio_quality,
            get_download_quality,
            set_download_quality,
            recover_playback_stream,
            manual_upgrade_current_track,
            revert_to_original_audio,
            analyze_track_file,
            probe_flac_file,
            verify_flac_file,
            transcode_download_to_flac,
            get_flac_cache_stats,
            clear_flac_cache,
            trim_flac_cache,
            get_audio_output_devices,
            get_audio_output_mode,
            set_audio_output_mode,
            get_spatial_sound_capabilities,
            get_audio_output_policy_status,
            get_app_settings,
            save_app_settings,
            open_downloads_folder,
            open_folder_in_explorer,
            list_local_music_folders,
            add_local_music_folder,
            remove_local_music_folder,
            get_dsp_profiles,
            save_dsp_session_state,
            set_dsp_device_profile,
            save_eq_preset,
            delete_eq_preset,
            export_dsp_backup_json,
            import_dsp_backup_json,
            export_app_backup,
            import_app_backup,
            get_diagnostics_report,
            export_diagnostics_to_downloads,
            share_diagnostics_log,
            clear_diagnostic_logs,
            check_github_update,
            open_external_url,
            get_sleep_timer_status,
            get_nerd_stats,
            set_sleep_timer,
            is_opus_supported,
            get_auth_bridge_status,
            set_spotify_sp_dc,
            harvest_spotify_token,
            exchange_monochrome_token,
            solve_monochrome_turnstile,
            set_manual_po_token,
            mint_youtube_po_token,
            clear_auth_bridges,
            login_youtube_music,
            set_youtube_cookie,
            refresh_youtube_account,
            sign_out_youtube_music,
            fetch_lyrics,
            fetch_lyrics_from_source,
            fetch_studio_artwork,
            get_translation_languages,
            translate_lyrics,
            search_tracks,
            browse_entity,
            browse_category,
            get_mood_and_genres,
            get_mood_genre_artwork,
            fetch_spotify_canvas,
            preview_spotify_import,
            import_spotify_playlist,
            import_youtube_playlist,
            scan_local_music_folder,
            get_home_shelves,
            get_remote_home_page,
            get_youtube_library_playlists,
            write_audio_file_tags,
            get_search_suggestions,
            resolve_and_play,
            queue_remote_next,
            set_provider_config,
            list_sources,
            add_addon_source,
            update_addon_source,
            remove_addon_source,
            reorder_addon_sources,
            toggle_source_enabled,
            probe_source_candidate,
            test_webdav_library,
            test_smb_library,
            test_addon_server_cmd,
            refresh_monochrome_session,
            get_playlists,
            create_playlist,
            delete_playlist,
            rename_playlist,
            update_playlist_details,
            touch_playlist_played,
            toggle_like,
            get_playlist_tracks,
            add_to_playlist,
            remove_from_playlist,
            get_history,
            clear_history,
            add_search_history,
            get_search_history,
            remove_search_history,
            clear_search_history,
            cache_track_analysis,
            get_cached_track_analysis,
            start_download,
            cancel_download,
            list_downloads,
            delete_download,
            get_saved_queue,
            play_queue,
            start_radio,
            skip_next,
            skip_previous,
            add_to_queue,
            add_to_queue_next,
            remove_queue_item,
            move_queue_item,
            jump_to_queue_item,
            toggle_shuffle,
            toggle_repeat
        ])
        .setup(|app| {
            obsidian_providers::set_diagnostic_log_sink(diagnostics::record_external_event);
            obsidian_audio::set_diagnostic_log_sink(diagnostics::record_external_event);
            let opus_ok = is_opus_decoder_available();
            obsidian_providers::set_youtube_opus_enabled(opus_ok);
            dev_log!("startup: opus_decoder_available={opus_ok}");
            dev_log!("application setup started");
            let db = Database::open_default().map_err(std::io::Error::other)?;
            if let Ok(reset) = db.reset_interrupted_downloads() {
                if reset > 0 {
                    dev_log!("reset {reset} interrupted downloads to FAILED on startup");
                }
            }
            let mut saved_queue = load_checkpoint(db.queue_checkpoint_path())
                .ok()
                .flatten()
                .unwrap_or_default();
            if let Ok(Some(progress)) = load_progress(db.queue_progress_path()) {
                if saved_queue.index_of_entry(Some(&progress.entry)).is_some() {
                    saved_queue.current_entry = Some(progress.entry);
                    saved_queue.position_ms = progress.position_ms;
                    saved_queue.repeat_mode = progress.repeat_mode;
                }
            }
            dev_log!(
                "sqlite db ready at {:?} (restored {} queued entries)",
                db.data_dir(),
                saved_queue.entries.len()
            );
            let audio = AudioEngine::new().map_err(std::io::Error::other)?;
            if let Some(analyzer_state) = app.try_state::<std::sync::Arc<TrackAnalyzer>>() {
                let cb_db = db.clone();
                let cb_audio = audio.clone();
                let cb_analyzer = Arc::clone(&*analyzer_state);
                audio.set_stream_complete_callback(Arc::new(move |track_id, path, cleanup| {
                    let path_str = path.to_string_lossy().into_owned();
                    spawn_background_analysis_with_guard(
                        cb_db.clone(),
                        cb_audio.clone(),
                        Arc::clone(&cb_analyzer),
                        track_id,
                        path_str,
                        false,
                        Some(cleanup),
                    );
                }));
            }
            let media = MediaControls::start(audio.clone(), app.handle().clone())
                .map_err(std::io::Error::other)?;
            dev_log!("audio engine and Windows media controls ready");
            let flac_cache = FlacCacheManager::new(db.data_dir());
            let purged_flac = flac_cache.purge_legacy_format_if_needed();
            if purged_flac > 0 {
                dev_log!("purged {purged_flac} legacy FLAC cache entries");
            }
            app.manage(flac_cache);
            let dsp_profiles = load_dsp_profiles(&dsp_profiles_path(db.data_dir()));
            apply_dsp_session_to_engine(&dsp_profiles.session_state, &audio);
            dev_log!(
                "restored persisted DSP session (eq_enabled={}, preset={}, device={:?})",
                dsp_profiles.session_state.master_enabled,
                dsp_profiles.session_state.selected_preset_name,
                dsp_profiles.session_state.device_type
            );
            app.manage(DspProfilesState(RwLock::new(dsp_profiles)));
            let persisted_settings = load_persisted_app_settings(&app_settings_path(db.data_dir()));
            let playback_state = PlaybackSettingsState::default();
            let quality_state_ref = app.try_state::<QualitySettingsState>();
            let analyzer_ref = app.try_state::<std::sync::Arc<TrackAnalyzer>>();
            apply_app_settings_to_runtime(
                &persisted_settings,
                &audio,
                quality_state_ref.as_deref(),
                analyzer_ref.as_deref().map(|a| a.as_ref()),
                Some(&playback_state),
            );
            dev_log!(
                "restored persisted app settings (quality={}, dl={}, bit_perfect={}, spatial={})",
                persisted_settings.streaming_quality,
                persisted_settings.download_quality,
                persisted_settings.bit_perfect,
                persisted_settings.spatial_enabled
            );
            app.manage(AppSettingsState(RwLock::new(persisted_settings)));
            let saved_local_folders = load_local_folders(&local_folders_path(db.data_dir()));
            app.manage(LocalFoldersState(RwLock::new(saved_local_folders)));
            app.manage(SleepTimerState::default());
            app.manage(obsidian_providers::NerdStatsState::default());
            let auth_file = auth_bridge::auth_state_path(db.data_dir());
            install_panic_hook(db.data_dir().to_path_buf());
            app.manage(db);
            app.manage(QueueState::new(QueueManager::from_saved(saved_queue)));
            app.manage(ActiveDownloads::default());
            app.manage(TransitionScheduler::default());
            app.manage(playback_state);
            app.manage(audio);
            app.manage(media);
            let mut config = ProviderConfig::default();
            let saved_auth = auth_bridge::load_persisted_auth(&auth_file);
            if let Some(auth_state) = app.try_state::<auth_bridge::AuthBridgeState>() {
                auth_state.restore_persisted(&saved_auth);
                obsidian_providers::set_youtube_po_token_provider(Some(Arc::new(
                    auth_bridge::DesktopPoTokenProvider::new(
                        app.handle().clone(),
                        auth_state.inner().clone(),
                    ),
                )));
            }
            if saved_auth.monochrome_session.is_some() {
                if auth_bridge::is_monochrome_expiry_valid(saved_auth.monochrome_expires.as_deref()) {
                    config.monochrome_session = saved_auth.monochrome_session.clone();
                    dev_log!("restored persisted Monochrome session from auth_state.json");
                } else {
                    if let Some(auth_state) = app.try_state::<auth_bridge::AuthBridgeState>() {
                        auth_state.set_monochrome_expires(None);
                    }
                    dev_log!("discarded expired persisted Monochrome session from auth_state.json");
                }
            }
            if saved_auth.manual_po_token.is_some() {
                dev_log!("restored persisted YouTube PoToken from auth_state.json");
            }
            let breaker = Arc::new(GlobalBotBreaker::default());
            let cooldowns = Arc::new(Cooldowns::default());
            let registry = Arc::new(SourceRegistry::from_provider_config(&config));
            app.manage(ProviderState {
                resolver: RwLock::new(make_resolver(
                    &registry,
                    &config,
                    Arc::clone(&breaker),
                    Arc::clone(&cooldowns),
                )),
                registry,
                config: RwLock::new(config),
                breaker,
                cooldowns,
                config_ready: Arc::new(tokio::sync::Notify::new()),
                config_initialized: AtomicBool::new(false),
            });
            let show_hide = MenuItem::with_id(app, "show-hide", "Show / Hide", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_hide, &quit])?;
            let icon = app
                .default_window_icon()
                .cloned()
                .expect("configured application icon is required for the tray");

            TrayIconBuilder::new()
                .icon(icon)
                .tooltip("Basalt Music")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show-hide" => toggle_main_window(app),
                    "quit" => {
                        dev_log!("tray quit requested");
                        app.state::<ExitGuard>().0.store(true, Ordering::SeqCst);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        dev_log!("tray icon left click");
                        toggle_main_window(tray.app_handle());
                    }
                })
                .build(app)?;

            create_main_window(app.handle())?;
            let resume_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                // Let setup finish registering managed state and the initial window.
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                resume_saved_playback(resume_handle).await;
            });
            let scheduler_handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                transition_scheduler_loop(scheduler_handle).await;
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Basalt Music");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            let db = app_handle.state::<Database>();
            let queue = app_handle.state::<QueueState>();
            let pos = app_handle.state::<AudioEngine>().snapshot().position_ms;
            persist_queue_progress(&db, &queue, pos);
            if !app_handle.state::<ExitGuard>().0.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::{
        select_buffering_stall_action, should_advance_on_terminal_error,
        should_fallback_for_preview_duration, BufferingStallAction,
    };

    #[test]
    fn preview_fallback_matches_android_2087_and_allows_short_tracks() {
        // Alternative source serving <=45s when target is full-length or unknown -> fallback
        assert!(should_fallback_for_preview_duration(true, 30_000, 200_000));
        assert!(should_fallback_for_preview_duration(true, 45_000, 0));
        // Genuinely short track (expected <=45s) -> do NOT fallback
        assert!(!should_fallback_for_preview_duration(true, 30_000, 30_000));
        assert!(!should_fallback_for_preview_duration(true, 45_000, 45_000));
        // Native YouTube (not alternative) -> do NOT fallback
        assert!(!should_fallback_for_preview_duration(false, 30_000, 200_000));
        // Full-length stream -> do NOT fallback
        assert!(!should_fallback_for_preview_duration(true, 180_000, 200_000));
    }

    #[test]
    fn buffering_stall_action_respects_alternative_and_max_stalls() {
        assert_eq!(
            select_buffering_stall_action(true, 0),
            BufferingStallAction::FallbackToYouTube
        );
        assert_eq!(
            select_buffering_stall_action(false, 1),
            BufferingStallAction::RefreshStream
        );
        assert_eq!(
            select_buffering_stall_action(true, 2),
            BufferingStallAction::None
        );
        assert_eq!(
            select_buffering_stall_action(false, 2),
            BufferingStallAction::None
        );
    }

    #[test]
    fn terminal_error_advances_up_to_two_consecutive_failures() {
        assert!(should_advance_on_terminal_error(0, true));
        assert!(should_advance_on_terminal_error(1, true));
        assert!(!should_advance_on_terminal_error(2, true));
        assert!(!should_advance_on_terminal_error(0, false));
    }

    #[test]
    fn initial_stream_plan_consumes_prewarmed_or_fast_starts_for_lossless() {
        use super::{select_initial_stream_plan, InitialStreamPlan};
        use obsidian_providers::{AudioQuality, AudioQualityTier, ResolvedStream, SourceKind};

        let lossless_prewarm = ResolvedStream {
            source_kind: SourceKind::Monochrome,
            quality: AudioQualityTier::Lossless,
            ..Default::default()
        };
        let hires_prewarm = ResolvedStream {
            source_kind: SourceKind::Monochrome,
            quality: AudioQualityTier::HiResLossless,
            ..Default::default()
        };

        // Prewarmed lossless stream within target tier is consumed directly
        assert_eq!(
            select_initial_stream_plan(
                Some(&lossless_prewarm),
                SourceKind::YouTube,
                AudioQuality::MonochromeLossless
            ),
            InitialStreamPlan::UsePrewarmed
        );

        // Prewarmed Hi-Res stream exceeds High target -> do NOT use prewarmed
        assert_eq!(
            select_initial_stream_plan(
                Some(&hires_prewarm),
                SourceKind::YouTube,
                AudioQuality::High
            ),
            InitialStreamPlan::DirectFullResolve
        );

        // No prewarm + lossless target + non-Monochrome candidate -> fast-start then background upgrade
        assert_eq!(
            select_initial_stream_plan(
                None,
                SourceKind::YouTube,
                AudioQuality::MonochromeLossless
            ),
            InitialStreamPlan::FastStartThenUpgrade
        );

        // Monochrome candidate or non-lossless target -> direct full resolve
        assert_eq!(
            select_initial_stream_plan(
                None,
                SourceKind::Monochrome,
                AudioQuality::MonochromeLossless
            ),
            InitialStreamPlan::DirectFullResolve
        );
        assert_eq!(
            select_initial_stream_plan(None, SourceKind::YouTube, AudioQuality::High),
            InitialStreamPlan::DirectFullResolve
        );
    }

    #[test]
    fn quality_change_reload_decision_handles_tier_transitions() {
        use super::should_reload_active_on_quality_change;
        use obsidian_providers::{AudioQuality, AudioQualityTier, SourceKind};
        // No-op when setting is unchanged
        assert!(!should_reload_active_on_quality_change(
            AudioQuality::MonochromeLossless,
            AudioQuality::MonochromeLossless,
            AudioQualityTier::Lossless,
            SourceKind::Monochrome,
        ));
        // Lossless -> High must reload to downgrade
        assert!(should_reload_active_on_quality_change(
            AudioQuality::MonochromeLossless,
            AudioQuality::High,
            AudioQualityTier::HiResLossless,
            SourceKind::Monochrome,
        ));
        // High -> MonochromeLossless on lossy YouTube must reload to upgrade
        assert!(should_reload_active_on_quality_change(
            AudioQuality::High,
            AudioQuality::MonochromeLossless,
            AudioQualityTier::High,
            SourceKind::YouTube,
        ));
        // MonochromeLossless -> Lossless while playing Monochrome must reload (Lossless excludes Monochrome)
        assert!(should_reload_active_on_quality_change(
            AudioQuality::MonochromeLossless,
            AudioQuality::Lossless,
            AudioQualityTier::Lossless,
            SourceKind::Monochrome,
        ));
        // Lossless -> MonochromeLossless when already Hi-Res Monochrome needs no reload
        assert!(!should_reload_active_on_quality_change(
            AudioQuality::Lossless,
            AudioQuality::MonochromeLossless,
            AudioQualityTier::HiResLossless,
            SourceKind::Monochrome,
        ));
        // High -> Low reloads to honor lower bitrate cap
        assert!(should_reload_active_on_quality_change(
            AudioQuality::High,
            AudioQuality::Low,
            AudioQualityTier::High,
            SourceKind::YouTube,
        ));
    }

    #[test]
    fn original_youtube_guard_detects_already_direct_youtube() {
        use super::is_already_original_youtube;
        use obsidian_providers::SourceKind;
        assert!(is_already_original_youtube(true, SourceKind::YouTube));
        assert!(!is_already_original_youtube(false, SourceKind::YouTube));
        assert!(!is_already_original_youtube(true, SourceKind::Monochrome));
        assert!(!is_already_original_youtube(false, SourceKind::JioSaavn));
    }
}
