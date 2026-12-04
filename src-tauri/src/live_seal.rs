//! Live seals on your other devices (plan 3.5f, decided 2026-12-03). While this device is sealed
//! it keeps a small note on its own device row, sealed under the vault key like an op: the
//! session's sync id, its profile, when it started, its planned end with idle time added, its
//! focus so far, whether it's idle now, and this device's clock at writing. The other devices
//! read it with the device list they already fetch each pass, and show the seal and count its
//! focus. Show only: nothing here blocks, resumes or ends another device's seal.
//!
//! Skew: the receiver never compares the writer's clock with its own. It takes the time left
//! (`planned_end - writer_now`) and the time since start (`writer_now - started_at`), less how
//! long the note sat on the server by the server's own clock, and counts them from when it read
//! the note. A skewed clock on either device doesn't move the countdown.

use crate::vault::{self, Stored};
use serde::{Deserialize, Serialize};

/// A note not refreshed in this long is ignored: its device went quiet (offline, asleep, closed).
pub const STALE_MS: i64 = 3 * 60_000;
/// The server takes at most 1 KB of ciphertext (20261203140000_sync_live_seals.sql).
pub const MAX_SEALED: usize = 1024;
/// Profile names are cut to this many characters in a note, to stay well under the cap.
const PROFILE_CHARS: usize = 80;
/// The remote seals changed. Payload: Vec<RemoteSeal> (fresh ones only).
pub const EVENT: &str = "sanctum://remote-seals";

/// What a device writes while it's sealed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Note {
    /// The session's sync id: the finished row carries the same one.
    pub sync_id: String,
    pub profile: String,
    /// When it started, by the writer's clock.
    pub started_at: i64,
    /// Its planned end with idle time added, by the writer's clock.
    pub planned_end: i64,
    pub focus_ms: i64,
    /// Idle now: the countdown is paused, and the end moves later with it.
    pub idle: bool,
    /// The writer's clock when it wrote the note.
    pub writer_now: i64,
}

fn context(user_id: &str, device: &str) -> Vec<u8> {
    format!("sanctum live v1|{user_id}|{device}").into_bytes()
}

/// The note, sealed under the vault key and bound to the account and the device that wrote it:
/// the server can't move it to another device's row.
pub fn seal_note(stored: &Stored, device: &str, note: &Note) -> Vec<u8> {
    let mut note = note.clone();
    note.profile = note.profile.chars().take(PROFILE_CHARS).collect();
    loop {
        let sealed = vault::seal(&stored.key, &context(&stored.user_id, device), &serde_json::to_vec(&note).expect("a note serializes"));
        if sealed.len() <= MAX_SEALED || note.profile.is_empty() {
            return sealed;
        }
        // Wide characters: shorter still.
        let n = note.profile.chars().count();
        note.profile = note.profile.chars().take(n / 2).collect();
    }
}

/// Opens another device's note. A note under another key (written before a removal moved the
/// key) doesn't open: its device writes a fresh one within a minute.
pub fn open_note(stored: &Stored, device: &str, sealed: &[u8]) -> Result<Note, String> {
    let plain = vault::open(&stored.key, &context(&stored.user_id, device), sealed)?;
    serde_json::from_slice(&plain).map_err(|_| vault::BROKEN.to_string())
}

/// Another device's seal as this device shows it, every time on this device's clock.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RemoteSeal {
    pub device_id: String,
    pub device_name: String,
    pub sync_id: String,
    pub profile_name: String,
    /// When it started.
    pub started_at: i64,
    /// Time left when this device read the note.
    pub remaining_ms: i64,
    /// Focus so far when this device read the note.
    pub focus_ms: i64,
    pub idle: bool,
    /// When this device read the note.
    pub read_at: i64,
    /// When the note was written.
    pub written_at: i64,
}

impl RemoteSeal {
    /// Time left at `now`. Idle holds it still, as it does on the device itself.
    pub fn left_ms(&self, now: i64) -> i64 {
        if self.idle {
            self.remaining_ms
        } else {
            self.remaining_ms - (now - self.read_at).max(0)
        }
    }

    /// Focus so far at `now`.
    pub fn focus_now(&self, now: i64) -> i64 {
        if self.idle {
            self.focus_ms
        } else {
            self.focus_ms + (now - self.read_at).max(0)
        }
    }

    /// Still shown: refreshed in the last 3 minutes and not past its end.
    pub fn fresh(&self, now: i64) -> bool {
        now - self.written_at <= STALE_MS && self.left_ms(now) > 0
    }
}

/// Reads a note into a seal on this device's clock. `age_ms` is how long it sat on the server,
/// by the server's clock; `local_now` is this device's clock as it read it. None when the note
/// is stale or past its end.
pub fn receive(note: &Note, age_ms: i64, local_now: i64, device_id: &str, device_name: &str) -> Option<RemoteSeal> {
    let age = age_ms.max(0);
    if age > STALE_MS {
        return None;
    }
    let ran = if note.idle { 0 } else { age };
    let remaining = note.planned_end - note.writer_now - ran;
    if remaining <= 0 {
        return None;
    }
    Some(RemoteSeal {
        device_id: device_id.to_string(),
        device_name: device_name.to_string(),
        sync_id: note.sync_id.clone(),
        profile_name: note.profile.clone(),
        started_at: local_now - age - (note.writer_now - note.started_at).max(0),
        remaining_ms: remaining,
        focus_ms: note.focus_ms.max(0) + ran,
        idle: note.idle,
        read_at: local_now,
        written_at: local_now - age,
    })
}

/// The seals still fresh at `now`, ending last first: Home shows the one ending last, "+1" for
/// another.
pub fn fresh(seals: &[RemoteSeal], now: i64) -> Vec<RemoteSeal> {
    let mut out: Vec<RemoteSeal> = seals.iter().filter(|s| s.fresh(now)).cloned().collect();
    out.sort_by_key(|s| std::cmp::Reverse(s.left_ms(now)));
    out
}

/// The live entries Stats sweeps in with the finished sessions.
pub fn stats_entries(seals: &[RemoteSeal], now: i64) -> Vec<crate::stats::RemoteLive> {
    fresh(seals, now)
        .into_iter()
        .map(|s| crate::stats::RemoteLive { sync_id: s.sync_id.clone(), started_at: s.started_at, focus_ms: s.focus_now(now), now })
        .collect()
}

/// This device's note for the running seal.
pub fn note_of(active: &crate::session::Active, sync_id: &str) -> Note {
    let view = active.view();
    Note {
        sync_id: sync_id.to_string(),
        profile: active.profile_name.clone(),
        started_at: active.started_at,
        planned_end: view.ends_at,
        focus_ms: view.elapsed_ms.max(0),
        idle: view.idle,
        writer_now: active.now(),
    }
}

/// The other devices' notes from the device list: removed rows, this device's own, notes that
/// don't open, stale ones and ones past their end are left out. `rows` carry the note and its
/// age by the server's clock.
pub fn read_rows(rows: &[crate::keys::DeviceKeyRow], stored: &Stored, this: &str, local_now: i64) -> Vec<RemoteSeal> {
    rows.iter()
        .filter(|r| !r.revoked && r.id != this)
        .filter_map(|r| {
            let sealed = r.live.as_deref()?;
            let note = open_note(stored, &r.id, sealed).ok()?;
            receive(&note, r.live_age_ms?, local_now, &r.id, &r.name)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keys::DeviceKeyRow;

    const MIN: i64 = 60_000;

    fn key() -> Stored {
        Stored { user_id: "user-1".into(), epoch: 1, key: [7u8; 32].into() }
    }

    fn note(writer_now: i64) -> Note {
        // Started 20 minutes ago by the writer's clock, 40 minutes left, 20 focused.
        Note { sync_id: "s1".into(), profile: "Deep work".into(), started_at: writer_now - 20 * MIN, planned_end: writer_now + 40 * MIN, focus_ms: 20 * MIN, idle: false, writer_now }
    }

    #[test]
    fn a_note_round_trips_sealed_and_opened() {
        let n = note(1_000_000);
        let sealed = seal_note(&key(), "desk", &n);
        assert!(sealed.len() <= MAX_SEALED);
        assert_eq!(open_note(&key(), "desk", &sealed).unwrap(), n);
        // Bound to its device and account, and only under the vault key.
        assert!(open_note(&key(), "laptop", &sealed).is_err());
        assert!(open_note(&Stored { user_id: "user-2".into(), ..key() }, "desk", &sealed).is_err());
        assert!(open_note(&Stored { key: [9u8; 32].into(), ..key() }, "desk", &sealed).is_err());
    }

    #[test]
    fn a_long_profile_name_still_fits() {
        let n = Note { profile: "專注".repeat(500), ..note(0) };
        let sealed = seal_note(&key(), "desk", &n);
        assert!(sealed.len() <= MAX_SEALED);
        let back = open_note(&key(), "desk", &sealed).unwrap();
        assert!(back.profile.chars().count() <= PROFILE_CHARS);
    }

    #[test]
    fn skew_on_either_side_doesnt_move_the_end() {
        let local_now = 50_000_000;
        // The writer's clock is right, two hours fast, or a day slow.
        for writer_now in [local_now, local_now + 120 * MIN, local_now - 24 * 60 * MIN] {
            let s = receive(&note(writer_now), 30_000, local_now, "desk", "Desk").unwrap();
            assert_eq!(s.left_ms(local_now), 40 * MIN - 30_000, "writer at {writer_now}");
            assert_eq!(s.started_at, local_now - 30_000 - 20 * MIN);
            assert_eq!(s.focus_now(local_now), 20 * MIN + 30_000);
            // Counted from when it was read: five minutes on, five minutes less.
            assert_eq!(s.left_ms(local_now + 5 * MIN), 35 * MIN - 30_000);
        }
        // This device's own clock off by an hour reads the same countdown.
        let a = receive(&note(7), 0, local_now, "desk", "Desk").unwrap();
        let b = receive(&note(7), 0, local_now + 60 * MIN, "desk", "Desk").unwrap();
        assert_eq!(a.left_ms(local_now + MIN), b.left_ms(local_now + 61 * MIN));
    }

    #[test]
    fn idle_holds_the_countdown_and_the_focus() {
        let n = Note { idle: true, ..note(0) };
        let s = receive(&n, 60_000, 1_000, "desk", "Desk").unwrap();
        assert_eq!(s.left_ms(1_000), 40 * MIN);
        assert_eq!(s.left_ms(1_000 + 2 * MIN), 40 * MIN);
        assert_eq!(s.focus_now(1_000 + 2 * MIN), 20 * MIN);
    }

    #[test]
    fn a_stale_or_past_end_note_is_ignored() {
        assert!(receive(&note(0), STALE_MS + 1, 0, "desk", "Desk").is_none(), "not refreshed in 3 minutes");
        assert!(receive(&note(0), STALE_MS, 0, "desk", "Desk").is_some());
        let ended = Note { planned_end: 0, ..note(0) };
        assert!(receive(&ended, 0, 0, "desk", "Desk").is_none(), "past its end");
        let ending = Note { planned_end: 30_000, ..note(0) };
        assert!(receive(&ending, 30_000, 0, "desk", "Desk").is_none(), "its end passed while it sat on the server");
        // One that was fresh goes stale, or ends, as this device's clock moves on.
        let s = receive(&note(0), 0, 0, "desk", "Desk").unwrap();
        assert!(s.fresh(STALE_MS));
        assert!(!s.fresh(STALE_MS + 1));
        let short = receive(&Note { planned_end: MIN, ..note(0) }, 0, 0, "desk", "Desk").unwrap();
        assert!(!short.fresh(MIN));
        assert!(fresh(&[short], MIN).is_empty());
    }

    #[test]
    fn two_seals_list_the_one_ending_last_first() {
        let a = receive(&note(0), 0, 0, "desk", "Desk").unwrap();
        let b = receive(&Note { planned_end: 90 * MIN, ..note(0) }, 0, 0, "tablet", "Tablet").unwrap();
        let list = fresh(&[a, b], 0);
        assert_eq!(list.iter().map(|s| s.device_name.as_str()).collect::<Vec<_>>(), vec!["Tablet", "Desk"]);
    }

    #[test]
    fn rows_skip_this_device_removed_ones_and_notes_that_dont_open() {
        let k = key();
        let row = |id: &str, name: &str, live: Option<Vec<u8>>, revoked: bool| DeviceKeyRow { id: id.into(), name: name.into(), live, live_age_ms: Some(1_000), revoked, ..Default::default() };
        let rows = vec![
            row("me", "This", Some(seal_note(&k, "me", &note(0))), false),
            row("desk", "Desk", Some(seal_note(&k, "desk", &note(0))), false),
            row("gone", "Gone", Some(seal_note(&k, "gone", &note(0))), true),
            row("moved", "Moved", Some(seal_note(&k, "desk", &note(0))), false),
            row("quiet", "Quiet", None, false),
        ];
        let got = read_rows(&rows, &k, "me", 0);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0].device_id.as_str(), got[0].device_name.as_str(), got[0].profile_name.as_str()), ("desk", "Desk", "Deep work"));
    }

    #[test]
    fn it_reads_as_the_frontend_expects() {
        let s = receive(&note(0), 0, 10, "desk", "Desk").unwrap();
        let v = serde_json::to_value(s).unwrap();
        for k in ["deviceId", "deviceName", "syncId", "profileName", "startedAt", "remainingMs", "focusMs", "idle", "readAt", "writtenAt"] {
            assert!(v.get(k).is_some(), "{k}");
        }
    }
}
