//! Runs focus sessions: starts and resumes them, enforces the seal once a second, shows the
//! intercept overlay, and finishes them. The frontend follows along through events;
//! Rust is the source of truth for whether Sanctum is sealed.
//!
//! This file owns the Engine, its locks, the tick loop and the helpers the parts share; the seal
//! itself, quiet hours, pause mode, breaks, the watcher and the intercept cards live beside it.
//! Engine commands stay with their part (seal.rs, quiet.rs, pausing.rs, brk.rs, intercept.rs)
//! beside the state they drive, not in a commands.rs.

use crate::cmd::Text;
use crate::blocker::{self, SystemBlocker};
use crate::session::{self, Active, SessionView};
use crate::{pause, winutil, Shared};
use serde::Serialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) mod brk;
pub(crate) mod intercept;
pub(crate) mod pausing;
pub(crate) mod quiet;
pub(crate) mod seal;
pub(crate) mod watch;

use brk::BreakView;
use intercept::{show_intercept, Intercept};
use quiet::{quiet_changed, quiet_tick};
use seal::{complete, session_sweep};

pub use intercept::show_park;
pub use pausing::{load_pause, log_site_pause};
pub use quiet::{load_quiet, quiet_resume};
pub use seal::{end_unlocked, record_external_attempt, refresh_seal, resume_on_startup};
pub use watch::spawn_watch;

/// Locks a mutex even after a panic poisoned it (2026-11-17). One panicking pass must not take
/// the seal's state down with it; every write behind these locks is whole between statements.
pub(crate) trait Locked<T> {
    fn locked(&self) -> MutexGuard<'_, T>;
}

impl<T> Locked<T> for Mutex<T> {
    fn locked(&self) -> MutexGuard<'_, T> {
        self.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// Runs one pass of a background loop, surviving a panic in it (2026-11-17: release builds
/// unwind, so one panic used to stop ticks, completion, tamper checks, and the sweep for good).
/// The panic hook has already written the crash log; this says the loop carries on.
pub(crate) fn guarded(what: &str, pass: impl FnOnce()) -> bool {
    let ok = std::panic::catch_unwind(std::panic::AssertUnwindSafe(pass)).is_ok();
    if !ok {
        eprintln!("{what}: a pass panicked; carrying on");
    }
    ok
}

/// What a start says while a seal runs, or while another start is still underway.
const ALREADY_SEALED: &str = "A session is already running.";

pub const EV_SESSION: &str = "sanctum://session";
pub const EV_TICK: &str = "sanctum://tick";
pub const EV_HELD: &str = "sanctum://held";
pub const EV_INTERCEPT: &str = "sanctum://intercept";
pub const EV_END_EARLY: &str = "sanctum://end-early";
/// Quiet hours started, ended, paused, or changed. Payload: quiet::Status.
pub const EV_QUIET: &str = "sanctum://quiet";
/// Open the pause dialog (tray or the quiet overlay).
pub const EV_QUIET_PAUSE: &str = "sanctum://quiet-pause";
/// A break after a seal started or ended. Payload: Option<BreakView>.
pub const EV_BREAK: &str = "sanctum://break";
/// Pause mode's settings changed. Payload: pause::Status.
pub const EV_PAUSE: &str = "sanctum://pause";
/// A seal ended but the database couldn't record it (2026-11-17), so Sanctum ended it anyway and
/// keeps trying to save it. Payload: SealError.
pub const EV_SEAL_ERROR: &str = "sanctum://seal-error";

/// What the window shows when a seal's end couldn't be saved.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SealError {
    pub session_id: i64,
    /// "complete" (ran to its end) or "unlock" (the ladder or the emergency unlock).
    pub what: &'static str,
    /// The database's error.
    pub message: String,
}

/// How long past its end a seal waits on a failing database write before it ends in memory
/// anyway, and how many failed ticks before that. The guard's GRACE_MS bounds the hosts block.
pub const CLOSE_GRACE_MS: i64 = 60_000;
pub const CLOSE_TRIES: u32 = 10;

/// A seal that ran out gives up on its database write and ends in memory (2026-11-17: a write
/// that kept failing, say on a full disk, held the seal on for good and said nothing).
pub(crate) fn give_up_on_close(now: i64, end: i64, failures: u32) -> bool {
    failures >= CLOSE_TRIES || now >= end + CLOSE_GRACE_MS
}

/// A session end the database hasn't taken yet: retried every few seconds until it lands.
/// A startup in between still finds the row unended; one past its end is closed by the resume.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum PendingClose {
    Ran { id: i64, idle_ms: i64, outcome: &'static str, ended_at: i64 },
    Early { id: i64, reason: String, level: i64, at: i64 },
}

impl PendingClose {
    pub(crate) fn write(&self, conn: &mut rusqlite::Connection) -> Result<(), String> {
        match self {
            PendingClose::Ran { id, idle_ms, outcome, ended_at } => session::close(conn, *id, *idle_ms, outcome, *ended_at).text(),
            PendingClose::Early { id, reason, level, at } => session::end_early(conn, *id, reason, *level, *at),
        }
    }
    /// Written now, or once more right away.
    fn write_twice(&self, conn: &mut rusqlite::Connection) -> Result<(), String> {
        self.write(conn).or_else(|e| {
            eprintln!("close: {e}; trying again");
            self.write(conn)
        })
    }
}

const HEARTBEAT_EVERY_S: u64 = 10;

#[derive(Clone, Debug)]
struct LastApp {
    hwnd: isize,
    exe: String,
}

pub struct Engine {
    active: Mutex<Option<Active>>,
    blocker: Mutex<SystemBlocker>,
    /// Last non-sealed app in front, for "Back to <app>".
    last_app: Mutex<Option<LastApp>>,
    pub quiet: Mutex<crate::quiet::State>,
    /// Pause mode: asks before a flagged app opens, outside seals.
    pub pause: Mutex<pause::State>,
    /// A break after a seal, while it runs.
    pub brk: Mutex<Option<BreakView>>,
    /// The blocker holds the Distractions list outside a seal (quiet hours or a break).
    outside: AtomicBool,
    /// What the browsers last heard about pause mode, so its hours reach them as they turn.
    pausing_sent: AtomicBool,
    /// A start is underway (2026-11-17): a double-click, or the tray racing the button, used
    /// to pass the running check twice and leave an orphaned row that later closed as broken.
    starting: AtomicBool,
    /// Session ends the database couldn't take yet (2026-11-17), retried from the tick.
    pending_closes: Mutex<Vec<PendingClose>>,
    /// Ticks in a row that couldn't write the running seal's end.
    close_fails: AtomicU32,
    /// When each closed app last counted as an attempt this seal.
    kills: Mutex<Kills>,
    /// Pause mode's flagged apps (lowercase exes) and when they were read: the tick asked the
    /// database every second for hours (race review 2026-12-04).
    pause_flags: Mutex<Option<(Instant, Vec<String>)>>,
}

/// How long an app that keeps coming back counts as one attempt (2026-11-17). An app that
/// respawns used to log a row and raise the overlay on every kill, several a second.
pub const ATTEMPT_EVERY_MS: i64 = 30_000;

/// Per seal, the last time each exe's kill was logged. It's still closed every time.
#[derive(Default)]
pub struct Kills {
    session: Option<i64>,
    last: HashMap<String, i64>,
}

impl Kills {
    /// True when this kill counts: the first for `exe` this seal, or ATTEMPT_EVERY_MS after the
    /// last that did.
    pub fn counts(&mut self, session: i64, exe: &str, now: i64) -> bool {
        if self.session != Some(session) {
            *self = Kills { session: Some(session), last: HashMap::new() };
        }
        match self.last.get(exe) {
            Some(at) if (0..ATTEMPT_EVERY_MS).contains(&(now - at)) => false,
            _ => {
                self.last.insert(exe.to_string(), now);
                true
            }
        }
    }
}

/// One of something at a time: holds a flag set until dropped, panics included.
pub(crate) struct Claim<'a>(&'a AtomicBool);

impl<'a> Claim<'a> {
    /// None while someone else holds it.
    pub(crate) fn take(flag: &'a AtomicBool) -> Option<Self> {
        // Lazily: an eager Claim built on a failed exchange would drop and clear the holder's flag.
        flag.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok().then(|| Claim(flag))
    }
}

impl Drop for Claim<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Engine {
    pub fn new() -> Self {
        Engine {
            active: Mutex::new(None),
            blocker: Mutex::new(SystemBlocker::new()),
            last_app: Mutex::new(None),
            quiet: Mutex::new(crate::quiet::State::default()),
            pause: Mutex::new(pause::State::default()),
            brk: Mutex::new(None),
            outside: AtomicBool::new(false),
            pausing_sent: AtomicBool::new(false),
            starting: AtomicBool::new(false),
            pending_closes: Mutex::new(Vec::new()),
            close_fails: AtomicU32::new(0),
            kills: Mutex::new(Kills::default()),
            pause_flags: Mutex::new(None),
        }
    }
    /// Retries session ends the database refused. Returns how many are still waiting.
    pub(crate) fn retry_closes(&self, conn: &mut rusqlite::Connection) -> usize {
        let mut list = self.pending_closes.locked();
        list.retain(|c| c.write(conn).is_err());
        list.len()
    }
    pub fn is_active(&self) -> bool {
        self.active.locked().is_some()
    }
    /// Claims the start: refused while a seal runs or another start holds the claim.
    pub(crate) fn begin_start(&self) -> Result<Claim<'_>, String> {
        let claim = Claim::take(&self.starting).ok_or(ALREADY_SEALED)?;
        if self.is_active() {
            return Err(ALREADY_SEALED.into());
        }
        Ok(claim)
    }
    /// The running seal's id and its monotonic clock (`Active::now`), which setting the system
    /// clock can't move. The ladder's waits read it (2026-11-17).
    pub fn session_clock(&self) -> Option<(i64, i64)> {
        self.active.locked().as_ref().map(|a| (a.id, a.now()))
    }
    /// (session id, profile id) of the running seal, for tagging activity.
    pub fn session_ids(&self) -> Option<(i64, Option<i64>)> {
        self.active.locked().as_ref().map(|a| (a.id, a.profile_id))
    }
    pub fn active_mut(&self) -> MutexGuard<'_, Option<Active>> {
        self.active.locked()
    }
    pub fn view(&self) -> Option<SessionView> {
        self.active.locked().as_ref().map(Active::view)
    }
    /// While quiet hours are blocking: when the window ends.
    pub fn quiet_until(&self) -> Option<i64> {
        let mut q = self.quiet.locked();
        if !q.on {
            return None;
        }
        q.evaluate(session::now_ms()).1
    }
    /// While a break is running: when it ends.
    pub fn break_until(&self) -> Option<i64> {
        self.brk.locked().as_ref().map(|b| b.until).filter(|u| *u > session::now_ms())
    }
    /// Outside a seal and quiet hours, with pause mode on: the browsers ask before flagged sites.
    pub fn pausing(&self) -> bool {
        !self.is_active() && self.quiet_until().is_none() && self.break_until().is_none() && self.pause.locked().on(session::now_ms())
    }
    /// For the tray: (blocking now, paused).
    pub fn quiet_menu(&self) -> (bool, bool) {
        let q = self.quiet.locked();
        (q.on, q.paused_until.is_some())
    }
}

/// Sends the running session's view to the window now (outside the tick).
pub fn emit_view(app: &AppHandle) {
    if let Some(v) = app.state::<Shared>().engine.view() {
        let _ = app.emit(EV_TICK, v);
    }
}

/// Friendly name for an exe from the app scan (when it has run), else the exe stem.
fn app_name(shared: &Shared, exe: &str) -> String {
    if let Some(a) = shared.apps.locked().as_ref().and_then(|list| list.iter().find(|a| a.exe == exe).cloned()) {
        return a.name;
    }
    // A Mac bundle id reads by its catalog name or last part ("Discord" for com.hnc.discord).
    if crate::appid::os_of(exe) == Some(crate::appid::Os::Mac) {
        return crate::appid::label(exe);
    }
    let stem = exe.trim_end_matches(".exe");
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

pub fn spawn_loop(app: AppHandle) {
    std::thread::Builder::new()
        .name("sanctum-engine".into())
        .spawn(move || {
            let mut n: u64 = 0;
            loop {
                std::thread::sleep(Duration::from_secs(1));
                guarded("sanctum-engine", || tick(&app, n));
                n += 1;
            }
        })
        .expect("engine thread");
}

fn tick(app: &AppHandle, n: u64) {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    // Session ends the database refused earlier: try again every few seconds.
    if n % 5 == 0 && !engine.pending_closes.locked().is_empty() {
        engine.retry_closes(&mut shared.db.locked());
    }
    // Catch up with the tracker's idle state (it also pushes changes as they happen).
    if let Some((_, id, Some(total))) = sync_idle(&shared, shared.activity.idle_since()) {
        {
            let conn = shared.db.locked();
            let _ = session::save_idle(&conn, id, total);
        }
        // Idle pushed the end later: tell the browsers, so a seal they hold while Sanctum is
        // unreachable lasts as long as the real one.
        crate::browser::push_rules(app);
    }
    let Some(remaining) = engine.active.locked().as_ref().map(Active::remaining_ms) else {
        quiet_tick(app);
        return;
    };
    // A session owns the blocker; quiet hours pick up again after it ends.
    engine.outside.store(false, Ordering::SeqCst);
    let was_quiet = std::mem::replace(&mut engine.quiet.locked().on, false);
    if was_quiet {
        quiet_changed(app);
    }
    if remaining == 0 {
        complete(app);
        return;
    }
    crate::tamper::check(app, n);

    let intercept = session_sweep(app);
    track_foreground(&shared);

    let now = session::now_ms();
    // The heartbeat waits for the database without holding `active`: the window's commands,
    // the activity step and the watcher all read `active`, and a busy database would stall
    // them too (race review 2026-12-04).
    let Some(id) = engine.active.locked().as_ref().map(|a| a.id) else { return };
    if n % HEARTBEAT_EVERY_S == 0 {
        let conn = shared.db.locked();
        let _ = session::heartbeat_at(&conn, id, now, crate::tamper::uptime_ms());
    }
    let Some(view) = engine.view() else { return };
    if let Some(i) = intercept {
        show_intercept(app, &i);
    }
    let _ = app.emit(EV_TICK, view);
}

/// Follows the tracker's idle state into the running seal (idle extends it) and
/// shows "Welcome back" when you return from a real idle stretch mid-session.
pub fn on_idle_event(app: &AppHandle, event: &crate::activity::Event, threshold_ms: i64) {
    use crate::activity::Event;
    let shared = app.state::<Shared>();
    let since = match event {
        Event::IdleStarted { since } => Some(*since),
        Event::IdleEnded { .. } => None,
    };
    let Some((view, id, saved)) = sync_idle(&shared, since) else { return };
    if let Some(total) = saved {
        let _ = session::save_idle(&shared.db.locked(), id, total);
    }
    // The other devices' countdown holds while idle, and moves on after.
    crate::live_run::seal_changed(app);
    let _ = app.emit(EV_TICK, view.clone());
    if let Event::IdleEnded { since, until } = event {
        if until - since < threshold_ms {
            return;
        }
        let before = shared.activity.tracker.locked().before_idle.clone();
        let payload = Intercept {
            kind: "welcome",
            label: before.as_ref().map(|b| app_name(&shared, &b.exe)).unwrap_or_default(),
            attempts: view.attempts,
            profile_name: view.profile_name.clone(),
            elapsed_ms: view.elapsed_ms,
            remaining_ms: view.remaining_ms,
            back_to: None,
            keyword: None,
            title: before.map(|b| b.title),
            idle_ms: Some(until - since),
            ends_at: Some(view.ends_at),
            plan: None,
        };
        show_intercept(app, &payload);
    }
}

/// Applies an idle state to the running seal. Returns its view, id, and the idle total to
/// persist when a stretch just ended.
fn sync_idle(shared: &Shared, since: Option<i64>) -> Option<(SessionView, i64, Option<i64>)> {
    let mut guard = shared.engine.active.locked();
    let active = guard.as_mut()?;
    let saved = active.set_idle(since);
    Some((active.view(), active.id, saved))
}

fn track_foreground(shared: &Shared) {
    let Some(fg) = winutil::foreground() else { return };
    if fg.pid == std::process::id() {
        return;
    }
    let mut b = shared.engine.blocker.locked();
    let Some(exe) = b.exe_of(fg.pid) else { return };
    if blocker::is_protected(&exe) || b.is_sealed(&exe) {
        return;
    }
    *shared.engine.last_app.locked() = Some(LastApp { hwnd: fg.hwnd, exe });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_keeps_respawning_counts_once_every_30_seconds() {
        let mut k = Kills::default();
        assert!(k.counts(1, "discord.exe", 0));
        // Killed again and again, several a second: no new attempt.
        for t in (150..ATTEMPT_EVERY_MS).step_by(150) {
            assert!(!k.counts(1, "discord.exe", t));
        }
        // Another app counts on its own.
        assert!(k.counts(1, "steam.exe", 1_000));
        assert!(k.counts(1, "discord.exe", ATTEMPT_EVERY_MS));
        // A new seal starts fresh.
        assert!(k.counts(2, "discord.exe", ATTEMPT_EVERY_MS + 1));
        // A clock set back doesn't silence it.
        assert!(k.counts(2, "discord.exe", 0));
    }

    #[test]
    fn only_one_start_at_a_time() {
        let engine = Engine::new();
        let first = engine.begin_start().unwrap();
        // A double-click, or the tray racing the button: refused like a running seal.
        assert_eq!(engine.begin_start().err().as_deref(), Some(ALREADY_SEALED));
        drop(first);
        // A start that failed lets the next one in.
        drop(engine.begin_start().unwrap());

        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::prepare(&mut conn).unwrap();
        conn.execute("INSERT INTO profiles (id, name, created_at) VALUES (1, 'Deep Work', 0)", []).unwrap();
        *engine.active.locked() = Some(session::start(&conn, 1, "Deep Work", 60, 0).unwrap());
        assert_eq!(engine.begin_start().err().as_deref(), Some(ALREADY_SEALED));
    }

    #[test]
    fn concurrent_starts_make_one_session() {
        let engine = Engine::new();
        let barrier = std::sync::Barrier::new(8);
        let (won, tried) = (std::sync::atomic::AtomicUsize::new(0), std::sync::atomic::AtomicUsize::new(0));
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    barrier.wait();
                    let claim = engine.begin_start();
                    tried.fetch_add(1, Ordering::SeqCst);
                    if claim.is_ok() {
                        won.fetch_add(1, Ordering::SeqCst);
                        // Stands in for the DB write and the store: held until everyone has tried.
                        while tried.load(Ordering::SeqCst) < 8 {
                            std::thread::yield_now();
                        }
                    }
                });
            }
        });
        assert_eq!(won.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_panicking_pass_does_not_stop_the_next() {
        let ran = std::sync::atomic::AtomicUsize::new(0);
        let lock = Mutex::new(0);
        for n in 0..3 {
            let ok = guarded("test", || {
                let mut held = lock.locked();
                *held += 1;
                assert!(n != 1, "tick {n} fails");
                ran.fetch_add(1, Ordering::SeqCst);
            });
            assert_eq!(ok, n != 1);
        }
        assert_eq!(ran.load(Ordering::SeqCst), 2);
        // The panic poisoned the lock while held; the next pass still got in.
        assert!(lock.is_poisoned());
        assert_eq!(*lock.locked(), 3);
    }

    #[test]
    fn a_seal_whose_end_cannot_be_saved_still_ends() {
        // Keeps trying for a while past its end...
        assert!(!give_up_on_close(1_000, 1_000, 1));
        assert!(!give_up_on_close(1_000 + CLOSE_GRACE_MS - 1, 1_000, CLOSE_TRIES - 1));
        // ...then ends in memory: a minute past the end, or after enough failed ticks.
        assert!(give_up_on_close(1_000 + CLOSE_GRACE_MS, 1_000, 1));
        assert!(give_up_on_close(1_000, 1_000, CLOSE_TRIES));
    }

    #[test]
    fn a_queued_close_lands_once_the_database_takes_it() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::prepare(&mut conn).unwrap();
        conn.execute("INSERT INTO profiles (id, name, created_at) VALUES (1, 'Deep Work', 0)", []).unwrap();
        let ran = session::start(&conn, 1, "Deep Work", 60, 0).unwrap();
        let early = session::start(&conn, 1, "Deep Work", 60, 100 * 60_000).unwrap();
        let engine = Engine::new();
        engine.pending_closes.locked().push(PendingClose::Ran { id: ran.id, idle_ms: 0, outcome: "completed", ended_at: 60 * 60_000 });
        engine.pending_closes.locked().push(PendingClose::Early { id: early.id, reason: "Family emergency at home.".into(), level: 3, at: 110 * 60_000 });
        // The disk is still refusing writes: both wait.
        conn.execute_batch("PRAGMA query_only = ON").unwrap();
        assert_eq!(engine.retry_closes(&mut conn), 2);
        conn.execute_batch("PRAGMA query_only = OFF").unwrap();
        assert_eq!(engine.retry_closes(&mut conn), 0);
        let outcome = |id: i64| -> String { conn.query_row("SELECT outcome FROM sessions WHERE id = ?1", [id], |r| r.get(0)).unwrap() };
        assert_eq!(outcome(ran.id), "completed");
        assert_eq!(outcome(early.id), "unlocked_early");
    }
}
