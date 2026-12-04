//! Live sync, phase 3 (docs/decisions/2026-12-01-cross-device-sync.md, 3.1 and 3.2).
//!
//! Each PC sends what changed here as encrypted batches of entries, and applies the other PCs'
//! batches field by field: the newer clock wins. Clocks are hybrid logical clocks (wall time, a
//! counter, the device), so edits stay ordered even when PC clocks disagree. Local integer ids
//! never leave this PC: entries name rows by their sync id or natural key (sync.rs), and
//! references are turned back into local ids here.

use crate::sync::{self, Category, Change, Key, Ref, Synced};
use crate::vault::{self, Stored};
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

/// Moves this PC's clock past one that arrived, so its next write is newer.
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

/// What this PC sends next: entries, and what to mark sent once the server has them.
pub struct Outgoing {
    pub entries: Vec<Entry>,
    max_seq: i64,
    batched: Vec<(&'static str, Vec<sync::Unsent>)>,
    /// `sync_paused` rows going now that their category is back on.
    resumed: Vec<i64>,
}

/// One `sync_changes` row: seq, table, key, op, fields, and the clock it was made at.
type LogRow = (i64, String, Option<String>, String, Option<String>, Option<String>);
/// A logged change with its key: seq, table, key, op, fields, clock.
type Keyed = (i64, String, String, String, Option<String>, Option<String>);
/// What [`coalesce`] folds: table, key, op, fields, clock.
type Logged = (String, String, String, Option<String>, Option<String>);

struct Acc {
    op: String,
    fields: Map<String, Value>,
    /// The newest clock of the changes folded in; none for rows logged before clocks were kept.
    hlc: Option<String>,
}

/// The log's entries for each row folded into one, rows in the order they first changed (so a
/// parent usually goes before its children). An insert then a delete is a delete: the other PC
/// may hold a row with the same natural key.
fn coalesce(rows: Vec<Logged>) -> Vec<(String, String, Acc)> {
    let mut order: Vec<(String, String)> = Vec::new();
    let mut acc: std::collections::HashMap<(String, String), Acc> = std::collections::HashMap::new();
    for (tbl, key, op, fields, hlc) in rows {
        let fields: Map<String, Value> = fields.and_then(|f| serde_json::from_str(&f).ok()).unwrap_or_default();
        let id = (tbl, key);
        let prev = acc.remove(&id);
        let next = match op.as_str() {
            "delete" => Acc { op: "delete".into(), fields: Map::new(), hlc: None },
            // Made again after a delete (a natural key): sent whole, as the new row.
            "insert" => match prev {
                Some(mut a) if a.op != "delete" => {
                    a.op = "insert".into();
                    a.fields.extend(fields);
                    a
                }
                _ => Acc { op: "insert".into(), fields, hlc: None },
            },
            _ => match prev {
                Some(mut a) if a.op != "delete" => {
                    a.fields.extend(fields);
                    a
                }
                _ => Acc { op: "update".into(), fields, hlc: None },
            },
        };
        // Logged in order, so the last change's clock is the newest.
        let mut next = next;
        next.hlc = hlc;
        if !order.contains(&id) {
            order.push(id.clone());
        }
        acc.insert(id, next);
    }
    order.into_iter().filter_map(|id| acc.remove(&id).map(|a| (id.0, id.1, a))).collect()
}

fn set_meta(conn: &Connection, tbl: &str, key: &str, field: &str, h: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sync_meta (tbl, row_key, field, hlc) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (tbl, row_key, field) DO UPDATE SET hlc = MAX(hlc, excluded.hlc)",
        params![tbl, key, field, h],
    )?;
    Ok(())
}

/// Folds what changed here into entries, each with a fresh clock, and stamps those clocks on the
/// fields here, so an older edit from another PC can't overwrite them later. `open_activity` is
/// the tracker's open row, which never goes. None when there's nothing to send.
pub fn prepare_push(conn: &Connection, device: &str, now: i64, open_activity: Option<i64>, limit: usize) -> rusqlite::Result<Option<Outgoing>> {
    let off = sync::off(conn)?;
    if !off.is_empty() {
        park_out(conn, device, now, &off)?;
    }
    let window: Vec<LogRow> = {
        let mut stmt = conn.prepare("SELECT seq, tbl, row_key, op, fields, hlc FROM sync_changes ORDER BY seq LIMIT ?1")?;
        let rows = stmt.query_map([limit as i64], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    // Everything up to the window's last entry goes, entries without a key too (a row that lost
    // its sync id can't land anywhere). Entries past the window wait for the next batch.
    let max_seq = window.last().map_or(0, |r| r.0);
    let rows: Vec<Keyed> =
        window.into_iter().filter_map(|(seq, t, k, o, f, h)| k.map(|k| (seq, t, k, o, f, h))).collect();
    let mut batched = Vec::new();
    let mut folded = coalesce(rows.into_iter().map(|(_, t, k, o, f, h)| (t, k, o, f, h)).collect());
    // Activity goes in batches of its own; while History is off it stays unsent, and goes when
    // History is back on.
    let history = !off.contains(&Category::History);
    for t in ["activity", "idle_periods"].into_iter().filter(|_| history) {
        let unsent = sync::unsent(conn, t, if t == "activity" { open_activity } else { None }, limit)?;
        for u in &unsent {
            let fields = serde_json::from_str(u.change.fields.as_deref().unwrap_or("{}")).unwrap_or_default();
            if let Some(k) = u.change.row_key.clone() {
                folded.push((t.to_string(), k, Acc { op: "insert".into(), fields, hlc: None }));
            }
        }
        if !unsent.is_empty() {
            batched.push((t, unsent));
        }
    }
    // Changes parked while their category was off go first, with the clocks they got then.
    let (mut entries, resumed) = resumed_out(conn, &off, limit)?;
    if folded.is_empty() && max_seq == 0 && resumed.is_empty() {
        return Ok(None);
    }
    entries.extend(stamp(conn, device, now, folded)?);
    Ok(Some(Outgoing { entries, max_seq, batched, resumed }))
}

/// Gives each folded change a fresh clock, stamps it on the fields here (or records the delete),
/// and makes it an entry ready to travel.
fn stamp(conn: &Connection, device: &str, now: i64, folded: Vec<(String, String, Acc)>) -> rusqlite::Result<Vec<Entry>> {
    let mut entries = Vec::with_capacity(folded.len());
    for (t, k, mut a) in folded {
        // The clock the change was made at (review A2); rows from before that are clocked now.
        let h = match a.hlc.take() {
            Some(h) => h,
            None => tick(conn, device, now)?,
        };
        match a.op.as_str() {
            "delete" => {
                conn.execute(
                    "INSERT INTO sync_tombstones (tbl, row_key, hlc) VALUES (?1, ?2, ?3)
                     ON CONFLICT (tbl, row_key) DO UPDATE SET hlc = MAX(hlc, excluded.hlc)",
                    params![t, k, h],
                )?;
                conn.execute("DELETE FROM sync_meta WHERE tbl = ?1 AND row_key = ?2", params![t, k])?;
            }
            _ => {
                if a.op == "insert" {
                    // Only a delete older than this insert gives way to it.
                    conn.execute("DELETE FROM sync_tombstones WHERE tbl = ?1 AND row_key = ?2 AND hlc < ?3", params![t, k, h])?;
                }
                // A page's text names the version it was edited from, so the other PC can tell
                // an edit of what it has from an edit made alongside its own.
                if a.op == "update" && PAGES.contains(&t.as_str()) && CONTENT.iter().any(|c| a.fields.contains_key(*c)) {
                    if let Some(base) = version(conn, &t, &k)? {
                        a.fields.insert(BASE.into(), Value::String(base));
                    }
                }
                for f in a.fields.keys().filter(|f| *f != BASE) {
                    set_meta(conn, &t, &k, f, &h)?;
                }
            }
        }
        let mut fields = a.fields;
        if PAGES.contains(&t.as_str()) && a.op != "delete" {
            if let Some(Value::String(doc)) = fields.get("doc") {
                let out = images_out(conn, doc)?;
                fields.insert("doc".into(), Value::String(out));
            }
        }
        let f = if a.op == "delete" { None } else { Some(fields) };
        entries.push(Entry { t, k, o: a.op, f, h });
    }
    Ok(entries)
}

/// Whether an entry's category is turned off for the account.
fn is_off(off: &[Category], t: &str, k: &str) -> bool {
    !off.is_empty() && sync::category_of(t, k).is_some_and(|c| off.contains(&c))
}

/// Moves this PC's changes to categories that are off out of the log, with the clocks they were
/// made at, so that when the category is back on they meet other PCs' changes by their
/// clocks and the newer edit to each field wins (decided 2026-12-02).
fn park_out(conn: &Connection, device: &str, now: i64, off: &[Category]) -> rusqlite::Result<()> {
    let rows: Vec<Keyed> = {
        let mut stmt = conn.prepare("SELECT seq, tbl, row_key, op, fields, hlc FROM sync_changes WHERE row_key IS NOT NULL ORDER BY seq")?;
        let rows = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?)))?;
        rows.collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter(|(_, t, k, _, _, _): &Keyed| is_off(off, t, k))
            .collect()
    };
    if rows.is_empty() {
        return Ok(());
    }
    let seqs: Vec<i64> = rows.iter().map(|r| r.0).collect();
    let folded = coalesce(rows.into_iter().map(|(_, t, k, o, f, h)| (t, k, o, f, h)).collect());
    for e in stamp(conn, device, now, folded)? {
        let body = serde_json::to_string(&e).map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
        conn.execute("INSERT INTO sync_paused (dir, tbl, entry, at) VALUES ('out', ?1, ?2, ?3)", params![e.t, body, now])?;
    }
    for seq in seqs {
        conn.execute("DELETE FROM sync_changes WHERE seq = ?1", [seq])?;
    }
    Ok(())
}

/// Parked entries going `dir` whose category is on again, oldest first, with their rows.
fn resumed(conn: &Connection, dir: &str, off: &[Category], limit: usize) -> rusqlite::Result<(Vec<Entry>, Vec<i64>)> {
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT seq, entry FROM sync_paused WHERE dir = ?1 ORDER BY seq")?;
        let rows = stmt.query_map([dir], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let (mut entries, mut seqs) = (Vec::new(), Vec::new());
    for (seq, body) in rows {
        if entries.len() >= limit {
            break;
        }
        match serde_json::from_str::<Entry>(&body) {
            Ok(e) if is_off(off, &e.t, &e.k) => {}
            Ok(e) => {
                entries.push(e);
                seqs.push(seq);
            }
            // A row that can't be read never will be: it goes.
            Err(_) => {
                conn.execute("DELETE FROM sync_paused WHERE seq = ?1", [seq])?;
            }
        }
    }
    Ok((entries, seqs))
}

fn resumed_out(conn: &Connection, off: &[Category], limit: usize) -> rusqlite::Result<(Vec<Entry>, Vec<i64>)> {
    resumed(conn, "out", off, limit)
}

/// The server has the batch (`id`): drop what it carried from the log. Anything logged since stays.
pub fn finish_push(conn: &Connection, out: &Outgoing, id: i64) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sync_changes WHERE seq <= ?1", [out.max_seq])?;
    for seq in &out.resumed {
        conn.execute("DELETE FROM sync_paused WHERE seq = ?1", [seq])?;
    }
    conn.execute("UPDATE sync_control SET sent = MAX(sent, ?1) WHERE id = 1", [id])?;
    for (t, sent) in &out.batched {
        sync::mark_sent(conn, t, sent)?;
    }
    Ok(())
}

// --- Encryption ----------------------------------------------------------------------------

fn op_context(user_id: &str, device: &str, epoch: i64, batch: &str) -> Vec<u8> {
    format!("sanctum op v1|{user_id}|{device}|{epoch}|{batch}").into_bytes()
}

/// A batch, sealed under the vault key and bound to the account, the PC that sent it, the key's
/// epoch and the batch's id: the server can't move it to another PC or account.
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

/// This PC's state while applying: what the seal gate needs, and the clock.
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
    /// Changes this PC couldn't take.
    pub skipped: usize,
    /// Changes parked because their category is off.
    pub paused: usize,
}

/// A reference whose row hasn't arrived yet.
#[derive(Debug)]
struct Missing;

enum Landed {
    Done(bool),
    Waiting,
}

fn alias(conn: &Connection, tbl: &str, key: &str) -> rusqlite::Result<String> {
    Ok(conn
        .query_row("SELECT to_key FROM sync_alias WHERE tbl = ?1 AND from_key = ?2", params![tbl, key], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| key.to_string()))
}

/// A natural key with each parent part put through the parent's alias (review A3): a rule on a
/// profile merged into this PC's same-named one is keyed by this PC's profile, so its clock,
/// tombstone and pending checks meet the rule's key here. Unchanged keys come back as they were.
fn canonical_key(conn: &Connection, s: &Synced, key: &str) -> rusqlite::Result<String> {
    let Key::Natural(cols) = s.key else { return Ok(key.to_string()) };
    let Ok(Value::Array(mut parts)) = serde_json::from_str::<Value>(key) else { return Ok(key.to_string()) };
    let mut changed = false;
    for (col, part) in cols.iter().zip(parts.iter_mut()) {
        let parent = s.refs.iter().find_map(|(c, r)| match r {
            Ref::Row(t) if c == col => Some(*t),
            _ => None,
        });
        let (Some(parent), Value::String(k)) = (parent, &*part) else { continue };
        if !matches!(sync::synced_table(parent).map(|p| p.key), Some(Key::SyncId)) {
            continue;
        }
        let to = alias(conn, parent, k)?;
        if &to != k {
            *part = Value::String(to);
            changed = true;
        }
    }
    Ok(if changed { Value::Array(parts).to_string() } else { key.to_string() })
}

fn text_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// The local rowid of the row a key names, or `Missing` when a referenced row isn't here yet.
fn rowid_of(conn: &Connection, tbl: &str, key: &Value) -> rusqlite::Result<Result<Option<i64>, Missing>> {
    let Some(s) = sync::synced_table(tbl) else { return Ok(Ok(None)) };
    match s.key {
        Key::SyncId => {
            let Value::String(k) = key else { return Ok(Ok(None)) };
            let k = alias(conn, tbl, k)?;
            Ok(Ok(conn.query_row(&format!("SELECT rowid FROM {tbl} WHERE sync_id = ?1"), [k], |r| r.get(0)).optional()?))
        }
        Key::Natural(cols) => {
            let Value::Array(parts) = key else { return Ok(Ok(None)) };
            if parts.len() != cols.len() {
                return Ok(Ok(None));
            }
            let mut values = Vec::new();
            for (col, v) in cols.iter().zip(parts) {
                match to_local(conn, &s, tbl, col, v, None, false)? {
                    Ok(x) => values.push(x),
                    Err(m) => return Ok(Err(m)),
                }
            }
            let wh: Vec<String> = cols.iter().enumerate().map(|(i, c)| format!("{c} IS ?{}", i + 1)).collect();
            let sql = format!("SELECT rowid FROM {tbl} WHERE {} LIMIT 1", wh.join(" AND "));
            Ok(Ok(conn.query_row(&sql, params_from_iter(values), |r| r.get(0)).optional()?))
        }
    }
}

/// A field's value as it's stored here: references become local ids, hex becomes bytes.
fn to_local(conn: &Connection, s: &Synced, _tbl: &str, col: &str, v: &Value, task_kind: Option<&str>, blob: bool) -> rusqlite::Result<Result<Sql, Missing>> {
    if v.is_null() {
        return Ok(Ok(Sql::Null));
    }
    let parent_id = |parent: &str, key: &Value| -> rusqlite::Result<Result<Sql, Missing>> {
        Ok(match rowid_of(conn, parent, key)? {
            Ok(Some(id)) => Ok(Sql::Integer(id)),
            _ => Err(Missing),
        })
    };
    match s.refs.iter().find(|(c, _)| *c == col).map(|(_, r)| *r) {
        Some(Ref::Row(parent)) => parent_id(parent, v),
        Some(Ref::Task) => match task_kind {
            Some("todo") => parent_id("todos", v),
            Some("routine") => parent_id("daily_goals", v),
            _ => Ok(Err(Missing)),
        },
        Some(Ref::JsonIds(parent)) => match v {
            Value::Array(keys) => {
                let mut ids = Vec::new();
                for k in keys {
                    match rowid_of(conn, parent, k)? {
                        Ok(Some(id)) => ids.push(id),
                        _ => return Ok(Err(Missing)),
                    }
                }
                Ok(Ok(Sql::Text(serde_json::to_string(&ids).unwrap_or_default())))
            }
            other => Ok(Ok(Sql::Text(text_of(other)))),
        },
        None if blob => Ok(Ok(v.as_str().and_then(vault::unhex).map(Sql::Blob).unwrap_or(Sql::Null))),
        None => Ok(Ok(match v {
            Value::Bool(b) => Sql::Integer(*b as i64),
            Value::Number(n) => n.as_i64().map(Sql::Integer).unwrap_or_else(|| Sql::Real(n.as_f64().unwrap_or(0.0))),
            Value::String(t) => Sql::Text(t.clone()),
            other => Sql::Text(other.to_string()),
        })),
    }
}

/// A local edit to this row (or this field) not yet sent, made after `h` (review A2): it wins
/// over the change arriving. An edit logged before clocks were kept counts as newer, as before.
fn pending_here(conn: &Connection, tbl: &str, key: &str, field: Option<&str>, h: &str) -> rusqlite::Result<bool> {
    let path = field.map(|f| format!("$.{f}"));
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM sync_changes WHERE tbl = ?1 AND row_key = ?2
           AND (op <> 'update' OR ?3 IS NULL OR json_type(fields, ?3) IS NOT NULL)
           AND (hlc IS NULL OR hlc > ?4))",
        params![tbl, key, path, h],
        |r| r.get(0),
    )
}

fn tombstone(conn: &Connection, tbl: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT hlc FROM sync_tombstones WHERE tbl = ?1 AND row_key = ?2", params![tbl, key], |r| r.get(0)).optional()
}

fn key_value(s: &Synced, key: &str) -> Value {
    match s.key {
        Key::SyncId => Value::String(key.to_string()),
        Key::Natural(_) => serde_json::from_str(key).unwrap_or(Value::Null),
    }
}

fn setting_name(key: &str) -> Option<String> {
    serde_json::from_str::<Vec<String>>(key).ok().and_then(|k| k.into_iter().next())
}

fn setting_syncs(key: &str) -> bool {
    setting_name(key).is_some_and(|n| sync::SYNCED_SETTINGS.iter().any(|(k, _)| *k == n))
}

fn constraint(e: &rusqlite::Error) -> bool {
    matches!(e, rusqlite::Error::SqliteFailure(f, _) if f.code == rusqlite::ErrorCode::ConstraintViolation)
}

/// Lands one change. Done(true) when something here changed.
fn land(conn: &Connection, tbl: &str, key: &str, op: &str, fields: Option<&Map<String, Value>>, h: &str) -> rusqlite::Result<Landed> {
    let Some(s) = sync::synced_table(tbl) else { return Ok(Landed::Done(false)) };
    // Only settings that sync land; this PC's own (its device id, its Google link) never do.
    if tbl == "settings" && !setting_syncs(key) {
        return Ok(Landed::Done(false));
    }
    let key = alias(conn, tbl, key)?;
    let mut key = canonical_key(conn, &s, &key)?;
    let tomb = tombstone(conn, tbl, &key)?;

    if op == "delete" {
        if tomb.as_deref().is_some_and(|t| t >= h) {
            return Ok(Landed::Done(false));
        }
        let found = rowid_of(conn, tbl, &key_value(&s, &key))?;
        if let (Ok(Some(rowid)), Key::Natural(_)) = (&found, &s.key) {
            // The same key edited or made again here, later than this delete: it stays, and goes
            // back whole to the PC that deleted it, so the two don't stay apart (review A1).
            let newest: Option<String> = conn.query_row("SELECT MAX(hlc) FROM sync_meta WHERE tbl = ?1 AND row_key = ?2", params![tbl, key], |r| r.get(0))?;
            if newest.as_deref().is_some_and(|n| n > h) || pending_here(conn, tbl, &key, None, h)? {
                sync::relog_whole(conn, tbl, *rowid)?;
                return Ok(Landed::Done(false));
            }
        }
        conn.execute(
            "INSERT INTO sync_tombstones (tbl, row_key, hlc) VALUES (?1, ?2, ?3)
             ON CONFLICT (tbl, row_key) DO UPDATE SET hlc = excluded.hlc",
            params![tbl, key, h],
        )?;
        let Ok(Some(rowid)) = found else { return Ok(Landed::Done(false)) };
        calendar_gone(conn, tbl, rowid)?;
        conn.execute(&format!("DELETE FROM {tbl} WHERE rowid = ?1"), [rowid])?;
        conn.execute("DELETE FROM sync_meta WHERE tbl = ?1 AND row_key = ?2", params![tbl, key])?;
        return Ok(Landed::Done(true));
    }

    if let Some(t) = tomb {
        match s.key {
            // A deleted row stays deleted: its id is never used again.
            Key::SyncId => return Ok(Landed::Done(false)),
            // A natural key made again after the delete comes back; an edit doesn't.
            Key::Natural(_) if op == "update" || t.as_str() >= h => return Ok(Landed::Done(false)),
            Key::Natural(_) => {
                conn.execute("DELETE FROM sync_tombstones WHERE tbl = ?1 AND row_key = ?2", params![tbl, key])?;
            }
        }
    }

    let empty = Map::new();
    let mut fields = std::borrow::Cow::Borrowed(fields.unwrap_or(&empty));
    // Images arrive by their sha; a page whose image isn't here yet waits for it.
    if PAGES.contains(&tbl) {
        if let Some(Value::String(doc)) = fields.get("doc") {
            match images_in(conn, doc)? {
                Some(d) => {
                    fields.to_mut().insert("doc".into(), Value::String(d));
                }
                None => return Ok(Landed::Waiting),
            }
        }
    }
    let fields = fields.as_ref();
    let cols = sync::columns(conn, tbl, &s)?;
    let mut rowid = match rowid_of(conn, tbl, &key_value(&s, &key))? {
        Ok(r) => r,
        Err(Missing) => return Ok(Landed::Waiting),
    };
    // Two profiles made with one name on two PCs are one profile (plan 1.2): the other PC's
    // changes land on this one from now on.
    if rowid.is_none() && tbl == "profiles" {
        if let Some(Value::String(name)) = fields.get("name") {
            let same: Option<(i64, String)> =
                conn.query_row("SELECT rowid, sync_id FROM profiles WHERE name = ?1", [name], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
            if let Some((id, here)) = same {
                conn.execute("INSERT OR REPLACE INTO sync_alias (tbl, from_key, to_key) VALUES ('profiles', ?1, ?2)", params![key, here])?;
                key = here;
                rowid = Some(id);
            }
        }
    }
    let task_kind: Option<String> = match fields.get("task_kind").and_then(Value::as_str) {
        Some(k) => Some(k.to_string()),
        None => match rowid {
            Some(id) if tbl == "sessions" => conn.query_row("SELECT task_kind FROM sessions WHERE rowid = ?1", [id], |r| r.get(0)).optional()?.flatten(),
            _ => None,
        },
    };

    // Both PCs changed this page since the version this edit was made from, and this edit is
    // the later one: this PC's version is kept too (plan 3.2). The PC whose version loses keeps
    // it, so only one copy is ever made.
    let losing = match rowid {
        Some(id) if op == "update" && PAGES.contains(&tbl) && CONTENT.iter().any(|c| fields.contains_key(*c)) => {
            let here = version(conn, tbl, &key)?;
            let base = fields.get(BASE).and_then(Value::as_str);
            let alongside = here.as_deref().is_some_and(|v| Some(v) != base);
            let mut pending = false;
            for c in CONTENT {
                pending |= pending_here(conn, tbl, &key, Some(c), h)?;
            }
            if alongside && !pending && here.as_deref().is_some_and(|v| v < h) {
                Some(page(conn, tbl, id)?)
            } else {
                None
            }
        }
        _ => None,
    };

    // Each field this change may set, as stored here.
    let mut sets: Vec<(String, Sql)> = Vec::new();
    for (col, blob) in &cols {
        let Some(v) = fields.get(col) else { continue };
        if rowid.is_some() {
            if pending_here(conn, tbl, &key, Some(col), h)? {
                continue;
            }
            let meta: Option<String> =
                conn.query_row("SELECT hlc FROM sync_meta WHERE tbl = ?1 AND row_key = ?2 AND field = ?3", params![tbl, key, col], |r| r.get(0)).optional()?;
            if meta.as_deref().is_some_and(|m| m >= h) {
                continue;
            }
        }
        match to_local(conn, &s, tbl, col, v, task_kind.as_deref(), *blob)? {
            Ok(x) => sets.push((col.clone(), x)),
            Err(Missing) => return Ok(Landed::Waiting),
        }
    }

    let mut inserted: Option<i64> = None;
    let changed = match rowid {
        Some(id) => {
            if sets.is_empty() {
                false
            } else {
                let assign: Vec<String> = sets.iter().enumerate().map(|(i, (c, _))| format!("{c} = ?{}", i + 1)).collect();
                let mut values: Vec<Sql> = sets.iter().map(|(_, v)| v.clone()).collect();
                values.push(Sql::Integer(id));
                let sql = format!("UPDATE {tbl} SET {} WHERE rowid = ?{}", assign.join(", "), values.len());
                match conn.execute(&sql, params_from_iter(values)) {
                    Ok(n) => n > 0,
                    // A rename onto a name already used here: this PC keeps its own.
                    Err(e) if constraint(&e) => return Ok(Landed::Done(false)),
                    Err(e) => return Err(e),
                }
            }
        }
        // An edit to a row this PC never had: nothing to edit.
        None if op == "update" => return Ok(Landed::Done(false)),
        None => {
            let mut names: Vec<String> = sets.iter().map(|(c, _)| c.clone()).collect();
            let mut values: Vec<Sql> = sets.iter().map(|(_, v)| v.clone()).collect();
            if matches!(s.key, Key::SyncId) {
                names.push("sync_id".into());
                values.push(Sql::Text(key.clone()));
            }
            if !s.triggers {
                // Activity from another PC isn't this PC's to send.
                names.push("sync_rev".into());
                values.push(Sql::Integer(0));
            }
            let marks: Vec<String> = (1..=values.len()).map(|i| format!("?{i}")).collect();
            let sql = format!("INSERT INTO {tbl} ({}) VALUES ({})", names.join(", "), marks.join(", "));
            match conn.execute(&sql, params_from_iter(values)) {
                // Read now: the sync_meta writes below move last_insert_rowid (review B2).
                Ok(n) => {
                    inserted = Some(conn.last_insert_rowid());
                    n > 0
                }
                // A row this PC can't hold (a constraint from a newer schema): skipped, not stuck.
                Err(e) if constraint(&e) => return Ok(Landed::Done(false)),
                Err(e) => return Err(e),
            }
        }
    };
    for (col, _) in &sets {
        set_meta(conn, tbl, &key, col, h)?;
    }
    if changed {
        if let Some(id) = rowid.or(inserted) {
            calendar_follows(conn, tbl, id, &sets)?;
        }
    }
    if let (Some(mine), Some(id)) = (losing, rowid) {
        keep_both(conn, tbl, id, mine)?;
    }
    Ok(Landed::Done(changed))
}

// --- Google Calendar ---------------------------------------------------------------------

/// The links the calendar lease holder writes (gcal/lease.rs).
const LINKS: &[&str] = &["gcal_event_id", "gcal_etag", "gcal_start_date"];

/// A planner change from another PC is queued for Google here, like one made here: if this PC
/// holds the calendar lease it pushes it, and if not the queue is let go (gcal::sync::prune_reader).
/// A change to links alone is the holder's own write coming back, and isn't.
fn calendar_follows(conn: &Connection, tbl: &str, id: i64, sets: &[(String, Sql)]) -> rusqlite::Result<()> {
    use crate::gcal::sync::{enqueue, Job};
    if !sets.iter().any(|(c, _)| !LINKS.contains(&c.as_str())) {
        return Ok(());
    }
    match tbl {
        "todos" => enqueue(conn, Job::Todo(id)),
        "daily_goals" => enqueue(conn, Job::Routine(id)),
        "daily_goal_checks" => match check_of(conn, id)? {
            Some((goal, date)) => enqueue(conn, Job::Check(goal, date)),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

/// Before a row from another PC's delete goes: its event goes from Google too, and a day's check
/// is pushed again (it reads as not done once the row is gone).
fn calendar_gone(conn: &Connection, tbl: &str, id: i64) -> rusqlite::Result<()> {
    use crate::gcal::sync::{enqueue, Job};
    match tbl {
        "todos" | "daily_goals" => {
            let ev: Option<String> = conn.query_row(&format!("SELECT gcal_event_id FROM {tbl} WHERE rowid = ?1"), [id], |r| r.get(0)).optional()?.flatten();
            match ev {
                Some(ev) => enqueue(conn, Job::Delete(ev)),
                None => Ok(()),
            }
        }
        "daily_goal_checks" => match check_of(conn, id)? {
            Some((goal, date)) => enqueue(conn, Job::Check(goal, date)),
            None => Ok(()),
        },
        _ => Ok(()),
    }
}

fn check_of(conn: &Connection, id: i64) -> rusqlite::Result<Option<(i64, String)>> {
    conn.query_row("SELECT goal_id, date FROM daily_goal_checks WHERE rowid = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()
}

// --- Notes and the journal -----------------------------------------------------------------

/// Pages: text that two PCs can both change, kept side by side instead of overwritten.
const PAGES: &[&str] = &["notes", "journal_days"];
const CONTENT: &[&str] = &["doc", "body"];
/// Carried in a page edit's fields: the clock of the version it was edited from.
const BASE: &str = "~base";
const IMG: &str = "noteimg:";
const IMG_SHA: &str = "noteimg:sha:";
/// An image the sending PC no longer had.
const IMG_GONE: &str = "noteimg:gone";

/// The clock of the page's text here, if it changed since sync began.
fn version(conn: &Connection, tbl: &str, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row(
        "SELECT MAX(hlc) FROM sync_meta WHERE tbl = ?1 AND row_key = ?2 AND field IN ('doc', 'body')",
        params![tbl, key],
        |r| r.get(0),
    )
}

/// Each `"noteimg:<ref>"` in a document, through `swap`. None when `swap` finds a reference it
/// can't resolve yet.
fn swap_images(doc: &str, mut swap: impl FnMut(&str) -> rusqlite::Result<Option<String>>) -> rusqlite::Result<Option<String>> {
    let pat = "\"noteimg:";
    let mut out = String::with_capacity(doc.len());
    let mut rest = doc;
    while let Some(i) = rest.find(pat) {
        out.push_str(&rest[..=i]);
        let after = &rest[i + pat.len()..];
        let Some(end) = after.find('"') else {
            out.push_str(&rest[i + 1..]);
            return Ok(Some(out));
        };
        match swap(&after[..end])? {
            Some(r) => out.push_str(&r),
            None => return Ok(None),
        }
        rest = &after[end..];
    }
    out.push_str(rest);
    Ok(Some(out))
}

/// Image ids are this PC's own: the document goes out naming each image by its sha.
fn images_out(conn: &Connection, doc: &str) -> rusqlite::Result<String> {
    let out = swap_images(doc, |r| {
        let Ok(id) = r.parse::<i64>() else { return Ok(Some(format!("{IMG}{r}"))) };
        let sha: Option<String> = conn.query_row("SELECT sha FROM note_images WHERE id = ?1", [id], |x| x.get(0)).optional()?;
        Ok(Some(sha.map_or_else(|| IMG_GONE.to_string(), |sha| format!("{IMG_SHA}{sha}"))))
    })?;
    Ok(out.unwrap_or_else(|| doc.to_string()))
}

/// A document from another PC, its images named by this PC's ids. None while one hasn't arrived.
fn images_in(conn: &Connection, doc: &str) -> rusqlite::Result<Option<String>> {
    swap_images(doc, |r| {
        let Some(sha) = r.strip_prefix("sha:") else {
            // A bare id is another PC's, and means nothing here.
            return Ok(Some(IMG_GONE.to_string()));
        };
        let id: Option<i64> = conn.query_row("SELECT id FROM note_images WHERE sha = ?1", [sha], |x| x.get(0)).optional()?;
        Ok(id.map(|id| format!("{IMG}{id}")))
    })
}

/// A page's text as it is here.
struct Page {
    title: String,
    body: String,
    doc: Option<String>,
}

fn page(conn: &Connection, tbl: &str, id: i64) -> rusqlite::Result<Page> {
    let title = if tbl == "notes" { "title" } else { "''" };
    conn.query_row(&format!("SELECT {title}, body, doc FROM {tbl} WHERE rowid = ?1"), [id], |r| {
        Ok(Page { title: r.get(0)?, body: r.get(1)?, doc: r.get(2)? })
    })
}

/// The note as the window titles it: its title, else its first line, else "Untitled".
fn shown_title(p: &Page) -> String {
    let t = p.title.trim();
    if !t.is_empty() {
        return t.to_string();
    }
    let first = p.body.trim().lines().next().unwrap_or("");
    let first = first.trim_start_matches("- ").trim_start_matches("[ ] ").trim_start_matches("[x] ").trim_start_matches('#').trim();
    if first.is_empty() {
        "Untitled".into()
    } else {
        first.chars().take(60).collect()
    }
}

/// A document's blocks, or the plain text as paragraphs when there's no document.
fn blocks(p: &Page) -> Vec<Value> {
    if let Some(Value::Object(d)) = p.doc.as_deref().and_then(|d| serde_json::from_str(d).ok()) {
        if let Some(Value::Array(c)) = d.get("content") {
            return c.clone();
        }
    }
    p.body
        .lines()
        .map(|l| {
            if l.is_empty() {
                serde_json::json!({ "type": "paragraph" })
            } else {
                serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": l }] })
            }
        })
        .collect()
}

/// Keeps this PC's losing version: a note becomes its own note, "<title> (from <PC>)"; a journal
/// day holds one page, so the version goes under a divider, "From <PC>". Either is an edit made
/// here, sent to the other PCs like any other.
fn keep_both(conn: &Connection, tbl: &str, id: i64, mine: Page) -> rusqlite::Result<()> {
    let name = crate::devices::this_pc(conn).1;
    let now = crate::session::now_ms();
    record_here(conn, || {
        if tbl == "notes" {
            conn.execute(
                "INSERT INTO notes (title, body, doc, pinned, created_at, updated_at) VALUES (?1, ?2, ?3, 0, ?4, ?4)",
                params![format!("{} (from {name})", shown_title(&mine)), mine.body, mine.doc, now],
            )?;
        } else {
            let theirs = page(conn, tbl, id)?;
            let divider = format!("From {name}");
            let mut content = blocks(&theirs);
            content.push(serde_json::json!({ "type": "horizontalRule" }));
            content.push(serde_json::json!({ "type": "paragraph", "content": [{ "type": "text", "text": divider }] }));
            content.extend(blocks(&mine));
            let doc = serde_json::json!({ "type": "doc", "content": content }).to_string();
            let body = format!("{}\n\n{divider}\n\n{}", theirs.body.trim_end(), mine.body.trim_start());
            conn.execute(&format!("UPDATE {tbl} SET doc = ?1, body = ?2, updated_at = ?3 WHERE rowid = ?4"), params![doc, body, now, id])?;
        }
        Ok(())
    })
}

/// Inside `apply`, which records nothing: what `f` writes is recorded as this PC's own edit.
fn record_here<T>(conn: &Connection, f: impl FnOnce() -> rusqlite::Result<T>) -> rusqlite::Result<T> {
    conn.execute("UPDATE sync_control SET applying = 0 WHERE id = 1", [])?;
    let out = f();
    conn.execute("UPDATE sync_control SET applying = 1 WHERE id = 1", [])?;
    out
}

/// `land` inside a savepoint: a change this PC can't take is skipped and counted, never left to
/// fail the whole batch again on every pull.
fn land_one(conn: &Connection, tbl: &str, key: &str, op: &str, fields: Option<&Map<String, Value>>, h: &str, out: &mut Applied) -> rusqlite::Result<Option<Landed>> {
    conn.execute_batch("SAVEPOINT live_land")?;
    match land(conn, tbl, key, op, fields, h) {
        Ok(l) => {
            conn.execute_batch("RELEASE live_land")?;
            Ok(Some(l))
        }
        Err(e) => {
            conn.execute_batch("ROLLBACK TO live_land; RELEASE live_land")?;
            eprintln!("sync: skipped a change to {tbl}: {e}");
            out.skipped += 1;
            Ok(None)
        }
    }
}

fn wait(conn: &Connection, e: &Entry, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sync_waiting (tbl, row_key, op, fields, hlc, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![e.t, e.k, e.o, e.f.as_ref().map(|f| Value::Object(f.clone()).to_string()), e.h, now],
    )?;
    Ok(())
}

fn landed(out: &mut Applied, tbl: &str, l: Landed) {
    match l {
        Landed::Done(true) => {
            out.tables.insert(tbl.to_string());
        }
        Landed::Done(false) => {}
        Landed::Waiting => out.waiting += 1,
    }
}

/// Lands changes that waited for a parent, until a pass lands nothing more. Old ones go.
fn retry_waiting(conn: &Connection, here: &Here, out: &mut Applied) -> rusqlite::Result<()> {
    conn.execute("DELETE FROM sync_waiting WHERE at < ?1", [here.now - WAITING_MS])?;
    loop {
        let rows: Vec<(i64, Entry)> = {
            let mut stmt = conn.prepare("SELECT seq, tbl, row_key, op, fields, hlc FROM sync_waiting ORDER BY seq")?;
            let rows = stmt.query_map([], |r| {
                let f: Option<String> = r.get(4)?;
                Ok((
                    r.get(0)?,
                    Entry { t: r.get(1)?, k: r.get::<_, Option<String>>(2)?.unwrap_or_default(), o: r.get(3)?, f: f.and_then(|f| serde_json::from_str(&f).ok()), h: r.get(5)? },
                ))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let mut progress = false;
        for (seq, e) in rows {
            // A seal may have started since it first waited (review B5): it goes through the
            // gate again, and if held, leaves the waiting list for the held one.
            let change = Change { tbl: e.t.clone(), row_key: Some(e.k.clone()), op: e.o.clone(), fields: e.f.as_ref().map(|f| Value::Object(f.clone()).to_string()) };
            if !sync::gate(conn, &change, &e.h, here.sealed, here.quiet_on, here.now)? {
                conn.execute("DELETE FROM sync_waiting WHERE seq = ?1", [seq])?;
                out.held += 1;
                progress = true;
                continue;
            }
            match land_one(conn, &e.t, &e.k, &e.o, e.f.as_ref(), &e.h, out)? {
                Some(Landed::Waiting) => {}
                done => {
                    conn.execute("DELETE FROM sync_waiting WHERE seq = ?1", [seq])?;
                    if let Some(Landed::Done(true)) = done {
                        out.tables.insert(e.t.clone());
                    }
                    progress = true;
                }
            }
        }
        if !progress {
            break;
        }
    }
    out.waiting = conn.query_row("SELECT COUNT(*) FROM sync_waiting", [], |r| r.get::<_, i64>(0))? as usize;
    Ok(())
}

/// Applies another PC's entries in one transaction, without logging them as changes made here.
/// Anything that would loosen blocking while this PC is sealed or quiet waits (sync::gate).
/// Categories turned off park arriving changes until they're back on (`sync_paused`), and every
/// call lands the parked ones whose category is on again.
pub fn apply(conn: &Connection, entries: &[Entry], here: &Here) -> rusqlite::Result<Applied> {
    let tx = conn.unchecked_transaction()?;
    let out = sync::unrecorded(&tx, || {
        let mut out = Applied::default();
        let mut off = sync::off(&tx)?;
        for e in entries {
            observe(&tx, &e.h, here.device, here.now)?;
            if sync::synced_table(&e.t).is_none() {
                continue;
            }
            if is_off(&off, &e.t, &e.k) {
                let body = serde_json::to_string(e).map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
                tx.execute("INSERT INTO sync_paused (dir, tbl, entry, at) VALUES ('in', ?1, ?2, ?3)", params![e.t, body, here.now])?;
                out.paused += 1;
                continue;
            }
            take(&tx, e, here, &mut out)?;
            // The switches themselves arrived: what follows is sorted by the new ones.
            if e.t == "settings" && setting_name(&e.k).is_some_and(|n| sync::is_switch(&n)) {
                off = sync::off(&tx)?;
            }
        }
        let (back, seqs) = resumed(&tx, "in", &off, usize::MAX)?;
        for (e, seq) in back.iter().zip(seqs) {
            tx.execute("DELETE FROM sync_paused WHERE seq = ?1", [seq])?;
            take(&tx, e, here, &mut out)?;
        }
        retry_waiting(&tx, here, &mut out)?;
        Ok(out)
    })?;
    tx.commit()?;
    Ok(out)
}

/// One arriving change: held behind the seal if it loosens blocking, else landed or left waiting
/// for its parent.
fn take(tx: &Connection, e: &Entry, here: &Here, out: &mut Applied) -> rusqlite::Result<()> {
    let change = Change { tbl: e.t.clone(), row_key: Some(e.k.clone()), op: e.o.clone(), fields: e.f.as_ref().map(|f| Value::Object(f.clone()).to_string()) };
    if !sync::gate(tx, &change, &e.h, here.sealed, here.quiet_on, here.now)? {
        out.held += 1;
        return Ok(());
    }
    match land_one(tx, &e.t, &e.k, &e.o, e.f.as_ref(), &e.h, out)? {
        Some(Landed::Waiting) => wait(tx, e, here.now)?,
        Some(l) => landed(out, &e.t, l),
        None => {}
    }
    Ok(())
}

/// Lands the held changes this PC's state now allows (a seal or quiet window ended).
pub fn release_held(conn: &Connection, here: &Here) -> rusqlite::Result<Applied> {
    let tx = conn.unchecked_transaction()?;
    let out = sync::unrecorded(&tx, || {
        let mut out = Applied::default();
        for (c, h) in sync::release(&tx, here.sealed, here.quiet_on)? {
            let fields: Option<Map<String, Value>> = c.fields.as_deref().and_then(|f| serde_json::from_str(f).ok());
            let key = c.row_key.clone().unwrap_or_default();
            match land_one(&tx, &c.tbl, &key, &c.op, fields.as_ref(), &h, &mut out)? {
                Some(Landed::Waiting) => wait(&tx, &Entry { t: c.tbl.clone(), k: key, o: c.op.clone(), f: fields, h }, here.now)?,
                Some(l) => landed(&mut out, &c.tbl, l),
                None => {}
            }
        }
        retry_waiting(&tx, here, &mut out)?;
        Ok(out)
    })?;
    tx.commit()?;
    Ok(out)
}

// --- The server ----------------------------------------------------------------------------

/// One batch on the server, as another PC sent it.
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
    /// Batches after `after` from other PCs, oldest first, and the server's clock now.
    fn pull(&self, after: i64, not_from: &str, limit: usize) -> Result<(Vec<OpRow>, i64), String>;
    /// How far this PC has read, so compaction knows what every PC has.
    fn ack(&self, device: &str, cursor: i64) -> Result<(), String>;
    /// Compaction deleted batches from other PCs that this PC never read.
    fn missed(&self, device: &str) -> Result<bool, String>;
    /// This PC took the recovery copy, which has everything it missed.
    fn caught_up(&self, device: &str) -> Result<(), String>;
    /// Deletes the batches every active PC has read (or sent) and the recovery copy covers, and
    /// marks each PC that hadn't read them (the server decides; plan 3.1).
    fn compact(&self) -> Result<(), String>;
}

/// This PC was away past compaction: some changes it never read are gone from the server, so it
/// catches up from the recovery copy instead (decided 2026-12-02).
/// Marks this PC seen and read through `cursor` (a copy's place) before it downloads that copy.
pub fn hold_place(ops: &dyn Ops, device: &str, cursor: i64) -> Result<(), String> {
    ops.ack(device, cursor)
}

pub fn behind(ops: &dyn Ops, device: &str) -> Result<bool, String> {
    ops.missed(device)
}

pub fn new_batch_id() -> String {
    vault::hex(&vault::random_key()[..16])
}

/// Sends one prepared batch and returns its id. The caller finishes it on the database once this
/// returns.
pub fn send(ops: &dyn Ops, stored: &Stored, device: &str, out: &Outgoing) -> Result<i64, String> {
    let batch = new_batch_id();
    ops.push(device, stored.epoch, &batch, &seal_batch(stored, device, &batch, &out.entries))
}

/// What a pull brought: entries to apply, in order, and where the cursor can move once they land.
pub struct Pulled {
    pub entries: Vec<Entry>,
    pub cursor: i64,
    /// A full page the cursor passed whole: read on.
    pub more: bool,
    /// Batches that couldn't be opened under this PC's key (damaged on the server).
    pub damaged: usize,
}

/// Sealed under a key this PC doesn't have yet (another PC rotated it): fetch it first.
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

pub fn cursor(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("SELECT cursor FROM sync_control WHERE id = 1", [], |r| r.get(0))
}

/// What a copy of this database covers: the other PCs' batches read through the cursor, and
/// this PC's own through the last one it sent.
pub fn covers(conn: &Connection) -> rusqlite::Result<crate::pairing::Covers> {
    let device = crate::db::get_setting(conn, sync::K_DEVICE)?.unwrap_or_default();
    conn.query_row("SELECT cursor, sent FROM sync_control WHERE id = 1", [], |r| Ok(crate::pairing::Covers { device, cursor: r.get(0)?, sent: r.get(1)? }))
}

pub fn set_cursor(conn: &Connection, to: i64) -> rusqlite::Result<()> {
    conn.execute("UPDATE sync_control SET cursor = MAX(cursor, ?1) WHERE id = 1", [to])?;
    Ok(())
}

#[cfg(test)]
mod tests;
