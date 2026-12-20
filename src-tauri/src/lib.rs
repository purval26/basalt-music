use obsidian_audio::{AudioEngine, PlaybackSnapshot};
use obsidian_providers::providers::{
    AddonProvider, JioSaavnProvider, MonochromeProvider, YouTubeProvider,
};
use obsidian_providers::{
    GlobalBotBreaker, MusicProvider, ProviderConfig, ResolvedStream, SourceResolver, TrackCandidate,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use tauri::State;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::WebviewWindowBuilder,
    AppHandle, Manager, WebviewUrl, WebviewWindow,
};

const MAIN_WINDOW: &str = "main";

#[cfg(debug_assertions)]
macro_rules! dev_log {
    ($($arg:tt)*) => { eprintln!("[obsidian-dev][tauri] {}", format_args!($($arg)*)); };
}
#[cfg(not(debug_assertions))]
macro_rules! dev_log {
    ($($arg:tt)*) => {};
}

#[cfg(windows)]
mod media_controls {
    use obsidian_audio::{AudioEngine, PlaybackState};
    use smtc_tokio::{WindowsMediaEvent, WindowsMediaManager};
    use std::{path::Path, sync::mpsc, thread, time::Duration};

    enum Update {
        Metadata(String),
        Status(PlaybackState),
        Position(u64),
    }

    /// Publishes this app as a Windows media session and routes OS transport actions to audio.
    pub struct MediaControls(mpsc::Sender<Update>);

    impl MediaControls {
        pub fn start(audio: AudioEngine) -> Result<Self, String> {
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
                    let Some(mut events) = manager.take_event_rx() else { return };
                    let runtime = match tokio::runtime::Builder::new_current_thread().enable_time().build() {
                        Ok(runtime) => runtime,
                        Err(error) => {
                            eprintln!("Unable to start Windows media event loop: {error}");
                            return;
                        }
                    };
                    runtime.block_on(async move {
                        let mut ticker = tokio::time::interval(Duration::from_secs(1));
                        let mut current_title: Option<String> = None;
                        let mut published_duration = 0;
                        let mut published_title: Option<String> = None;
                        loop {
                            tokio::select! {
                                event = events.recv() => match event {
                                    Some(WindowsMediaEvent::Play) => { dev_log!("Windows media play action"); let _ = audio.resume(); }
                                    Some(WindowsMediaEvent::Pause) => { dev_log!("Windows media pause action"); let _ = audio.pause(); }
                                    Some(WindowsMediaEvent::Stop) => { dev_log!("Windows media stop action"); let _ = audio.stop(); }
                                    Some(WindowsMediaEvent::SetPosition(ms)) => { dev_log!("Windows media seek action: position_ms={ms}"); let _ = audio.seek(ms); }
                                    Some(WindowsMediaEvent::Next | WindowsMediaEvent::Previous) => {}
                                    None => break,
                                },
                                _ = ticker.tick() => {
                                    while let Ok(update) = update_rx.try_recv() {
                                        match update {
                                            Update::Metadata(title) => current_title = Some(title),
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
                                    if let (Some(title), Some(track)) = (&current_title, &snapshot.track) {
                                        if published_duration != track.duration_ms || published_title.as_ref() != Some(title) {
                                            published_duration = track.duration_ms;
                                            published_title = Some(title.clone());
                                            manager.set_metadata(
                                                title, &["Unknown Artist".to_string()], "Local Files", published_duration, None,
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
            let _ = self.0.send(Update::Metadata(title));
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
    pub struct MediaControls;
    impl MediaControls {
        pub fn start(_: AudioEngine) -> Result<Self, String> {
            Ok(Self)
        }
        pub fn loaded(&self, _: &str) {}
        pub fn status(&self, _: PlaybackState) {}
        pub fn position(&self, _: u64) {}
    }
}

use media_controls::MediaControls;

struct ExitGuard(AtomicBool);

struct ProviderState {
    resolver: RwLock<Arc<SourceResolver>>,
    config: RwLock<ProviderConfig>,
}
fn make_resolver(config: &ProviderConfig) -> Arc<SourceResolver> {
    let breaker = Arc::new(GlobalBotBreaker::default());
    let mut providers: Vec<Arc<dyn MusicProvider>> = Vec::new();
    if let Some(url) = &config.addon_url {
        providers.push(Arc::new(AddonProvider::new(url.clone())));
    }
    if config.enable_monochrome {
        providers.push(Arc::new(MonochromeProvider::new(
            config.monochrome_session.clone(),
        )));
    }
    if config.enable_jiosaavn {
        providers.push(Arc::new(JioSaavnProvider::default()));
    }
    if config.enable_youtube {
        providers.push(Arc::new(YouTubeProvider::new(Arc::clone(&breaker))));
    }
    Arc::new(SourceResolver::with_breaker(providers, breaker))
}

#[tauri::command]
async fn search_tracks(
    query: String,
    providers: State<'_, ProviderState>,
) -> Result<Vec<TrackCandidate>, String> {
    dev_log!("IPC search_tracks query_chars={}", query.chars().count());
    let resolver = Arc::clone(
        &*providers
            .resolver
            .read()
            .map_err(|_| "provider state unavailable")?,
    );
    let results = resolver.search(&query).await;
    dev_log!("IPC search_tracks completed results={}", results.len());
    Ok(results)
}
#[tauri::command]
async fn resolve_and_play(
    candidate: TrackCandidate,
    providers: State<'_, ProviderState>,
    audio: State<'_, AudioEngine>,
    media: State<'_, MediaControls>,
) -> Result<ResolvedStream, String> {
    dev_log!(
        "IPC resolve_and_play source={:?} title={:?}",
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
    audio.play_url(stream.url.clone(), stream.headers.clone())?;
    media.loaded(&candidate.title);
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
    dev_log!(
        "IPC remote standby deck queued source={:?} quality={:?}",
        stream.source_kind,
        stream.quality
    );
    Ok(stream)
}
#[tauri::command]
fn set_provider_config(
    config: ProviderConfig,
    providers: State<'_, ProviderState>,
) -> Result<(), String> {
    dev_log!(
        "IPC provider config: monochrome={} jiosaavn={} youtube={} addon_configured={}",
        config.enable_monochrome,
        config.enable_jiosaavn,
        config.enable_youtube,
        config.addon_url.is_some()
    );
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = config.clone();
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(&config);
    Ok(())
}
#[tauri::command]
async fn refresh_monochrome_session(
    token: String,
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
    *providers
        .resolver
        .write()
        .map_err(|_| "provider state unavailable")? = make_resolver(&config);
    *providers
        .config
        .write()
        .map_err(|_| "provider config unavailable")? = config;
    dev_log!("Monochrome session refreshed and provider resolver rebuilt");
    Ok(session)
}

fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        dev_log!("reusing existing main window");
        return Ok(window);
    }

    let window = WebviewWindowBuilder::new(app, MAIN_WINDOW, WebviewUrl::App("index.html".into()))
        .title("Obsidian Music")
        .inner_size(1120.0, 720.0)
        .min_inner_size(760.0, 520.0)
        .background_color(tauri::webview::Color(0, 0, 0, 255))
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
        dev_log!("tray requested main window hide/destroy");
        let _ = window.destroy();
    } else {
        dev_log!("tray requested main window show/create");
        let _ = create_main_window(app);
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
) -> Result<(), String> {
    dev_log!("IPC play_file path={path}");
    audio.play_file(path.clone())?;
    media.loaded(&path);
    Ok(())
}

#[tauri::command]
fn pause(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    dev_log!("IPC pause");
    audio.pause()?;
    media.status(obsidian_audio::PlaybackState::Paused);
    Ok(())
}

#[tauri::command]
fn resume(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    dev_log!("IPC resume");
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
) -> Result<(), String> {
    dev_log!("IPC seek position_ms={position_ms}");
    audio.seek(position_ms)?;
    media.position(position_ms);
    Ok(())
}

#[tauri::command]
fn set_volume(volume: f32, audio: State<'_, AudioEngine>) {
    dev_log!("IPC volume={volume}");
    audio.set_volume(volume);
}

#[tauri::command]
fn get_playback_state(audio: State<'_, AudioEngine>) -> PlaybackSnapshot {
    audio.snapshot()
}

#[tauri::command]
fn queue_next_file(path: String, audio: State<'_, AudioEngine>) -> Result<(), String> {
    dev_log!("IPC queue_next_file path={path}");
    audio.queue_next_file(path)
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

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // Keep repeated launches from creating additional tray processes or windows.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main_window(app);
        }))
        .manage(ExitGuard(AtomicBool::new(false)))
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
            queue_next_file,
            trigger_crossfade,
            set_spatial_audio,
            set_eq_enabled,
            set_eq_band,
            reset_eq,
            search_tracks,
            resolve_and_play,
            queue_remote_next,
            set_provider_config,
            refresh_monochrome_session
        ])
        .setup(|app| {
            dev_log!("application setup started");
            let audio = AudioEngine::new().map_err(std::io::Error::other)?;
            let media = MediaControls::start(audio.clone()).map_err(std::io::Error::other)?;
            dev_log!("audio engine and Windows media controls ready");
            app.manage(audio);
            app.manage(media);
            let config = ProviderConfig::default();
            app.manage(ProviderState {
                resolver: RwLock::new(make_resolver(&config)),
                config: RwLock::new(config),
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
                .tooltip("Obsidian Music")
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
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building Obsidian Music");

    app.run(|app_handle, event| {
        if let tauri::RunEvent::ExitRequested { api, .. } = event {
            if !app_handle.state::<ExitGuard>().0.load(Ordering::SeqCst) {
                api.prevent_exit();
            }
        }
    });
}
