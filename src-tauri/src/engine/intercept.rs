//! The intercept window: the cards a seal, quiet hours, a break or pause mode show over what
//! you tried to open (and the park card), where they sit, and their buttons.

use super::{app_name, Locked, EV_END_EARLY, EV_INTERCEPT, EV_QUIET_PAUSE};
use crate::{winutil, Shared};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, State};

/// What the intercept window shows.
#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Intercept {
    /// "app" / "allowlist": the sealed-app overlay. "title": the corner nudge.
    pub kind: &'static str,
    pub label: String,
    pub attempts: i64,
    pub profile_name: String,
    pub elapsed_ms: i64,
    pub remaining_ms: i64,
    pub back_to: Option<String>,
    pub keyword: Option<String>,
    /// "welcome": the window title you were on when idle began.
    pub title: Option<String>,
    /// "welcome": how long you were idle, and the seal's new end.
    pub idle_ms: Option<i64>,
    pub ends_at: Option<i64>,
    /// The seal's if-then plan, shown on every catch: "If I'm tempted, I'll …".
    pub plan: Option<String>,
}

/// "Back to <app>": hide the overlay and return to the last app that wasn't sealed.
#[tauri::command(async)]
pub fn intercept_return(app: AppHandle, shared: State<Shared>) {
    hide_intercept(&app);
    if let Some(last) = shared.engine.last_app.locked().clone() {
        winutil::focus(last.hwnd);
    }
}

#[tauri::command]
pub fn intercept_hide(app: AppHandle) {
    hide_intercept(&app);
}

/// "Break the seal" from the overlay: open Sanctum on the End early dialog.
#[tauri::command]
pub fn intercept_break(app: AppHandle) {
    hide_intercept(&app);
    crate::window::show_main_window(&app);
    let _ = app.emit(EV_END_EARLY, ());
}

/// The park card: Ctrl Alt P while sealed opens it in the corner, focused for typing.
pub fn show_park(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let Some(view) = shared.engine.view() else { return };
    let payload = Intercept {
        kind: "park",
        label: String::new(),
        attempts: view.attempts,
        profile_name: view.profile_name,
        elapsed_ms: view.elapsed_ms,
        remaining_ms: view.remaining_ms,
        back_to: None,
        keyword: None,
        title: None,
        idle_ms: None,
        ends_at: Some(view.ends_at),
        plan: None,
    };
    show_intercept(app, &payload);
}

pub(super) fn hide_intercept(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("intercept") {
        let _ = w.hide();
    }
}

/// The intercept window's size in logical pixels, per kind. The centre cards are 420px wide in a
/// 520px window (50px each side), tall enough with a plan for the seal ruler and the card's
/// 0 12px 32px shadow, so the shadow is never clipped (redesign, Intercept.dc.html).
fn intercept_size(kind: &str, plan: bool) -> (f64, f64) {
    match kind {
        "title" => (380.0, if plan { 108.0 } else { 84.0 }),
        "welcome" => (400.0, 118.0),
        "park" => (400.0, 132.0),
        _ => (520.0, if plan { 360.0 } else { 330.0 }),
    }
}

pub(super) fn show_intercept(app: &AppHandle, payload: &Intercept) {
    let Some(w) = app.get_webview_window("intercept") else { return };
    let Ok(Some(monitor)) = w.primary_monitor() else { return };
    let scale = monitor.scale_factor();
    let area = monitor.work_area();
    let px = |v: f64| (v * scale).round() as i32;
    let corner = matches!(payload.kind, "title" | "welcome" | "park");
    let (lw, lh) = intercept_size(payload.kind, payload.plan.is_some());
    let (width, height) = (px(lw), px(lh));
    let (x, y) = if corner {
        // Corner nudge, bottom-right above the taskbar.
        (area.position.x + area.size.width as i32 - width - px(16.0), area.position.y + area.size.height as i32 - height - px(16.0))
    } else {
        (area.position.x + (area.size.width as i32 - width) / 2, area.position.y + (area.size.height as i32 - height) / 2)
    };
    let _ = w.set_size(PhysicalSize::new(width as u32, height as u32));
    let _ = w.set_position(PhysicalPosition::new(x, y));
    let _ = app.emit(EV_INTERCEPT, payload.clone());
    let _ = w.show();
    let _ = w.set_always_on_top(true);
    // The park card takes the keyboard so you can type; the other corner cards never steal it.
    if !corner || payload.kind == "park" {
        let _ = w.set_focus();
    }
}

/// "Pause 15 min" on the quiet overlay: open Sanctum on the pause dialog.
#[tauri::command]
pub fn intercept_quiet_pause(app: AppHandle) {
    hide_intercept(&app);
    crate::window::show_main_window(&app);
    let _ = app.emit(EV_QUIET_PAUSE, ());
}

pub(super) fn make_intercept(shared: &Shared, kind: &'static str, label: String, attempts: i64, keyword: Option<String>) -> Intercept {
    let (profile_name, elapsed_ms, remaining_ms, plan) = shared
        .engine
        .active
        .locked()
        .as_ref()
        .map(|a| {
            let v = a.view();
            (v.profile_name, v.elapsed_ms, v.remaining_ms, v.plan)
        })
        .unwrap_or_default();
    let back_to = shared.engine.last_app.locked().as_ref().map(|l| app_name(shared, &l.exe));
    Intercept { kind, label, attempts, profile_name, elapsed_ms, remaining_ms, back_to, keyword, title: None, idle_ms: None, ends_at: None, plan }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intercept_window_fits_the_card_and_its_shadow() {
        // 520x360 with a plan (was 480x320): the 420px card keeps 50px each side.
        assert_eq!(intercept_size("app", true), (520.0, 360.0));
        assert_eq!(intercept_size("allowlist", false), (520.0, 330.0));
        assert_eq!(intercept_size("quiet", false), (520.0, 330.0));
        assert_eq!(intercept_size("pause", false), (520.0, 330.0));
        // Corner cards keep their sizes.
        assert_eq!(intercept_size("title", true), (380.0, 108.0));
        assert_eq!(intercept_size("welcome", false), (400.0, 118.0));
        assert_eq!(intercept_size("park", false), (400.0, 132.0));
    }
}
