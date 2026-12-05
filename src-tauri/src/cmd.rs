//! The command layer's shared pieces.
//!
//! Where commands live: each domain's Tauri commands sit in `<domain>/commands.rs`, a child of
//! `<domain>.rs` declared there as `pub(crate) mod commands;`, so the domain's own functions keep
//! their plain names (`planner::list_todos` is the query, `planner::commands::list_todos` the
//! command). lib.rs only names them in `generate_handler!`. Smaller modules (notes, journal,
//! trackers and others) keep their commands inline, and the engine's sit with each part.
//!
//! Every command stays off the main thread: `#[tauri::command(async)]` or an `async fn`, unless it
//! only touches windows (the MAIN_THREAD list in lib.rs's tests).

use crate::engine::Locked;
use crate::Shared;
use std::fmt::Display;

/// An error the window can show: `.text()` is `.map_err(|e| e.to_string())`.
pub(crate) trait Text<T> {
    fn text(self) -> Result<T, String>;
}

impl<T, E: Display> Text<T> for Result<T, E> {
    fn text(self) -> Result<T, String> {
        self.map_err(|e| e.to_string())
    }
}

/// Runs `f` with the database locked.
pub(crate) fn db_call<T>(shared: &Shared, f: impl FnOnce(&rusqlite::Connection) -> Result<T, String>) -> Result<T, String> {
    let conn = shared.db.locked();
    f(&conn)
}
