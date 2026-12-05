//! Routines and one-time items, for the window (see crate::cmd for the layout).

use crate::cmd::{db_call, Text};
use crate::{gcal, planner, Shared};
use tauri::State;

#[tauri::command(async)]
pub fn list_routines(shared: State<Shared>) -> Result<Vec<planner::Routine>, String> {
    db_call(&shared, |c| planner::list_routines(c).text())
}

#[tauri::command(async)]
pub fn save_routine(shared: State<Shared>, draft: planner::RoutineDraft) -> Result<planner::Routine, String> {
    db_call(&shared, |c| {
        let r = planner::save_routine(c, draft)?;
        gcal::queue(&shared, c, gcal::sync::Job::Routine(r.id));
        Ok(r)
    })
}

/// The Google event linked to a routine or item, read before it's deleted.
fn linked_event(c: &rusqlite::Connection, table: &str, id: i64) -> Option<String> {
    c.query_row(&format!("SELECT gcal_event_id FROM {table} WHERE id = ?1"), [id], |r| r.get(0)).ok().flatten()
}

#[tauri::command(async)]
pub fn delete_routine(shared: State<Shared>, id: i64) -> Result<(), String> {
    db_call(&shared, |c| {
        let event = linked_event(c, "daily_goals", id);
        planner::delete_routine(c, id).text()?;
        if let Some(e) = event {
            gcal::queue(&shared, c, gcal::sync::Job::Delete(e));
        }
        Ok(())
    })
}

#[tauri::command(async)]
pub fn reorder_routines(shared: State<Shared>, ids: Vec<i64>) -> Result<(), String> {
    db_call(&shared, |c| planner::reorder_routines(c, &ids).text())
}

#[tauri::command(async)]
pub fn reorder_todos(shared: State<Shared>, ids: Vec<i64>) -> Result<(), String> {
    db_call(&shared, |c| planner::reorder_todos(c, &ids).text())
}

#[tauri::command(async)]
pub fn list_routine_checks(shared: State<Shared>, from: String, to: String) -> Result<Vec<planner::RoutineCheck>, String> {
    db_call(&shared, |c| planner::list_checks(c, &from, &to).text())
}

#[tauri::command(async)]
pub fn set_routine_done(shared: State<Shared>, id: i64, date: String, done: bool) -> Result<(), String> {
    db_call(&shared, |c| {
        planner::set_routine_done(c, id, &date, done)?;
        gcal::queue(&shared, c, gcal::sync::Job::Check(id, date));
        Ok(())
    })
}

#[tauri::command(async)]
pub fn set_routine_progress(shared: State<Shared>, id: i64, date: String, completed: i64) -> Result<(), String> {
    db_call(&shared, |c| {
        planner::set_routine_progress(c, id, &date, completed)?;
        gcal::queue(&shared, c, gcal::sync::Job::Check(id, date));
        Ok(())
    })
}

#[tauri::command(async)]
pub fn list_todos(shared: State<Shared>, from: String, to: String) -> Result<Vec<planner::Todo>, String> {
    db_call(&shared, |c| planner::list_todos(c, &from, &to).text())
}

#[tauri::command(async)]
pub fn save_todo(shared: State<Shared>, draft: planner::TodoDraft) -> Result<planner::Todo, String> {
    db_call(&shared, |c| {
        let t = planner::save_todo(c, draft)?;
        gcal::queue(&shared, c, gcal::sync::Job::Todo(t.id));
        Ok(t)
    })
}

#[tauri::command(async)]
pub fn set_todo_done(shared: State<Shared>, id: i64, done: bool) -> Result<planner::Todo, String> {
    db_call(&shared, |c| {
        let t = planner::set_todo_done(c, id, done)?;
        gcal::queue(&shared, c, gcal::sync::Job::Todo(t.id));
        Ok(t)
    })
}

#[tauri::command(async)]
pub fn delete_todo(shared: State<Shared>, id: i64) -> Result<(), String> {
    db_call(&shared, |c| {
        let event = linked_event(c, "todos", id);
        planner::delete_todo(c, id).text()?;
        if let Some(e) = event {
            gcal::queue(&shared, c, gcal::sync::Job::Delete(e));
        }
        Ok(())
    })
}
