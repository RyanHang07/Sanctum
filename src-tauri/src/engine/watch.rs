//! The watcher: a process snapshot every 150 ms while anything is sealed, so a flagged app
//! that starts closes before the next tick.

use super::intercept::show_intercept;
use super::quiet::quiet_sweep;
use super::seal::session_sweep;
use super::{emit_view, guarded, Locked};
use crate::{winutil, Shared};
use std::time::Duration;
use tauri::{AppHandle, Manager};

/// How often the watcher looks for new processes.
const WATCH_EVERY: Duration = Duration::from_millis(150);

/// Instant blocking: while anything is sealed, a process snapshot every 150 ms. A
/// flagged app that starts closes right away, usually before its window draws, instead of
/// waiting for the next one-second tick.
pub fn spawn_watch(app: AppHandle) {
    std::thread::Builder::new()
        .name("sanctum-watch".into())
        .spawn(move || {
            let mut known: std::collections::HashSet<u32> = std::collections::HashSet::new();
            loop {
                std::thread::sleep(WATCH_EVERY);
                guarded("sanctum-watch", || {
                    let shared = app.state::<Shared>();
                    let Some(watch) = shared.engine.blocker.locked().watch_list() else {
                        known.clear();
                        return;
                    };
                    let procs = winutil::process_snapshot();
                    let started = !known.is_empty() && procs.iter().any(|(pid, exe)| !known.contains(pid) && watch.contains(exe));
                    shared.engine.blocker.locked().saw_watched(procs.iter().any(|(_, exe)| watch.contains(exe)));
                    known = procs.into_iter().map(|(pid, _)| pid).collect();
                    if started {
                        sweep_now(&app);
                    }
                });
            }
        })
        .expect("watch thread");
}

/// Enforces right now, outside the tick: the session's seal, or quiet hours.
fn sweep_now(app: &AppHandle) {
    let shared = app.state::<Shared>();
    if shared.engine.is_active() {
        if let Some(i) = session_sweep(app) {
            show_intercept(app, &i);
            emit_view(app);
        }
    } else if let Some(end) = shared.engine.quiet_until() {
        quiet_sweep(app, Some(end), false);
    } else if let Some(end) = shared.engine.break_until() {
        quiet_sweep(app, Some(end), true);
    }
}
