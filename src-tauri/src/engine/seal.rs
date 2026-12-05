//! The seal itself: starting, resuming and ending a session, the once-a-second sweep that
//! closes flagged apps and logs attempts, and what the seal holds (`seal_set`).

use super::{app_name, give_up_on_close, BreakView, Locked, PendingClose, SealError, EV_BREAK, EV_HELD, EV_SEAL_ERROR, EV_SESSION, EV_TICK};
use super::intercept::{make_intercept, Intercept};
use crate::blocker::{Blocker, SealSet};
use crate::cmd::Text;
use crate::session::{self, Active, HeldStats, SessionView};
use crate::{distractions, profiles, tray, winutil, AppState, Shared};
use std::sync::atomic::Ordering;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};

/// Logs an attempt caught outside the engine's own sweep (the browser extension). Returns
/// the session's new attempt count.
pub fn record_external_attempt(app: &AppHandle, what: &str, kind: &str) -> Option<i64> {
    let shared = app.state::<Shared>();
    let id = shared.engine.active.locked().as_ref()?.id;
    let attempts = {
        let conn = shared.db.locked();
        session::record_attempt(&conn, id, what, kind, session::now_ms()).ok()?
    };
    let view = {
        let mut guard = shared.engine.active.locked();
        let active = guard.as_mut().filter(|a| a.id == id)?;
        active.attempts = attempts;
        active.view()
    };
    let _ = app.emit(EV_TICK, view);
    Some(attempts)
}

fn set_sealed(app: &AppHandle, sealed: bool) {
    let shared = app.state::<Shared>();
    *shared.app_state.locked() = if sealed { AppState::Sealed } else { AppState::Open };
    crate::tamper::on_seal(app, sealed);
    crate::dnd::on_seal(app, sealed);
    crate::focus::on_seal(app, sealed);
    let _ = tray::refresh(app, sealed);
    crate::browser::push_rules(app);
    if sealed {
        // The other devices see this seal within a tick.
        crate::live_run::seal_changed(app);
    } else {
        // Changes from other devices held during the seal land now, after this device's live note
        // is cleared.
        crate::live_run::wake(app);
    }
}

/// The Distractions list, minus what this profile opens.
pub(super) fn seal_set(shared: &Shared, profile: Option<&profiles::Profile>) -> SealSet {
    let flags = distractions::list(&shared.db.locked()).unwrap_or_default();
    SealSet::new(&flags, profile)
}

/// A flag added mid-seal takes effect right away: apps close, the extension hears.
pub fn refresh_seal(app: &AppHandle) {
    let shared = app.state::<Shared>();
    shared.engine.distractions_changed();
    let Some(profile_id) = shared.engine.session_ids().map(|s| s.1) else { return };
    let profile = profile_id.and_then(|id| load_profile(&shared, id).ok());
    let seal = seal_set(&shared, profile.as_ref());
    if let Some(a) = shared.engine.active.locked().as_mut() {
        a.sealed_count = seal.enforced_count() as i64;
    }
    shared.engine.blocker.locked().set_rules(seal);
    crate::browser::push_rules(app);
}

fn load_profile(shared: &Shared, id: i64) -> Result<profiles::Profile, String> {
    let conn = shared.db.locked();
    profiles::get(&conn, id).text()
}

#[tauri::command(async)]
pub fn get_session(shared: State<Shared>) -> Option<SessionView> {
    shared.engine.active.locked().as_ref().map(Active::view)
}

#[tauri::command(async)]
pub fn preview_seal(shared: State<Shared>, profile_id: i64) -> Result<Vec<String>, String> {
    let profile = load_profile(&shared, profile_id)?;
    let seal = seal_set(&shared, Some(&profile));
    let exes = shared.engine.blocker.locked().preview(&seal);
    Ok(exes.iter().map(|e| app_name(&shared, e)).collect())
}

#[tauri::command]
pub async fn start_session(
    app: AppHandle,
    profile_id: i64,
    minutes: i64,
    task: Option<session::TaskLink>,
) -> Result<SessionView, String> {
    tauri::async_runtime::spawn_blocking(move || start(&app, profile_id, minutes, task)).await.text()?
}

fn start(app: &AppHandle, profile_id: i64, minutes: i64, task: Option<session::TaskLink>) -> Result<SessionView, String> {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    // Held until the seal is stored (or this start fails): a second start meanwhile is refused.
    let _claim = engine.begin_start()?;
    if !profiles::DURATIONS.contains(&minutes) {
        return Err("Focus length must be 15 minutes to 2 hours, in 15-minute steps.".into());
    }
    let profile = load_profile(&shared, profile_id)?;
    let seal = seal_set(&shared, Some(&profile));
    let mut active = {
        let conn = shared.db.locked();
        // One transaction (2026-11-17): a failed task or plan write leaves no unended row behind.
        let tx = conn.unchecked_transaction().text()?;
        let mut a = session::start(&tx, profile.id, &profile.name, minutes, session::now_ms()).text()?;
        // A task is optional; a malformed one is dropped rather than refusing the seal.
        if let Some(t) = task.filter(session::TaskLink::valid) {
            session::set_task(&tx, a.id, &t).text()?;
            a.task = Some(session::TaskLink { title: t.title.trim().to_string(), ..t });
        }
        a.plan = crate::focus::seal_plan(&tx, a.id, a.profile_id).text()?;
        // The first heartbeat carries the uptime, for the resume clock (2026-11-17).
        session::heartbeat_at(&tx, a.id, a.started_at, crate::tamper::uptime_ms()).text()?;
        tx.commit().text()?;
        a
    };
    active.sealed_count = seal.enforced_count() as i64;
    {
        let mut b = engine.blocker.locked();
        b.set_rules(seal);
        // First sweep closes what the focus row warned about; it isn't an attempt. Allowlist
        // mode leaves what's already running alone.
        b.block_apps();
    }
    let view = active.view();
    *engine.active.locked() = Some(active);
    if engine.brk.locked().take().is_some() {
        let _ = app.emit(EV_BREAK, None::<BreakView>);
    }
    engine.outside.store(false, Ordering::SeqCst);
    set_sealed(app, true);
    let _ = app.emit(EV_SESSION, Some(view.clone()));
    Ok(view)
}

/// Ends the running session as unlocked early: the ladder finished, or the emergency unlock.
/// Only unlock.rs calls this; there's no command that skips the ladder.
/// `session_id` is the seal the ladder ran for (2026-11-17): a different one running now is
/// left alone. A database that won't take the end doesn't keep the seal on: it ends in memory,
/// the write is retried, and the window hears (EV_SEAL_ERROR).
pub fn end_unlocked(app: &AppHandle, session_id: i64, reason: &str, level: i64) -> Result<(), String> {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    let mut guard = engine.active.locked();
    match guard.as_ref() {
        None => return Err("No session is running.".into()),
        Some(a) if a.id != session_id => return Err("That session already ended.".into()),
        Some(_) => {}
    }
    let close = PendingClose::Early { id: session_id, reason: reason.trim().to_string(), level, at: session::now_ms() };
    let failed = close.write_twice(&mut shared.db.locked()).err();
    if failed.is_some() {
        engine.pending_closes.locked().push(close);
    }
    *guard = None;
    drop(guard);
    engine.blocker.locked().unblock_all();
    set_sealed(app, false);
    let _ = app.emit(EV_SESSION, None::<SessionView>);
    if let Some(message) = failed {
        let _ = app.emit(EV_SEAL_ERROR, SealError { session_id, what: "unlock", message });
    }
    Ok(())
}

#[tauri::command(async)]
pub fn focus_minutes_since(shared: State<Shared>, since: i64) -> Result<i64, String> {
    let conn = shared.db.locked();
    session::focus_minutes_since(&conn, since).text()
}

/// Picks up an unfinished session after a restart or crash.
pub fn resume_on_startup(app: &AppHandle) {
    let shared = app.state::<Shared>();
    // The boot clock (2026-11-17): a clock set forward while Sanctum was down can't end the seal.
    let (resumed, downtime) = session::resume_after_boot(&shared.db.locked(), session::now_ms(), crate::tamper::uptime_ms());
    // Downtime broke the seal (the device went off, or Sanctum was closed): it's tamper, so the
    // partner hears, and the window says why once it's up.
    if let Some(d) = downtime {
        crate::cloud::notify(app, "session_broken", format!("{}: {}", d.profile_name, d.detail()));
        let app = app.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(4));
            crate::tamper::announce(&app, d.kind, d.detail().to_string());
        });
    }
    let Some(mut active) = resumed else { return };
    let profile = active.profile_id.and_then(|id| load_profile(&shared, id).ok());
    let seal = seal_set(&shared, profile.as_ref());
    active.sealed_count = seal.enforced_count() as i64;
    shared.engine.blocker.locked().set_rules(seal);
    *shared.engine.active.locked() = Some(active);
    set_sealed(app, true);
}

/// One enforcement pass for the running session: closes flagged apps, minimizes keyword
/// windows, logs attempts. Returns the overlay to show for the first thing caught.
pub(super) fn session_sweep(app: &AppHandle) -> Option<Intercept> {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    let (blocked, title) = {
        let mut b = engine.blocker.locked();
        let blocked = b.block_apps();
        b.block_sites();
        (blocked, b.check_title())
    };
    let now = session::now_ms();
    let mut intercept: Option<Intercept> = None;
    let record = |exe: &str, kind: &str| -> Option<i64> {
        let id = engine.active.locked().as_ref()?.id;
        let conn = shared.db.locked();
        session::record_attempt(&conn, id, exe, kind, now).ok()
    };
    let session = engine.active.locked().as_ref().map(|a| a.id);
    // What's in front before anything goes down: an app that couldn't be closed counts only then.
    let front = winutil::foreground().map(|f| f.pid);
    // What couldn't be closed (usually run as administrator) still can't be used: its windows go
    // back down every pass (2026-11-20). It used to be skipped, which left it open beside the seal.
    for b in &blocked {
        if !b.left.is_empty() {
            winutil::minimize_windows_of(&b.left);
        }
    }
    for b in blocked.iter().filter(|b| is_attempt(b.closed, &b.left, front)) {
        // Closed every time; logged and shown once per ATTEMPT_EVERY_MS.
        if !session.is_some_and(|id| engine.kills.locked().counts(id, &b.exe, now)) {
            continue;
        }
        if let Some(attempts) = record(&b.exe, b.kind) {
            if intercept.is_none() {
                intercept = Some(make_intercept(&shared, b.kind, app_name(&shared, &b.exe), attempts, None));
            }
        }
    }
    if let Some(hit) = title {
        if let Some(attempts) = record(&hit.exe, "title") {
            if intercept.is_none() {
                intercept = Some(make_intercept(&shared, "title", hit.title, attempts, Some(hit.keyword)));
            }
        }
    }
    if let Some(i) = &intercept {
        if let Some(a) = engine.active.locked().as_mut() {
            a.attempts = i.attempts;
        }
    }
    intercept
}

/// Whether a blocked app counts as an attempt (logged, and the card shown): it was just closed,
/// or it couldn't be closed and you brought it to the front (2026-11-21). One sitting in the tray
/// is kept down without a card every 30 seconds or a padded attempt count.
fn is_attempt(closed: bool, left: &[u32], front: Option<u32>) -> bool {
    closed || front.is_some_and(|pid| left.contains(&pid))
}

pub(super) fn complete(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    // The row ends before memory does (2026-11-17): taking the seal first and ignoring a failed
    // write showed Open while the row stayed unended. A write that fails leaves the seal running
    // and the next tick tries again, but only for so long (`give_up_on_close`): then the seal
    // ends in memory, the write is queued, and the window hears.
    let (active, failed) = {
        let mut guard = engine.active.locked();
        let Some(a) = guard.as_ref() else { return };
        let outcome = if a.broken { "broken" } else { "completed" };
        let (id, idle_ms, end) = (a.id, a.idle_ms, a.effective_end());
        let close = PendingClose::Ran { id, idle_ms, outcome, ended_at: end };
        let failed = match close.write_twice(&mut shared.db.locked()) {
            Ok(()) => None,
            Err(e) => {
                let fails = engine.close_fails.fetch_add(1, Ordering::SeqCst) + 1;
                if !give_up_on_close(a.now(), end, fails) {
                    return;
                }
                eprintln!("complete: ending seal {id} without saving it ({e}); the save is retried");
                engine.pending_closes.locked().push(close);
                Some(e)
            }
        };
        engine.close_fails.store(0, Ordering::SeqCst);
        let Some(a) = guard.take() else { return };
        (a, failed)
    };
    if let Some(message) = failed {
        let _ = app.emit(EV_SEAL_ERROR, SealError { session_id: active.id, what: "complete", message });
    }
    shared.unlock.clear();
    shared.engine.blocker.locked().unblock_all();
    set_sealed(app, false);
    if active.broken && !active.tampered {
        // The streak resets; the partner hears about it. Tampering already told them.
        crate::cloud::notify(app, "session_broken", active.profile_name.clone());
    }
    let mut held: HeldStats = active.held();
    if active.broken {
        held.broke = session::first_break(&shared.db.locked(), active.id, active.started_at).ok().flatten();
    }
    let _ = app.emit(EV_SESSION, None::<SessionView>);
    let _ = app.emit(EV_HELD, held);
    // The compact timer shows "Held." for a beat before the held page takes over.
    let compact_visible = app.get_webview_window("compact").and_then(|w| w.is_visible().ok()).unwrap_or(false);
    if compact_visible {
        std::thread::sleep(Duration::from_millis(1600));
    }
    crate::window::show_main_window(app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_app_that_cant_be_closed_counts_only_when_brought_forward() {
        // Closed: always an attempt.
        assert!(is_attempt(true, &[], None));
        // Left running (run as administrator), sitting in the tray: kept down, not counted.
        assert!(!is_attempt(false, &[40, 41], None));
        assert!(!is_attempt(false, &[40, 41], Some(7)));
        // Brought to the front: an attempt, and the card.
        assert!(is_attempt(false, &[40, 41], Some(41)));
        // Nothing caught.
        assert!(!is_attempt(false, &[], Some(41)));
    }
}
