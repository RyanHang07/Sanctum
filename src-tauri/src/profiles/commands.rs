//! Profiles, for the window (see crate::cmd for the layout).

use crate::cmd::Text;
use crate::engine::Locked;
use crate::{profiles, Shared};
use tauri::State;

fn unsealed(shared: &Shared) -> Result<(), String> {
    if shared.sealed() {
        Err("Profiles are locked while you're sealed.".into())
    } else {
        Ok(())
    }
}

pub(crate) fn with_db<T>(shared: &Shared, f: impl FnOnce(&mut rusqlite::Connection) -> profiles::Result<T>) -> Result<T, String> {
    let mut conn = shared.db.locked();
    let out = f(&mut conn).text();
    // Profiles feed activity classification.
    shared.activity.mark_dirty();
    out
}

#[tauri::command(async)]
pub fn list_profiles(shared: State<Shared>) -> Result<Vec<profiles::Profile>, String> {
    with_db(&shared, |c| profiles::list(c))
}

#[tauri::command(async)]
pub fn create_profile(shared: State<Shared>, draft: profiles::ProfileDraft) -> Result<profiles::Profile, String> {
    unsealed(&shared)?;
    with_db(&shared, |c| profiles::create(c, draft))
}

#[tauri::command(async)]
pub fn update_profile(shared: State<Shared>, id: i64, patch: profiles::ProfilePatch) -> Result<profiles::Profile, String> {
    unsealed(&shared)?;
    with_db(&shared, |c| profiles::update(c, id, patch))
}

#[tauri::command(async)]
pub fn delete_profile(shared: State<Shared>, id: i64) -> Result<(), String> {
    unsealed(&shared)?;
    with_db(&shared, |c| profiles::delete(c, id))
}

#[tauri::command(async)]
pub fn add_rule(shared: State<Shared>, profile_id: i64, rule: profiles::NewRule) -> Result<profiles::Profile, String> {
    unsealed(&shared)?;
    with_db(&shared, |c| profiles::add_rule(c, profile_id, rule))
}

#[tauri::command(async)]
pub fn remove_rule(shared: State<Shared>, rule_id: i64) -> Result<profiles::Profile, String> {
    unsealed(&shared)?;
    with_db(&shared, |c| profiles::remove_rule(c, rule_id))
}
