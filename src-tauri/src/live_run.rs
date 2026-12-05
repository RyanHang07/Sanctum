//! The sync loop: a `sanctum-sync` thread that sends this device's changes and applies
//! the others'. It checks for local edits every few seconds, and sends and receives every minute,
//! when the main window gains focus, and when a seal ends. Network calls never hold the database
//! lock. Hidden in release builds until phase 3 ships, like the rest of sync.

use crate::cmd::Text;
use crate::engine::Locked;
use crate::live::{self, Here, Ops};
use crate::live_seal::{self, RemoteSeal};
use crate::sync_server::Supabase;
use crate::{db, vault, Shared};
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// How often a local edit is looked for: it goes out within this.
const TICK: Duration = Duration::from_secs(5);
/// Changes from the other devices, at least this often (decided 2026-12-01).
const POLL: Duration = Duration::from_secs(60);
const FOCUS_GAP: Duration = Duration::from_secs(30);
const BATCH: usize = 500;
/// Batches sent or read in one pass, so one pass can't run forever.
const PASSES: usize = 20;
/// Changes landed per database hold when a pull brings many (race review 2026-12-04).
const APPLY_CHUNK: usize = 500;
pub const EVENT: &str = "sanctum://synced";
pub const STATUS_EVENT: &str = "sanctum://sync-status";

pub const CATCH_UP: &str = "This device was away too long to catch up change by change. It takes your synced data from your other devices; what changed here while it was away stays in a backup.";
pub const PAUSED_SIGN_IN: &str = "Sync is paused. Sign in again to pick up where you left off.";
pub const OTHER_ACCOUNT: &str = "This device syncs with another account. Sign in with that one, or turn sync off here.";
pub const REMOVED: &str = "This device was removed from sync on another device. Its data stays here. To sync again, join with a code.";
pub const CUT_OFF: &str = "Your other devices changed the sync key while this one was away. Its data stays here. To sync again, join with a code.";
/// Part of the server's refusal to add a device without a code (sync_devices_lock).
const NEEDS_CODE: &str = "Join with a code from it.";

/// What Setup shows about sync on this device (decided 2026-12-02).
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub last_synced_at: Option<i64>,
    /// Changes from other devices waiting for this device's seal or quiet window.
    pub held: usize,
    /// Sync can't run until you do something (sign in again): the sidebar shows a dot.
    pub needs_you: Option<String>,
    /// A passing problem (offline); the next pass tries again.
    pub error: Option<String>,
    /// Away past compaction: nothing syncs until this device takes the recovery copy (sync_catch_up).
    pub catch_up: bool,
    /// Batches from other devices this one couldn't open and skipped, since the app started.
    pub skipped: usize,
}

/// What this device's live note on the server says, as far as it knows (live_seal.rs).
#[derive(Clone, Debug, PartialEq)]
enum Written {
    /// Not known since the app started: a note left by a crash is cleared on the first pass.
    Unknown,
    Clear,
    /// The note for this session (its sync id).
    Note(String),
}

/// What a pass does with this device's live note.
#[derive(Debug, PartialEq)]
enum NoteStep {
    Keep,
    Write,
    Clear,
}

/// Writes the note at a seal's start (`dirty`), on every full pass while it runs, and when idle
/// starts or ends (`dirty`); clears it once nothing is sealed (or History is off).
fn note_step(written: &Written, want: Option<&str>, full: bool, dirty: bool) -> NoteStep {
    match want {
        Some(id) if full || dirty || *written != Written::Note(id.to_string()) => NoteStep::Write,
        Some(_) => NoteStep::Keep,
        None if *written != Written::Clear => NoteStep::Clear,
        None => NoteStep::Keep,
    }
}

pub struct State {
    wake: Mutex<bool>,
    cv: Condvar,
    status: Mutex<Status>,
    /// Other devices' seals from the last device list read.
    remote: Mutex<Vec<RemoteSeal>>,
    written: Mutex<Written>,
    /// The seal started, or idle started or ended: the note is written on the next tick.
    seal_dirty: AtomicBool,
    /// When the last full pass started, for spacing out focus wakes.
    full_at: Mutex<Option<Instant>>,
}

impl Default for State {
    fn default() -> Self {
        State {
            wake: Mutex::new(false),
            cv: Condvar::new(),
            status: Mutex::new(Status::default()),
            remote: Mutex::new(Vec::new()),
            written: Mutex::new(Written::Unknown),
            seal_dirty: AtomicBool::new(false),
            full_at: Mutex::new(None),
        }
    }
}

impl State {
    /// A full pass as soon as the thread is free.
    pub fn wake(&self) {
        *self.wake.locked() = true;
        self.cv.notify_all();
    }

    /// Waits one tick; true when woken for a full pass.
    fn sleep(&self) -> bool {
        let guard = self.wake.locked();
        let (mut woken, _) = self.cv.wait_timeout_while(guard, TICK, |w| !*w).unwrap();
        std::mem::replace(&mut *woken, false)
    }

    pub fn status(&self) -> Status {
        self.status.locked().clone()
    }

    /// Other devices' seals as last read, stale ones included: callers keep the fresh ones.
    pub fn remote_seals(&self) -> Vec<RemoteSeal> {
        self.remote.locked().clone()
    }
}

/// This device's seal started, or idle started or ended: its live note goes out within a tick.
pub fn seal_changed(app: &AppHandle) {
    if let Some(s) = app.try_state::<State>() {
        s.seal_dirty.store(true, Ordering::SeqCst);
    }
}

/// The window gained focus: a full pass, unless one started in the last `FOCUS_GAP`. Switching
/// in and out of the window started a full pass (6 or more requests) every time (race review
/// 2026-12-04); the minute's poll still runs.
pub fn wake_on_focus(app: &AppHandle) {
    if let Some(s) = app.try_state::<State>() {
        if focus_wakes(*s.full_at.locked()) {
            s.wake();
        }
    }
}

/// Whether a focus wake starts a full pass: not within `FOCUS_GAP` of the last one.
fn focus_wakes(last_full: Option<Instant>) -> bool {
    last_full.map_or(true, |t| t.elapsed() >= FOCUS_GAP)
}

/// Whether the loop waits longer before the next pass: after a failure, and while the user's
/// needed (sign in, join with a code, catch up), which no retry can fix.
fn backs_off(s: &Status) -> bool {
    s.error.is_some() || s.needs_you.is_some()
}

/// Asks for a pass now: a seal ended, sync was turned on, the user signed in or joined.
pub fn wake(app: &AppHandle) {
    if let Some(s) = app.try_state::<State>() {
        s.wake();
    }
}

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("sanctum-sync".into())
        .spawn(move || {
            let mut last_full: Option<Instant> = None;
            let mut woken = true;
            // After a pass that failed (offline, the server down), the next waits longer each
            // time, up to 5 minutes; a wake or a pass that works starts over.
            let mut fails = 0u32;
            let mut failed_at: Option<Instant> = None;
            loop {
                if woken {
                    fails = 0;
                }
                let waiting = failed_at.is_some_and(|t| fails > 0 && t.elapsed() < backoff(fails));
                let full = woken || last_full.map_or(true, |t| t.elapsed() >= POLL);
                let note_due = app.state::<State>().seal_dirty.load(Ordering::SeqCst);
                if !waiting && (full || note_due || pending(&app)) {
                    // Only a full pass that got through the catch-up check counts: until one
                    // does, every pass is full, so a device away too long never sends first.
                    let mut checked = false;
                    if full {
                        *app.state::<State>().full_at.locked() = Some(Instant::now());
                    }
                    crate::engine::guarded("sanctum-sync", || checked = pass(&app, full));
                    if checked {
                        last_full = Some(Instant::now());
                    }
                    // Waiting on the user (sign in, join with a code, catch up) backs off like a
                    // failure: each 5 s tick was a full pass, ~50k requests a day (race review
                    // 2026-12-04). Signing in or joining wakes it at once.
                    if backs_off(&app.state::<State>().status()) {
                        fails = fails.saturating_add(1);
                        failed_at = Some(Instant::now());
                    } else {
                        fails = 0;
                    }
                }
                woken = app.state::<State>().sleep();
            }
        })
        .expect("spawn sync thread");
}

/// How long to wait after `fails` failed passes in a row: 5 s, 10 s, 20 s ... at most 5 minutes.
fn backoff(fails: u32) -> Duration {
    TICK.saturating_mul(1 << fails.saturating_sub(1).min(6)).min(Duration::from_secs(300))
}

/// Something changed here since the last batch went.
fn pending(app: &AppHandle) -> bool {
    let shared = app.state::<Shared>();
    let conn = shared.db.locked();
    conn.query_row("SELECT EXISTS (SELECT 1 FROM sync_changes)", [], |r| r.get(0)).unwrap_or(false)
}

fn set_status(app: &AppHandle, f: impl FnOnce(&mut Status)) {
    let state = app.state::<State>();
    let next = {
        let mut s = state.status.locked();
        let before = s.clone();
        f(&mut s);
        (*s != before).then(|| s.clone())
    };
    if let Some(s) = next {
        let _ = app.emit(STATUS_EVENT, s);
    }
}

/// The sign-in is gone ("Sign in first.", "Your sign-in expired. Sign in again."), not just
/// out of reach.
fn signed_out(e: &str) -> bool {
    e.contains("Sign in")
}

/// Why sync can't run right now, from the sign-in error. A lost sign-in pauses it and keeps the
/// vault key, so signing in again resumes with no new code (decided 2026-12-02).
fn connect(app: &AppHandle) -> Result<Option<(Supabase, vault::Stored)>, String> {
    let shared = app.state::<Shared>();
    let Some(owner) = vault::owner() else { return Ok(None) };
    // This device syncs: changes are recorded from here on, signed in or not, so nothing made
    // offline or while paused is missed.
    {
        let conn = shared.db.locked();
        let _ = conn.execute("UPDATE sync_control SET enabled = 1 WHERE id = 1 AND enabled = 0", []);
    }
    let server = match Supabase::connect(&shared.cloud) {
        Ok(s) => s,
        Err(_) if !crate::cloud::configured() => return Ok(None),
        Err(e) if signed_out(&e) => return Err(PAUSED_SIGN_IN.into()),
        Err(e) => return Err(e),
    };
    if Ops::user_id(&server) != owner {
        return Err(OTHER_ACCOUNT.into());
    }
    Ok(vault::load(&owner).map(|stored| (server, stored)))
}

/// The account's server while this device syncs with others, for the calendar lease (gcal/lease.rs).
/// None when it doesn't sync; an error when it does but can't reach the server as itself.
pub(crate) fn lease_server(app: &AppHandle) -> Result<Option<Supabase>, String> {
    connect(app).map(|c| c.map(|(server, _)| server))
}

/// One pass: send what changed here; on a full pass, also read the others' changes and land any
/// held ones this device's state now allows.
/// True when a full pass got through the catch-up check.
fn pass(app: &AppHandle, full: bool) -> bool {
    // Edits made while away past compaction never go: this device takes the recovery copy first.
    if app.state::<State>().status().catch_up {
        return false;
    }
    let (server, stored) = match connect(app) {
        Ok(Some(c)) => c,
        // Not syncing (any more): nothing from before stays on show.
        Ok(None) => {
            set_status(app, |s| *s = Status::default());
            set_remote(app, Vec::new());
            return false;
        }
        Err(e) => {
            let needs_you = e == PAUSED_SIGN_IN || e == OTHER_ACCOUNT;
            set_status(app, |s| {
                if needs_you {
                    s.needs_you = Some(e);
                    s.error = None;
                } else {
                    s.error = Some(e);
                }
            });
            return false;
        }
    };
    let shared = app.state::<Shared>();
    let (device, generation) = {
        let conn = shared.db.locked();
        (db::get_setting(&conn, crate::sync::K_DEVICE).ok().flatten().unwrap_or_default(), shared.db_generation.current())
    };
    // The key comes first: a device that was away while another was removed needs the new key to
    // open the recovery copy, and a removed one is told so instead of to catch up.
    let stored = if full {
        match keep_key(app, &server, &stored, &device) {
            Ok(s) => s,
            Err(Stop::NeedsYou(e)) => {
                set_status(app, |s| {
                    s.needs_you = Some(e);
                    s.error = None;
                });
                return false;
            }
            Err(Stop::Error(e)) => {
                fail(app, e, false);
                return false;
            }
        }
    } else {
        stored
    };
    if full {
        match live::behind(&server, &device) {
            Ok(true) => {
                set_status(app, |s| {
                    s.catch_up = true;
                    s.needs_you = Some(CATCH_UP.into());
                    s.error = None;
                });
                return false;
            }
            Ok(false) => {}
            Err(e) => {
                fail(app, e, false);
                return false;
            }
        }
    }
    // The live note first: a seal that just ended is cleared before its finished session goes.
    live_note(app, &server, &stored, &device, full);
    let result = push(app, &server, &stored, &device, generation).and_then(|_| if full { pull(app, &server, &stored, &device, generation) } else { Ok(()) });
    match result {
        Ok(()) => set_status(app, |s| {
            s.needs_you = None;
            s.error = None;
            if full {
                s.last_synced_at = Some(crate::session::now_ms());
            }
        }),
        Err(e) => fail(app, e, true),
    }
    full
}

/// The server refused a write on its access rules, not for being out of reach.
fn policy_refused(e: &str) -> bool {
    e == crate::cloud::REFUSED
}

/// Shows why a pass stopped. A refusal on the access rules may mean the sign-in itself ended (a
/// password reset on another device): the sign-in is asked about again, and if it's gone sync
/// pauses for it instead of showing the server's refusal.
fn fail(app: &AppHandle, e: String, clear_needs_you: bool) {
    let gone = policy_refused(&e)
        && matches!(crate::cloud::recheck_session(&app.state::<Shared>().cloud), Err(x) if signed_out(&x));
    set_status(app, |s| {
        if gone {
            s.needs_you = Some(PAUSED_SIGN_IN.into());
            s.error = None;
        } else {
            if clear_needs_you {
                s.needs_you = None;
            }
            s.error = Some(e);
        }
    });
    if gone {
        crate::cloud::emit(app);
    }
}

pub(crate) enum Stop {
    NeedsYou(String),
    Error(String),
}

/// Picks up a key another device moved to when it removed one, and notices this device's own removal
/// (keys.rs). Publishes this device's public key under the current key, so the next removal can hand
/// it the new one.
/// [`keep_key`] for a command: the current key, or why there isn't one.
pub(crate) fn current_key(app: &AppHandle, server: &Supabase, stored: &vault::Stored, device: &str) -> Result<vault::Stored, String> {
    keep_key(app, server, stored, device).map_err(|e| match e {
        Stop::NeedsYou(e) | Stop::Error(e) => e,
    })
}

fn keep_key(app: &AppHandle, server: &Supabase, stored: &vault::Stored, device: &str) -> Result<vault::Stored, Stop> {
    use crate::keys::{self, Keys, Standing};
    let secret = vault::device_secret().map_err(Stop::Error)?;
    let mut c = keys::check(server, stored, device, &secret).map_err(Stop::Error)?;
    let rows = std::mem::take(&mut c.rows);
    let now = match c.standing {
        Standing::Current => stored.clone(),
        Standing::Moved(s) => {
            vault::save(&s).map_err(Stop::Error)?;
            s
        }
        Standing::Removed => {
            left(app);
            // Removal ended this device's sign-in on the server, but the access token still
            // verifies for up to an hour: ask now, so My Account stops saying "Signed in".
            let _ = crate::cloud::recheck_session(&app.state::<Shared>().cloud);
            crate::cloud::emit(app);
            return Err(Stop::NeedsYou(REMOVED.into()));
        }
        Standing::CutOff => {
            left(app);
            return Err(Stop::NeedsYou(CUT_OFF.into()));
        }
    };
    if c.missing {
        let (_, name) = crate::devices::this_pc(&app.state::<Shared>().db.locked());
        if let Err(e) = server.register_device(device, &name) {
            // The server adds a device only with a code from another device that is signed
            // in, or once none is (20261203120000_sync_device_bound.sql): that needs the user.
            if e.contains(NEEDS_CODE) {
                return Err(Stop::NeedsYou(e));
            }
            eprintln!("sync: couldn't add this device: {e}");
        }
    }
    if c.publish {
        if let Err(e) = server.publish_key(device, &keys::sealed_public(&now, device, &secret), now.epoch) {
            eprintln!("sync: couldn't publish this device's key: {e}");
        }
    }
    remember_seals(app, &rows, &now, device);
    Ok(now)
}

// --- Live seals on the other devices ---------------------------------------------

/// History and stats syncs: live notes are written and read only then.
fn history_on(conn: &rusqlite::Connection) -> bool {
    crate::sync::off(conn).is_ok_and(|off| !off.contains(&crate::sync::Category::History))
}

/// This device's note for its running seal, or None when nothing is sealed or History is off.
fn wanted_note(app: &AppHandle) -> Option<live_seal::Note> {
    let shared = app.state::<Shared>();
    // The seal's lock before the database's, the order the engine uses.
    let guard = shared.engine.active_mut();
    let active = guard.as_ref()?;
    let conn = shared.db.locked();
    if !history_on(&conn) {
        return None;
    }
    let sync_id: String = conn.query_row("SELECT sync_id FROM sessions WHERE id = ?1", [active.id], |r| r.get(0)).ok()?;
    Some(live_seal::note_of(active, &sync_id))
}

/// Writes, refreshes or clears this device's live note. A failure is only logged: the note goes
/// stale on the other devices, and the next full pass tries again.
fn live_note(app: &AppHandle, server: &Supabase, stored: &vault::Stored, device: &str, full: bool) {
    let state = app.state::<State>();
    let dirty = state.seal_dirty.swap(false, Ordering::SeqCst);
    let want = wanted_note(app);
    let written = state.written.locked().clone();
    let (sent, next) = match (note_step(&written, want.as_ref().map(|n| n.sync_id.as_str()), full, dirty), want) {
        (NoteStep::Write, Some(note)) => (server.live_set(device, Some(&live_seal::seal_note(stored, device, &note))), Written::Note(note.sync_id)),
        (NoteStep::Clear, _) => (server.live_set(device, None), Written::Clear),
        _ => return,
    };
    match sent {
        Ok(()) => *state.written.locked() = next,
        Err(e) => eprintln!("sync: couldn't update this device's live seal: {e}"),
    }
}

/// Keeps the other devices' seals from the device list just read, and tells the windows.
fn remember_seals(app: &AppHandle, rows: &[crate::keys::DeviceKeyRow], stored: &vault::Stored, device: &str) {
    let now = crate::session::now_ms();
    let shared = app.state::<Shared>();
    let seals = {
        let conn = shared.db.locked();
        if history_on(&conn) {
            live_seal::read_rows(rows, stored, device, now)
                .into_iter()
                // Its finished session is already here: it's counted from that row.
                .filter(|s| !conn.query_row("SELECT EXISTS (SELECT 1 FROM sessions WHERE sync_id = ?1 AND ended_at IS NOT NULL)", [&s.sync_id], |r| r.get(0)).unwrap_or(false))
                .collect()
        } else {
            Vec::new()
        }
    };
    set_remote(app, seals);
}

fn set_remote(app: &AppHandle, seals: Vec<RemoteSeal>) {
    let state = app.state::<State>();
    let changed = {
        let mut remote = state.remote.locked();
        let changed = *remote != seals;
        *remote = seals;
        changed
    };
    if changed {
        let _ = app.emit(live_seal::EVENT, live_seal::fresh(&state.remote_seals(), crate::session::now_ms()));
    }
}

/// This device no longer syncs: it forgets the vault key and stops recording, and keeps its data. Its
/// own key pair stays, for joining again with a code. Signing out, deleting the account and
/// being removed all end here. Google is signed out first, while the account can still release
/// the calendar lease: a device that left would otherwise write to the shared calendar
/// unchecked, and its Clean up would take the other devices' events as leftovers.
pub(crate) fn left(app: &AppHandle) {
    let shared = app.state::<Shared>();
    // This device's live note goes first, while the sign-in still works. A removed
    // device's was cleared by sync_remove.
    let wrote = matches!(*app.state::<State>().written.locked(), Written::Note(_));
    if wrote && vault::owner().is_some() {
        let device = db::get_setting(&shared.db.locked(), crate::sync::K_DEVICE).ok().flatten().unwrap_or_default();
        if let Ok(server) = Supabase::connect(&shared.cloud) {
            let _ = server.live_set(&device, None);
        }
    }
    *app.state::<State>().written.locked() = Written::Unknown;
    set_remote(app, Vec::new());
    let google = crate::gcal::sync::connected(&shared.db.locked());
    if google && vault::owner().is_some() {
        let _ = crate::gcal::sign_out(app);
    }
    vault::forget();
    {
        let conn = shared.db.locked();
        let _ = conn.execute("UPDATE sync_control SET enabled = 0 WHERE id = 1", []);
        let _ = conn.execute("DELETE FROM sync_changes", []);
        let _ = conn.execute("DELETE FROM sync_paused", []);
    }
    set_status(app, |s| *s = Status::default());
}

/// The database was swapped (Restore, Start over, a join) while a batch was out: that batch
/// belongs to the old one, so nothing more lands from this pass.
const REPLACED: &str = "Your data changed while syncing; the next pass picks it up.";

fn push(app: &AppHandle, server: &Supabase, stored: &vault::Stored, device: &str, generation: u64) -> Result<(), String> {
    let shared = app.state::<Shared>();
    for _ in 0..PASSES {
        let out = {
            // The tracker's lock is let go before the database's, the order the tracker uses.
            let open = shared.activity.tracker.locked().open_row();
            let conn = shared.db.locked();
            if shared.db_generation.current() != generation {
                return Err(REPLACED.into());
            }
            live::prepare_push(&conn, device, crate::session::now_ms(), open, BATCH).text()?
        };
        let Some(out) = out else { return Ok(()) };
        let id = live::send(server, stored, device, &out)?;
        let conn = shared.db.locked();
        if shared.db_generation.current() != generation {
            return Err(REPLACED.into());
        }
        live::finish_push(&conn, &out, id).text()?;
    }
    Ok(())
}

fn here_now(app: &AppHandle) -> (bool, bool, i64) {
    let shared = app.state::<Shared>();
    let sealed = shared.sealed() || shared.engine.is_active();
    (sealed, shared.engine.quiet_until().is_some(), crate::session::now_ms())
}

fn pull(app: &AppHandle, server: &Supabase, stored: &vault::Stored, device: &str, generation: u64) -> Result<(), String> {
    let shared = app.state::<Shared>();
    let mut landed = std::collections::BTreeSet::new();
    let mut held = 0;
    for _ in 0..PASSES {
        let cursor = live::cursor(&shared.db.locked()).text()?;
        let back = |e: i64| crate::keys::Keys::key_row(server, e, crate::keys::BACK);
        let p = live::pull_with(server, stored, device, cursor, 200, &back)?;
        if p.damaged > 0 {
            eprintln!("sync: {} batches couldn't be opened and were skipped", p.damaged);
            set_status(app, |s| s.skipped += p.damaged);
        }
        let (sealed, quiet_on, now) = here_now(app);
        let here = Here { device, sealed, quiet_on, now };
        let current = || shared.db_generation.current() == generation;
        let Some(a) = live::land_page(&shared.db, current, &p.entries, &here, p.cursor, APPLY_CHUNK).text()? else {
            return Err(REPLACED.into());
        };
        if a.skipped > 0 {
            eprintln!("sync: {} changes this PC couldn't take were skipped", a.skipped);
        }
        landed.extend(a.tables);
        if !p.more {
            break;
        }
    }
    // Held changes this device can take now (a seal or quiet window ended since they arrived).
    {
        let (sealed, quiet_on, now) = here_now(app);
        let conn = shared.db.locked();
        if shared.db_generation.current() == generation {
            let here = Here { device, sealed, quiet_on, now };
            if let Ok(a) = live::release_held(&conn, &here) {
                landed.extend(a.tables);
            }
            held = conn.query_row("SELECT COUNT(*) FROM sync_held", [], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize;
        }
    }
    // Every full pass says how far this device has read, and that it's still here: compaction only
    // waits for devices seen in the last 30 days. Never with the database held (`with_cursor`).
    live::with_cursor(&shared.db, |c| {
        let _ = server.ack(device, c);
    });
    set_status(app, |s| s.held = held);
    if !landed.is_empty() {
        tell_windows(app, landed);
    }
    Ok(())
}

/// Tells the windows what changed, so each reloads only what it shows. Some changes also need
/// the backend to pick them up (the quiet schedule, pause mode, the theme).
fn tell_windows(app: &AppHandle, tables: std::collections::BTreeSet<String>) {
    if tables.contains("settings") {
        crate::engine::load_quiet(app);
        crate::engine::load_pause(app);
    }
    if tables.iter().any(|t| matches!(t.as_str(), "distractions" | "distraction_allows" | "profiles" | "profile_rules")) {
        app.state::<Shared>().engine.distractions_changed();
        crate::browser::push_rules(app);
    }
    if tables.iter().any(|t| matches!(t.as_str(), "todos" | "daily_goals" | "daily_goal_checks")) {
        let _ = app.emit(crate::gcal::PLANNER_EVENT, ());
        // Queued for Google as they landed: the lease holder pushes them now.
        app.state::<Shared>().gcal.wake();
    }
    let _ = app.emit(EVENT, tables.into_iter().collect::<Vec<_>>());
}

/// The recovery copy is in: sync picks up from it.
pub fn caught_up(app: &AppHandle) {
    set_status(app, |s| {
        s.catch_up = false;
        s.needs_you = None;
    });
    wake(app);
}

#[tauri::command]
pub fn sync_status(app: AppHandle) -> Status {
    app.state::<State>().status()
}

/// Other devices' seals still running, ending last first.
#[tauri::command]
pub fn sync_remote_seals(app: AppHandle) -> Vec<RemoteSeal> {
    live_seal::fresh(&app.state::<State>().remote_seals(), crate::session::now_ms())
}

/// Focused minutes since `since` with every running seal counted live, this device's and the
/// others', overlap once: Home's ruler and total while another device is sealed.
#[tauri::command(async)]
pub fn focus_minutes_live(app: AppHandle, since: i64) -> Result<i64, String> {
    let shared = app.state::<Shared>();
    let now = crate::session::now_ms();
    let live = shared.engine.view().map(|v| crate::stats::Live { started_at: v.started_at, focus_ms: v.elapsed_ms.max(0), now });
    let remote = live_seal::stats_entries(&app.state::<State>().remote_seals(), now);
    let conn = shared.db.locked();
    crate::stats::focus_ms_since_live(&conn, since, live, &remote).map(|ms| ms / 60_000).text()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn waiting_on_the_user_backs_off_like_a_failure() {
        // Each 5 s tick was a full pass while sync needed a code: ~50k requests a day.
        assert!(!backs_off(&Status::default()));
        assert!(backs_off(&Status { needs_you: Some(NEEDS_CODE.into()), ..Status::default() }));
        assert!(backs_off(&Status { needs_you: Some(PAUSED_SIGN_IN.into()), ..Status::default() }));
        assert!(backs_off(&Status { error: Some("Can't reach Sanctum's server.".into()), ..Status::default() }));
    }

    #[test]
    fn focus_wakes_are_spaced_out() {
        assert!(focus_wakes(None), "the first focus syncs");
        assert!(!focus_wakes(Some(Instant::now())), "switching back right after doesn't");
        assert!(focus_wakes(Instant::now().checked_sub(FOCUS_GAP + Duration::from_secs(1))));
    }

    #[test]
    fn a_wake_is_kept_until_the_thread_sleeps() {
        let s = State::default();
        s.wake();
        let t = Instant::now();
        assert!(s.sleep(), "woken for a full pass");
        assert!(t.elapsed() < TICK, "without waiting out the tick");
    }

    #[test]
    fn a_refusal_on_the_access_rules_asks_about_the_sign_in() {
        // What a write gets when a reset elsewhere ended this sign-in but its token still verifies.
        assert!(policy_refused(crate::cloud::REFUSED));
        assert!(!policy_refused("Can't reach Sanctum's server."));
    }

    #[test]
    fn a_lost_sign_in_pauses_and_being_offline_doesnt() {
        assert!(signed_out("Sign in first."));
        assert!(signed_out("Your sign-in expired. Sign in again."));
        assert!(!signed_out("Can't reach Sanctum's server."));
    }

    #[test]
    fn the_live_note_is_written_at_start_each_full_pass_and_on_idle_and_cleared_at_the_end() {
        let note = |id: &str| Written::Note(id.into());
        // Start: written at once (the start marks it due), and before that as soon as it's new.
        assert_eq!(note_step(&Written::Clear, Some("s1"), false, true), NoteStep::Write);
        assert_eq!(note_step(&Written::Clear, Some("s1"), false, false), NoteStep::Write);
        // Running: refreshed on every full pass, and on idle starting or ending; not every tick.
        assert_eq!(note_step(&note("s1"), Some("s1"), true, false), NoteStep::Write);
        assert_eq!(note_step(&note("s1"), Some("s1"), false, true), NoteStep::Write);
        assert_eq!(note_step(&note("s1"), Some("s1"), false, false), NoteStep::Keep);
        // A new seal replaces an old note.
        assert_eq!(note_step(&note("s1"), Some("s2"), false, false), NoteStep::Write);
        // The end (or History turned off): cleared, once.
        assert_eq!(note_step(&note("s1"), None, true, false), NoteStep::Clear);
        assert_eq!(note_step(&Written::Clear, None, true, false), NoteStep::Keep);
        // After a restart, a note a crash left behind is cleared.
        assert_eq!(note_step(&Written::Unknown, None, false, false), NoteStep::Clear);
    }

    #[test]
    fn history_off_writes_and_reads_no_live_seal() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        db::prepare(&mut conn).unwrap();
        assert!(history_on(&conn));
        db::set_setting(&conn, &crate::sync::off_key(crate::sync::Category::History), "1").unwrap();
        assert!(!history_on(&conn));
        // Focus and planning off takes History with it.
        db::set_setting(&conn, &crate::sync::off_key(crate::sync::Category::History), "0").unwrap();
        db::set_setting(&conn, &crate::sync::off_key(crate::sync::Category::Focus), "1").unwrap();
        assert!(!history_on(&conn));
        // With History off there's no note to want, so a written one is cleared.
        assert_eq!(note_step(&Written::Note("s1".into()), None, true, false), NoteStep::Clear);
    }

    #[test]
    fn a_failing_pass_waits_longer_each_time_up_to_five_minutes() {
        let secs: Vec<u64> = (1..=9).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(secs, vec![5, 10, 20, 40, 80, 160, 300, 300, 300]);
    }

    #[test]
    fn status_reads_as_the_frontend_expects() {
        let s = Status { last_synced_at: Some(5), held: 2, needs_you: Some(PAUSED_SIGN_IN.into()), error: None, catch_up: false, skipped: 3 };
        let v = serde_json::to_value(s).unwrap();
        assert_eq!(v["lastSyncedAt"], 5);
        assert_eq!(v["held"], 2);
        assert_eq!(v["needsYou"], PAUSED_SIGN_IN);
        assert!(v["error"].is_null());
        assert_eq!(v["catchUp"], false);
        assert_eq!(v["skipped"], 3);
    }
}
