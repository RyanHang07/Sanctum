//! Sending: folding this device's logged changes into stamped entries, parking those whose
//! category is off, and handing a sealed batch to the server.

use crate::sync::{self, Category};
use crate::vault::{self, Stored};
use rusqlite::{params, Connection};
use serde_json::{Map, Value};
use super::pages::{images_out, version, BASE, CONTENT, PAGES};
use super::{seal_batch, tick, Entry, Ops};

/// What this device sends next: entries, and what to mark sent once the server has them.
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
/// parent usually goes before its children). An insert then a delete is a delete: the other device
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

pub(super) fn set_meta(conn: &Connection, tbl: &str, key: &str, field: &str, h: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO sync_meta (tbl, row_key, field, hlc) VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT (tbl, row_key, field) DO UPDATE SET hlc = MAX(hlc, excluded.hlc)",
        params![tbl, key, field, h],
    )?;
    Ok(())
}

/// Folds what changed here into entries, each with a fresh clock, and stamps those clocks on the
/// fields here, so an older edit from another device can't overwrite them later. `open_activity` is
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
        // The clock the change was made at; rows from before that are clocked now.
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
                // A page's text names the version it was edited from, so the other device can tell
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
pub(super) fn is_off(off: &[Category], t: &str, k: &str) -> bool {
    !off.is_empty() && sync::category_of(t, k).is_some_and(|c| off.contains(&c))
}

/// Moves this device's changes to categories that are off out of the log, with the clocks they were
/// made at, so that when the category is back on they meet other devices' changes by their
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
pub(super) fn resumed(conn: &Connection, dir: &str, off: &[Category], limit: usize) -> rusqlite::Result<(Vec<Entry>, Vec<i64>)> {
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

pub fn new_batch_id() -> String {
    vault::hex(&vault::random_key()[..16])
}

/// Sends one prepared batch and returns its id. The caller finishes it on the database once this
/// returns.
pub fn send(ops: &dyn Ops, stored: &Stored, device: &str, out: &Outgoing) -> Result<i64, String> {
    let batch = new_batch_id();
    ops.push(device, stored.epoch, &batch, &seal_batch(stored, device, &batch, &out.entries))
}
