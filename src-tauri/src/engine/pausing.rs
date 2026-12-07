//! Pause mode, the engine's side: outside seals and quiet hours, a flagged app is
//! held behind "Still want it?" until you answer. Its settings and log are in `crate::pause`.

use super::intercept::{hide_intercept, show_intercept, Intercept};
use super::{app_name, track_foreground, Engine, Locked, EV_PAUSE};
use crate::cmd::Text;
use crate::{blocker, distractions, pause, session, winutil, Shared};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};

impl Engine {

    /// Pause mode's flagged apps (lowercase exes), from `read` at most every `PAUSE_FLAGS_FOR`
    /// unless they changed (`distractions_changed`).
    fn pause_flags_with(&self, read: impl FnOnce() -> Vec<distractions::Distraction>) -> Vec<String> {
        let mut cache = self.pause_flags.locked();
        if let Some((at, flags)) = cache.as_ref() {
            if at.elapsed() < PAUSE_FLAGS_FOR {
                return flags.clone();
            }
        }
        // Under either OS's name, as seals match (Slice 1): Discord flagged on Windows pauses here.
        let flags: Vec<String> = read().into_iter().filter(|d| d.kind == "app").flat_map(|d| crate::appid::aliases(&d.value.to_lowercase())).collect();
        *cache = Some((Instant::now(), flags.clone()));
        flags
    }
    /// The Distractions list changed (here, from another device, or a restore): Pause mode
    /// reads it again.
    pub fn distractions_changed(&self) {
        *self.pause_flags.locked() = None;
    }
}

/// Pause mode's flagged apps: the database is read only when the cached list is stale.
fn pause_flags(shared: &Shared) -> Vec<String> {
    shared.engine.pause_flags_with(|| distractions::list(&shared.db.locked()).unwrap_or_default())
}
const PAUSE_FLAGS_FOR: Duration = Duration::from_secs(30);

/// Reads pause mode's settings into the engine (startup, and after Start over).
pub fn load_pause(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let config = pause::load(&shared.db.locked());
    *shared.engine.pause.locked() = pause::State { config, ..Default::default() };
}

/// Outside seals and quiet hours, with pause mode on: a flagged app coming to the front is
/// minimized behind "Still want it?" until you answer.
pub(super) fn pause_tick(app: &AppHandle, now: i64) {
    let shared = app.state::<Shared>();
    let engine = &shared.engine;
    // Left unanswered, the card turns the app back: it's closed, as "Not now" would. A card that
    // outlived pause mode's hours, or went stale while quiet hours held the engine, is let go
    // instead (2026-11-21): closing the app hours later would cost unsaved work.
    let on = engine.pause.locked().on(now);
    let expired = engine.pause.locked().expire(now, on);
    match expired {
        pause::Expired::Close(w) => {
            let _ = pause::log(&shared.db.locked(), &w.exe, "app", "turned_back", now);
            hide_intercept(app);
            engine.blocker.locked().close_exe(&w.exe);
            return;
        }
        pause::Expired::Drop(_) => hide_intercept(app),
        pause::Expired::Keep => {}
    }
    if !on {
        return;
    }
    track_foreground(&shared);
    let Some(fg) = winutil::foreground() else { return };
    if fg.pid == std::process::id() {
        return;
    }
    // While its card waits, the app stays behind it. Brought to the front (on another monitor,
    // say), it goes back down and the card comes forward, so it can't be used unanswered.
    let waiting = engine.pause.locked().pending.as_ref().map(|w| w.exe.clone());
    if let Some(waiting) = waiting {
        let fg_exe = engine.blocker.locked().exe_of(fg.pid);
        if fg_exe.as_deref() == Some(waiting.as_str()) {
            let pids = engine.blocker.locked().pids_of(&waiting);
            winutil::minimize_windows_of(&pids);
            if let Some(w) = app.get_webview_window("intercept") {
                let _ = w.show();
                let _ = w.set_focus();
            }
            return;
        }
    }
    let flags = pause_flags(&shared);
    let exe = {
        let mut b = engine.blocker.locked();
        b.exe_of(fg.pid)
    };
    let Some(exe) = exe.filter(|e| flags.iter().any(|f| f == e) && !blocker::is_protected(e)) else {
        return;
    };
    if !engine.pause.locked().should_pause(&exe, now) {
        return;
    }
    let pids = engine.blocker.locked().pids_of(&exe);
    winutil::minimize_windows_of(&pids);
    engine.pause.locked().pending = Some(pause::Pending { exe: exe.clone(), pids, at: now });
    let back_to = engine.last_app.locked().as_ref().map(|l| app_name(&shared, &l.exe));
    show_intercept(
        app,
        &Intercept {
            kind: "pause",
            label: app_name(&shared, &exe),
            attempts: 0,
            profile_name: String::new(),
            elapsed_ms: 0,
            remaining_ms: pause::WAIT_MS,
            back_to,
            keyword: None,
            title: None,
            idle_ms: None,
            ends_at: Some(now + pause::WAIT_MS),
            plan: None,
        },
    );
}

/// "Go on" (after the wait) or "Not now" on the pause card.
#[tauri::command(async)]
pub fn pause_answer(app: AppHandle, shared: State<Shared>, go_on: bool) -> Result<(), String> {
    let now = session::now_ms();
    let pending = {
        let mut p = shared.engine.pause.locked();
        let pending = p.pending.clone().ok_or("Nothing is waiting.")?;
        if go_on && !pause::ready(&pending, now) {
            return Err("A few more seconds.".into());
        }
        p.pending = None;
        if go_on {
            p.allow(&pending.exe, now);
        }
        pending
    };
    {
        let conn = shared.db.locked();
        let _ = pause::log(&conn, &pending.exe, "app", if go_on { "went_on" } else { "turned_back" }, now);
    }
    hide_intercept(&app);
    if go_on {
        winutil::focus_process_window(&pending.pids);
    } else {
        shared.engine.blocker.locked().close_exe(&pending.exe);
        if let Some(last) = shared.engine.last_app.locked().clone() {
            winutil::focus(last.hwnd);
        }
    }
    Ok(())
}

#[tauri::command(async)]
pub fn pause_status(shared: State<Shared>) -> pause::Status {
    pause::status(&shared.engine.pause.locked())
}

#[tauri::command(async)]
pub fn pause_save(app: AppHandle, shared: State<Shared>, config: pause::Config) -> Result<pause::Status, String> {
    {
        let conn = shared.db.locked();
        pause::save(&conn, &config)?;
    }
    shared.engine.pause.locked().config = config;
    let status = pause::status(&shared.engine.pause.locked());
    let _ = app.emit(EV_PAUSE, status.clone());
    crate::browser::push_rules(&app);
    Ok(status)
}

/// A site the extension paused, and what you chose there.
pub fn log_site_pause(app: &AppHandle, site: &str, went_on: bool) {
    let shared = app.state::<Shared>();
    {
        let conn = shared.db.locked();
        let _ = pause::log(&conn, site, "site", if went_on { "went_on" } else { "turned_back" }, session::now_ms());
    }
}

#[tauri::command(async)]
pub fn pause_summary(shared: State<Shared>, from: String, to: String) -> Result<pause::Summary, String> {
    let conn = shared.db.locked();
    let parse = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| format!("{s} is not a date."));
    let days = crate::stats::Days::load(&conn);
    let (f, t) = (parse(&from)?, parse(&to)?);
    pause::summary(&conn, crate::stats::start_ms(&days, f), crate::stats::start_ms(&days, t + chrono::Duration::days(1))).text()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pause_mode_reads_the_distractions_list_only_when_it_changed() {
        // Race review 2026-12-04: one database read a second, for the whole of Pause mode's hours.
        let e = Engine::new();
        let reads = std::cell::Cell::new(0);
        let read = |exe: &'static str| {
            reads.set(reads.get() + 1);
            let d = |kind: &str, value: &str| distractions::Distraction {
                id: 1,
                kind: kind.into(),
                value: value.into(),
                label: None,
                path: None,
                allow: Vec::new(),
            };
            vec![d("app", exe), d("site", "reddit.com")]
        };
        // A catalog app is matched under both OSes' names (Slice 1).
        assert_eq!(e.pause_flags_with(|| read("Discord.exe")), vec!["discord.exe", "com.hnc.discord"]);
        assert_eq!(e.pause_flags_with(|| read("steam.exe")), vec!["discord.exe", "com.hnc.discord"], "cached");
        assert_eq!(reads.get(), 1);
        e.distractions_changed();
        assert_eq!(e.pause_flags_with(|| read("steam.exe")), vec!["steam.exe", "com.valvesoftware.steam"]);
        assert_eq!(reads.get(), 2);
    }

}
