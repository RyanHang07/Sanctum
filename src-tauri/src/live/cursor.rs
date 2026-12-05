//! The cursor: how far this device has read the other devices' batches.

use crate::sync;
use rusqlite::Connection;

pub fn cursor(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT cursor FROM sync_control WHERE id = 1", [], |r| r.get(0))
}

/// What a copy of this database covers: the other devices' batches read through the cursor, and
/// this device's own through the last one it sent.
pub fn covers(conn: &Connection) -> rusqlite::Result<crate::pairing::Covers> {
    let device = crate::db::get_setting(conn, sync::K_DEVICE)?.unwrap_or_default();
    conn.query_row("SELECT cursor, sent FROM sync_control WHERE id = 1", [], |r| Ok(crate::pairing::Covers { device, cursor: r.get(0)?, sent: r.get(1)? }))
}

pub fn set_cursor(conn: &Connection, to: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE sync_control SET cursor = MAX(cursor, ?1) WHERE id = 1", [to])?;
    Ok(())
}

/// Reads the cursor and lets go of the database before `send` runs (it's a network call: the
/// ack). In an `if let`, the guard would live through the whole block, and every command
/// waiting on the database would wait on the server too (race review 2026-12-04).
pub fn with_cursor(db: &std::sync::Mutex<Connection>, send: impl FnOnce(i64)) {
    use crate::engine::Locked;
    let cursor = cursor(&db.locked());
    if let Ok(c) = cursor {
        send(c);
    }
}
