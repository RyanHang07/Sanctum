//! The crate root: the module list, the state commands share (`Shared`), and `run`, which sets up
//! Tauri, the background threads and the windows.

mod activity;
mod apps;
mod backup;
mod blocker;
pub mod bridge;
mod browser;
mod classify;
mod cloud;
mod cmd;
mod db;
mod devices;
mod distractions;
mod dnd;
mod engine;
mod gcal;
mod keys;
pub mod guard;
mod ladder;
mod unlock;
mod updates;
mod launcher;
mod live;
mod live_run;
mod live_seal;
mod notes;
mod note_windows;
mod focus;
mod pause;
mod review;
mod insights;
mod journal;
mod note_images;
mod note_share;
mod planner;
mod profiles;
mod quiet;
mod session;
mod startup;
mod stats;
mod pairing;
mod snapshot;
mod sync;
mod sync_server;
mod vault;
mod tamper;
mod trackers;
mod tray;
mod window;
mod winutil;

use crate::engine::Locked;
use crate::window::{show_main_window, CloseAction};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{Emitter, Manager, WindowEvent};

/// Passed by the autostart entry so we can tell a login launch from a manual one.
pub const AUTOSTART_ARG: &str = "--autostart";

/// A test build's own name (SANCTUM_INSTANCE at build time, scripts/synctest/README.md), empty
/// in every normal build. A tagged build keeps its own Credential Manager entries and leaves the
/// browsers' extension bridge to the Sanctum you use.
pub(crate) const INSTANCE: &str = env!("SANCTUM_INSTANCE");

/// Mirror of the frontend store's state. The UI owns it and pushes changes here
/// so the tray and close handling can enforce the sealed rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AppState {
    Open,
    Sealed,
    Event,
}

pub struct Shared {
    pub db: Mutex<rusqlite::Connection>,
    pub db_path: PathBuf,
    pub app_state: Mutex<AppState>,
    /// Installed-app scan, cached until the picker asks for a refresh.
    pub apps: Mutex<Option<Vec<apps::InstalledApp>>>,
    pub icons: Mutex<HashMap<String, Option<String>>>,
    pub engine: engine::Engine,
    pub activity: activity::State,
    pub gcal: gcal::State,
    pub browser: browser::State,
    pub cloud: cloud::State,
    pub unlock: unlock::State,
    pub checkins: trackers::State,
    pub tamper: tamper::State,
    pub journal: journal::State,
    /// A downloaded update waiting for its click.
    pub update: updates::Ready,
    /// Which database `db` is: bumped by Start over and Restore (2026-11-17).
    pub db_generation: db::Generation,
}

impl Shared {
    pub fn sealed(&self) -> bool {
        *self.app_state.locked() == AppState::Sealed
    }

    /// After Start over or Restore swapped the database, called with `db` still locked
    /// (2026-11-17): work begun on the old one is told, and the activity tracker forgets the
    /// rows it was growing there (their ids mean other rows now).
    pub fn replaced(&self) {
        self.db_generation.bump();
        *self.activity.tracker.locked() = activity::Tracker::default();
        self.gcal.wake();
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Must be registered first: a second launch focuses the existing window instead.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_main_window(app)))
        // Images in notes, from the database (src/note_images.rs).
        .register_uri_scheme_protocol(note_images::SCHEME, |ctx, request| note_images::serve(ctx.app_handle(), &request))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_autostart::init(
            tauri_plugin_autostart::MacosLauncher::LaunchAgent,
            Some(vec![AUTOSTART_ARG]),
        ))
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir)?;
            updates::install_panic_hook(&dir);
            // Dev builds keep their own database so sample data never reaches a real install.
            let db_path = dir.join(if cfg!(debug_assertions) { "sanctum-dev.db" } else { "sanctum.db" });
            let backups = dir.join("Backups before updates");
            let conn = match db::open_at_launch(&db_path, &backups, &backup::stamp(chrono::Local::now())) {
                Ok(c) => c,
                Err(e) => fatal(&e, Some(&dir)),
            };
            classify::seed_from_catalog(&conn)?;
            // The guard brought Sanctum back mid-seal: log it (the seal resumes below).
            if std::env::args().any(|a| a == guard::RESTART_ARG) {
                let _ = guard::log_restart(&conn, session::now_ms(), tamper::uptime_ms());
            }

            // Start with Windows is on by default (SPEC 4.11 step 6). The startup entry is
            // rewritten on every launch, so an update or reinstall can't lose it; the
            // on/off switch is Windows' own (src/startup.rs).
            startup::ensure(app.handle());
            // Images no note uses any more (a day old or older).
            let _ = note_images::sweep(&conn, session::now_ms());
            let start_in_tray = std::env::args().any(|a| a == AUTOSTART_ARG)
                && db::get_setting(&conn, "on_login")?.as_deref() == Some("tray");

            app.manage(Shared {
                db: Mutex::new(conn),
                db_path,
                app_state: Mutex::new(AppState::Open),
                apps: Mutex::new(None),
                icons: Mutex::new(HashMap::new()),
                engine: engine::Engine::new(),
                activity: activity::State::new(),
                gcal: gcal::State::new(),
                browser: browser::State::new(),
                cloud: cloud::State::new(),
                unlock: unlock::State::default(),
                checkins: trackers::State::new(),
                tamper: tamper::State::default(),
                journal: journal::State::default(),
                update: updates::Ready::default(),
                db_generation: db::Generation::default(),
            });
            app.manage(note_windows::Open::default());
            app.manage(devices::State::default());
            app.manage(live_run::State::default());
            // Windows are created here, not by Tauri, so no page can call a command before
            // Shared is managed (that panics inside WebView2 and aborts the app).
            for cfg in app.config().app.windows.clone() {
                tauri::WebviewWindowBuilder::from_config(app.handle(), &cfg)?.build()?;
            }
            tray::create(app.handle())?;
            // Shared-note links that expired while Sanctum was closed come down.
            note_share::sweep_expired(app.handle());
            tray::spawn_pulse(app.handle().clone());
            engine::load_quiet(app.handle());
            engine::load_pause(app.handle());
            engine::resume_on_startup(app.handle());
            // Sanctum closed mid-seal last time: give Do Not Disturb back if no seal resumed.
            if !app.state::<Shared>().sealed() {
                let handle = app.handle().clone();
                std::thread::spawn(move || dnd::restore(&handle));
            }
            engine::spawn_loop(app.handle().clone());
            engine::spawn_watch(app.handle().clone());
            activity::spawn(app.handle().clone());
            gcal::spawn(app.handle().clone());
            trackers::spawn(app.handle().clone());
            devices::spawn_recovery(app.handle().clone());
            live_run::spawn(app.handle().clone());
            // The browser extension. A failure here leaves app blocking untouched. A test
            // build leaves the browsers pointed at the Sanctum you use.
            if INSTANCE.is_empty() {
                if let Err(e) = browser::register(&dir) {
                    eprintln!("browser bridge registration failed: {e}");
                }
            }
            if let Err(e) = browser::start(app.handle(), &dir) {
                eprintln!("browser bridge server failed: {e}");
            }
            browser::spawn_watch(app.handle().clone());
            updates::spawn_background(app.handle().clone());

            // On login, open Home by default; "Start in tray" keeps the window hidden.
            if !start_in_tray {
                show_main_window(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| match (window.label(), event) {
            // A note in its own window (2026-11-20): saved place, closing, and the open list.
            (label, _) if note_windows::id_of(label).is_some() => note_windows::on_event(window, event),
            ("main", WindowEvent::CloseRequested { api, .. }) => {
                api.prevent_close();
                let app = window.app_handle();
                let shared = app.state::<Shared>();
                let saved = Some(shared.db.locked())
                    .and_then(|c| db::get_setting(&c, "close_action").ok().flatten());
                match window::resolve_close(shared.sealed(), saved.as_deref()) {
                    CloseAction::Tray => {
                        let _ = window.hide();
                    }
                    CloseAction::Quit => window::quit_via_window(app),
                    CloseAction::Ask => {
                        let _ = app.emit("sanctum://close-requested", ());
                    }
                }
            }
            ("tray-panel", WindowEvent::Focused(false)) => tray::hide_panel(window.app_handle()),
            // Leaving the window pauses the ladder's waits; coming back resumes them.
            ("main", WindowEvent::Focused(focused)) => {
                if window.app_handle().try_state::<Shared>().is_some() {
                    if *focused {
                        unlock::returned_to_window(window.app_handle());
                        live_run::wake_on_focus(window.app_handle());
                    } else {
                        unlock::left_window(window.app_handle());
                    }
                }
            }
            ("compact", WindowEvent::Moved(pos)) => {
                // Remember where it was dragged, relative to top middle.
                let Some(w) = window.app_handle().get_webview_window("compact") else { return };
                let Some(geo) = window::compact_geometry(&w) else { return };
                let (x0, y0) = window::compact_anchor(&geo);
                // Windows move while they're created, before setup has managed Shared.
                let Some(shared) = window.app_handle().try_state::<Shared>() else { return };
                {
                    let conn = shared.db.locked();
                    let _ = db::set_setting(&conn, "compact_offset", &format!("{},{}", pos.x - x0, pos.y - y0));
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            db::commands::db_status,
            db::commands::get_setting,
            db::commands::set_setting,
            window::commands::set_app_state,
            window::commands::hide_to_tray,
            window::commands::quit_app,
            window::commands::request_quit,
            window::commands::show_compact,
            window::commands::show_main,
            window::commands::toggle_fullscreen,
            profiles::commands::list_profiles,
            profiles::commands::create_profile,
            profiles::commands::update_profile,
            profiles::commands::delete_profile,
            profiles::commands::add_rule,
            profiles::commands::remove_rule,
            distractions::commands::list_distractions,
            distractions::commands::add_distraction,
            distractions::commands::remove_distraction,
            distractions::commands::add_distraction_allow,
            distractions::commands::remove_distraction_allow,
            distractions::commands::distraction_suggestions,
            browser::browser_status,
            guard::commands::guard_status,
            db::commands::reset_all,
            notes::list_notes,
            notes::save_note,
            notes::pin_note,
            notes::delete_note,
            note_windows::note_window_open,
            note_windows::note_window_close,
            note_windows::note_window_list,
            updates::update_check,
            startup::startup_status,
            startup::set_startup,
            note_images::save_note_image,
            note_share::share_note,
            note_share::update_note_share,
            note_share::stop_note_share,
            journal::journal_status,
            journal::journal_get,
            journal::journal_save,
            journal::journal_written,
            journal::journal_set_lock,
            journal::journal_unlock_pin,
            journal::journal_unlock_hello,
            journal::journal_lock,
            journal::journal_search,
            journal::journal_export,
            updates::update_install,
            updates::update_ready,
            updates::update_apply,
            updates::open_site,
            insights::stats_sessions,
            insights::stats_session,
            insights::stats_sessions_csv,
            insights::stats_activity,
            insights::stats_reclassify,
            insights::stats_day,
            insights::stats_recap,
            focus::focus_prepare,
            focus::focus_set_plan,
            focus::focus_park,
            focus::focus_park_hotkey,
            focus::focus_wrap,
            updates::app_version,
            updates::diagnostics,
            guard::commands::guard_install,
            guard::commands::guard_uninstall,
            cloud::commands::cloud_status,
            cloud::commands::cloud_sign_in_google,
            cloud::commands::cloud_sign_up,
            cloud::commands::cloud_sign_in_password,
            cloud::commands::cloud_send_code,
            cloud::commands::cloud_confirm,
            cloud::commands::cloud_reset_password,
            cloud::commands::cloud_cancel_sign_in,
            cloud::commands::cloud_sign_out,
            cloud::commands::cloud_partner,
            cloud::commands::cloud_create_invite,
            cloud::commands::cloud_cancel_invite,
            cloud::commands::cloud_email_invite,
            cloud::commands::cloud_request_removal,
            browser::browser_open_extension_dir,
            browser::browser_set_theme,
            window::commands::set_tray_theme,
            apps::commands::list_installed_apps,
            apps::commands::app_icon,
            launcher::commands::launch_profile,
            engine::seal::get_session,
            engine::seal::preview_seal,
            engine::seal::start_session,
            engine::quiet::quiet_status,
            review::review_week_target,
            review::review_set_week_target,
            review::review_save,
            review::review_suggestions,
            review::review_recap_shown,
            engine::pausing::pause_status,
            engine::pausing::pause_save,
            engine::pausing::pause_answer,
            engine::pausing::pause_summary,
            engine::brk::break_start,
            engine::brk::break_end,
            engine::brk::break_status,
            dnd::dnd_status,
            guard::commands::guard_close_elevated,
            cloud::commands::cloud_delete_account,
            backup::export_data,
            backup::backup_create,
            backup::backup_list,
            backup::backup_restore,
            live_run::sync_status,
            live_run::sync_remote_seals,
            live_run::focus_minutes_live,
            devices::sync_catch_up,
            devices::devices_status,
            devices::devices_rename,
            devices::devices_remove,
            devices::devices_set_category,
            devices::devices_start_sync,
            devices::devices_save_recovery_key,
            devices::devices_offer,
            devices::devices_offer_poll,
            devices::devices_offer_cancel,
            devices::devices_join_code,
            devices::devices_join_poll,
            devices::devices_recover,
            devices::devices_join_cancel,
            devices::devices_join_confirm,
            backup::data_reveal,
            dnd::dnd_set_enabled,
            dnd::dnd_set_quiet,
            engine::quiet::quiet_save,
            engine::quiet::quiet_pause,
            engine::quiet::quiet_resume,
            engine::intercept::intercept_quiet_pause,
            unlock::ladder_open,
            unlock::ladder_view,
            unlock::ladder_reason,
            unlock::ladder_continue,
            unlock::ladder_retype,
            unlock::ladder_request,
            unlock::ladder_finish_solo,
            unlock::ladder_cancel,
            unlock::emergency_unlock,
            engine::seal::focus_minutes_since,
            engine::intercept::intercept_return,
            engine::intercept::intercept_hide,
            engine::intercept::intercept_break,
            classify::commands::list_class_rules,
            classify::commands::add_class_rule,
            classify::commands::set_class_rule_category,
            classify::commands::remove_class_rule,
            activity::commands::activity_summary,
            stats::stats_overview,
            trackers::list_trackers,
            trackers::save_tracker,
            trackers::delete_tracker,
            trackers::tracker_entries,
            trackers::log_entries,
            trackers::delete_tracker_entry,
            trackers::list_checkins_cmd,
            trackers::save_checkin_cmd,
            trackers::delete_checkin_cmd,
            trackers::checkin_pending,
            trackers::checkin_answer,
            trackers::next_checkin,
            planner::commands::list_routines,
            planner::commands::save_routine,
            planner::commands::delete_routine,
            planner::commands::list_routine_checks,
            planner::commands::set_routine_done,
            planner::commands::set_routine_progress,
            planner::commands::list_todos,
            planner::commands::save_todo,
            planner::commands::set_todo_done,
            planner::commands::delete_todo,
            planner::commands::reorder_routines,
            planner::commands::reorder_todos,
            gcal::commands::gcal_status,
            gcal::commands::gcal_connect,
            gcal::commands::gcal_cancel_connect,
            gcal::commands::gcal_disconnect,
            gcal::commands::gcal_remove_calendar,
            gcal::commands::gcal_leftovers,
            gcal::commands::gcal_remove_leftovers,
            gcal::commands::gcal_calendars,
            gcal::commands::gcal_set_selected,
            gcal::commands::gcal_events,
            gcal::commands::gcal_sync_now,
            gcal::commands::gcal_save_event,
            gcal::commands::gcal_delete_event,
            gcal::commands::gcal_open
        ])
        .run(tauri::generate_context!())
        .unwrap_or_else(|e| fatal(&format!("Sanctum couldn't start: {e}"), None));
}

/// A start that can't go on (2026-11-17: these used to panic with no word to the user). Says why
/// in a native message box, keeps it in the logs folder when there is one, and exits.
fn fatal(message: &str, app_data: Option<&std::path::Path>) -> ! {
    if let Some(dir) = app_data {
        let logs = updates::logs_dir(dir);
        let _ = std::fs::create_dir_all(&logs);
        let _ = std::fs::write(logs.join(format!("startup-{}.log", chrono::Local::now().format("%Y%m%d-%H%M%S"))), message);
    }
    #[cfg(windows)]
    {
        use windows::core::PCWSTR;
        use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        let (text, title) = (wide(message), wide("Sanctum"));
        unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), PCWSTR(title.as_ptr()), MB_OK | MB_ICONERROR) };
    }
    #[cfg(not(windows))]
    eprintln!("{message}");
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Rust source file in the crate, with its path.
    fn sources() -> Vec<(String, String)> {
        fn walk(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else if p.extension().is_some_and(|x| x == "rs") {
                    out.push((p.display().to_string(), std::fs::read_to_string(&p).unwrap()));
                }
            }
        }
        let mut out = Vec::new();
        walk(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
        out
    }

    /// Commands that stay on the main thread: they show, hide or open windows and pages, read
    /// nothing behind a lock, and return at once.
    const MAIN_THREAD: &[&str] = &[
        "app_version", "browser_open_extension_dir", "cloud_sign_in_google", "data_reveal", "focus_park_hotkey", "gcal_cancel_connect",
        "gcal_open", "hide_to_tray", "intercept_break", "intercept_hide", "intercept_quiet_pause", "note_window_close", "open_site",
        "set_startup", "set_tray_theme", "show_compact", "show_main", "startup_status", "sync_remote_seals", "sync_status", "toggle_fullscreen",
    ];

    #[test]
    fn commands_run_off_the_main_thread() {
        // Race review 2026-12-04 (an AppHang in v0.5.0): a plain `#[tauri::command] fn` runs on
        // the main thread, so one waiting on the database or the blocker froze the window while
        // sync or a watcher held it. A new command is async or `(async)`, or joins the list
        // above on purpose.
        let mut found = Vec::new();
        for (path, src) in sources() {
            let lines: Vec<&str> = src.lines().collect();
            for (i, l) in lines.iter().enumerate() {
                if l.trim() != "#[tauri::command]" {
                    continue;
                }
                let sig = lines.get(i + 1).copied().unwrap_or_default();
                if sig.contains("async fn") {
                    continue;
                }
                let name = sig.split("fn ").nth(1).and_then(|r| r.split('(').next()).unwrap_or_default().to_string();
                if !MAIN_THREAD.contains(&name.as_str()) {
                    found.push(format!("{path}:{}: {name}", i + 2));
                }
            }
        }
        assert!(found.is_empty(), "main-thread commands; mark them #[tauri::command(async)]:\n{}", found.join("\n"));
    }

    #[test]
    fn window_titles_are_read_without_a_message() {
        // GetWindowText(Length) sends the window a message and waits for its thread: for
        // Sanctum's own window that's the main thread, which a watcher holding a lock must
        // never wait on (race review 2026-12-04). InternalGetWindowText sends none.
        for (path, src) in sources() {
            if path.ends_with("lib.rs") {
                continue;
            }
            for call in ["GetWindowTextW", "GetWindowTextLengthW", "GetWindowTextA"] {
                assert!(!src.contains(call), "{path} calls {call}");
            }
        }
    }

    /// Lines of code a file may hold before its tests (decided 2026-12-04): past it, split it by job.
    const MAX_LINES: usize = 800;
    /// Files still over it, at their size when the guard went in. They may only shrink, and leave the
    /// list once they're under it.
    const OVER: &[(&str, usize)] = &[("gcal/sync.rs", 882), ("guard.rs", 1092)];

    #[test]
    fn no_file_grows_past_800_lines() {
        let mut found = Vec::new();
        for (path, src) in sources() {
            let path = path.replace('\\', "/");
            let rel = path.rsplit_once("/src/").map_or(path.as_str(), |(_, r)| r);
            if rel == "tests.rs" || rel.ends_with("/tests.rs") {
                continue;
            }
            let lines: Vec<&str> = src.lines().collect();
            let code = lines.windows(2).position(|w| w[0] == "#[cfg(test)]" && w[1].starts_with("mod tests")).unwrap_or(lines.len());
            match OVER.iter().find(|(p, _)| *p == rel) {
                Some((_, limit)) if code > *limit => found.push(format!("{rel}: {code} lines, up from {limit}")),
                Some((_, limit)) if code <= MAX_LINES => found.push(format!("{rel}: {code} lines, under {MAX_LINES}: take it off OVER (was {limit})")),
                Some(_) => {}
                None if code > MAX_LINES => found.push(format!("{rel}: {code} lines, over {MAX_LINES}")),
                None => {}
            }
        }
        assert!(found.is_empty(), "split these by job:\n{}", found.join("\n"));
    }

    #[test]
    fn app_state_matches_frontend_names() {
        let s: AppState = serde_json::from_str("\"sealed\"").unwrap();
        assert_eq!(s, AppState::Sealed);
        assert_eq!(serde_json::to_string(&AppState::Event).unwrap(), "\"event\"");
    }
}
