use obsidian_audio::{AudioEngine, PlaybackSnapshot};
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::State;
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::WebviewWindowBuilder,
    AppHandle, Manager, WebviewUrl, WebviewWindow,
};

const MAIN_WINDOW: &str = "main";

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
                                    Some(WindowsMediaEvent::Play) => { let _ = audio.resume(); }
                                    Some(WindowsMediaEvent::Pause) => { let _ = audio.pause(); }
                                    Some(WindowsMediaEvent::Stop) => { let _ = audio.stop(); }
                                    Some(WindowsMediaEvent::SetPosition(ms)) => { let _ = audio.seek(ms); }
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
            let title = Path::new(path).file_stem().and_then(|s| s.to_str()).unwrap_or("Local audio").to_owned();
            let _ = self.0.send(Update::Metadata(title));
            let _ = self.0.send(Update::Status(PlaybackState::Playing));
        }
        pub fn status(&self, state: PlaybackState) { let _ = self.0.send(Update::Status(state)); }
        pub fn position(&self, ms: u64) { let _ = self.0.send(Update::Position(ms)); }
    }
}

#[cfg(not(windows))]
mod media_controls {
    use obsidian_audio::{AudioEngine, PlaybackState};
    pub struct MediaControls;
    impl MediaControls {
        pub fn start(_: AudioEngine) -> Result<Self, String> { Ok(Self) }
        pub fn loaded(&self, _: &str) {}
        pub fn status(&self, _: PlaybackState) {}
        pub fn position(&self, _: u64) {}
    }
}

use media_controls::MediaControls;

struct ExitGuard(AtomicBool);

fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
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

    let window_for_events = window.clone();
    window.on_window_event(move |event| {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window_for_events.destroy();
        }
    });

    Ok(window)
}

fn toggle_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.destroy();
    } else {
        let _ = create_main_window(app);
    }
}

fn show_main_window(app: &AppHandle) {
    if let Ok(window) = create_main_window(app) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

#[tauri::command]
fn release_main_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.destroy();
    }
}

#[tauri::command]
fn play_file(path: String, audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    audio.play_file(path.clone())?;
    media.loaded(&path);
    Ok(())
}

#[tauri::command]
fn pause(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    audio.pause()?;
    media.status(obsidian_audio::PlaybackState::Paused);
    Ok(())
}

#[tauri::command]
fn resume(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    audio.resume()?;
    media.status(obsidian_audio::PlaybackState::Playing);
    Ok(())
}

#[tauri::command]
fn stop(audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    audio.stop()?;
    media.status(obsidian_audio::PlaybackState::Idle);
    Ok(())
}

#[tauri::command]
fn seek(position_ms: u64, audio: State<'_, AudioEngine>, media: State<'_, MediaControls>) -> Result<(), String> {
    audio.seek(position_ms)?;
    media.position(position_ms);
    Ok(())
}

#[tauri::command]
fn set_volume(volume: f32, audio: State<'_, AudioEngine>) {
    audio.set_volume(volume);
}

#[tauri::command]
fn get_playback_state(audio: State<'_, AudioEngine>) -> PlaybackSnapshot {
    audio.snapshot()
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
            play_file,
            pause,
            resume,
            stop,
            seek,
            set_volume,
            get_playback_state
        ])
        .setup(|app| {
            let audio = AudioEngine::new().map_err(std::io::Error::other)?;
            let media = MediaControls::start(audio.clone()).map_err(std::io::Error::other)?;
            app.manage(audio);
            app.manage(media);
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
