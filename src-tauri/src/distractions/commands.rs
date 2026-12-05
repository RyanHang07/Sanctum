//! Flagged distractions, for the window (see crate::cmd for the layout).

use crate::cmd::Text;
use crate::engine::{self, Locked};
use crate::{distractions, session, Shared};
use tauri::{AppHandle, State};

fn flags<T>(shared: &Shared, f: impl FnOnce(&rusqlite::Connection) -> Result<T, String>) -> Result<T, String> {
    let conn = shared.db.locked();
    let out = f(&conn);
    // Flags are distracting time too.
    shared.activity.mark_dirty();
    out
}

#[tauri::command(async)]
pub fn list_distractions(shared: State<Shared>) -> Result<Vec<distractions::Distraction>, String> {
    flags(&shared, |c| distractions::list(c).text())
}

/// Flagging works any time, even mid-seal (it only tightens the seal).
#[tauri::command(async)]
pub fn add_distraction(app: AppHandle, shared: State<Shared>, item: distractions::NewDistraction) -> Result<Vec<distractions::Distraction>, String> {
    let out = flags(&shared, |c| distractions::add(c, item, session::now_ms()))?;
    engine::refresh_seal(&app);
    Ok(out)
}

#[tauri::command(async)]
pub fn remove_distraction(shared: State<Shared>, id: i64) -> Result<Vec<distractions::Distraction>, String> {
    locked_while_sealed(&shared)?;
    let list = flags(&shared, |c| distractions::remove(c, id));
    shared.engine.distractions_changed();
    list
}

#[tauri::command(async)]
pub fn add_distraction_allow(shared: State<Shared>, id: i64, prefix: String) -> Result<Vec<distractions::Distraction>, String> {
    locked_while_sealed(&shared)?;
    flags(&shared, |c| distractions::add_allow(c, id, &prefix))
}

#[tauri::command(async)]
pub fn remove_distraction_allow(app: AppHandle, shared: State<Shared>, id: i64) -> Result<Vec<distractions::Distraction>, String> {
    let out = flags(&shared, |c| distractions::remove_allow(c, id))?;
    engine::refresh_seal(&app);
    Ok(out)
}

#[tauri::command(async)]
pub fn distraction_suggestions(shared: State<Shared>) -> Result<Vec<distractions::Suggestion>, String> {
    let week_ago = session::now_ms() - 7 * 24 * 3_600_000;
    flags(&shared, |c| distractions::suggestions(c, week_ago).text())
}

/// Loosening the seal (unflagging, allowing pages) waits until it ends.
fn locked_while_sealed(shared: &Shared) -> Result<(), String> {
    if shared.sealed() {
        Err("Distractions can't be loosened while you're sealed.".into())
    } else {
        Ok(())
    }
}
