//! The database for the window: its status, settings, and Start over (see crate::cmd for the
//! layout).

use crate::cmd::Text;
use crate::engine::{self, Locked};
use crate::{backup, classify, cloud, db, gcal, sync, vault, Shared};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DbStatus {
    ready: bool,
    schema_version: usize,
    tables: Vec<String>,
    path: String,
}

#[tauri::command(async)]
pub fn db_status(shared: State<Shared>) -> Result<DbStatus, String> {
    let conn = shared.db.locked();
    let s = db::status(&conn).text()?;
    Ok(DbStatus {
        ready: s.ready,
        schema_version: s.version,
        tables: s.tables,
        path: shared.db_path.display().to_string(),
    })
}

/// Settings only Rust writes (2026-11-17): the window could reset the emergency unlock, drop the
/// journal lock, turn off the guard's elevated pass mid-seal, or forget the partner. Each has
/// its own command with its own checks, or is internal state.
const SET_EXACT: &[&str] = &[
    "journal_lock",
    "quiet_hours",
    "pause_mode",
    "browser_extension_seen",
    "dnd_restore",
    "partner_summary_sent_week",
    cloud::K_PARTNER_LINKED,
    cloud::K_PARTNER_NAME,
    // Sessions and the guard find this device's open seal by it (security review 2026-12-01).
    sync::K_DEVICE,
];
const SET_PREFIX: &[&str] = &["emergency_", "journal_pin", "guard_", "gcal_"];
/// Settings the window may not read: secrets.
const GET_PREFIX: &[&str] = &["journal_pin"];

fn settable(key: &str) -> bool {
    !SET_EXACT.contains(&key) && !SET_PREFIX.iter().any(|p| key.starts_with(p))
}

fn readable(key: &str) -> bool {
    !GET_PREFIX.iter().any(|p| key.starts_with(p))
}

#[tauri::command(async)]
pub fn get_setting(shared: State<Shared>, key: String) -> Result<Option<String>, String> {
    if !readable(&key) {
        return Err("That setting isn't readable from here.".into());
    }
    let conn = shared.db.locked();
    db::get_setting(&conn, &key).text()
}

#[tauri::command(async)]
pub fn set_setting(shared: State<Shared>, key: String, value: String) -> Result<(), String> {
    if !settable(&key) {
        return Err("That setting changes through its own control.".into());
    }
    let conn = shared.db.locked();
    db::set_setting(&conn, &key, &value).text()?;
    shared.activity.mark_dirty();
    Ok(())
}

/// Start over's answer when Google can't be reached: nothing is erased yet, and the page offers
/// Try again or Erase anyway (`force`), which leaves the Sanctum calendar in Google.
const CALENDAR_STUCK: &str = "calendar-stuck:";

/// Start over (Setup › General): the Sanctum calendar deleted from Google with its events, a
/// fresh database with the defaults, and this device signed out of Google Calendar and the account,
/// so first-run setup opens again. Events on your own calendars stay. The account, the partner,
/// and Protection are left as they are. Never while sealed.
#[tauri::command]
pub async fn reset_all(app: AppHandle, force: bool) -> Result<(), String> {
    const WAITS: &str = "Starting over waits until the seal ends.";
    {
        let shared = app.state::<Shared>();
        if shared.sealed() || shared.engine.is_active() {
            return Err(WAITS.into());
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Shared>();
        // Held for the whole reset (2026-11-17): a seal started part way used to have its row
        // wiped by the replace below.
        let _claim = shared.engine.begin_start().map_err(|_| WAITS.to_string())?;
        if shared.sealed() {
            return Err(WAITS.into());
        }
        let connected = gcal::sync::connected(&shared.db.locked());
        // A device that syncs with others shares the Sanctum calendar with them: starting over
        // here signs this device out of Google and leaves the calendar to them.
        if connected && !force && vault::owner().is_none() {
            gcal::remove_calendar(&app).map_err(|e| format!("{CALENDAR_STUCK} {e}"))?;
        } else {
            let _ = gcal::sign_out(&app);
        }
        cloud::sign_out(&app);
        let mut conn = shared.db.locked();
        // Checked again under the database lock. Safe from deadlock: with the claim held no seal
        // can become active, so nothing holds the session lock while waiting on this one.
        if shared.engine.is_active() {
            return Err(WAITS.into());
        }
        // The partner link and the emergency unlock's day aren't data to start over.
        let carried = backup::carried_settings(&conn);
        // On any failure the old data stays, and so does a real connection (db::replace).
        db::replace(&mut conn, &shared.db_path, |_| Ok(()), |fresh| {
            backup::restore_carried(fresh, &carried)?;
            classify::seed_from_catalog(fresh).text()?;
            // A clean slate in dev builds too: no sample profiles, so first-run setup shows.
            if cfg!(debug_assertions) {
                db::set_setting(fresh, "dev_seeded", "1").text()?;
            }
            Ok(())
        })
        .map_err(|e| format!("Couldn't clear the old data: {e}"))?;
        shared.replaced();
        drop(conn);
        engine::load_quiet(&app);
        engine::load_pause(&app);
        shared.unlock.clear();
        shared.activity.mark_dirty();
        Ok(())
    })
    .await
    .text()?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_cannot_write_protected_settings() {
        for key in ["emergency_used_at", "emergency_used_uptime", "journal_lock", "journal_pin_hash", "guard_close_elevated", "partner_linked", "partner_name", "quiet_hours", "pause_mode", "browser_extension_seen", "gcal_sync_token"] {
            assert!(!settable(key), "{key}");
        }
        // Everything the window sets today still goes through.
        for key in [
            "checkin_on_startup", "close_action", "compact_on_focus", "daily_goal_min", "daily_reset_time", "dev_seeded", "dev_seeded_planner", "display_name",
            "home_layout", "note_font_size", "notes_list_hidden", "on_login", "onboarded", "partner_weekly_summary", "rest_days_mask", "sidebar_collapsed",
            "sound_styles", "sound_volume", "sounds", "week_view", "weekly_recap", "recap_seen_week", "journal_setup", "theme", "distraction_suggestions_dismissed",
            "idle_threshold_min", "activity_retention_days", "passive_apps", "private_apps",
        ] {
            assert!(settable(key), "{key}");
        }
        // Reads: only secrets are refused (the window reads guard_close_elevated).
        assert!(!readable("journal_pin_hash"));
        assert!(readable("guard_close_elevated") && readable("emergency_used_at"));
    }
}
