//! The first copy (docs/decisions/2026-12-01-cross-device-sync.md, 2.4): the database a joining device
//! starts from. The sending device strips a copy of its own down to what syncs, encrypts it in
//! chunks under the vault key, and the joining device replaces everything it had with it. No merge:
//! the joiner's own data is saved to Backups first and is otherwise gone.

use crate::cmd::Text;
use crate::sync::{Class, SYNCED_SETTINGS, TABLES};
use crate::vault;
use rusqlite::Connection;
use serde::Serialize;
use std::path::Path;

/// Each encrypted piece stays well under Supabase Storage's per-file limit.
pub const CHUNK: usize = 8 * 1024 * 1024;
/// The joining device's own uptime stamp for an emergency unlock. The join takes the sending device's
/// unlock time (the user's call, 2026-12-01), so this device's stamp no longer describes it.
const EMERGENCY_UPTIME: &str = "emergency_used_uptime";

/// Cuts a copy of the database down to what syncs. Runs on a copy only (made by `VACUUM INTO`),
/// never on the live file. `open_activity` is the tracker's row still growing.
pub fn strip(copy: &Connection, open_activity: Option<i64>) -> rusqlite::Result<()> {
    // First, so nothing below records into the copy's change log.
    copy.execute("UPDATE sync_control SET enabled = 0, applying = 0, sent = 0", [])?;
    for (table, class) in TABLES {
        match class {
            Class::Local | Class::Derived => {
                copy.execute(&format!("DELETE FROM {table}"), [])?;
            }
            // The sender's outgoing log stays with it: it sends those changes itself. Its field
            // clocks, tombstones, aliases, held and waiting changes, and read cursor go along, so
            // the joiner picks up where the sender is instead of replaying the account's history
            // over newer values.
            Class::Internal if *table == "sync_changes" => {
                copy.execute(&format!("DELETE FROM {table}"), [])?;
            }
            // Likewise its changes waiting for a category to come back on; other devices' go along.
            Class::Internal if *table == "sync_paused" => {
                copy.execute("DELETE FROM sync_paused WHERE dir = 'out'", [])?;
            }
            Class::Internal => {}
            Class::Sync(s) => {
                if let Some(only) = s.only {
                    copy.execute(&format!("DELETE FROM {table} WHERE NOT ({})", only.replace("{r}", table)), [])?;
                }
                for col in s.skip {
                    let reset = reset_value(copy, table, col)?;
                    copy.execute(&format!("UPDATE {table} SET {col} = {reset}"), [])?;
                }
                if has_column(copy, table, "sync_rev")? {
                    // The sender already has these; on the joiner they count as sent.
                    copy.execute(&format!("UPDATE {table} SET sync_rev = 0"), [])?;
                }
            }
        }
    }
    if let Some(id) = open_activity {
        copy.execute("DELETE FROM activity WHERE id = ?1", [id])?;
    }
    // Deleted rows linger in free pages until the file is rebuilt.
    copy.execute_batch("VACUUM")
}

/// What a skipped column goes back to: its default, or NULL.
fn reset_value(conn: &Connection, table: &str, col: &str) -> rusqlite::Result<String> {
    let (default, notnull): (Option<String>, bool) =
        conn.query_row(&format!("SELECT dflt_value, \"notnull\" FROM pragma_table_info('{table}') WHERE name = ?1"), [col], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok(match default {
        Some(d) => d,
        None if !notnull => "NULL".into(),
        // Every skipped column has a default or allows NULL (tested), so this never runs.
        None => col.to_string(),
    })
}

fn has_column(conn: &Connection, table: &str, col: &str) -> rusqlite::Result<bool> {
    conn.query_row(&format!("SELECT COUNT(*) FROM pragma_table_info('{table}') WHERE name = ?1"), [col], |r| r.get::<_, i64>(0)).map(|n| n > 0)
}

/// The stripped copy as bytes, made beside `scratch` and removed after (tests; the app copies
/// under the lock and finishes without it, `devices::stripped_at`).
#[cfg(test)]
pub fn make(conn: &Connection, scratch: &Path, open_activity: Option<i64>) -> Result<Vec<u8>, String> {
    copy(conn, scratch)?;
    finish(scratch, open_activity)
}

/// The first half of `make`, the only part that needs the live database: the raw copy at
/// `scratch`. A caller holding the shared connection lets go of it before `finish`.
pub fn copy(conn: &Connection, scratch: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(scratch);
    crate::backup::snapshot(conn, scratch).map_err(|e| {
        let _ = std::fs::remove_file(scratch);
        e.to_string()
    })
}

/// The second half of `make`: strips the copy at `scratch`, reads it and removes it.
pub fn finish(scratch: &Path, open_activity: Option<i64>) -> Result<Vec<u8>, String> {
    let result = (|| {
        {
            let copy = Connection::open(scratch).text()?;
            strip(&copy, open_activity).text()?;
        }
        std::fs::read(scratch).text()
    })();
    let _ = std::fs::remove_file(scratch);
    result
}

/// What a copy is: its account, what it's for ("join" or "recovery"), its id and when it was
/// made. Bound into every chunk, so a join copy can't pass as a recovery copy, and an older
/// copy put back in place still shows its own date on the join screen (security review
/// 2026-12-01).
pub struct Label<'a> {
    pub user_id: &'a str,
    pub purpose: &'a str,
    pub id: &'a str,
    pub made_at: i64,
}

fn context(l: &Label, i: usize, n: usize) -> Vec<u8> {
    format!("sanctum snapshot v2|{}|{}|{}|{}|{i}/{n}", l.user_id, l.purpose, l.id, l.made_at).into_bytes()
}

/// Encrypts a snapshot in chunks. Each chunk is bound to its label, its place and the count,
/// so chunks can't be swapped, reordered or dropped unnoticed.
pub fn encrypt(key: &[u8; 32], label: &Label, plain: &[u8]) -> Vec<Vec<u8>> {
    let parts: Vec<&[u8]> = if plain.is_empty() { vec![&[][..]] } else { plain.chunks(CHUNK).collect() };
    let n = parts.len();
    parts.iter().enumerate().map(|(i, p)| vault::seal(key, &context(label, i, n), p)).collect()
}

pub fn decrypt(key: &[u8; 32], label: &Label, chunks: &[Vec<u8>]) -> Result<Vec<u8>, String> {
    let n = chunks.len();
    let mut out = Vec::new();
    for (i, c) in chunks.iter().enumerate() {
        out.extend(vault::open(key, &context(label, i, n), c)?);
    }
    Ok(out)
}

// --- The joining device ---

/// What the join screen says this device holds now ("On this device now: …").
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub routines: i64,
    pub todos: i64,
    pub trackers: i64,
    pub notes: i64,
    pub journal_days: i64,
    pub sessions: i64,
}

impl Counts {
    /// A fresh install, or nothing past onboarding: "This device has no data of its own yet."
    pub fn is_empty(&self) -> bool {
        *self == Counts::default()
    }
}

pub fn counts(conn: &Connection) -> rusqlite::Result<Counts> {
    let n = |sql: &str| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    Ok(Counts {
        routines: n("SELECT COUNT(*) FROM daily_goals")?,
        todos: n("SELECT COUNT(*) FROM todos")?,
        trackers: n("SELECT COUNT(*) FROM trackers")?,
        notes: n("SELECT COUNT(*) FROM notes")?,
        journal_days: n("SELECT COUNT(*) FROM journal_days WHERE TRIM(COALESCE(body, '')) <> ''")?,
        sessions: n("SELECT COUNT(*) FROM sessions")?,
    })
}

/// The joining device's settings that stay: everything that doesn't sync (this device's window, startup,
/// guard, partner link, sync id), except its Google Calendar link, which starts over
/// disconnected until phase 3, and its emergency uptime stamp.
pub fn kept_settings(conn: &Connection) -> rusqlite::Result<Vec<(String, String)>> {
    let mut stmt = conn.prepare("SELECT key, value FROM settings")?;
    let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
    let mut out = Vec::new();
    for row in rows {
        let (k, v) = row?;
        let synced = SYNCED_SETTINGS.iter().any(|(s, _)| *s == k);
        if !synced && !k.starts_with("gcal_") && k != EMERGENCY_UPTIME {
            out.push((k, v));
        }
    }
    Ok(out)
}

/// Runs on the joined database before it goes live: this device's own settings back, the built-in
/// classification catalog back, and no seal left open.
pub fn finish_join(conn: &Connection, kept: &[(String, String)]) -> Result<(), String> {
    crate::sync::unrecorded(conn, || {
        for (k, v) in kept {
            conn.execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value", [k, v])?;
        }
        conn.execute("DELETE FROM settings WHERE key = ?1", [EMERGENCY_UPTIME])?;
        Ok(())
    })
    .text()?;
    crate::classify::seed_from_catalog(conn).text()?;
    crate::backup::close_open_sessions(conn).map(|_| ()).text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    fn live() -> Connection {
        let mut c = Connection::open_in_memory().unwrap();
        db::prepare(&mut c).unwrap();
        c
    }

    fn scratch(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("sanctum-snap-{}-{name}.db", std::process::id()))
    }

    /// A sending device with a bit of everything, including what must not leave it.
    fn sender() -> (Connection, i64) {
        let c = live();
        c.execute_batch(
            "INSERT INTO profiles (id, name, created_at, allowlist_mode) VALUES (1, 'Deep Work', 0, 1);
             INSERT INTO profile_rules (profile_id, kind, value, path) VALUES (1, 'app', 'discord.exe', 'C:\\secret\\discord.exe');
             INSERT INTO todos (title, created_at, updated_at, gcal_event_id) VALUES ('Write', 0, 0, 'g1');
             INSERT INTO notes (title, body, created_at, updated_at, share_token) VALUES ('n', 'b', 0, 0, 'tok-123');
             INSERT INTO sessions (profile_id, started_at, ended_at, planned_minutes, outcome, source, last_seen_at) VALUES (1, 0, 60000, 30, 'completed', 'manual', 50000);
             INSERT INTO sessions (profile_id, started_at, planned_minutes, source) VALUES (1, 100000, 30, 'manual');
             INSERT INTO blocked_attempts (session_id, ts, exe, kind) VALUES (1, 1, 'secretgame.exe', 'app');
             INSERT INTO idle_periods (started_at, ended_at) VALUES (1, 2);
             INSERT INTO idle_periods (started_at) VALUES (3);
             INSERT INTO settings (key, value) VALUES ('theme', 'dusk'), ('emergency_used_at', '777'), ('emergency_used_uptime', '777:5'),
               ('partner_name', 'Sam'), ('gcal_sanctum_id', 'cal'), ('quiet_hours', '{}');
             INSERT INTO activity (ts, exe, title, duration_s, category) VALUES (1, 'code.exe', 'main.rs', 2, 'productive');
             INSERT INTO activity (ts, exe, title, duration_s, category) VALUES (2, 'code.exe', 'lib.rs', 2, 'productive');",
        )
        .unwrap();
        crate::sync::set_recording(&c, true);
        c.execute("UPDATE todos SET title = 'Write more'", []).unwrap();
        let open = c.query_row("SELECT MAX(id) FROM activity", [], |r| r.get(0)).unwrap();
        (c, open)
    }

    fn one<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    #[test]
    fn the_snapshot_holds_only_what_syncs() {
        let (c, open) = sender();
        let path = scratch("strip");
        let bytes = make(&c, &path, Some(open)).unwrap();
        assert!(!path.exists(), "the scratch copy is removed");
        let out = scratch("strip-out");
        std::fs::write(&out, &bytes).unwrap();
        let s = Connection::open(&out).unwrap();
        // Local tables, the change log and the open rows are gone.
        assert_eq!(one::<i64>(&s, "SELECT COUNT(*) FROM blocked_attempts"), 0);
        assert_eq!(one::<i64>(&s, "SELECT COUNT(*) FROM sync_changes"), 0);
        assert_eq!(one::<i64>(&s, "SELECT enabled FROM sync_control"), 0);
        assert_eq!(one::<i64>(&s, "SELECT COUNT(*) FROM sessions"), 1, "the unfinished session stays behind");
        assert_eq!(one::<i64>(&s, "SELECT COUNT(*) FROM idle_periods"), 1);
        assert_eq!(one::<String>(&s, "SELECT group_concat(title) FROM activity"), "main.rs", "closed activity goes, titles and all");
        // Local columns are reset.
        assert_eq!(one::<i64>(&s, "SELECT allowlist_mode FROM profiles"), 0);
        assert_eq!(one::<Option<String>>(&s, "SELECT path FROM profile_rules"), None);
        // Google links travel since the calendar lease.
        assert_eq!(one::<Option<String>>(&s, "SELECT gcal_event_id FROM todos").as_deref(), Some("g1"));
        assert_eq!(one::<Option<String>>(&s, "SELECT share_token FROM notes"), None);
        assert_eq!(one::<Option<i64>>(&s, "SELECT last_seen_at FROM sessions"), None);
        assert_eq!(one::<String>(&s, "SELECT title FROM todos"), "Write more");
        // Settings: only the synced ones, including the unlock time; never this device's id.
        let keys: String = one(&s, "SELECT group_concat(key) FROM (SELECT key FROM settings ORDER BY key)");
        assert!(keys.contains("theme") && keys.contains("emergency_used_at") && keys.contains("quiet_hours"), "{keys}");
        for k in ["emergency_used_uptime", "partner_name", "gcal_sanctum_id", "device_id"] {
            assert!(!keys.split(',').any(|x| x == k), "{k} leaked");
        }
        assert_eq!(one::<i64>(&s, "SELECT COUNT(*) FROM activity WHERE sync_rev <> 0"), 0, "arrives as sent");
        // Nothing stripped survives in the file's free pages either.
        drop(s);
        let raw = String::from_utf8_lossy(&bytes);
        for secret in ["tok-123", "C:\\secret", "secretgame.exe", "lib.rs", "777:5", "Sam"] {
            assert!(!raw.contains(secret), "{secret} is still in the file");
        }
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn every_skipped_column_can_be_reset() {
        let c = live();
        for (table, class) in TABLES {
            let Class::Sync(s) = class else { continue };
            for col in s.skip {
                let (default, notnull): (Option<String>, bool) = c
                    .query_row(&format!("SELECT dflt_value, \"notnull\" FROM pragma_table_info('{table}') WHERE name = ?1"), [col], |r| Ok((r.get(0)?, r.get(1)?)))
                    .unwrap();
                assert!(default.is_some() || !notnull, "{table}.{col} needs a default or to allow NULL");
            }
        }
    }

    #[test]
    fn chunks_open_only_together_in_order_for_their_snapshot() {
        let key = vault::random_key();
        let plain: Vec<u8> = (0..(CHUNK * 2 + 10)).map(|i| (i % 251) as u8).collect();
        let l = |user_id, purpose, id, made_at| Label { user_id, purpose, id, made_at };
        let chunks = encrypt(&key, &l("u1", "join", "s1", 5), &plain);
        assert_eq!(chunks.len(), 3);
        assert_eq!(decrypt(&key, &l("u1", "join", "s1", 5), &chunks).unwrap(), plain);
        assert!(decrypt(&key, &l("u1", "join", "s2", 5), &chunks).is_err(), "another snapshot");
        assert!(decrypt(&key, &l("u2", "join", "s1", 5), &chunks).is_err(), "another account");
        assert!(decrypt(&key, &l("u1", "recovery", "s1", 5), &chunks).is_err(), "a join copy can't pass as recovery");
        assert!(decrypt(&key, &l("u1", "join", "s1", 6), &chunks).is_err(), "its date can't be changed");
        assert!(decrypt(&key, &l("u1", "join", "s1", 5), &chunks[..2]).is_err(), "a chunk dropped");
        let swapped = vec![chunks[1].clone(), chunks[0].clone(), chunks[2].clone()];
        assert!(decrypt(&key, &l("u1", "join", "s1", 5), &swapped).is_err(), "reordered");
        assert!(decrypt(&vault::random_key(), &l("u1", "join", "s1", 5), &chunks).is_err());
        assert_eq!(decrypt(&key, &l("u", "join", "s", 0), &encrypt(&key, &l("u", "join", "s", 0), &[])).unwrap(), Vec::<u8>::new());
    }

    #[test]
    fn joining_keeps_this_pcs_own_settings_and_takes_the_senders_unlock() {
        let joiner = live();
        joiner
            .execute_batch(
                "INSERT INTO settings (key, value) VALUES ('theme', 'light'), ('partner_name', 'Alex'), ('gcal_sanctum_id', 'mine'),
                   ('emergency_used_at', '999'), ('emergency_used_uptime', '999:1'), ('window_bounds', 'x');
                 INSERT INTO todos (title, created_at, updated_at) VALUES ('Mine', 0, 0);",
            )
            .unwrap();
        let before = counts(&joiner).unwrap();
        assert_eq!(before.todos, 1);
        assert!(!before.is_empty());
        let kept = kept_settings(&joiner).unwrap();
        let device: String = one(&joiner, "SELECT value FROM settings WHERE key = 'device_id'");

        // The sender's stripped copy becomes this device's database.
        let (c, open) = sender();
        let bytes = make(&c, &scratch("join-src"), Some(open)).unwrap();
        let path = scratch("join");
        std::fs::write(&path, &bytes).unwrap();
        let joined = db::open(&path).unwrap();
        finish_join(&joined, &kept).unwrap();

        let get = |k: &str| joined.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get::<_, String>(0)).ok();
        assert_eq!(get("theme").as_deref(), Some("dusk"), "synced settings come from the sender");
        assert_eq!(get("emergency_used_at").as_deref(), Some("777"), "the sender's unlock time");
        assert_eq!(get("emergency_used_uptime"), None);
        assert_eq!(get("partner_name").as_deref(), Some("Alex"), "this PC's own");
        assert_eq!(get("window_bounds").as_deref(), Some("x"));
        assert_eq!(get("device_id"), Some(device), "still this PC");
        assert_eq!(get("gcal_sanctum_id"), None, "Google starts disconnected");
        assert_eq!(one::<String>(&joined, "SELECT group_concat(title) FROM todos"), "Write more", "none of this PC's rows survive");
        assert!(one::<i64>(&joined, "SELECT COUNT(*) FROM classification_rules") > 0, "the catalog is back");
        drop(joined);
        let _ = std::fs::remove_file(&path);
        assert!(counts(&live()).unwrap().is_empty());
    }
}
