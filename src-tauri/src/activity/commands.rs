//! Tracked activity, for the window (see crate::cmd for the layout).

use crate::cmd::{db_call, Text};
use crate::{activity, session, Shared};
use tauri::State;

#[tauri::command(async)]
pub fn activity_summary(shared: State<Shared>, since: i64) -> Result<activity::Summary, String> {
    db_call(&shared, |c| activity::summary(c, since, session::now_ms()).text())
}
