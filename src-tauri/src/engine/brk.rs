//! A break after a seal: starting, ending and reading it. The quiet tick enforces it.

use super::{Locked, EV_BREAK};
use crate::{session, Shared};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

/// A break after a seal (decided 2026-10-30): the Distractions list stays blocked, like
/// quiet hours, until it ends; then "Next block?" offers the same profile. Ending it early is
/// free; it never touches streaks. Scheduled breaks beat taking them ad hoc (Biwer et al. 2023).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct BreakView {
    pub until: i64,
    pub minutes: i64,
    /// The profile and length "Next block?" offers.
    pub profile_id: Option<i64>,
    pub next_minutes: i64,
}

pub const BREAK_LENGTHS: [i64; 3] = [5, 10, 15];

#[tauri::command(async)]
pub fn break_start(app: AppHandle, shared: State<Shared>, minutes: i64, profile_id: Option<i64>, next_minutes: i64) -> Result<BreakView, String> {
    if shared.engine.is_active() {
        return Err("A break comes after the seal.".into());
    }
    if !BREAK_LENGTHS.contains(&minutes) {
        return Err("A break is 5, 10, or 15 minutes.".into());
    }
    let view = BreakView { until: session::now_ms() + minutes * 60_000, minutes, profile_id, next_minutes };
    *shared.engine.brk.locked() = Some(view.clone());
    let _ = app.emit(EV_BREAK, Some(view.clone()));
    Ok(view)
}

/// Ends the break now: free, no questions.
#[tauri::command(async)]
pub fn break_end(app: AppHandle, shared: State<Shared>) {
    if shared.engine.brk.locked().take().is_some() {
        let _ = app.emit(EV_BREAK, None::<BreakView>);
    }
}

#[tauri::command(async)]
pub fn break_status(shared: State<Shared>) -> Option<BreakView> {
    shared.engine.brk.locked().clone().filter(|b| b.until > session::now_ms())
}
