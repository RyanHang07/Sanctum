//! The app's state, windows and quitting, for the window (see crate::cmd for the layout).

use crate::cmd::Text;
use crate::engine::Locked;
use crate::window::{quit_via_window, show_compact_window, show_main_window};
use crate::{note_windows, tray, AppState, Shared};
use tauri::{AppHandle, Manager, State};

#[tauri::command(async)]
pub fn set_app_state(app: AppHandle, shared: State<Shared>, state: AppState) -> Result<(), String> {
    // A running session owns the sealed state; only it can end the seal.
    if shared.engine.is_active() {
        return if state == AppState::Sealed { Ok(()) } else { Err("A session is running.".into()) };
    }
    *shared.app_state.locked() = state;
    tray::refresh(&app, state == AppState::Sealed).text()
}

#[tauri::command]
pub fn hide_to_tray(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    crate::window::sync_dock(&app);
}

#[tauri::command(async)]
pub fn quit_app(app: AppHandle, shared: State<Shared>) -> Result<(), String> {
    if shared.sealed() {
        return Err("Sanctum stays open while sealed.".into());
    }
    // Note windows save their last typing first (2026-11-21).
    note_windows::exit_after_saving(&app);
    Ok(())
}

#[tauri::command(async)]
pub fn request_quit(app: AppHandle, shared: State<Shared>) -> Result<(), String> {
    if shared.sealed() {
        return Err("Sanctum stays open while sealed.".into());
    }
    quit_via_window(&app);
    Ok(())
}

#[tauri::command]
pub fn show_compact(app: AppHandle) {
    show_compact_window(&app);
}

#[tauri::command]
pub fn show_main(app: AppHandle) {
    show_main_window(&app);
}

/// F11: the main window fills the screen, or goes back to its window.
#[tauri::command]
pub fn toggle_fullscreen(app: AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let on = w.is_fullscreen().unwrap_or(false);
        let _ = w.set_fullscreen(!on);
    }
}

#[tauri::command]
pub fn set_tray_theme(app: AppHandle, accent: Option<String>) {
    tray::set_theme(&app, accent);
}
