//! The app's windows: showing main and the compact timer, where the timer sits, what closing
//! main does, and quitting. lib.rs routes the window events here.

use crate::engine::Locked;
use crate::{db, note_windows, Shared};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) mod commands;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum CloseAction {
    Ask,
    Tray,
    Quit,
}

/// Same rule as `resolveClose` in src/state/appState.ts: a saved Quit goes to the tray while sealed.
pub(crate) fn resolve_close(sealed: bool, saved: Option<&str>) -> CloseAction {
    match saved {
        Some("tray") => CloseAction::Tray,
        Some("quit") if sealed => CloseAction::Tray,
        Some("quit") => CloseAction::Quit,
        _ => CloseAction::Ask,
    }
}

/// The Dock icon on a Mac (Slice 7, decided 2026-12-07): shown while the main window, the
/// compact timer or a note window is open; hidden when only the menu bar icon is left.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn dock_shown(main: bool, compact: bool, notes: usize) -> bool {
    main || compact || notes > 0
}

/// Sets the Dock icon from what's open now. Does nothing off a Mac.
pub fn sync_dock(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let visible = |w: &tauri::WebviewWindow| w.is_visible().unwrap_or(false);
        let open = |label: &str| app.get_webview_window(label).is_some_and(|w| visible(&w));
        let notes = app.webview_windows().iter().filter(|(l, w)| l.starts_with("note") && visible(w)).count();
        let policy = if dock_shown(open("main"), open("compact"), notes) { tauri::ActivationPolicy::Regular } else { tauri::ActivationPolicy::Accessory };
        let _ = app.set_activation_policy(policy);
    }
    #[cfg(not(target_os = "macos"))]
    let _ = app;
}

pub fn show_main_window(app: &AppHandle) {
    COMPACT_WAS_LAST.store(false, std::sync::atomic::Ordering::Relaxed);
    for label in ["compact", "tray-panel"] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.hide();
        }
    }
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    sync_dock(app);
}

pub fn show_compact_window(app: &AppHandle) {
    COMPACT_WAS_LAST.store(true, std::sync::atomic::Ordering::Relaxed);
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    let Some(w) = app.get_webview_window("compact") else { return };
    if let Some(geo) = compact_geometry(&w) {
        let saved = Some(app.state::<Shared>().db.locked())
            .and_then(|c| db::get_setting(&c, "compact_offset").ok().flatten())
            .and_then(|s| parse_pair(&s))
            .unwrap_or((0, 0));
        let (x, y) = compact_position(&geo, saved);
        let _ = w.set_position(tauri::PhysicalPosition::new(x, y));
    }
    let _ = w.show();
    let _ = w.set_focus();
    sync_dock(app);
}

/// Work area of the primary screen plus the timer's size, all in physical pixels.
pub(crate) struct CompactGeometry {
    area: (i32, i32, i32, i32),
    size: (i32, i32),
    margin: i32,
}

pub(crate) fn compact_geometry(w: &tauri::WebviewWindow) -> Option<CompactGeometry> {
    let m = w.primary_monitor().ok()??;
    let a = m.work_area();
    let s = w.outer_size().ok()?;
    Some(CompactGeometry {
        area: (a.position.x, a.position.y, a.size.width as i32, a.size.height as i32),
        size: (s.width as i32, s.height as i32),
        margin: (12.0 * m.scale_factor()).round() as i32,
    })
}

/// Home spot for the compact timer: top middle of the primary screen.
pub(crate) fn compact_anchor(g: &CompactGeometry) -> (i32, i32) {
    let (ax, ay, aw, _) = g.area;
    (ax + (aw - g.size.0) / 2, ay + g.margin)
}

/// Top middle plus the offset it was last dragged by. Falls back to top middle if that
/// would put the timer off screen (e.g. after a monitor change).
fn compact_position(g: &CompactGeometry, offset: (i32, i32)) -> (i32, i32) {
    let (x0, y0) = compact_anchor(g);
    let (x, y) = (x0 + offset.0, y0 + offset.1);
    let (ax, ay, aw, ah) = g.area;
    let fits = x >= ax && y >= ay && x + g.size.0 <= ax + aw && y + g.size.1 <= ay + ah;
    if fits { (x, y) } else { (x0, y0) }
}

fn parse_pair(s: &str) -> Option<(i32, i32)> {
    let (x, y) = s.split_once(',')?;
    Some((x.trim().parse().ok()?, y.trim().parse().ok()?))
}

pub(crate) use crate::quit_reason::QuitReason;

/// Whether to refuse a quit the OS sent (`RunEvent::ExitRequested`, Mac support Slice 0,
/// 2026-12-06). `code` is Some when Sanctum itself called `exit` (after saving, the updater's
/// restart), which always goes through; None when the person or the OS asked. While sealed the
/// person's quit (Cmd+Q, Dock › Quit) is refused, as the tray's Quit is; logging out,
/// restarting and shutting down go through and the seal resumes on the next start.
pub(crate) fn should_block_exit(sealed: bool, code: Option<i32>, reason: QuitReason) -> bool {
    sealed && code.is_none() && reason == QuitReason::User
}

/// Which window a Dock click brings back (`RunEvent::Reopen`).
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) enum Reopen {
    Main,
    Compact,
}

/// A quit the person asked for (not Sanctum's own exit, not log out or shutdown) goes through
/// `quit_via_window`, which saves before exiting. Log out and shutdown exit at once.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn quit_saves_first(code: Option<i32>, reason: QuitReason) -> bool {
    code.is_none() && reason == QuitReason::User
}

/// A Dock click with no window showing brings one back: the compact timer if a seal is on and it
/// was the last one shown, otherwise the main window. With a window showing, the Mac just brings
/// Sanctum forward.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn reopen_target(has_visible_windows: bool, sealed: bool, compact_was_last: bool) -> Option<Reopen> {
    match (has_visible_windows, sealed && compact_was_last) {
        (true, _) => None,
        (false, true) => Some(Reopen::Compact),
        (false, false) => Some(Reopen::Main),
    }
}

/// Whether the compact timer, not the main window, was the last one shown (for a Dock click).
static COMPACT_WAS_LAST: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub(crate) fn compact_was_last() -> bool {
    COMPACT_WAS_LAST.load(std::sync::atomic::Ordering::Relaxed)
}

/// Quits by way of the main window, which saves what's still waiting (typing, deletes in
/// their undo window) and then calls quit_app. If the window doesn't answer, quits anyway.
pub fn quit_via_window(app: &AppHandle) {
    if app.state::<Shared>().sealed() {
        return;
    }
    if app.get_webview_window("main").is_none() || app.emit_to("main", "sanctum://quit", ()).is_err() {
        note_windows::exit_after_saving(app);
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        // Main didn't answer: note windows still get their chance to save.
        note_windows::exit_after_saving(&app);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dock_quit_saves_first_but_sanctums_own_exit_and_shutdown_dont_wait() {
        assert!(quit_saves_first(None, QuitReason::User));
        assert!(!quit_saves_first(Some(0), QuitReason::User), "quit_via_window's own exit");
        assert!(!quit_saves_first(None, QuitReason::LogOut));
        assert!(!quit_saves_first(None, QuitReason::ShutDown));
    }

    #[test]
    fn the_dock_icon_goes_only_when_nothing_but_the_menu_bar_icon_is_left() {
        assert!(dock_shown(true, false, 0));
        assert!(dock_shown(false, true, 0));
        assert!(dock_shown(false, false, 2));
        assert!(!dock_shown(false, false, 0));
    }

    #[test]
    fn close_goes_to_tray_while_sealed() {
        assert_eq!(resolve_close(true, Some("quit")), CloseAction::Tray);
        assert_eq!(resolve_close(true, Some("tray")), CloseAction::Tray);
        assert_eq!(resolve_close(true, Some("ask")), CloseAction::Ask);
        assert_eq!(resolve_close(false, Some("quit")), CloseAction::Quit);
        assert_eq!(resolve_close(false, None), CloseAction::Ask);
    }

    // Mac support, Slice 0 (2026-12-06): Cmd+Q and Dock › Quit can't end a seal, but Sanctum's
    // own exits and the Mac logging out or shutting down always go through.
    #[test]
    fn a_quit_the_person_asks_for_is_refused_only_while_sealed() {
        assert!(should_block_exit(true, None, QuitReason::User));
        assert!(!should_block_exit(false, None, QuitReason::User));
    }

    #[test]
    fn sanctums_own_exit_is_never_refused() {
        // Quit after saving exits with 0; the updater's restart with its own code.
        for code in [0, 1, i32::MAX] {
            assert!(!should_block_exit(true, Some(code), QuitReason::User), "{code}");
            assert!(!should_block_exit(false, Some(code), QuitReason::User), "{code}");
        }
    }

    #[test]
    fn logging_out_restarting_and_shutting_down_go_through_even_while_sealed() {
        // Refusing would leave "Sanctum interrupted log out" on screen; the seal resumes on the
        // next start, as after a Windows shutdown.
        for r in [QuitReason::LogOut, QuitReason::Restart, QuitReason::ShutDown] {
            assert!(!should_block_exit(true, None, r), "{r:?}");
        }
    }

    #[test]
    fn a_dock_click_brings_back_a_window_only_when_none_shows() {
        assert_eq!(reopen_target(true, false, false), None);
        assert_eq!(reopen_target(true, true, true), None);
        assert_eq!(reopen_target(false, false, false), Some(Reopen::Main));
        // Not sealed: there's no compact timer to go back to.
        assert_eq!(reopen_target(false, false, true), Some(Reopen::Main));
        assert_eq!(reopen_target(false, true, false), Some(Reopen::Main));
        assert_eq!(reopen_target(false, true, true), Some(Reopen::Compact));
    }

    #[test]
    fn compact_timer_sits_top_middle() {
        // 1920x1040 work area, 300x58 timer at 100% scale.
        let g = CompactGeometry { area: (0, 0, 1920, 1040), size: (300, 58), margin: 12 };
        assert_eq!(compact_position(&g, (0, 0)), (810, 12));
        assert_eq!(compact_position(&g, (200, 40)), (1010, 52));
        // An offset that would leave the screen snaps back to top middle.
        assert_eq!(compact_position(&g, (2000, 0)), (810, 12));
        // Secondary layouts: work area not at the origin.
        let g = CompactGeometry { area: (-1920, 0, 1920, 1080), size: (450, 87), margin: 18 };
        assert_eq!(compact_position(&g, (0, 0)), (-1920 + 735, 18));
        assert_eq!(parse_pair("-20, 7"), Some((-20, 7)));
        assert_eq!(parse_pair("junk"), None);
    }
}
