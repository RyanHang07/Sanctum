//! Two devices on one fake server: each with its own database, joined the way pairing
//! joins (a copy of the first), then edited apart and synced.

use super::*;
use super::apply::apply;
use super::cursor::set_cursor;
use super::pull::{pull, NEWER_KEY};
use super::push::new_batch_id;
use crate::sync::{self, Category};
use std::cell::{Cell, RefCell};

struct Server {
    ops: RefCell<Vec<OpRow>>,
    next: Cell<i64>,
    clock: Cell<i64>,
    acks: RefCell<Vec<(String, i64)>>,
    /// What the recovery copy covers, as the server holds it.
    copy: RefCell<Option<crate::pairing::Covers>>,
    missed: RefCell<Vec<String>>,
    /// Devices not seen in 30 days: compaction doesn't wait for them.
    away: RefCell<Vec<String>>,
}

impl Server {
    fn new() -> Self {
        Server {
            ops: RefCell::new(Vec::new()),
            next: Cell::new(1),
            clock: Cell::new(1_000_000),
            acks: RefCell::new(Vec::new()),
            copy: RefCell::new(None),
            missed: RefCell::new(Vec::new()),
            away: RefCell::new(Vec::new()),
        }
    }

    /// The highest id below which every batch passes `read` (as sync_compact works it out).
    fn read_through(&self, read: impl Fn(&OpRow) -> bool) -> i64 {
        let ops = self.ops.borrow();
        let max = ops.iter().map(|o| o.id).max().unwrap_or(0);
        ops.iter().filter(|o| !read(o)).map(|o| o.id - 1).min().unwrap_or(max)
    }
}

impl Ops for Server {
    fn user_id(&self) -> &str {
        "user-1"
    }
    fn push(&self, device: &str, epoch: i64, batch: &str, body: &[u8]) -> Result<i64, String> {
        let mut ops = self.ops.borrow_mut();
        let id = self.next.get();
        self.next.set(id + 1);
        ops.push(OpRow { id, device: device.into(), epoch, batch: batch.into(), body: body.to_vec(), created_at: self.clock.get() });
        Ok(id)
    }
    fn pull(&self, after: i64, not_from: &str, limit: usize) -> Result<(Vec<OpRow>, i64), String> {
        let rows = self.ops.borrow().iter().filter(|r| r.id > after && r.device != not_from).take(limit).cloned().collect();
        // Everything stored has settled by the time anyone reads it, unless a test says otherwise.
        Ok((rows, self.clock.get() + SETTLE_MS))
    }
    fn ack(&self, device: &str, cursor: i64) -> Result<(), String> {
        self.acks.borrow_mut().push((device.into(), cursor));
        // An ack marks the device seen, as last_seen_at does.
        self.away.borrow_mut().retain(|d| d != device);
        Ok(())
    }
    fn missed(&self, device: &str) -> Result<bool, String> {
        Ok(self.missed.borrow().iter().any(|d| d == device))
    }
    fn caught_up(&self, device: &str) -> Result<(), String> {
        self.missed.borrow_mut().retain(|d| d != device);
        Ok(())
    }
    fn compact(&self) -> Result<(), String> {
        let Some(c) = self.copy.borrow().clone() else { return Ok(()) };
        // The copy has what its maker read, and its own batches up to the last it had sent.
        let mut f = self.read_through(|o| o.id <= c.cursor || (o.device == c.device && o.id <= c.sent));
        // Every device seen lately has read it, or sent it.
        let mut latest: std::collections::BTreeMap<String, i64> = Default::default();
        for (d, at) in self.acks.borrow().iter() {
            latest.insert(d.clone(), *at);
        }
        let through: Vec<_> = latest.into_iter().map(|(d, at)| (d.clone(), self.read_through(|o| o.id <= at || o.device == d))).collect();
        let active: Vec<_> = through.iter().filter(|(d, _)| !self.away.borrow().contains(d)).collect();
        if active.is_empty() {
            return Ok(());
        }
        for (_, r) in active {
            f = f.min(*r);
        }
        // A device away that hadn't read what goes now catches up from the copy.
        for (d, r) in &through {
            if *r < f && !self.missed.borrow().contains(d) {
                self.missed.borrow_mut().push(d.clone());
            }
        }
        self.ops.borrow_mut().retain(|o| o.id > f);
        Ok(())
    }
}

struct Pc {
    conn: Connection,
    device: String,
    now: Cell<i64>,
    sealed: Cell<bool>,
    /// The database file of a device made from a copy, removed once its connection closes. Removing
    /// it while open works on macOS and Linux and leaves the connection read-only.
    file: Option<std::path::PathBuf>,
}

impl Drop for Pc {
    fn drop(&mut self) {
        let Some(path) = self.file.take() else { return };
        drop(std::mem::replace(&mut self.conn, Connection::open_in_memory().unwrap()));
        let _ = std::fs::remove_file(&path);
    }
}

fn key() -> Stored {
    Stored { user_id: "user-1".into(), epoch: 1, key: [7u8; 32].into() }
}

fn first_pc() -> Pc {
    let mut conn = Connection::open_in_memory().unwrap();
    crate::db::prepare(&mut conn).unwrap();
    let device = "a".repeat(32);
    conn.execute("UPDATE settings SET value = ?1 WHERE key = 'device_id'", [&device]).unwrap();
    sync::set_recording(&conn, true);
    Pc { conn, device, now: Cell::new(10_000_000), sealed: Cell::new(false), file: None }
}

/// A second device that joined from the first: the same data, its own device id.
fn joined(from: &Pc) -> Pc {
    let path = std::env::temp_dir().join(format!("sanctum-live-{}.db", new_batch_id()));
    from.conn.execute("VACUUM INTO ?1", [path.to_string_lossy()]).unwrap();
    let mut conn = Connection::open(&path).unwrap();
    crate::db::prepare(&mut conn).unwrap();
    let device = "b".repeat(32);
    conn.execute("UPDATE sync_control SET enabled = 0", []).unwrap();
    conn.execute("UPDATE settings SET value = ?1 WHERE key = 'device_id'", [&device]).unwrap();
    conn.execute("DELETE FROM sync_changes", []).unwrap();
    conn.execute("UPDATE sync_control SET enabled = 1, hlc = '', cursor = 0", []).unwrap();
    // The first device's log up to the copy went with it; it starts fresh too.
    from.conn.execute("DELETE FROM sync_changes", []).unwrap();
    Pc { conn, device, now: Cell::new(from.now.get()), sealed: Cell::new(false), file: Some(path) }
}

impl Pc {
    fn here(&self) -> Here<'_> {
        Here { device: &self.device, sealed: self.sealed.get(), quiet_on: false, now: self.now.get() }
    }
    fn push(&self, server: &Server) {
        if let Some(out) = prepare_push(&self.conn, &self.device, self.now.get(), None, 500).unwrap() {
            let id = send(server, &key(), &self.device, &out).unwrap();
            finish_push(&self.conn, &out, id).unwrap();
        }
    }
    fn pull(&self, server: &Server) -> Applied {
        let mut total = Applied::default();
        loop {
            let p = pull(server, &key(), &self.device, cursor(&self.conn).unwrap(), 50).unwrap();
            let a = apply(&self.conn, &p.entries, &self.here()).unwrap();
            total.tables.extend(a.tables);
            total.held += a.held;
            total.waiting = a.waiting;
            set_cursor(&self.conn, p.cursor).unwrap();
            if !p.more {
                return total;
            }
        }
    }
    fn sync(&self, server: &Server) -> Applied {
        self.push(server);
        self.pull(server)
    }
    fn ack(&self, server: &Server) {
        server.ack(&self.device, cursor(&self.conn).unwrap()).unwrap();
    }
    fn later(&self, ms: i64) {
        self.now.set(self.now.get() + ms);
    }
    fn one<T: rusqlite::types::FromSql>(&self, sql: &str) -> T {
        self.conn.query_row(sql, [], |r| r.get(0)).unwrap()
    }
    fn titles(&self) -> Vec<String> {
        let mut stmt = self.conn.prepare("SELECT title FROM todos ORDER BY title").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    }
}

fn add_todo(pc: &Pc, title: &str) -> String {
    pc.conn.execute("INSERT INTO todos (title, updated_at, created_at) VALUES (?1, 1, 1)", [title]).unwrap();
    pc.one(&format!("SELECT sync_id FROM todos WHERE title = '{title}'"))
}

#[test]
fn edits_on_both_pcs_converge() {
    let server = Server::new();
    let a = first_pc();
    add_todo(&a, "Before the join");
    let b = joined(&a);
    add_todo(&a, "From A");
    add_todo(&b, "From B");
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.titles(), vec!["Before the join", "From A", "From B"]);
    assert_eq!(b.titles(), a.titles());
    // Same rows everywhere, by sync id; nothing echoes back as a change made here.
    assert_eq!(a.one::<String>("SELECT group_concat(sync_id) FROM (SELECT sync_id FROM todos ORDER BY sync_id)"), b.one::<String>("SELECT group_concat(sync_id) FROM (SELECT sync_id FROM todos ORDER BY sync_id)"));
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM sync_changes"), 0);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM sync_changes"), 0);
}

#[test]
fn fields_merge_one_by_one() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Write");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'Write the essay' WHERE sync_id = ?1", [&id]).unwrap();
    b.later(5);
    b.conn.execute("UPDATE todos SET done_at = 42 WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    for pc in [&a, &b] {
        assert_eq!(pc.one::<String>("SELECT title FROM todos"), "Write the essay");
        assert_eq!(pc.one::<i64>("SELECT done_at FROM todos"), 42);
    }
}

#[test]
fn the_newer_edit_to_one_field_wins_everywhere() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Draft");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'From A' WHERE sync_id = ?1", [&id]).unwrap();
    a.push(&server);
    b.later(60_000);
    b.conn.execute("UPDATE todos SET title = 'From B, later' WHERE sync_id = ?1", [&id]).unwrap();
    // B's own unsent edit is newer than A's arriving one, so it stays.
    b.pull(&server);
    assert_eq!(b.titles(), vec!["From B, later"]);
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.titles(), vec!["From B, later"]);
}

#[test]
fn a_clock_running_behind_still_orders_edits() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Plan");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'A, first' WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    // B's clock is an hour slow, but its edit comes after it saw A's.
    b.now.set(a.now.get() - 3_600_000);
    b.conn.execute("UPDATE todos SET title = 'B, second' WHERE sync_id = ?1", [&id]).unwrap();
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.titles(), vec!["B, second"]);
    assert_eq!(b.titles(), vec!["B, second"]);
}

#[test]
fn a_delete_beats_a_late_edit() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Old");
    let b = joined(&a);
    a.conn.execute("DELETE FROM todos WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    // B edits it later, before hearing of the delete.
    b.later(60_000);
    b.conn.execute("UPDATE todos SET title = 'Edited late' WHERE sync_id = ?1", [&id]).unwrap();
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    assert!(a.titles().is_empty(), "the late edit didn't bring it back on A");
    assert!(b.titles().is_empty(), "the delete reached B");
}

#[test]
fn a_routine_check_is_one_row_and_can_come_back() {
    let server = Server::new();
    let a = first_pc();
    a.conn.execute("INSERT INTO daily_goals (name) VALUES ('Read')", []).unwrap();
    let b = joined(&a);
    let check = "INSERT INTO daily_goal_checks (goal_id, date, done_at) SELECT id, '2026-12-02', ?1 FROM daily_goals";
    a.conn.execute(check, [1]).unwrap();
    b.conn.execute(check, [2]).unwrap();
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    for pc in [&a, &b] {
        assert_eq!(pc.one::<i64>("SELECT COUNT(*) FROM daily_goal_checks"), 1);
    }
    // Unchecked on A: gone on B.
    a.later(1_000);
    a.conn.execute("DELETE FROM daily_goal_checks", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM daily_goal_checks"), 0);
    // Checked again later on B: back on A.
    b.later(5_000);
    b.conn.execute(check, [3]).unwrap();
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.one::<i64>("SELECT done_at FROM daily_goal_checks"), 3);
}

#[test]
fn two_profiles_with_one_name_become_one() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Deep work', 1)", []).unwrap();
    b.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Deep work', 2)", []).unwrap();
    b.conn.execute("INSERT INTO profile_rules (profile_id, kind, value) SELECT id, 'app', 'code.exe' FROM profiles WHERE name = 'Deep work'", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    for pc in [&a, &b] {
        // Deep work merged; None has one sync id everywhere, so there's one of it too.
        assert_eq!(pc.one::<i64>("SELECT COUNT(*) FROM profiles"), 2);
        assert_eq!(pc.one::<i64>("SELECT COUNT(*) FROM profiles WHERE sync_id = 'none'"), 1);
        assert_eq!(pc.one::<String>("SELECT value FROM profile_rules"), "code.exe");
    }
    // A later rule from B lands on A's merged profile, through the alias.
    b.later(1_000);
    b.conn.execute("INSERT INTO profile_rules (profile_id, kind, value) SELECT id, 'domain', 'docs.rs' FROM profiles WHERE name = 'Deep work'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM profile_rules"), 2);
}

#[test]
fn a_rule_on_a_merged_profile_made_again_here_outlives_an_older_delete() {
    // B's delete names the rule by B's profile; A keeps it under its own merged one.
    // A made the rule again after B deleted it, so A's stays and goes back to B.
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Deep work', 1)", []).unwrap();
    b.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Deep work', 2)", []).unwrap();
    b.conn.execute("INSERT INTO profile_rules (profile_id, kind, value) SELECT id, 'app', 'code.exe' FROM profiles WHERE name = 'Deep work'", []).unwrap();
    for _ in 0..2 {
        a.sync(&server);
        b.sync(&server);
    }
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM profile_rules"), 1);
    b.later(1_000);
    b.conn.execute("DELETE FROM profile_rules", []).unwrap();
    b.push(&server);
    a.later(2_000);
    a.conn.execute("DELETE FROM profile_rules", []).unwrap();
    a.conn.execute("INSERT INTO profile_rules (profile_id, kind, value) SELECT id, 'app', 'code.exe' FROM profiles WHERE name = 'Deep work'", []).unwrap();
    a.pull(&server);
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM profile_rules"), 1, "made again here after the delete");
    a.sync(&server);
    b.sync(&server);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM profile_rules"), 1, "and back on B");
}

#[test]
fn a_child_waits_for_its_parent() {
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Study', 1)", []).unwrap();
    a.conn.execute("INSERT INTO profile_rules (profile_id, kind, value) SELECT id, 'domain', 'anki.net' FROM profiles WHERE name = 'Study'", []).unwrap();
    let out = prepare_push(&a.conn, &a.device, a.now.get(), None, 500).unwrap().unwrap();
    let mut entries = out.entries.clone();
    entries.reverse();
    // The rule first: it waits. Then its profile: both land.
    let first = apply(&b.conn, &entries[..1], &b.here()).unwrap();
    assert_eq!(first.waiting, 1);
    let rest = apply(&b.conn, &entries[1..], &b.here()).unwrap();
    assert_eq!(rest.waiting, 0);
    assert_eq!(b.one::<String>("SELECT value FROM profile_rules"), "anki.net");
}

#[test]
fn a_loosening_change_waiting_for_its_parent_still_waits_for_a_seal_that_began_meanwhile() {
    // The allow arrived before its distraction, unsealed, and waited. A seal began;
    // then the distraction came. The allow is held for the seal, not landed.
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO distractions (kind, value, created_at) VALUES ('site', 'youtube.com', 1)", []).unwrap();
    a.conn.execute("INSERT INTO distraction_allows (distraction_id, prefix) SELECT id, 'youtube.com/watch?v=lecture' FROM distractions", []).unwrap();
    let out = prepare_push(&a.conn, &a.device, a.now.get(), None, 500).unwrap().unwrap();
    let (parent, child): (Vec<_>, Vec<_>) = out.entries.iter().cloned().partition(|e| e.t == "distractions");
    assert_eq!(apply(&b.conn, &child, &b.here()).unwrap().waiting, 1);
    b.sealed.set(true);
    let got = apply(&b.conn, &parent, &b.here()).unwrap();
    assert_eq!((got.waiting, got.held), (0, 1));
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM distraction_allows"), 0, "nothing loosened mid-seal");
    b.sealed.set(false);
    release_held(&b.conn, &b.here()).unwrap();
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM distraction_allows"), 1);
}

#[test]
fn a_loosening_change_waits_for_the_seal() {
    let server = Server::new();
    let a = first_pc();
    a.conn.execute("INSERT INTO distractions (kind, value, created_at) VALUES ('site', 'youtube.com', 1)", []).unwrap();
    let b = joined(&a);
    a.conn.execute("DELETE FROM distractions", []).unwrap();
    a.sync(&server);
    b.sealed.set(true);
    let got = b.sync(&server);
    assert_eq!(got.held, 1);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM distractions"), 1, "still blocked while sealed");
    b.sealed.set(false);
    release_held(&b.conn, &b.here()).unwrap();
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM distractions"), 0);
}

#[test]
fn a_batch_is_bound_to_its_pc_and_account() {
    let a = first_pc();
    add_todo(&a, "Secret");
    let out = prepare_push(&a.conn, &a.device, a.now.get(), None, 500).unwrap().unwrap();
    let body = seal_batch(&key(), &a.device, "batch-1", &out.entries);
    assert_eq!(open_batch(&key(), &a.device, 1, "batch-1", &body).unwrap(), out.entries);
    assert!(open_batch(&key(), &"b".repeat(32), 1, "batch-1", &body).is_err(), "moved to another PC");
    assert!(open_batch(&key(), &a.device, 1, "batch-2", &body).is_err(), "relabeled");
    let other = Stored { user_id: "user-2".into(), ..key() };
    assert!(open_batch(&other, &a.device, 1, "batch-1", &body).is_err(), "another account");
    assert!(open_batch(&key(), &a.device, 2, "batch-1", &body).is_err(), "another epoch");
}

#[test]
fn the_cursor_waits_for_recent_batches_to_settle() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    add_todo(&a, "One");
    a.push(&server);
    // Read right away: applied, but the cursor stays put so a slower commit isn't skipped.
    let (rows, _) = server.pull(0, &b.device, 10).unwrap();
    let fresh = Server::new();
    *fresh.ops.borrow_mut() = rows;
    fresh.clock.set(server.clock.get());
    struct Fresh<'a>(&'a Server);
    impl Ops for Fresh<'_> {
        fn user_id(&self) -> &str {
            "user-1"
        }
        fn push(&self, _: &str, _: i64, _: &str, _: &[u8]) -> Result<i64, String> {
            Ok(0)
        }
        fn pull(&self, after: i64, not_from: &str, limit: usize) -> Result<(Vec<OpRow>, i64), String> {
            self.0.pull(after, not_from, limit).map(|(r, _)| (r, self.0.clock.get() + 1))
        }
        fn ack(&self, _: &str, _: i64) -> Result<(), String> {
            Ok(())
        }
        fn missed(&self, _: &str) -> Result<bool, String> {
            Ok(false)
        }
        fn caught_up(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn compact(&self) -> Result<(), String> {
            Ok(())
        }
    }
    let p = pull(&Fresh(&fresh), &key(), &b.device, 0, 10).unwrap();
    assert_eq!(p.entries.len(), 1);
    assert_eq!(p.cursor, 0);
    let p = pull(&fresh, &key(), &b.device, 0, 10).unwrap();
    assert_eq!(p.cursor, 1);
}

#[test]
fn reapplying_a_batch_changes_nothing() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Once");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'Twice?' WHERE sync_id = ?1", [&id]).unwrap();
    a.push(&server);
    b.pull(&server);
    b.conn.execute("UPDATE sync_control SET cursor = 0", []).unwrap();
    let again = b.pull(&server);
    assert!(again.tables.is_empty());
    assert_eq!(b.titles(), vec!["Twice?"]);
}

#[test]
fn activity_from_another_pc_isnt_sent_back() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO activity (ts, exe, duration_s) VALUES (1, 'code.exe', 60)", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM activity"), 1);
    assert_eq!(b.one::<i64>("SELECT sync_rev FROM activity"), 0);
    let before = server.ops.borrow().len();
    b.push(&server);
    assert_eq!(server.ops.borrow().len(), before, "nothing of B's own to send");
}

#[test]
fn only_settings_that_sync_land() {
    let a = first_pc();
    let b = joined(&a);
    let theirs = |k: &str, v: &str| Entry {
        t: "settings".into(),
        k: serde_json::json!([k]).to_string(),
        o: "update".into(),
        f: Some(serde_json::from_value(serde_json::json!({ "key": k, "value": v })).unwrap()),
        h: hlc_text(99_000_000, 0, &a.device),
    };
    b.conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('theme', 'dark')", []).unwrap();
    // Already sent: an unsent edit here would rightly beat the arriving one.
    b.conn.execute("DELETE FROM sync_changes", []).unwrap();
    apply(&b.conn, &[theirs("device_id", &"c".repeat(32)), theirs("theme", "light")], &b.here()).unwrap();
    assert_eq!(b.one::<String>("SELECT value FROM settings WHERE key = 'device_id'"), b.device);
    assert_eq!(b.one::<String>("SELECT value FROM settings WHERE key = 'theme'"), "light");
}

#[test]
fn a_long_log_goes_in_batches_without_losing_any() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    for i in 0..30 {
        add_todo(&a, &format!("Todo {i:02}"));
    }
    // A change whose row lost its key, past the first batch.
    a.conn.execute("INSERT INTO sync_changes (tbl, row_key, op, fields, at) VALUES ('todos', NULL, 'update', '{}', 1)", []).unwrap();
    add_todo(&a, "Todo 30");
    while let Some(out) = prepare_push(&a.conn, &a.device, a.now.get(), None, 7).unwrap() {
        let id = send(&server, &key(), &a.device, &out).unwrap();
        finish_push(&a.conn, &out, id).unwrap();
    }
    b.pull(&server);
    assert_eq!(b.titles().len(), 31);
}

#[test]
fn a_change_this_pc_cant_take_is_skipped_not_stuck() {
    let server = Server::new();
    let a = first_pc();
    a.conn.execute("INSERT INTO profiles (name, created_at) VALUES ('Work', 1), ('Study', 1)", []).unwrap();
    let b = joined(&a);
    // A renames Work to Gym; B renamed Study to Gym first. B keeps its own Gym.
    b.conn.execute("UPDATE profiles SET name = 'Gym' WHERE name = 'Study'", []).unwrap();
    a.later(1_000);
    a.conn.execute("UPDATE profiles SET name = 'Gym' WHERE name = 'Work'", []).unwrap();
    add_todo(&a, "After the rename");
    a.sync(&server);
    let got = b.pull(&server);
    assert!(b.titles().contains(&"After the rename".to_string()), "the batch still landed");
    assert_eq!(got.skipped, 0, "a refused rename is skipped quietly");
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM profiles WHERE name = 'Gym'"), 1);
}

#[test]
fn a_damaged_batch_is_skipped_and_the_rest_land() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    add_todo(&a, "Lost");
    a.push(&server);
    server.ops.borrow_mut()[0].body[30] ^= 1;
    add_todo(&a, "Kept");
    a.push(&server);
    let p = pull(&server, &key(), &b.device, 0, 50).unwrap();
    assert_eq!(p.damaged, 1);
    apply(&b.conn, &p.entries, &b.here()).unwrap();
    assert_eq!(b.titles(), vec!["Kept"]);
    // A batch under a key this device doesn't have yet stops the pull instead.
    server.ops.borrow_mut()[1].epoch = 2;
    assert_eq!(pull(&server, &key(), &b.device, 0, 50).err().as_deref(), Some(NEWER_KEY));
}

#[test]
fn the_clock_stays_sortable_however_fast_it_ticks() {
    let a = first_pc();
    a.conn.execute("UPDATE sync_control SET hlc = ?1", [hlc_text(5_000, MAX_COUNT, &a.device)]).unwrap();
    let next = tick(&a.conn, &a.device, 1).unwrap();
    assert_eq!(next, hlc_text(5_001, 0, &a.device));
    assert!(next > hlc_text(5_000, MAX_COUNT, &a.device));
}

fn named(pc: &Pc, name: &str) {
    pc.conn.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('device_name', ?1)", [name]).unwrap();
}

fn image_doc(id: i64) -> String {
    format!(r#"{{"type":"doc","content":[{{"type":"image","attrs":{{"src":"noteimg:{id}"}}}}]}}"#)
}

fn notes(pc: &Pc) -> Vec<(String, String)> {
    let mut stmt = pc.conn.prepare("SELECT title, body FROM notes ORDER BY title").unwrap();
    stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
}

#[test]
fn a_note_image_travels_by_its_sha_and_lands_under_this_pcs_id() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    // B already holds an image, so the same image gets a different id there.
    crate::note_images::save(&b.conn, "image/png", b"\x89PNG only on B", 1).unwrap();
    let on_a = crate::note_images::save(&a.conn, "image/png", b"\x89PNG shared", 1).unwrap();
    a.conn.execute("INSERT INTO notes (title, body, doc, created_at, updated_at) VALUES ('Pic', '', ?1, 1, 1)", [image_doc(on_a)]).unwrap();
    a.push(&server);
    let sent = open_batch(&key(), &a.device, 1, &server.ops.borrow()[0].batch, &server.ops.borrow()[0].body).unwrap();
    let doc = sent.iter().find(|e| e.t == "notes").and_then(|e| e.f.as_ref()?.get("doc")?.as_str().map(str::to_string)).unwrap();
    assert!(doc.contains("noteimg:sha:") && !doc.contains(&format!("noteimg:{on_a}\"")), "no local id leaves A: {doc}");
    b.pull(&server);
    let on_b: i64 = b.one("SELECT id FROM note_images WHERE bytes = CAST(X'89504E47207368617265' AS BLOB) OR sha = (SELECT sha FROM note_images WHERE id = 2)");
    assert_ne!(on_b, on_a);
    assert_eq!(b.one::<String>("SELECT doc FROM notes WHERE title = 'Pic'"), image_doc(on_b));
}

#[test]
fn a_note_waits_for_its_image() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO notes (title, body, created_at, updated_at) VALUES ('Pic', '', 1, 1)", []).unwrap();
    a.push(&server);
    // The note's edit is logged before the image it shows: it goes first in the batch.
    a.conn.execute("UPDATE notes SET body = 'see below'", []).unwrap();
    let id = crate::note_images::save(&a.conn, "image/png", b"\x89PNG late", 1).unwrap();
    a.conn.execute("UPDATE notes SET doc = ?1", [image_doc(id)]).unwrap();
    // B gets them one batch at a time.
    while let Some(out) = prepare_push(&a.conn, &a.device, a.now.get(), None, 1).unwrap() {
        let id = send(&server, &key(), &a.device, &out).unwrap();
        finish_push(&a.conn, &out, id).unwrap();
    }
    let got = b.pull(&server);
    assert_eq!(got.waiting, 0, "the note landed once its image did");
    let on_b: i64 = b.one("SELECT MAX(id) FROM note_images");
    assert_eq!(b.one::<String>("SELECT doc FROM notes"), image_doc(on_b));
}

#[test]
fn a_note_changed_on_both_pcs_keeps_both_versions_once() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    named(&a, "Desk PC");
    named(&b, "Laptop");
    a.conn.execute("INSERT INTO notes (title, body, created_at, updated_at) VALUES ('Plan', 'first', 1, 1)", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    // Both change it before hearing from the other; B's change is the later one.
    a.later(1_000);
    a.conn.execute("UPDATE notes SET body = 'from the desk'", []).unwrap();
    a.push(&server);
    b.later(5_000);
    b.conn.execute("UPDATE notes SET body = 'from the laptop'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    let want = vec![("Plan".to_string(), "from the laptop".to_string()), ("Plan (from Desk PC)".to_string(), "from the desk".to_string())];
    assert_eq!(notes(&a), want);
    assert_eq!(notes(&b), want, "one copy, on both PCs");
}

#[test]
fn edits_one_after_another_make_no_copy() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.conn.execute("INSERT INTO notes (title, body, created_at, updated_at) VALUES ('Plan', 'first', 1, 1)", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    b.later(1_000);
    b.conn.execute("UPDATE notes SET body = 'second'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    a.later(2_000);
    a.conn.execute("UPDATE notes SET body = 'third'", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert_eq!(notes(&a), vec![("Plan".to_string(), "third".to_string())]);
    assert_eq!(notes(&b), notes(&a));
}

#[test]
fn a_journal_day_written_on_both_pcs_keeps_both_under_a_divider() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    named(&a, "Desk PC");
    a.conn.execute("INSERT INTO journal_days (date, body, created_at, updated_at) VALUES ('2026-12-01', 'Morning.', 1, 1)", []).unwrap();
    a.sync(&server);
    b.sync(&server);
    a.later(1_000);
    a.conn.execute("UPDATE journal_days SET body = 'Morning. Desk thoughts.'", []).unwrap();
    a.push(&server);
    b.later(5_000);
    b.conn.execute("UPDATE journal_days SET body = 'Morning. Laptop thoughts.'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    a.sync(&server);
    b.sync(&server);
    let want = "Morning. Laptop thoughts.\n\nFrom Desk PC\n\nMorning. Desk thoughts.";
    assert_eq!(a.one::<String>("SELECT body FROM journal_days"), want);
    assert_eq!(b.one::<String>("SELECT body FROM journal_days"), want);
    let doc: String = b.one("SELECT doc FROM journal_days");
    assert!(doc.contains("horizontalRule") && doc.contains("From Desk PC"), "{doc}");
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM journal_days"), 1);
}

#[test]
fn compaction_waits_for_every_active_pc_and_a_pc_away_catches_up_from_the_copy() {
    let server = Server::new();
    let a = first_pc();
    add_todo(&a, "Before");
    let b = joined(&a);
    add_todo(&b, "From B");
    b.sync(&server);
    b.ack(&server);
    a.sync(&server);
    a.ack(&server);
    add_todo(&a, "Unread by B");
    a.push(&server);
    a.ack(&server);
    *server.copy.borrow_mut() = Some(covers(&a.conn).unwrap());
    server.compact().unwrap();
    // B read A's batch before; it hasn't read the last one, so that one stays.
    assert_eq!(server.ops.borrow().len(), 1);
    assert!(!behind(&server, &b.device).unwrap());

    // B goes away for weeks, with an edit it never sent.
    server.away.borrow_mut().push(b.device.clone());
    add_todo(&b, "Made while away");
    add_todo(&a, "While B was away");
    a.push(&server);
    a.ack(&server);
    let copy_at = covers(&a.conn).unwrap();
    assert!(copy_at.sent > 0, "A's own batches count as covered");
    let scratch = std::env::temp_dir().join(format!("sanctum-live-copy-{}.db", new_batch_id()));
    let plain = crate::snapshot::make(&a.conn, &scratch, None).unwrap();
    *server.copy.borrow_mut() = Some(copy_at);
    server.compact().unwrap();
    assert!(server.ops.borrow().is_empty(), "nobody active still needs them");
    assert!(behind(&server, &b.device).unwrap(), "B missed batches that are gone");

    // B catches up: the copy replaces its data, as a join does, and keeps its own settings.
    let kept = crate::snapshot::kept_settings(&b.conn).unwrap();
    let path = std::env::temp_dir().join(format!("sanctum-live-caught-{}.db", new_batch_id()));
    std::fs::write(&path, plain).unwrap();
    let mut conn = Connection::open(&path).unwrap();
    crate::db::prepare(&mut conn).unwrap();
    crate::snapshot::finish_join(&conn, &kept).unwrap();
    conn.execute("UPDATE sync_control SET enabled = 1", []).unwrap();
    let b = Pc { conn, device: b.device.clone(), now: Cell::new(a.now.get()), sealed: Cell::new(false), file: Some(path) };
    assert_eq!(b.one::<String>("SELECT value FROM settings WHERE key = 'device_id'"), b.device);
    server.caught_up(&b.device).unwrap();
    assert_eq!(b.one::<i64>("SELECT sent FROM sync_control"), 0, "A's batches aren't B's");
    assert!(!behind(&server, &b.device).unwrap());
    assert_eq!(b.titles(), vec!["Before", "From B", "Unread by B", "While B was away"]);

    // It syncs on from there; what it made while away was never sent.
    add_todo(&a, "After");
    a.push(&server);
    b.sync(&server);
    a.sync(&server);
    assert_eq!(b.titles(), vec!["After", "Before", "From B", "Unread by B", "While B was away"]);
    assert_eq!(a.titles(), b.titles());
}

fn pause() {
    // The log's clocks come from the wall clock: edits a few ms apart are ordered.
    std::thread::sleep(std::time::Duration::from_millis(5));
}

#[test]
fn an_edit_made_offline_loses_to_a_newer_one_from_another_pc() {
    // A change keeps the clock it was made at.
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Call");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'Offline on A' WHERE sync_id = ?1", [&id]).unwrap();
    pause();
    b.conn.execute("UPDATE todos SET title = 'Later on B' WHERE sync_id = ?1", [&id]).unwrap();
    b.sync(&server);
    // A comes back online days later: it sends first, then reads.
    a.later(2 * 24 * 3_600_000);
    a.sync(&server);
    b.sync(&server);
    assert_eq!(a.titles(), vec!["Later on B"]);
    assert_eq!(b.titles(), vec!["Later on B"]);
}

#[test]
fn a_journal_day_deleted_on_one_pc_and_edited_later_on_the_other_comes_back_to_both() {
    // The delete left a tombstone on both devices and every later edit was dropped on A.
    let server = Server::new();
    let a = first_pc();
    a.conn.execute("INSERT INTO journal_days (date, body, created_at, updated_at) VALUES ('2026-12-01', 'Morning.', 1, 1)", []).unwrap();
    let b = joined(&a);
    // A empties the day; B, later and before reading that, writes in it.
    a.conn.execute("DELETE FROM journal_days", []).unwrap();
    a.sync(&server);
    pause();
    b.conn.execute("UPDATE journal_days SET body = 'Morning. More.'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    let body = "SELECT COALESCE((SELECT body FROM journal_days), 'none')";
    assert_eq!(a.one::<String>(body), "Morning. More.");
    assert_eq!(b.one::<String>(body), "Morning. More.");
    // And B's next edit reaches A.
    b.conn.execute("UPDATE journal_days SET body = 'Evening.'", []).unwrap();
    b.sync(&server);
    a.sync(&server);
    assert_eq!(a.one::<String>(body), "Evening.");
}

#[test]
fn a_lost_reply_resends_the_same_clock_so_a_later_edit_still_wins() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Call");
    let b = joined(&a);
    a.conn.execute("UPDATE todos SET title = 'From A' WHERE sync_id = ?1", [&id]).unwrap();
    // The server stores A's batch; the reply never comes back.
    let out = prepare_push(&a.conn, &a.device, a.now.get(), None, 500).unwrap().unwrap();
    send(&server, &key(), &a.device, &out).unwrap();
    b.pull(&server);
    pause();
    b.conn.execute("UPDATE todos SET title = 'Then B' WHERE sync_id = ?1", [&id]).unwrap();
    b.sync(&server);
    // A retries the same changes, then reads.
    a.later(5_000);
    a.sync(&server);
    b.sync(&server);
    assert_eq!(a.titles(), vec!["Then B"]);
    assert_eq!(b.titles(), vec!["Then B"]);
}

#[test]
fn a_compaction_while_a_pc_catches_up_keeps_what_the_copy_lacks() {
    // B, away and missed, takes the copy at cursor c; A sends more and compacts
    // before B clears the flag. What came after c must stay for B.
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    a.sync(&server);
    a.ack(&server);
    server.away.borrow_mut().push(b.device.clone());
    server.missed.borrow_mut().push(b.device.clone());
    let copy = covers(&a.conn).unwrap();
    *server.copy.borrow_mut() = Some(copy.clone());
    // B holds its place at the copy before downloading it.
    hold_place(&server, &b.device, copy.cursor).unwrap();
    add_todo(&a, "After the copy");
    a.push(&server);
    a.ack(&server);
    *server.copy.borrow_mut() = Some(covers(&a.conn).unwrap());
    server.compact().unwrap();
    let left = server.pull(copy.cursor, &b.device, 50).unwrap().0;
    assert_eq!(left.len(), 1, "A's batch after the copy is still there for B");
}

#[test]
fn batches_sent_before_a_removal_still_land_after_the_key_moves() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    add_todo(&a, "Before the removal");
    a.push(&server);
    // B picked up epoch 2 before reading A's epoch-1 batch.
    let newer = Stored { user_id: "user-1".into(), epoch: 2, key: [9u8; 32].into() };
    let back_row = crate::keys::seal_back(&newer.key, "user-1", 2, &key().key);
    let back = |e: i64| Ok(if e == 2 { Some(back_row.clone()) } else { None });
    let p = pull_with(&server, &newer, &b.device, 0, 50, &back).unwrap();
    assert_eq!(p.damaged, 0);
    apply(&b.conn, &p.entries, &b.here()).unwrap();
    assert_eq!(b.titles(), vec!["Before the removal"]);
    // Without the key history, the old batch can't be opened.
    assert_eq!(pull_with(&server, &newer, &b.device, 0, 50, &|_| Ok(None)).unwrap().damaged, 1);
}

#[test]
fn a_network_failure_fetching_an_older_key_retries_instead_of_skipping_the_batch() {
    // A failed fetch of the key history read as "damaged", and the cursor moved past.
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    add_todo(&a, "Before the removal");
    a.push(&server);
    let newer = Stored { user_id: "user-1".into(), epoch: 2, key: [9u8; 32].into() };
    let offline = |_: i64| -> Result<Option<Vec<u8>>, String> { Err("Can't reach Sanctum's server.".into()) };
    assert!(pull_with(&server, &newer, &b.device, 0, 50, &offline).is_err(), "the pass stops and retries");
    // The next try, online, still finds the batch.
    let back_row = crate::keys::seal_back(&newer.key, "user-1", 2, &key().key);
    let back = |e: i64| Ok(if e == 2 { Some(back_row.clone()) } else { None });
    let p = pull_with(&server, &newer, &b.device, 0, 50, &back).unwrap();
    assert_eq!((p.damaged, p.entries.is_empty()), (0, false));
}

// --- Category switches --------------------------------------------------

fn set(pc: &Pc, key: &str, value: &str) {
    pc.conn
        .execute("INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value", [key, value])
        .unwrap();
}

/// Sets every switch: the ones named off, the rest on.
fn set_off(pc: &Pc, ids: &[&str]) {
    for c in sync::SWITCHES {
        set(pc, &sync::off_key(*c), if ids.contains(&c.id()) { "1" } else { "0" });
    }
}

#[test]
fn two_pcs_turning_different_switches_off_at_once_both_count() {
    // The switches were one list, so one device's flip overwrote the other's.
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    set(&a, &sync::off_key(Category::Notes), "1");
    set(&b, &sync::off_key(Category::Journal), "1");
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    assert_eq!(sync::off(&a.conn).unwrap(), vec![Category::Notes, Category::Journal]);
    assert_eq!(sync::off(&b.conn).unwrap(), vec![Category::Notes, Category::Journal]);
}

fn title_of(pc: &Pc, id: &str) -> String {
    pc.one(&format!("SELECT title FROM todos WHERE sync_id = '{id}'"))
}

#[test]
fn a_category_off_keeps_each_pcs_edits_apart_and_the_newer_wins_when_its_back_on() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Plan");
    let b = joined(&a);
    // A turns Focus and planning off; the switch itself always syncs.
    set_off(&a, &["focus"]);
    a.sync(&server);
    b.sync(&server);
    assert_eq!(sync::off(&b.conn).unwrap(), vec![Category::Focus, Category::History]);
    // Both edit the same task while it's off: B first, A a minute later.
    b.later(1_000);
    b.conn.execute("UPDATE todos SET title = 'Plan from B' WHERE sync_id = ?1", [&id]).unwrap();
    b.sync(&server);
    a.later(60_000);
    a.conn.execute("UPDATE todos SET title = 'Plan from A' WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    a.sync(&server);
    // Nothing crossed, and neither log is stuck on it.
    assert_eq!(title_of(&a, &id), "Plan from A");
    assert_eq!(title_of(&b, &id), "Plan from B");
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM sync_changes"), 0);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM sync_paused WHERE dir = 'out'"), 1);
    // B turns it back on, later still: the newer edit (A's) wins on both, not the last to switch.
    b.later(120_000);
    set_off(&b, &[]);
    b.sync(&server);
    // A learns the switch on this pass, and sends what it parked on the next (a minute later in
    // the app).
    a.sync(&server);
    a.sync(&server);
    b.sync(&server);
    assert_eq!(title_of(&a, &id), "Plan from A");
    assert_eq!(title_of(&b, &id), "Plan from A");
    assert_eq!(a.one::<i64>("SELECT COUNT(*) FROM sync_paused"), 0);
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM sync_paused"), 0);
}

#[test]
fn a_change_made_while_off_reaches_the_other_pc_once_its_back_on() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    set_off(&a, &["focus"]);
    a.sync(&server);
    b.sync(&server);
    add_todo(&a, "Made while off");
    a.sync(&server);
    b.sync(&server);
    assert!(b.titles().is_empty());
    set_off(&a, &[]);
    a.sync(&server);
    b.sync(&server);
    assert_eq!(b.titles(), vec!["Made while off"]);
}

#[test]
fn safeguards_sync_with_every_switch_off() {
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    let all: Vec<&str> = sync::SWITCHES.iter().map(|c| c.id()).collect();
    set_off(&a, &all);
    a.sync(&server);
    b.sync(&server);
    // The emergency unlock is one a day across every device, whatever is switched off.
    set(&a, "emergency_used_at", "12345");
    set(&a, "theme", "light");
    a.sync(&server);
    b.sync(&server);
    assert_eq!(b.one::<String>("SELECT value FROM settings WHERE key = 'emergency_used_at'"), "12345");
    assert_eq!(b.one::<i64>("SELECT COUNT(*) FROM settings WHERE key = 'theme' AND value = 'light'"), 0);
}

// --- The calendar lease ---------------------------------------------------------------

fn outbox(pc: &Pc) -> Vec<String> {
    let mut stmt = pc.conn.prepare("SELECT kind || ':' || COALESCE(event_id, '') FROM gcal_outbox ORDER BY id").unwrap();
    stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
}

#[test]
fn planner_changes_from_another_pc_queue_for_google_and_links_alone_dont() {
    let server = Server::new();
    let a = first_pc();
    let id = add_todo(&a, "Call");
    let b = joined(&a);
    // B is signed in to Google; A isn't.
    set(&b, "gcal_account", "me@example.com");
    b.sync(&server);
    a.conn.execute("UPDATE todos SET due_time = '09:00' WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert_eq!(outbox(&b), vec!["todo:"]);
    b.conn.execute("DELETE FROM gcal_outbox", []).unwrap();
    // The holder's own link coming back from another device isn't a change to push.
    a.conn.execute("UPDATE todos SET gcal_event_id = 'ev-1', gcal_etag = 'e' WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert!(outbox(&b).is_empty());
    assert_eq!(b.one::<String>(&format!("SELECT gcal_event_id FROM todos WHERE sync_id = '{id}'")), "ev-1", "links sync");
    // Deleted on A: its event goes too.
    a.conn.execute("DELETE FROM todos WHERE sync_id = ?1", [&id]).unwrap();
    a.sync(&server);
    b.sync(&server);
    assert_eq!(outbox(&b), vec!["delete:ev-1"]);
    // A device not signed in to Google queues nothing.
    assert!(outbox(&a).is_empty());
}

#[test]
fn a_todo_made_on_another_pc_queues_for_google_under_its_own_id() {
    // The job took last_insert_rowid after the sync_meta writes moved it.
    let server = Server::new();
    let a = first_pc();
    let b = joined(&a);
    set(&b, "gcal_account", "me@example.com");
    // Rows on B first, so a sync_meta rowid can't match the todo's by chance.
    for t in ["One", "Two", "Three"] {
        add_todo(&b, t);
    }
    b.sync(&server);
    a.sync(&server);
    b.sync(&server);
    b.conn.execute("DELETE FROM gcal_outbox", []).unwrap();
    let sid = add_todo(&a, "Made on A");
    a.conn.execute("UPDATE todos SET due_time = '09:00' WHERE sync_id = ?1", [&sid]).unwrap();
    a.sync(&server);
    b.sync(&server);
    let here: i64 = b.one(&format!("SELECT id FROM todos WHERE sync_id = '{sid}'"));
    let queued: Vec<i64> = {
        let mut stmt = b.conn.prepare("SELECT ref_id FROM gcal_outbox").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect()
    };
    assert_eq!(queued, vec![here]);
}

// --- The database is never held across a network call or a whole page ---

#[test]
fn the_ack_runs_with_the_database_let_go() {
    let mut a = first_pc();
    let db = std::sync::Mutex::new(std::mem::replace(&mut a.conn, Connection::open_in_memory().unwrap()));
    let mut ran = false;
    with_cursor(&db, |c| {
        assert_eq!(c, 0);
        // The ack is a network call: anything else waiting on the database must get it now.
        assert!(db.try_lock().is_ok(), "the database is still held during the ack");
        ran = true;
    });
    assert!(ran);
}

#[test]
fn a_big_page_lands_a_chunk_at_a_time_and_the_cursor_moves_once() {
    let server = Server::new();
    let a = first_pc();
    let mut b = joined(&a);
    for i in 0..7 {
        add_todo(&a, &format!("Chunked {i}"));
    }
    a.push(&server);
    let device = b.device.clone();
    let now = b.now.get();
    let db = std::sync::Mutex::new(std::mem::replace(&mut b.conn, Connection::open_in_memory().unwrap()));
    let here = Here { device: &device, sealed: false, quiet_on: false, now };
    let start = cursor(&db.lock().unwrap()).unwrap();
    let p = pull(&server, &key(), &device, start, 50).unwrap();
    assert!(p.entries.len() >= 7, "one entry per task at least");
    let count = |db: &std::sync::Mutex<Connection>| -> i64 {
        db.lock().unwrap().query_row("SELECT COUNT(*) FROM todos WHERE title LIKE 'Chunked %'", [], |r| r.get(0)).unwrap()
    };

    // The database is replaced after the first chunk: what landed stays, the cursor doesn't move.
    let checks = Cell::new(0);
    let cut = land_page(&db, || {
        checks.set(checks.get() + 1);
        checks.get() < 2
    }, &p.entries, &here, p.cursor, 2)
    .unwrap();
    assert!(cut.is_none());
    assert_eq!(checks.get(), 2, "the database is checked again for each chunk");
    assert_eq!(cursor(&db.lock().unwrap()).unwrap(), start);

    // The page lands again in full: every chunk once, the cursor at the page's end.
    let landed = land_page(&db, || true, &p.entries, &here, p.cursor, 2).unwrap().unwrap();
    assert!(landed.tables.contains("todos"));
    assert_eq!(count(&db), 7, "nothing lands twice");
    assert_eq!(cursor(&db.lock().unwrap()).unwrap(), p.cursor);
}

#[test]
fn an_empty_page_still_moves_the_cursor() {
    let mut a = first_pc();
    let db = std::sync::Mutex::new(std::mem::replace(&mut a.conn, Connection::open_in_memory().unwrap()));
    let device = a.device.clone();
    let here = Here { device: &device, sealed: false, quiet_on: false, now: 1 };
    let landed = land_page(&db, || true, &[], &here, 9, 500).unwrap().unwrap();
    assert!(landed.tables.is_empty());
    assert_eq!(cursor(&db.lock().unwrap()).unwrap(), 9);
}
