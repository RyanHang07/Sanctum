//! The Google Calendar lease (docs/decisions/2026-12-01-cross-device-sync.md 3.4 and 3.5d).
//!
//! While this device syncs with others, only the one holding the lease writes to Google. Whichever
//! device is awake takes it once the last holder's 5 minutes run out, and the holder renews it every
//! calendar pass. A device without the lease still reads your other calendars for Week. The links
//! sync, and so does which Google account they belong to: a device signed in to a different Google
//! account never takes the lease.

use super::sync::{K_ACCOUNT, K_LEASE_TAKEN, K_LINKS_ACCOUNT};
use crate::db;
use rusqlite::Connection;

/// How long a lease runs; renewed every pass (2 minutes apart), so it lapses only when the
/// holder sleeps, quits or goes offline.
pub const SECONDS: i64 = 300;

#[derive(Clone, Debug, PartialEq)]
pub struct Lease {
    pub device: String,
    /// Changes only when the holder does.
    pub taken_at: String,
}

/// The server's side (sync_server.rs), faked in tests.
pub trait Leases {
    fn take(&self, device: &str, seconds: i64) -> Result<Lease, String>;
    fn release(&self, device: &str) -> Result<(), String>;
}

/// What this device does with Google on this pass.
#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    /// It doesn't sync with other devices: the calendar is its own, as before.
    Alone,
    /// It holds the lease. `fresh` the first pass after taking it: everything is read and pushed
    /// again, since the last holder's place in Google's changes isn't this device's.
    Holder { fresh: bool },
    /// Another device writes; this one only reads your other calendars.
    Reader(Reader),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reader {
    /// Another device holds the lease (its device id).
    Other(String),
    /// This device's Google account isn't the one the links belong to.
    OtherAccount,
    /// The lease couldn't be checked (offline, or the sign-in paused): nothing is written.
    Unchecked(String),
}

fn same_account(a: &str, b: &str) -> bool {
    a.trim().eq_ignore_ascii_case(b.trim())
}

/// This device's Google account differs from the one the links belong to.
pub fn other_account(conn: &Connection) -> bool {
    let mine = db::get_setting(conn, K_ACCOUNT).ok().flatten();
    let links = db::get_setting(conn, K_LINKS_ACCOUNT).ok().flatten().filter(|a| !a.trim().is_empty());
    matches!((mine, links), (Some(m), Some(l)) if !same_account(&m, &l))
}

/// Works out this pass's role. `leases` is None when this device doesn't sync with others, and an
/// error when it does but the server can't be asked. The calendar pass does the same in three
/// steps, so the database isn't locked while the server answers.
#[cfg(test)]
pub fn role(conn: &Connection, leases: Result<Option<&dyn Leases>, String>, device: &str) -> rusqlite::Result<Role> {
    let leases = match leases {
        Ok(None) => return Ok(Role::Alone),
        Ok(Some(l)) => l,
        Err(e) => return Ok(Role::Reader(Reader::Unchecked(e))),
    };
    if other_account(conn) {
        return Ok(Role::Reader(Reader::OtherAccount));
    }
    settle(conn, leases.take(device, SECONDS), device)
}

/// The role once the server has answered: holding it, or another device is.
pub fn settle(conn: &Connection, taken: Result<Lease, String>, device: &str) -> rusqlite::Result<Role> {
    let lease = match taken {
        Ok(l) => l,
        Err(e) => return Ok(Role::Reader(Reader::Unchecked(e))),
    };
    if lease.device != device {
        return Ok(Role::Reader(Reader::Other(lease.device)));
    }
    let fresh = db::get_setting(conn, K_LEASE_TAKEN)?.as_deref() != Some(lease.taken_at.as_str());
    if fresh {
        db::set_setting(conn, K_LEASE_TAKEN, &lease.taken_at)?;
    }
    Ok(Role::Holder { fresh })
}

/// The lease is still this device's, unchanged since the pass that settled it: nothing changed hands
/// in between. Unlike `settle`, it records nothing, so a lease lost and taken back reads as fresh
/// on the next pass, which then starts over.
pub fn still_held(conn: &Connection, taken: Result<Lease, String>, device: &str) -> bool {
    match taken {
        Ok(l) => l.device == device && db::get_setting(conn, K_LEASE_TAKEN).ok().flatten().as_deref() == Some(l.taken_at.as_str()),
        Err(_) => false,
    }
}

impl Role {
    /// This pass writes to Google.
    pub fn writes(&self) -> bool {
        !matches!(self, Role::Reader(_))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct Fake {
        lease: RefCell<Option<(Lease, bool)>>,
        calls: RefCell<usize>,
        down: bool,
    }

    impl Fake {
        fn new() -> Self {
            Fake { lease: RefCell::new(None), calls: RefCell::new(0), down: false }
        }
        /// The holder's lease runs out.
        fn lapse(&self) {
            if let Some((_, live)) = self.lease.borrow_mut().as_mut() {
                *live = false;
            }
        }
    }

    impl Leases for Fake {
        fn take(&self, device: &str, _seconds: i64) -> Result<Lease, String> {
            *self.calls.borrow_mut() += 1;
            if self.down {
                return Err("offline".into());
            }
            let mut l = self.lease.borrow_mut();
            let keep = matches!(&*l, Some((cur, live)) if cur.device == device && *live);
            let other = matches!(&*l, Some((cur, live)) if cur.device != device && *live);
            if !keep && !other {
                let n = *self.calls.borrow();
                *l = Some((Lease { device: device.into(), taken_at: format!("t{n}") }, true));
            }
            Ok(l.as_ref().unwrap().0.clone())
        }
        fn release(&self, _device: &str) -> Result<(), String> {
            self.lapse();
            Ok(())
        }
    }

    fn fresh_db() -> Connection {
        let mut conn = Connection::open_in_memory().unwrap();
        db::prepare(&mut conn).unwrap();
        db::set_setting(&conn, K_ACCOUNT, "Me@Example.com").unwrap();
        conn
    }

    const A: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

    #[test]
    fn a_pc_that_syncs_alone_keeps_its_calendar() {
        assert_eq!(role(&fresh_db(), Ok(None), A).unwrap(), Role::Alone);
    }

    #[test]
    fn one_pc_holds_and_the_other_reads_until_the_lease_lapses() {
        let (a, b) = (fresh_db(), fresh_db());
        let server = Fake::new();
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: true });
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: false });
        assert_eq!(role(&b, Ok(Some(&server)), B).unwrap(), Role::Reader(Reader::Other(A.into())));
        // A sleeps: B takes it and starts over; A, back, reads.
        server.lapse();
        assert_eq!(role(&b, Ok(Some(&server)), B).unwrap(), Role::Holder { fresh: true });
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Reader(Reader::Other(B.into())));
        // A takes it back later: fresh again, since B wrote in between.
        server.lapse();
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: true });
    }

    #[test]
    fn a_long_pass_keeps_writing_only_while_nothing_changed_hands() {
        let (a, b) = (fresh_db(), fresh_db());
        let server = Fake::new();
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: true });
        // Renewed mid-pass: still A's.
        assert!(still_held(&a, server.take(A, SECONDS), A));
        // The lease lapsed mid-pass and B took it: A stops.
        server.lapse();
        assert_eq!(role(&b, Ok(Some(&server)), B).unwrap(), Role::Holder { fresh: true });
        assert!(!still_held(&a, server.take(A, SECONDS), A));
        // Lapsed and taken back by A before B noticed: B may have written, so A stops too, and
        // its next pass starts over.
        server.lapse();
        assert!(!still_held(&a, server.take(A, SECONDS), A));
        assert_eq!(role(&a, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: true });
        // Offline mid-pass: it can't tell, so it stops.
        let down = Fake { down: true, ..Fake::new() };
        assert!(!still_held(&a, down.take(A, SECONDS), A));
    }

    #[test]
    fn a_different_google_account_never_takes_the_lease() {
        let conn = fresh_db();
        let server = Fake::new();
        db::set_setting(&conn, K_LINKS_ACCOUNT, "me@example.com ").unwrap();
        assert_eq!(role(&conn, Ok(Some(&server)), A).unwrap(), Role::Holder { fresh: true });
        db::set_setting(&conn, K_LINKS_ACCOUNT, "someone.else@example.com").unwrap();
        server.lapse();
        let calls = *server.calls.borrow();
        assert_eq!(role(&conn, Ok(Some(&server)), A).unwrap(), Role::Reader(Reader::OtherAccount));
        assert_eq!(*server.calls.borrow(), calls, "it doesn't even ask");
    }

    #[test]
    fn an_unreachable_server_writes_nothing() {
        let conn = fresh_db();
        let server = Fake { down: true, ..Fake::new() };
        assert!(matches!(role(&conn, Ok(Some(&server)), A).unwrap(), Role::Reader(Reader::Unchecked(_))));
        assert!(matches!(role(&conn, Err("Sign in again".into()), A).unwrap(), Role::Reader(Reader::Unchecked(_))));
        assert!(!Role::Reader(Reader::OtherAccount).writes());
        assert!(Role::Alone.writes() && Role::Holder { fresh: false }.writes());
    }
}
