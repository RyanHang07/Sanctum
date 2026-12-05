//! Quiet hours and the blocker outside a seal: the schedule, its pause, and the tick
//! that holds the Distractions list during quiet hours or a break. Pause mode is in `pausing`.

use super::intercept::{show_intercept, Intercept};
use super::pausing::pause_tick;
use super::seal::seal_set;
use super::{app_name, track_foreground, BreakView, Engine, Locked, EV_BREAK, EV_QUIET};
use crate::blocker::{Blocker, SealSet};
use crate::{quiet, session, tray, Shared};
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter, Manager, State};

impl Engine {

    /// Puts the Distractions list in force outside a seal (quiet hours, a break: `want`) or
    /// takes it out. Some(true) when it flipped; None while a seal is starting, which sets its
    /// own rules (under the blocker's lock, its claim already taken) before it's marked active:
    /// a flip then would clear them, leaving a seal with no app blocking, or swap in the quiet
    /// list. The next tick sees the seal (race review 2026-12-04).
    fn flip_outside(&self, want: bool, list: impl FnOnce() -> SealSet) -> Option<bool> {
        if self.outside.load(Ordering::SeqCst) == want {
            return Some(false);
        }
        let mut b = self.blocker.locked();
        if self.starting.load(Ordering::SeqCst) {
            return None;
        }
        self.outside.store(want, Ordering::SeqCst);
        if want {
            b.set_rules(list());
            // What's already open closes quietly, like the first sweep of a seal.
            b.block_apps();
        } else {
            b.unblock_all();
        }
        Some(true)
    }
}

/// Reads the schedule into the engine (startup, and after Start over).
pub fn load_quiet(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let config = quiet::load(&shared.db.locked());
    *shared.engine.quiet.locked() = quiet::State { config, ..Default::default() };
}

/// Once a second with no session: starts or stops blocking with quiet hours (and their pause)
/// or a break, enforces the Distractions list like a seal while either runs, and otherwise
/// lets pause mode ask before flagged apps.
pub(super) fn quiet_tick(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    let now = session::now_ms();
    let (quiet_want, quiet_end, quiet_flip) = {
        let mut q = engine.quiet.locked();
        let (inside, end, paused) = q.evaluate(now);
        let want = inside && !paused;
        let flip = q.on != want;
        q.on = want;
        (want, end, flip)
    };
    let break_until = {
        let mut b = engine.brk.locked();
        let until = b.as_ref().map(|x| x.until);
        if until.is_some_and(|u| u <= now) {
            // The break is over: the window offers the next block.
            let ended = b.take();
            drop(b);
            let _ = app.emit(EV_BREAK, None::<BreakView>);
            let _ = app.emit("sanctum://break-over", ended);
            None
        } else {
            until
        }
    };
    let want = quiet_want || break_until.is_some();
    let Some(flip) = engine.flip_outside(want, || seal_set(&shared, None)) else { return };
    if quiet_flip || flip {
        quiet_changed(app);
        return;
    }
    if want {
        track_foreground(&shared);
        // A break inside quiet hours shows the later end.
        let end = match (quiet_want.then_some(quiet_end).flatten(), break_until) {
            (Some(q), Some(b)) => Some(q.max(b)),
            (q, b) => q.or(b),
        };
        quiet_sweep(app, end, !quiet_want);
        return;
    }
    let pausing = engine.pausing();
    if engine.pausing_sent.swap(pausing, Ordering::SeqCst) != pausing {
        crate::browser::push_rules(app);
    }
    pause_tick(app, now);
}

/// One enforcement pass for quiet hours or a break: the Distractions list, no attempts logged.
pub(super) fn quiet_sweep(app: &AppHandle, ends_at: Option<i64>, on_break: bool) {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    let now = session::now_ms();
    let (blocked, title) = {
        let mut b = engine.blocker.locked();
        (b.block_apps(), b.check_title())
    };
    let label = if let Some(b) = blocked.iter().find(|b| b.closed) {
        Some(("quiet", app_name(&shared, &b.exe), None))
    } else {
        title.map(|t| ("title", t.title, Some(t.keyword)))
    };
    if let Some((kind, label, keyword)) = label {
        let back_to = engine.last_app.locked().as_ref().map(|l| app_name(&shared, &l.exe));
        let remaining_ms = ends_at.map_or(0, |e| (e - now).max(0));
        show_intercept(
            app,
            &Intercept {
                kind,
                label,
                attempts: 0,
                profile_name: if on_break { "Break".into() } else { "Quiet hours".into() },
                elapsed_ms: 0,
                remaining_ms,
                back_to,
                keyword,
                title: None,
                idle_ms: None,
                ends_at,
                plan: None,
            },
        );
    }
}

/// Tells the window, the tray, and the browsers.
pub(super) fn quiet_changed(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let status = shared.engine.quiet.locked().status();
    crate::dnd::on_quiet(app, status.on);
    let _ = app.emit(EV_QUIET, status);
    let _ = tray::refresh(app, shared.sealed());
    crate::browser::push_rules(app);
}

#[tauri::command(async)]
pub fn quiet_status(shared: State<Shared>) -> quiet::Status {
    shared.engine.quiet.locked().status()
}

#[tauri::command(async)]
pub fn quiet_save(app: AppHandle, shared: State<Shared>, config: quiet::Config) -> Result<quiet::Status, String> {
    // Mid-window the schedule holds; the way out is the pause, which asks why.
    if shared.engine.quiet.locked().on {
        return Err("The schedule can change after this window ends.".into());
    }
    {
        let conn = shared.db.locked();
        quiet::save(&conn, &config)?;
    }
    shared.engine.quiet.locked().config = config;
    let status = shared.engine.quiet.locked().status();
    let _ = app.emit(EV_QUIET, status.clone());
    Ok(status)
}

/// Fifteen minutes off, with a reason. No ladder, no partner, no effect on streaks.
#[tauri::command(async)]
pub fn quiet_pause(app: AppHandle, shared: State<Shared>, reason: String) -> Result<quiet::Status, String> {
    let now = session::now_ms();
    {
        let mut q = shared.engine.quiet.locked();
        let (inside, _, paused) = q.evaluate(now);
        if !inside || paused || shared.engine.is_active() {
            return Err("Quiet hours aren't blocking right now.".into());
        }
        let conn = shared.db.locked();
        quiet::log_pause(&conn, &reason, now)?;
        q.paused_until = Some(now + quiet::PAUSE_MS);
        q.on = false;
    }
    shared.engine.blocker.locked().unblock_all();
    // A break running alongside picks the blocker back up on the next tick.
    shared.engine.outside.store(false, Ordering::SeqCst);
    quiet_changed(&app);
    Ok(shared.engine.quiet.locked().status())
}

/// Ends a pause early; blocking resumes on the next tick.
#[tauri::command(async)]
pub fn quiet_resume(shared: State<Shared>) -> quiet::Status {
    let mut q = shared.engine.quiet.locked();
    q.paused_until = None;
    q.status()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn flagged(exe: &str) -> SealSet {
        SealSet { apps: [exe.to_string()].into_iter().collect(), ..SealSet::default() }
    }

    #[test]
    fn quiet_hours_never_flip_under_a_starting_seal() {
        // Race review 2026-12-04: the tick's quiet flip landing between a start's set_rules and
        // the seal being marked active cleared the seal's rules for the whole seal.
        let e = Engine::new();
        let claim = e.begin_start().unwrap();
        e.blocker.locked().set_rules(flagged("sanctum-test-seal.exe"));
        e.outside.store(true, Ordering::SeqCst);
        assert_eq!(e.flip_outside(false, SealSet::default), None, "no flip while a seal starts");
        assert!(e.blocker.locked().watch_list().is_some_and(|w| w.contains("sanctum-test-seal.exe")), "the seal's rules stand");
        assert!(e.outside.load(Ordering::SeqCst), "and the flip is left for the next tick");
        drop(claim);
        assert_eq!(e.flip_outside(false, SealSet::default), Some(true));
        assert!(e.blocker.locked().watch_list().is_none());
        assert_eq!(e.flip_outside(false, SealSet::default), Some(false), "nothing to flip twice");
    }

}
