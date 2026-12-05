//! Live sync, phase 3 (docs/decisions/2026-12-01-cross-device-sync.md, 3.1 and 3.2).
//!
//! Each device sends what changed here as encrypted batches of entries, and applies the other devices'
//! batches field by field: the newer clock wins. Clocks are hybrid logical clocks (wall time, a
//! counter, the device), so edits stay ordered even when device clocks disagree. Local integer ids
//! never leave this device: entries name rows by their sync id or natural key (sync.rs), and
//! references are turned back into local ids here.
//!
//! This file owns the clock, the entry and server types and the batch encryption; sending is
//! in `push`, reading in `pull`, landing in `apply` (pages in `pages`), the cursor in `cursor`.

use crate::vault::{self, Stored};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

mod apply;
mod cursor;
mod pages;
mod pull;
mod push;

pub use apply::release_held;
pub use cursor::{covers, cursor, with_cursor};
pub use pull::{behind, hold_place, land_page, pull_with};
pub use push::{finish_push, prepare_push, send};

/// Changes waiting for a parent row are dropped after a week: the parent is gone for good.
const WAITING_MS: i64 = 7 * 24 * 3_600_000;
/// Ops newer than this (by the server's clock) may still have a lower id committing, so the
/// cursor stops short of them and they're read again next time. Reapplying is harmless.
pub const SETTLE_MS: i64 = 10_000;

// --- The clock -----------------------------------------------------------------------------

/// Sortable as text: 13-digit wall ms, 5-digit counter, then the device.
pub fn hlc_text(wall: i64, count: u32, device: &str) -> String {
    format!("{wall:013}.{count:05}.{device}")
}

fn hlc_parts(h: &str) -> Option<(i64, u32)> {
    let mut p = h.splitn(3, '.');
    Some((p.next()?.parse().ok()?, p.next()?.parse().ok()?))
}

fn last_hlc(conn: &Connection) -> rusqlite::Result<(i64, u32)> {
    let h: String = conn.query_row("SELECT hlc FROM sync_control WHERE id = 1", [], |r| r.get(0))?;
    Ok(hlc_parts(&h).unwrap_or((0, 0)))
}

/// The counter has five digits: past them, the clock moves on a millisecond instead, so clocks
/// still sort as text.
const MAX_COUNT: u32 = 99_999;

fn bounded(w: i64, c: u32) -> (i64, u32) {
    if c > MAX_COUNT {
        (w + 1, 0)
    } else {
        (w, c)
    }
}

/// The clock for a write made here now.
pub fn tick(conn: &Connection, device: &str, now: i64) -> rusqlite::Result<String> {
    let (w, c) = last_hlc(conn)?;
    let (w, c) = if now > w { (now, 0) } else { bounded(w, c + 1) };
    let h = hlc_text(w, c, device);
    conn.execute("UPDATE sync_control SET hlc = ?1 WHERE id = 1", [&h])?;
    Ok(h)
}

/// Moves this device's clock past one that arrived, so its next write is newer.
pub fn observe(conn: &Connection, remote: &str, device: &str, now: i64) -> rusqlite::Result<()> {
    let Some((rw, rc)) = hlc_parts(remote) else { return Ok(()) };
    let (lw, lc) = last_hlc(conn)?;
    let w = now.max(lw).max(rw);
    let c = match (w == lw, w == rw) {
        (true, true) => lc.max(rc) + 1,
        (true, false) => lc + 1,
        (false, true) => rc + 1,
        (false, false) => 0,
    };
    let (w, c) = bounded(w, c);
    conn.execute("UPDATE sync_control SET hlc = ?1 WHERE id = 1", [hlc_text(w, c, device)])?;
    Ok(())
}

// --- Entries -------------------------------------------------------------------------------

/// One row's change as it travels: table, key, op, the changed fields (references as keys),
/// and its clock.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Entry {
    pub t: String,
    pub k: String,
    pub o: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub f: Option<Map<String, Value>>,
    pub h: String,
}

// --- Encryption ----------------------------------------------------------------------------

fn op_context(user_id: &str, device: &str, epoch: i64, batch: &str) -> Vec<u8> {
    format!("sanctum op v1|{user_id}|{device}|{epoch}|{batch}").into_bytes()
}

/// A batch, sealed under the vault key and bound to the account, the device that sent it, the key's
/// epoch and the batch's id: the server can't move it to another device or account.
pub fn seal_batch(stored: &Stored, device: &str, batch: &str, entries: &[Entry]) -> Vec<u8> {
    let plain = serde_json::to_vec(entries).expect("entries serialize");
    vault::seal(&stored.key, &op_context(&stored.user_id, device, stored.epoch, batch), &plain)
}

#[cfg(test)]
pub fn open_batch(stored: &Stored, device: &str, epoch: i64, batch: &str, body: &[u8]) -> Result<Vec<Entry>, String> {
    if epoch != stored.epoch {
        return Err(format!("A change was sealed with key {epoch}; this device holds key {}.", stored.epoch));
    }
    open_batch_with(&stored.key, &stored.user_id, device, epoch, batch, body)
}

/// Opens a batch under the key of its own epoch (an older one after a removal, keys.rs).
pub fn open_batch_with(key: &[u8; 32], user_id: &str, device: &str, epoch: i64, batch: &str, body: &[u8]) -> Result<Vec<Entry>, String> {
    let plain = vault::open(key, &op_context(user_id, device, epoch, batch), body)?;
    serde_json::from_slice(&plain).map_err(|_| vault::BROKEN.to_string())
}

// --- Applying ------------------------------------------------------------------------------

/// This device's state while applying: what the seal gate needs, and the clock.
pub struct Here<'a> {
    pub device: &'a str,
    pub sealed: bool,
    pub quiet_on: bool,
    pub now: i64,
}

#[derive(Default, Debug, PartialEq)]
pub struct Applied {
    /// Tables something landed in, for telling the windows.
    pub tables: std::collections::BTreeSet<String>,
    pub held: usize,
    pub waiting: usize,
    /// Changes this device couldn't take.
    pub skipped: usize,
    /// Changes parked because their category is off.
    pub paused: usize,
}

// --- The server ----------------------------------------------------------------------------

/// One batch on the server, as another device sent it.
#[derive(Clone, Debug)]
pub struct OpRow {
    pub id: i64,
    pub device: String,
    pub epoch: i64,
    pub batch: String,
    pub body: Vec<u8>,
    /// By the server's clock.
    pub created_at: i64,
}

/// The account's change batches on the server. Rows are the signed-in user's only (RLS).
pub trait Ops {
    fn user_id(&self) -> &str;
    /// Returns the batch's id.
    fn push(&self, device: &str, epoch: i64, batch: &str, body: &[u8]) -> Result<i64, String>;
    /// Batches after `after` from other devices, oldest first, and the server's clock now.
    fn pull(&self, after: i64, not_from: &str, limit: usize) -> Result<(Vec<OpRow>, i64), String>;
    /// How far this device has read, so compaction knows what every device has.
    fn ack(&self, device: &str, cursor: i64) -> Result<(), String>;
    /// Compaction deleted batches from other devices that this device never read.
    fn missed(&self, device: &str) -> Result<bool, String>;
    /// This device took the recovery copy, which has everything it missed.
    fn caught_up(&self, device: &str) -> Result<(), String>;
    /// Deletes the batches every active device has read (or sent) and the recovery copy covers, and
    /// marks each device that hadn't read them (the server decides).
    fn compact(&self) -> Result<(), String>;
}

#[cfg(test)]
mod tests;
