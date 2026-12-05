//! Protection (the guard service), for the window (see crate::cmd for the layout).

use crate::cmd::Text;
use crate::engine::Locked;
use crate::{db, guard, Shared};
use tauri::{AppHandle, Manager, State};

#[tauri::command(async)]
pub fn guard_status(shared: State<Shared>) -> Result<guard::GuardStatus, String> {
    let conn = shared.db.locked();
    Ok(guard::status(&conn))
}

/// Installs or updates the guard service: one UAC prompt.
#[tauri::command]
pub async fn guard_install(app: AppHandle) -> Result<guard::GuardStatus, String> {
    let db = app.state::<Shared>().db_path.clone();
    let code = tauri::async_runtime::spawn_blocking(move || guard::run_elevated("install", &db)).await.text()??;
    if code != guard::EXIT_OK {
        return Err(guard::last_error().map_or_else(|| "Protection couldn't be installed.".into(), |e| format!("Protection couldn't be installed: {e}")));
    }
    guard_status(app.state::<Shared>())
}

/// Removes the guard. Never while sealed (the elevated process checks again).
#[tauri::command]
pub async fn guard_uninstall(app: AppHandle) -> Result<guard::GuardStatus, String> {
    if app.state::<Shared>().sealed() {
        return Err("Protection stays on while you're sealed.".into());
    }
    let db = app.state::<Shared>().db_path.clone();
    let code = tauri::async_runtime::spawn_blocking(move || guard::run_elevated("uninstall", &db)).await.text()??;
    match code {
        guard::EXIT_OK => guard_status(app.state::<Shared>()),
        guard::EXIT_SEALED => Err("Protection stays on while you're sealed.".into()),
        _ => Err(guard::last_error().unwrap_or_else(|| "Protection couldn't be removed.".into())),
    }
}

/// The guard closing apps run as administrator. Turning it off waits for the seal.
#[tauri::command(async)]
pub fn guard_close_elevated(shared: State<Shared>, enabled: bool) -> Result<bool, String> {
    if !enabled && shared.sealed() {
        return Err("This stays on until the seal ends.".into());
    }
    let conn = shared.db.locked();
    db::set_setting(&conn, guard::CLOSE_ELEVATED, if enabled { "1" } else { "0" }).text()?;
    Ok(enabled)
}
