//! Google Calendar, for the window (see crate::cmd for the layout): connecting, clean up, and
//! the events Week shows and edits.

use super::lease::{Reader, Role};
use super::runner::{lease_still_mine, Turn};
use super::{emit, err, http, oauth, remove_calendar, secret, shared, sign_out, status, sync, with_api, with_conn, Fail, Status, SIGN_IN_TIMEOUT, WINDOW_AHEAD, WINDOW_BACK};
use crate::engine::Locked;
use crate::{db, planner};
use serde::Deserialize;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};
use tauri::AppHandle;

#[tauri::command(async)]
pub fn gcal_status(app: AppHandle) -> Status {
    status(&app)
}

#[tauri::command]
pub async fn gcal_connect(app: AppHandle) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || connect(&app)).await.map_err(err)?
}

fn connect(app: &AppHandle) -> Result<Status, String> {
    if !oauth::configured() {
        return Err("This build has no Google OAuth client. Add it to src-tauri/.env and rebuild.".into());
    }
    let st = &shared(app).gcal;
    if st.connecting.swap(true, Ordering::SeqCst) {
        return Err("Already connecting. Finish signing in in your browser.".into());
    }
    st.cancel.store(false, Ordering::SeqCst);
    *st.error.locked() = None;
    emit(app);
    let result = sign_in(app);
    st.connecting.store(false, Ordering::SeqCst);
    st.wake();
    emit(app);
    result.map(|_| status(app))
}

fn sign_in(app: &AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).map_err(err)?;
    let redirect = format!("http://127.0.0.1:{}", listener.local_addr().map_err(err)?.port());
    let pkce = oauth::pkce();
    let state = oauth::new_state();
    app.opener()
        .open_url(oauth::auth_url(&redirect, &pkce.challenge, &state), None::<&str>)
        .map_err(|_| "Couldn't open your browser to sign in.".to_string())?;
    let code = oauth::wait_for_code(&listener, &state, SIGN_IN_TIMEOUT, &shared(app).gcal.cancel)?;
    let http = http();
    let tokens = oauth::exchange(&http, &code, &pkce.verifier, &redirect).map_err(err)?;
    let refresh = tokens.refresh_token.clone().ok_or("Google didn't grant offline access. Try again.")?;
    secret::save(&refresh)?;
    let email = tokens.id_token.as_deref().and_then(oauth::email_from_id_token).unwrap_or_else(|| "Google account".into());
    *shared(app).gcal.access.locked() = Some((tokens.access_token, Instant::now() + Duration::from_secs(tokens.expires_in)));
    with_conn(app, |c| {
        let first = !sync::connected(c);
        db::set_setting(c, sync::K_ACCOUNT, &email)?;
        c.execute("DELETE FROM settings WHERE key = ?1", [sync::K_RECONNECT])?;
        if first {
            sync::backfill(c)?;
        }
        Ok(())
    })
    .map_err(err)
}

#[tauri::command]
pub fn gcal_cancel_connect(app: AppHandle) {
    shared(&app).gcal.cancel.store(true, Ordering::SeqCst);
}

/// Signs out and keeps the Sanctum calendar in Google (decided 2026-09-29).
#[tauri::command]
pub async fn gcal_disconnect(app: AppHandle) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || sign_out(&app)).await.map_err(err)?
}

/// Deletes the Sanctum calendar from Google, then signs out.
#[tauri::command]
pub async fn gcal_remove_calendar(app: AppHandle) -> Result<Status, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let s = shared(&app);
        let syncs = crate::vault::owner().is_some();
        let (role, holder) = (s.gcal.role.locked().clone(), s.gcal.holder_name.locked().clone());
        remove_allowed(role.as_ref(), syncs, holder.as_deref())?;
        if syncs {
            lease_still_mine(&app)?;
        }
        remove_calendar(&app)
    })
    .await
    .map_err(err)?
}

const SYNCING: &str = "Sanctum is syncing. Try again in a moment.";

/// Removing the Sanctum calendar deletes it for every device that shares it, so on a device that syncs
/// it runs only where the calendar is written from.
fn remove_allowed(role: Option<&Role>, syncs: bool, holder: Option<&str>) -> Result<(), String> {
    if !syncs {
        return Ok(());
    }
    match role {
        Some(Role::Holder { .. } | Role::Alone) => Ok(()),
        Some(Role::Reader(Reader::Other(_))) => Err(format!("{} syncs your calendar. Remove it there.", holder.unwrap_or("Another device"))),
        Some(Role::Reader(Reader::OtherAccount)) => Err("This device uses a different Google account than your other devices.".into()),
        _ => Err(SYNCING.into()),
    }
}

/// A debug build keeps its own database on the same Google account, so the installed app's
/// events would all look like leftovers to it.
const DEV_BUILD: &str = "Clean up runs only in an installed Sanctum. This build keeps its own data.";

/// Clean up and the lease: on a device that syncs with others, it runs only on the one holding
/// the lease, and only while tasks and routines sync, or the others' events would look like
/// leftovers.
fn clean_up_here(app: &AppHandle) -> Result<(), String> {
    let s = shared(app);
    let role = s.gcal.role.locked().clone();
    let syncs = crate::vault::owner().is_some();
    let focus_off = status(app).focus_off;
    let holder = s.gcal.holder_name.locked().clone();
    clean_up_allowed(role.as_ref(), syncs, focus_off, holder.as_deref())
}

fn clean_up_allowed(role: Option<&Role>, syncs: bool, focus_off: bool, holder: Option<&str>) -> Result<(), String> {
    match role {
        Some(Role::Reader(Reader::Other(_))) => Err(format!("{} syncs your calendar. Run Clean up there.", holder.unwrap_or("Another device"))),
        Some(Role::Reader(Reader::OtherAccount)) => Err("This device uses a different Google account than your other devices.".into()),
        Some(Role::Reader(Reader::Unchecked(_))) => Err(SYNCING.into()),
        None if syncs => Err(SYNCING.into()),
        _ if focus_off => Err("Clean up waits while Focus and planning doesn't sync: your other devices' events would look like leftovers.".into()),
        _ => Ok(()),
    }
}

/// The Sanctum calendar's leftovers right now, read from a full listing. The caller holds the
/// calendar's turn, so no sync is mid-push.
fn leftovers(app: &AppHandle) -> Result<(String, Vec<sync::Leftover>), String> {
    if cfg!(debug_assertions) {
        return Err(DEV_BUILD.into());
    }
    clean_up_here(app)?;
    lease_still_mine(app)?;
    let sanctum = with_conn(app, |c| db::get_setting(c, sync::K_SANCTUM)).map_err(err)?.ok_or("Sanctum hasn't made its calendar yet.")?;
    let page = with_api(app, |api| Ok(api.list_events(&sanctum, &[])?)).map_err(err)?;
    let found = with_conn(app, |c| sync::orphans(c, &page.items)).map_err(err)?;
    Ok((sanctum, found))
}

/// Setup › Google Calendar › Clean up (2026-11-30): what would be removed, for the confirm.
#[tauri::command]
pub async fn gcal_leftovers(app: AppHandle) -> Result<Vec<sync::Leftover>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let turn = Turn::take(&app).ok_or(SYNCING)?;
        let found = leftovers(&app).map(|(_, found)| found);
        drop(turn);
        shared(&app).gcal.wake();
        found
    })
    .await
    .map_err(err)?
}

/// Removes the confirmed leftovers that are still leftovers: the calendar is read again, so an
/// event linked since the confirm opened stays. Returns how many were removed.
#[tauri::command]
pub async fn gcal_remove_leftovers(app: AppHandle, ids: Vec<String>) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let turn = Turn::take(&app).ok_or(SYNCING)?;
        let removed = (|| {
            let (sanctum, now) = leftovers(&app)?;
            let doomed: Vec<String> = now.into_iter().map(|l| l.id).filter(|id| ids.contains(id)).collect();
            for id in &doomed {
                with_api(&app, |api| Ok(api.delete_event(&sanctum, id)?)).map_err(err)?;
            }
            Ok::<_, String>(doomed.len())
        })();
        drop(turn);
        // A sync that found the calendar busy runs now, whatever happened here.
        shared(&app).gcal.wake();
        removed
    })
    .await
    .map_err(err)?
}

#[tauri::command(async)]
pub fn gcal_calendars(app: AppHandle) -> Result<Vec<sync::Calendar>, String> {
    with_conn(&app, sync::list_calendars).map_err(err)
}

#[tauri::command(async)]
pub fn gcal_set_selected(app: AppHandle, id: String, selected: bool) -> Result<(), String> {
    with_conn(&app, |c| sync::set_selected(c, &id, selected)).map_err(err)?;
    shared(&app).gcal.wake();
    Ok(())
}

/// Cached events for [from, to]. A range outside the cached window is fetched in the
/// background; a `sanctum://gcal` event follows when it lands.
#[tauri::command(async)]
pub fn gcal_events(app: AppHandle, from: String, to: String) -> Result<Vec<sync::CalEvent>, String> {
    let (events, today) = with_conn(&app, |c| Ok((sync::list_events(c, &from, &to)?, sync::today(c)))).map_err(err)?;
    let covered = from >= sync::add_days(&today, -WINDOW_BACK) && to <= sync::add_days(&today, WINDOW_AHEAD);
    let st = &shared(&app).gcal;
    let mut windows = st.windows.locked();
    if !covered && !windows.contains(&(from.clone(), to.clone())) {
        windows.push((from, to));
        if windows.len() > 4 {
            windows.remove(0);
        }
        st.wake();
    }
    Ok(events)
}

#[tauri::command(async)]
pub fn gcal_sync_now(app: AppHandle) {
    shared(&app).gcal.wake();
}

#[derive(Deserialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct EventDraft {
    pub calendar_id: String,
    #[serde(default)]
    pub event_id: Option<String>,
    pub title: String,
    pub date: String,
    #[serde(default)]
    pub time: Option<String>,
    #[serde(default)]
    pub duration_min: Option<i64>,
    /// Set to edit the whole recurring series this occurrence belongs to. The date
    /// stays with the series; the name, time, and length change for every occurrence.
    #[serde(default)]
    pub series_id: Option<String>,
}

/// Creates or edits an event on one of your calendars (Week, decided 2026-09-29).
#[tauri::command]
pub async fn gcal_save_event(app: AppHandle, draft: EventDraft) -> Result<(), String> {
    let title = draft.title.trim().to_string();
    if title.is_empty() {
        return Err("Give it a name.".into());
    }
    if !planner::valid_date(&draft.date) || draft.time.as_deref().is_some_and(|t| !planner::valid_time(t)) {
        return Err("That date or time isn't valid.".into());
    }
    if let Some(series) = draft.series_id.clone() {
        return tauri::async_runtime::spawn_blocking(move || {
            with_api(&app, |api| {
                let master = api.get_event(&draft.calendar_id, &series)?;
                if draft.time.is_none() && master["start"]["dateTime"].is_string() {
                    return Err(Fail::Other("Switch a series to all day in Google Calendar.".into()));
                }
                let body = sync::series_body(&master, &title, draft.time.as_deref(), draft.duration_min)
                    .ok_or_else(|| Fail::Other("An all-day series can't take a time. Change it in Google Calendar.".into()))?;
                Ok(api.patch_event(&draft.calendar_id, &series, &body)?)
            })
            .map_err(err)?;
            with_conn(&app, |c| sync::forget_series(c, &draft.calendar_id, &series)).map_err(err)?;
            emit(&app);
            shared(&app).gcal.wake();
            Ok(())
        })
        .await
        .map_err(err)?;
    }
    let body = sync::event_body(&title, &draft.date, draft.time.as_deref(), draft.duration_min).ok_or("That date or time isn't valid.")?;
    tauri::async_runtime::spawn_blocking(move || {
        let saved = with_api(&app, |api| {
            Ok(match &draft.event_id {
                Some(id) => api.patch_event(&draft.calendar_id, id, &body)?,
                None => api.insert_event(&draft.calendar_id, &body)?,
            })
        })
        .map_err(err)?;
        with_conn(&app, |c| sync::store_one(c, &draft.calendar_id, &saved)).map_err(err)?;
        emit(&app);
        Ok(())
    })
    .await
    .map_err(err)?
}

/// Deletes one occurrence, or with `series_id` the whole recurring series.
#[tauri::command]
pub async fn gcal_delete_event(app: AppHandle, calendar_id: String, event_id: String, series_id: Option<String>) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let target = series_id.clone().unwrap_or_else(|| event_id.clone());
        with_api(&app, |api| Ok(api.delete_event(&calendar_id, &target)?)).map_err(err)?;
        with_conn(&app, |c| match &series_id {
            Some(s) => sync::forget_series(c, &calendar_id, s),
            None => sync::forget_event(c, &calendar_id, &event_id),
        })
        .map_err(err)?;
        emit(&app);
        Ok(())
    })
    .await
    .map_err(err)?
}

/// Opens an event in Google Calendar. Only Google Calendar links are allowed through.
#[tauri::command]
pub fn gcal_open(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let ok = reqwest::Url::parse(&url)
        .is_ok_and(|u| u.scheme() == "https" && matches!(u.host_str(), Some("www.google.com" | "calendar.google.com")));
    if !ok {
        return Err("That isn't a Google Calendar link.".into());
    }
    app.opener().open_url(url, None::<&str>).map_err(|_| "Couldn't open your browser.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_up_runs_only_on_the_holder_while_tasks_sync() {
        let other = Role::Reader(Reader::Other("b".repeat(32)));
        assert_eq!(clean_up_allowed(Some(&other), true, false, Some("Desktop")).unwrap_err(), "Desktop syncs your calendar. Run Clean up there.");
        assert!(clean_up_allowed(Some(&Role::Reader(Reader::OtherAccount)), true, false, None).is_err());
        assert!(clean_up_allowed(None, true, false, None).is_err(), "not known yet");
        assert!(clean_up_allowed(Some(&Role::Holder { fresh: false }), true, true, None).unwrap_err().contains("Focus and planning"));
        assert!(clean_up_allowed(Some(&Role::Holder { fresh: false }), true, false, None).is_ok());
        assert!(clean_up_allowed(None, false, false, None).is_ok(), "a PC on its own, as before");
        assert!(clean_up_allowed(Some(&Role::Alone), false, false, None).is_ok());
    }

    #[test]
    fn removing_the_calendar_runs_only_where_it_is_written_from() {
        let other = Role::Reader(Reader::Other("b".repeat(32)));
        assert_eq!(remove_allowed(Some(&other), true, Some("Desktop")).unwrap_err(), "Desktop syncs your calendar. Remove it there.");
        assert!(remove_allowed(None, true, None).is_err(), "not known yet");
        assert!(remove_allowed(Some(&Role::Reader(Reader::Unchecked("x".into()))), true, None).is_err());
        assert!(remove_allowed(Some(&Role::Holder { fresh: false }), true, None).is_ok());
        assert!(remove_allowed(None, false, None).is_ok(), "a PC on its own, as before");
    }

}
