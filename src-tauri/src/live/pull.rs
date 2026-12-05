//! Reading: batches from the server after the cursor, opened under the right key, and landed
//! a chunk at a time.

use crate::vault::Stored;
use rusqlite::Connection;
use super::apply::apply;
use super::cursor::set_cursor;
use super::{open_batch_with, Entry, Here, Ops, SETTLE_MS};

/// This device was away past compaction: some changes it never read are gone from the server, so it
/// catches up from the recovery copy instead (decided 2026-12-02).
/// Marks this device seen and read through `cursor` (a copy's place) before it downloads that copy.
pub fn hold_place(ops: &dyn Ops, device: &str, cursor: i64) -> Result<(), String> {
    ops.ack(device, cursor)
}

pub fn behind(ops: &dyn Ops, device: &str) -> Result<bool, String> {
    ops.missed(device)
}

/// What a pull brought: entries to apply, in order, and where the cursor can move once they land.
pub struct Pulled {
    pub entries: Vec<Entry>,
    pub cursor: i64,
    /// A full page the cursor passed whole: read on.
    pub more: bool,
    /// Batches that couldn't be opened under this device's key (damaged on the server).
    pub damaged: usize,
}

/// Sealed under a key this device doesn't have yet (another device rotated it): fetch it first.
pub const NEWER_KEY: &str = "Your other devices changed the sync key. This device needs it before it can sync.";

/// Reads batches after `cursor`. The cursor only passes batches settled for `SETTLE_MS`, since a
/// lower id can still commit after a higher one; those are read again next time.
#[cfg(test)]
pub fn pull(ops: &dyn Ops, stored: &Stored, device: &str, cursor: i64, limit: usize) -> Result<Pulled, String> {
    pull_with(ops, stored, device, cursor, limit, &|_| Ok(None))
}

/// [`pull`], reading batches sealed before a removal with the older key, walked back through
/// `back` (the server's key history).
pub fn pull_with(ops: &dyn Ops, stored: &Stored, device: &str, cursor: i64, limit: usize, back: &dyn Fn(i64) -> Result<Option<Vec<u8>>, String>) -> Result<Pulled, String> {
    let mut ring = crate::keys::Keyring::new(stored, back);
    let (rows, server_now) = ops.pull(cursor, device, limit)?;
    let mut entries = Vec::new();
    let mut next = cursor;
    let mut settled = true;
    let mut damaged = 0;
    for r in &rows {
        if r.epoch > stored.epoch {
            return Err(NEWER_KEY.into());
        }
        let opened = match ring.at(r.epoch)? {
            Some(key) => open_batch_with(&key, &stored.user_id, &r.device, r.epoch, &r.batch, &r.body),
            None => Err(crate::keys::NO_OLDER_KEY.into()),
        };
        match opened {
            Ok(e) => entries.extend(e),
            Err(_) => damaged += 1,
        }
        settled &= r.created_at <= server_now - SETTLE_MS;
        if settled {
            next = r.id;
        }
    }
    let more = rows.len() >= limit && rows.last().is_some_and(|r| r.id == next);
    Ok(Pulled { entries, cursor: next, more, damaged })
}

/// What landing a page did: the tables something landed in, and changes this device couldn't take.
#[derive(Default)]
pub struct PageLanded {
    pub tables: std::collections::BTreeSet<String>,
    pub skipped: usize,
}

/// Lands a pulled page `chunk` changes at a time, taking the database for each chunk and letting
/// go between them: a page can hold 200 batches of 500 changes, and one hold for all of them
/// stalled every command waiting on the database (race review 2026-12-04). The cursor moves
/// only once the whole page has landed, so a page cut short lands again, which changes nothing
/// twice. `current` says the database is still the one the pass started with; None when it
/// isn't (Start over, Restore or a join replaced it mid-pass).
pub fn land_page(
    db: &std::sync::Mutex<Connection>,
    current: impl Fn() -> bool,
    entries: &[Entry],
    here: &Here,
    to: i64,
    chunk: usize,
) -> rusqlite::Result<Option<PageLanded>> {
    use crate::engine::Locked;
    let mut out = PageLanded::default();
    let mut chunks = entries.chunks(chunk.max(1)).peekable();
    loop {
        let part = chunks.next().unwrap_or(&[]);
        let conn = db.locked();
        if !current() {
            return Ok(None);
        }
        let a = apply(&conn, part, here)?;
        out.tables.extend(a.tables);
        out.skipped += a.skipped;
        if chunks.peek().is_none() {
            set_cursor(&conn, to)?;
            return Ok(Some(out));
        }
    }
}
