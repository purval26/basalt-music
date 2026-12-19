use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    webview::WebviewWindowBuilder,
    AppHandle, Manager, WebviewUrl, WebviewWindow,
};
use std::sync::atomic::{AtomicBool, Ordering};

const MAIN_WINDOW: &str = "main";

struct ExitGuard(AtomicBool);

fn create_main_window(app: &AppHandle) -> tauri::Result<WebviewWindow> {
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

#[tauri::command]
fn release_main_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window(MAIN_WINDOW) {
        let _ = window.destroy();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .manage(ExitGuard(AtomicBool::new(false)))
        .invoke_handler(tauri::generate_handler![release_main_window])
        .setup(|app| {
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
