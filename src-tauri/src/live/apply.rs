//! Landing other devices' entries: the seal gate, changes held or waiting for a parent, and
//! each field's clock against this device's. Page text (notes, journal) is in `pages`.

use crate::sync::{self, Change, Key, Ref, Synced};
use crate::vault;
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection, OptionalExtension};
use serde_json::{Map, Value};
use super::pages::{images_in, keep_both, page, version, BASE, CONTENT, PAGES};
use super::push::{is_off, resumed, set_meta};
use super::{observe, Applied, Entry, Here, WAITING_MS};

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

/// A natural key with each parent part put through the parent's alias: a rule on a
/// profile merged into this device's same-named one is keyed by this device's profile, so its clock,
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

/// A local edit to this row (or this field) not yet sent, made after `h`: it wins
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
    // Only settings that sync land; this device's own (its device id, its Google link) never do.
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
            // back whole to the device that deleted it, so the two don't stay apart.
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
    // Two profiles made with one name on two devices are one profile: the other device's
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

    // Both devices changed this page since the version this edit was made from, and this edit is
    // the later one: this device's version is kept too. The device whose version loses keeps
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
                    // A rename onto a name already used here: this device keeps its own.
                    Err(e) if constraint(&e) => return Ok(Landed::Done(false)),
                    Err(e) => return Err(e),
                }
            }
        }
        // An edit to a row this device never had: nothing to edit.
        None if op == "update" => return Ok(Landed::Done(false)),
        None => {
            let mut names: Vec<String> = sets.iter().map(|(c, _)| c.clone()).collect();
            let mut values: Vec<Sql> = sets.iter().map(|(_, v)| v.clone()).collect();
            if matches!(s.key, Key::SyncId) {
                names.push("sync_id".into());
                values.push(Sql::Text(key.clone()));
            }
            if !s.triggers {
                // Activity from another device isn't this device's to send.
                names.push("sync_rev".into());
                values.push(Sql::Integer(0));
            }
            let marks: Vec<String> = (1..=values.len()).map(|i| format!("?{i}")).collect();
            let sql = format!("INSERT INTO {tbl} ({}) VALUES ({})", names.join(", "), marks.join(", "));
            match conn.execute(&sql, params_from_iter(values)) {
                // Read now: the sync_meta writes below move last_insert_rowid.
                Ok(n) => {
                    inserted = Some(conn.last_insert_rowid());
                    n > 0
                }
                // A row this device can't hold (a constraint from a newer schema): skipped, not stuck.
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

/// A planner change from another device is queued for Google here, like one made here: if this device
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

/// Before a row from another device's delete goes: its event goes from Google too, and a day's check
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

/// `land` inside a savepoint: a change this device can't take is skipped and counted, never left to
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
            // A seal may have started since it first waited: it goes through the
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

/// Applies another device's entries in one transaction, without logging them as changes made here.
/// Anything that would loosen blocking while this device is sealed or quiet waits (sync::gate).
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

/// Lands the held changes this device's state now allows (a seal or quiet window ended).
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
