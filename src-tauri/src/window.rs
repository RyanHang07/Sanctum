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

pub fn show_main_window(app: &AppHandle) {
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
}

pub fn show_compact_window(app: &AppHandle) {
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
    fn close_goes_to_tray_while_sealed() {
        assert_eq!(resolve_close(true, Some("quit")), CloseAction::Tray);
        assert_eq!(resolve_close(true, Some("tray")), CloseAction::Tray);
        assert_eq!(resolve_close(true, Some("ask")), CloseAction::Ask);
        assert_eq!(resolve_close(false, Some("quit")), CloseAction::Quit);
        assert_eq!(resolve_close(false, None), CloseAction::Ask);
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
