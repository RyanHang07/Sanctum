//! Activity classification rules, for the window (see crate::cmd for the layout).

use crate::cmd::{db_call, Text};
use crate::engine::Locked;
use crate::{classify, Shared};
use tauri::State;

#[tauri::command(async)]
pub fn list_class_rules(shared: State<Shared>) -> Result<Vec<classify::ClassRule>, String> {
    db_call(&shared, |c| classify::list(c).text())
}

#[tauri::command(async)]
pub fn add_class_rule(shared: State<Shared>, rule: classify::ClassRule) -> Result<classify::ClassRule, String> {
    let conn = shared.db.locked();
    let r = classify::add(&conn, rule)?;
    shared.activity.mark_dirty();
    Ok(r)
}

#[tauri::command(async)]
pub fn set_class_rule_category(shared: State<Shared>, id: i64, category: String) -> Result<(), String> {
    let conn = shared.db.locked();
    classify::set_category(&conn, id, &category)?;
    shared.activity.mark_dirty();
    Ok(())
}

#[tauri::command(async)]
pub fn remove_class_rule(shared: State<Shared>, id: i64) -> Result<(), String> {
    let conn = shared.db.locked();
    classify::remove(&conn, id).text()?;
    shared.activity.mark_dirty();
    Ok(())
}
