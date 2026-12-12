//! The WebView draws the title bar. Tauri owns the window, taskbar and tray.
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, Window, WindowEvent,
};

pub fn restore(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let open = MenuItem::with_id(app, "open", "Open YT Down", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "quit", "Quit…", true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &quit])?;
    TrayIconBuilder::with_id("yt-down")
        .icon(
            app.default_window_icon()
                .expect("packaged app icon")
                .clone(),
        )
        .tooltip("YT Down")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                }
            ) {
                restore(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => restore(app),
            "quit" => {
                restore(app);
                let _ = app.emit("confirm-close", ());
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}

pub fn action(app: &AppHandle, action: &str) -> tauri::Result<bool> {
    let window = app.get_webview_window("main").expect("main window");
    match action {
        "pin" => {
            let pin = !window.is_always_on_top()?;
            window.set_always_on_top(pin)?;
            Ok(pin)
        }
        "maximize" => {
            let maximize = !window.is_maximized()?;
            if maximize {
                window.maximize()?;
            } else {
                window.unmaximize()?;
            }
            Ok(maximize)
        }
        "maximized" => window.is_maximized(),
        "tray" => {
            window.hide()?;
            Ok(false)
        }
        _ => window.is_always_on_top(),
    }
}

pub fn event(window: &Window, event: &WindowEvent) {
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            restore(window.app_handle());
            let _ = window.emit("confirm-close", ());
        }
        WindowEvent::Resized(_) | WindowEvent::Focused(false) => {
            if window.is_minimized().unwrap_or(false) && window.is_visible().unwrap_or(false) {
                let _ = window.hide();
            }
        }
        _ => {}
    }
}
