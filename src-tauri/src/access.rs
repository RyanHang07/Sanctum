//! Accessibility on a Mac (Mac support, Slice 3, 2026-12-07): whether Sanctum may read window
//! titles and minimize single windows, and the one-time notice when an update took it away
//! (unsigned builds get a new identity, so macOS forgets the switch).
//!
//! Windows needs no permission: status says unsupported and trusted, so nothing shows there.

use crate::db;
use crate::engine::Locked;
use crate::Shared;
use rusqlite::Connection;
use serde::Serialize;
use tauri::State;

/// "1" once Sanctum has had Accessibility on this device (local: settings sync by allowlist).
pub const K_HAD: &str = "mac_access_had";
/// "1" once the lost notice was dismissed for the current loss.
pub const K_LOST_SEEN: &str = "mac_access_lost_seen";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Status {
    /// This OS asks for the permission (a Mac).
    pub supported: bool,
    /// Titles and single-window minimize work.
    pub trusted: bool,
    /// Sanctum had it, now doesn't, and the notice wasn't dismissed.
    pub lost: bool,
}

/// What a check decides from what was remembered and what macOS says now.
#[derive(Debug, PartialEq, Eq)]
pub struct Decision {
    pub lost: bool,
    pub had: bool,
    pub lost_seen: bool,
}

/// Having it marks "had" and clears a dismissed loss, so a later loss shows the notice again.
/// Not having it after having it is a loss, shown until dismissed. Never having it is no loss.
pub fn decide(had: bool, trusted: bool, lost_seen: bool) -> Decision {
    if trusted {
        Decision { lost: false, had: true, lost_seen: false }
    } else {
        Decision { lost: had && !lost_seen, had, lost_seen }
    }
}

fn flag(conn: &Connection, key: &str) -> bool {
    db::get_setting(conn, key).ok().flatten().as_deref() == Some("1")
}

fn put(conn: &Connection, key: &str, on: bool) -> rusqlite::Result<()> {
    if on {
        db::set_setting(conn, key, "1")
    } else {
        conn.execute("DELETE FROM settings WHERE key = ?1", [key]).map(|_| ())
    }
}

/// Reads and records the status. `trusted` is what macOS says now.
pub fn check(conn: &Connection, supported: bool, trusted: bool) -> rusqlite::Result<Status> {
    if !supported {
        return Ok(Status { supported: false, trusted: true, lost: false });
    }
    let (had, seen) = (flag(conn, K_HAD), flag(conn, K_LOST_SEEN));
    let d = decide(had, trusted, seen);
    if d.had != had {
        put(conn, K_HAD, d.had)?;
    }
    if d.lost_seen != seen {
        put(conn, K_LOST_SEEN, d.lost_seen)?;
    }
    Ok(Status { supported: true, trusted, lost: d.lost })
}

/// Whether macOS lets Sanctum use Accessibility now (always true off a Mac).
pub fn trusted_now() -> bool {
    #[cfg(target_os = "macos")]
    return crate::macapps::ax_trusted();
    #[cfg(not(target_os = "macos"))]
    true
}

#[tauri::command(async)]
pub fn accessibility_status(shared: State<Shared>) -> Result<Status, String> {
    let conn = shared.db.locked();
    check(&conn, cfg!(target_os = "macos"), trusted_now()).map_err(|e| e.to_string())
}

/// Puts Sanctum in the Accessibility list (so there's a switch to turn on) and opens that pane.
#[tauri::command(async)]
pub fn accessibility_open() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        crate::macapps::ax_prompt();
        std::process::Command::new("open")
            .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    #[cfg(not(target_os = "macos"))]
    Ok(())
}

/// Hides the lost notice until access comes back and is lost again.
#[tauri::command(async)]
pub fn accessibility_dismiss_lost(shared: State<Shared>) -> Result<(), String> {
    let conn = shared.db.locked();
    put(&conn, K_LOST_SEEN, true).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_combination_decides_once() {
        // Never had it: no notice, nothing remembered.
        assert_eq!(decide(false, false, false), Decision { lost: false, had: false, lost_seen: false });
        // Has it: remembered, any old dismissal cleared.
        assert_eq!(decide(false, true, false), Decision { lost: false, had: true, lost_seen: false });
        assert_eq!(decide(true, true, true), Decision { lost: false, had: true, lost_seen: false });
        // Had it, lost it: the notice, until dismissed.
        assert_eq!(decide(true, false, false), Decision { lost: true, had: true, lost_seen: false });
        assert_eq!(decide(true, false, true), Decision { lost: false, had: true, lost_seen: true });
        // A dismissal left over without "had" changes nothing.
        assert_eq!(decide(false, false, true), Decision { lost: false, had: false, lost_seen: true });
    }

    fn conn() -> Connection {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE settings (key TEXT PRIMARY KEY, value TEXT NOT NULL)").unwrap();
        c
    }

    #[test]
    fn a_loss_after_an_update_shows_once_and_again_after_the_next_loss() {
        let c = conn();
        let st = |trusted| check(&c, true, trusted).unwrap();
        assert!(!st(false).lost, "never had it");
        assert!(st(true).trusted);
        // An update took it away.
        assert!(st(false).lost);
        assert!(st(false).lost, "still shown until dismissed");
        put(&c, K_LOST_SEEN, true).unwrap();
        assert!(!st(false).lost, "dismissed");
        // Turned back on, then lost again: shown again.
        assert!(!st(true).lost);
        assert!(st(false).lost);
    }

    #[test]
    fn windows_never_asks() {
        let c = conn();
        assert_eq!(check(&c, false, false).unwrap(), Status { supported: false, trusted: true, lost: false });
        assert!(db::get_setting(&c, K_HAD).unwrap().is_none());
    }

    #[test]
    fn the_permission_stays_on_this_device() {
        assert!(!crate::sync::SYNCED_SETTINGS.iter().any(|(k, _)| *k == K_HAD || *k == K_LOST_SEEN));
    }
}
