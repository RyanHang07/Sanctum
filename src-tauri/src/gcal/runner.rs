//! The background sync: the thread, one pass at a time (`Turn`), the calendar lease's role in
//! it, and the push, pull and refresh a pass runs.

use super::api::{Api, ApiError};
use super::lease::{Leases, Reader, Role};
use super::sync::{self, Job};
use super::{emit, err, lease, oauth, shared, with_api, with_conn, Fail, CYCLE, PLANNER_EVENT, WINDOW_AHEAD, WINDOW_BACK};
use crate::engine::Locked;
use crate::db;
use serde_json::Value;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Emitter};

pub fn spawn(app: AppHandle) {
    std::thread::Builder::new()
        .name("sanctum-gcal".into())
        .spawn(move || loop {
            crate::engine::guarded("sanctum-gcal", || run_cycle(&app));
            shared(&app).gcal.sleep();
        })
        .expect("spawn gcal thread");
}

fn run_cycle(app: &AppHandle) {
    // A pass that panicked never got to clear it.
    CYCLE.set(None);
    let ready = with_conn(app, |c| {
        Ok(sync::connected(c) && db::get_setting(c, sync::K_RECONNECT)?.is_none())
    })
    .unwrap_or(false);
    if !oauth::configured() || !ready {
        return;
    }
    let st = &shared(app).gcal;
    // A clean up holding the calendar wakes the loop when it's done.
    let Some(_turn) = Turn::take(app) else { return };
    CYCLE.set(Some(shared(app).db_generation.current()));
    let (role, hold) = find_role(app);
    *st.role.locked() = Some(role.clone());
    let result = match &role {
        // Another device writes: this one lets its queue go and only reads your other calendars.
        Role::Reader(r) => with_conn(app, |c| if lets_queue_go(r) { sync::prune_reader(c, crate::session::now_ms()) } else { Ok(()) })
            .and_then(|_| with_api(app, |api| read_only(app, api)))
            .map(|_| false),
        Role::Holder { fresh } => {
            // Taking it over: Google's changes are read from the start, and everything is
            // pushed again, since the last holder may have stopped part way.
            let start = !*fresh
                || with_conn(app, |c| {
                    c.execute("DELETE FROM settings WHERE key = ?1", [sync::K_SYNC_TOKEN])?;
                    sync::handover(c)
                })
                .is_ok();
            if start {
                with_api(app, |api| cycle(app, api, hold.as_ref()))
            } else {
                Err(Fail::Other("The calendar couldn't start over on this device.".into()))
            }
        }
        Role::Alone => with_api(app, |api| cycle(app, api, None)),
    };
    // Still under the pass's generation, so a swap since leaves the new data alone.
    let landed = result.is_ok()
        && (!role.writes() || with_conn(app, |c| db::set_setting(c, sync::K_LAST_SYNC, &crate::session::now_ms().to_string())).is_ok());
    CYCLE.set(None);
    *st.error.locked() = match &result {
        Ok(changed) => {
            if *changed && landed {
                let _ = app.emit(PLANNER_EVENT, ());
            }
            None
        }
        // The next pass runs on the new data (the swap wakes it).
        Err(Fail::Reconnect | Fail::Replaced) => None,
        // The next pass finds the new holder and reads.
        Err(Fail::LeaseLost) => {
            *st.role.locked() = None;
            st.wake();
            None
        }
        Err(e) => Some(e.to_string()),
    };
}

/// The holder's lease during a pass. Renewed before a write once half of it has run, so a
/// long pass (a slow network, a big handover) never outlasts it; if it changed hands, or the
/// server can't say, the pass stops writing.
struct Hold {
    server: crate::sync_server::Supabase,
    device: String,
    renewed: std::cell::Cell<std::time::Instant>,
}

impl Hold {
    fn keep(&self, app: &AppHandle) -> Result<(), Fail> {
        // Disconnected mid-pass: the lease went with the disconnect, and taking it
        // back would hold Google for a device that no longer writes to it.
        if !with_conn(app, |c| Ok(sync::connected(c)))? {
            return Err(Fail::LeaseLost);
        }
        if self.renewed.get().elapsed() < std::time::Duration::from_secs(lease::SECONDS as u64 / 2) {
            return Ok(());
        }
        let asked = std::time::Instant::now();
        let taken = self.server.take(&self.device, lease::SECONDS);
        if with_conn(app, |c| Ok(lease::still_held(c, taken, &self.device)))? {
            self.renewed.set(asked);
            Ok(())
        } else {
            Err(Fail::LeaseLost)
        }
    }
}

/// One turn at the Sanctum calendar: a sync pass or a clean up, never both at once, so a clean
/// up can't catch an event a push made a moment ago before it's linked. Released on drop, a
/// panic included, so a failed pass never leaves the flag stuck.
pub(super) struct Turn<'a>(&'a AppHandle);

impl<'a> Turn<'a> {
    pub(super) fn take(app: &'a AppHandle) -> Option<Self> {
        let free = shared(app).gcal.syncing.compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst).is_ok();
        free.then(|| {
            emit(app);
            Turn(app)
        })
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        shared(self.0).gcal.syncing.store(false, Ordering::SeqCst);
        emit(self.0);
    }
}

/// This pass's role: alone, holding the calendar lease, or reading while another device writes.
/// The server is asked without the database locked. A holder also gets its lease to keep.
fn find_role(app: &AppHandle) -> (Role, Option<Hold>) {
    let st = &shared(app).gcal;
    let server = match crate::live_run::lease_server(app) {
        Ok(None) => return (Role::Alone, None),
        Ok(Some(s)) => s,
        Err(e) => return (Role::Reader(Reader::Unchecked(e)), None),
    };
    let Ok((device, other)) = with_conn(app, |c| Ok((db::get_setting(c, crate::sync::K_DEVICE)?.unwrap_or_default(), lease::other_account(c)))) else {
        return (Role::Reader(Reader::Unchecked("This device's settings couldn't be read.".into())), None);
    };
    if other {
        // It may have held the lease on the old account: let it go at once.
        let _ = server.release(&device);
        return (Role::Reader(Reader::OtherAccount), None);
    }
    let asked = std::time::Instant::now();
    let taken = server.take(&device, lease::SECONDS);
    let role = with_conn(app, |c| lease::settle(c, taken, &device)).unwrap_or_else(|e| Role::Reader(Reader::Unchecked(e.to_string())));
    *st.holder_name.locked() = match &role {
        Role::Reader(Reader::Other(id)) => server.devices().ok().and_then(|d| d.into_iter().find(|x| x.id == *id).map(|x| x.name)),
        _ => None,
    };
    let hold = matches!(role, Role::Holder { .. }).then(|| Hold { server, device, renewed: std::cell::Cell::new(asked) });
    (role, hold)
}

/// Clean up on a device that syncs: the lease must still be this device's, unchanged since the last
/// pass, or the other devices' latest events could look like leftovers.
pub(super) fn lease_still_mine(app: &AppHandle) -> Result<(), String> {
    let Some(server) = crate::live_run::lease_server(app)? else { return Ok(()) };
    let device = with_conn(app, |c| Ok(db::get_setting(c, crate::sync::K_DEVICE)?.unwrap_or_default())).map_err(err)?;
    let taken = server.take(&device, lease::SECONDS);
    if with_conn(app, |c| Ok(lease::still_held(c, taken, &device))).map_err(err)? {
        Ok(())
    } else {
        Err("Another device took over your calendar. Try Clean up after the next sync.".into())
    }
}

/// Lets this device's lease go (Google disconnected here, or the calendar removed), so another device
/// takes it on its next pass rather than in 5 minutes.
pub(super) fn release_lease(app: &AppHandle) {
    if let Ok(Some(server)) = crate::live_run::lease_server(app) {
        let device = shared(app).db.locked().query_row("SELECT value FROM settings WHERE key = 'device_id'", [], |r| r.get::<_, String>(0)).unwrap_or_default();
        let _ = server.release(&device);
    }
    *shared(app).gcal.role.locked() = None;
}

/// Without the lease: the calendar list and your other calendars' events for Week, read only.
/// Nothing is made in Google, not even the Sanctum calendar.
fn read_only(app: &AppHandle, api: &Api) -> Result<(), Fail> {
    let list = api.calendar_list()?;
    let saved = with_conn(app, |c| db::get_setting(c, sync::K_SANCTUM))?;
    let has = |id: &str| list.iter().any(|c| c["id"].as_str() == Some(id));
    let sanctum = saved.filter(|id| has(id)).or_else(|| {
        list.iter()
            .find(|c| c["description"].as_str() == Some(sync::SANCTUM_DESCRIPTION) && c["accessRole"].as_str() == Some("owner"))
            .and_then(|c| c["id"].as_str().map(str::to_string))
    });
    with_conn(app, |c| {
        if let Some(id) = &sanctum {
            db::set_setting(c, sync::K_SANCTUM, id)?;
        }
        sync::upsert_calendars(c, &list, sanctum.as_deref())
    })?;
    refresh_windows(app, api)
}

/// One sync pass. Returns true if edits made in Google changed local items.
fn cycle(app: &AppHandle, api: &Api, hold: Option<&Hold>) -> Result<bool, Fail> {
    with_conn(app, sync::claim_links)?;
    let (sanctum, tz) = ensure_calendars(app, api)?;
    push(app, api, &sanctum, &tz, hold)?;
    let changed = pull(app, api, &sanctum)?;
    refresh_windows(app, api)?;
    Ok(changed)
}

/// Refreshes the calendar list and makes sure the Sanctum calendar exists.
fn ensure_calendars(app: &AppHandle, api: &Api) -> Result<(String, String), Fail> {
    let mut list = api.calendar_list()?;
    let tz = list
        .iter()
        .find(|c| c["primary"].as_bool() == Some(true))
        .and_then(|c| c["timeZone"].as_str())
        .unwrap_or("UTC")
        .to_string();
    let saved = with_conn(app, |c| db::get_setting(c, sync::K_SANCTUM))?;
    let has = |id: &str| list.iter().any(|c| c["id"].as_str() == Some(id));
    let sanctum = match saved.filter(|id| has(id)) {
        Some(id) => id,
        None => {
            // Reuse the one a previous connection made, else create it.
            let found = list
                .iter()
                .find(|c| c["description"].as_str() == Some(sync::SANCTUM_DESCRIPTION) && c["accessRole"].as_str() == Some("owner"))
                .and_then(|c| c["id"].as_str().map(str::to_string));
            let id = match found {
                Some(id) => id,
                None => {
                    let id = api.insert_calendar(sync::SANCTUM_SUMMARY, sync::SANCTUM_DESCRIPTION, &tz)?;
                    list.push(serde_json::json!({ "id": id, "summary": sync::SANCTUM_SUMMARY, "accessRole": "owner" }));
                    // A new calendar: old links point nowhere, so push everything again.
                    with_conn(app, |c| {
                        sync::unlink_all(c)?;
                        sync::backfill(c)
                    })?;
                    id
                }
            };
            with_conn(app, |c| c.execute("DELETE FROM settings WHERE key = ?1", [sync::K_SYNC_TOKEN]).map(|_| ()))?;
            id
        }
    };
    with_conn(app, |c| {
        db::set_setting(c, sync::K_SANCTUM, &sanctum)?;
        db::set_setting(c, sync::K_TZ, &tz)?;
        sync::upsert_calendars(c, &list, Some(&sanctum))
    })?;
    Ok((sanctum, tz))
}

fn push(app: &AppHandle, api: &Api, sanctum: &str, tz: &str, hold: Option<&Hold>) -> Result<(), Fail> {
    for (ids, job) in with_conn(app, sync::pending)? {
        if let Some(h) = hold {
            h.keep(app)?;
        }
        match push_job(app, api, sanctum, tz, &job) {
            // Offline, busy, signed out, or a stale token: keep the job and stop for now.
            Err(e @ (Fail::Api(ApiError::Offline | ApiError::Busy | ApiError::Unauthorized) | Fail::Reconnect | Fail::Replaced)) => return Err(e),
            // Google refused this one; drop it so it can't block the rest.
            Err(e) => eprintln!("gcal: dropped {job:?}: {e}"),
            Ok(()) => {}
        }
        with_conn(app, |c| sync::clear_jobs(c, &ids))?;
    }
    Ok(())
}

fn etag_of(v: &Value) -> (String, String) {
    (v["id"].as_str().unwrap_or_default().to_string(), v["etag"].as_str().unwrap_or_default().to_string())
}

/// Patches the event, or creates it if it's missing (deleted in Google, or never pushed). Before
/// creating, an event already tagged with the item's sync id is used instead: one the last
/// holder made whose link hadn't arrived, or one an insert made before its reply was lost.
fn upsert(api: &Api, sanctum: &str, event_id: Option<&str>, body: &Value) -> Result<Value, Fail> {
    if let Some(id) = event_id {
        match api.patch_event(sanctum, id, body) {
            Ok(v) => return Ok(v),
            Err(ApiError::NotFound | ApiError::Gone) => {}
            Err(e) => return Err(e.into()),
        }
    }
    if let Some(tag) = body["extendedProperties"]["private"]["sanctum"].as_str().filter(|t| synced_tag(t)) {
        let found = api.list_events(sanctum, &[("privateExtendedProperty", format!("sanctum={tag}"))])?;
        if let Some(id) = tagged_event(&found.items) {
            match api.patch_event(sanctum, &id, body) {
                Ok(v) => return Ok(v),
                Err(ApiError::NotFound | ApiError::Gone) => {}
                Err(e) => return Err(e.into()),
            }
        }
    }
    Ok(api.insert_event(sanctum, body)?)
}

/// A tag by sync id ("todo:<32 hex>"), the same on every device; old "todo:<n>" tags aren't.
fn synced_tag(tag: &str) -> bool {
    tag.split_once(':').is_some_and(|(_, sid)| sid.len() == 32 && sid.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// The live event among those found by tag: not cancelled, and a series itself, not one day of it.
fn tagged_event(items: &[Value]) -> Option<String> {
    items
        .iter()
        .find(|i| i["status"].as_str() != Some("cancelled") && i["recurringEventId"].is_null())
        .and_then(|i| i["id"].as_str().map(str::to_string))
}

fn push_job(app: &AppHandle, api: &Api, sanctum: &str, tz: &str, job: &Job) -> Result<(), Fail> {
    match job {
        Job::Routine(id) => {
            let Some(r) = with_conn(app, |c| sync::push_routine(c, *id))? else { return Ok(()) };
            // Paused, anytime, and routines you haven't put on the calendar stay local. Unlinking
            // comes with the delete: a linked routine whose event is cancelled gets deleted here.
            if !r.on_calendar || !r.active || r.time.is_none() {
                if let Some(ev) = &r.event_id {
                    api.delete_event(sanctum, ev)?;
                    with_conn(app, |c| sync::forget_series(c, sanctum, ev))?;
                }
                return with_conn(app, |c| sync::set_routine_link(c, r.id, None, None)).map(|_| ());
            }
            let today = with_conn(app, |c| Ok(sync::today(c)))?;
            let start = sync::first_on_or_after(r.start_date.as_deref().unwrap_or(&today), r.days_mask);
            let Some(body) = sync::routine_body(&r, &start, tz) else { return Ok(()) };
            let v = upsert(api, sanctum, r.event_id.as_deref(), &body)?;
            let (ev, etag) = etag_of(&v);
            let linked = with_conn(app, |c| sync::set_routine_link(c, r.id, Some((&ev, &etag)), Some(&start)))?;
            orphan(api, sanctum, linked, &ev)
        }
        Job::Todo(id) => {
            let Some(t) = with_conn(app, |c| sync::push_todo(c, *id))? else { return Ok(()) };
            if t.time.is_none() {
                if let Some(ev) = &t.event_id {
                    api.delete_event(sanctum, ev)?;
                }
                return with_conn(app, |c| sync::set_todo_link(c, t.id, None)).map(|_| ());
            }
            let Some(body) = sync::todo_body(&t, tz) else { return Ok(()) };
            let v = upsert(api, sanctum, t.event_id.as_deref(), &body)?;
            let (ev, etag) = etag_of(&v);
            let linked = with_conn(app, |c| sync::set_todo_link(c, t.id, Some((&ev, &etag))))?;
            orphan(api, sanctum, linked, &ev)
        }
        Job::Check(id, date) => {
            let Some(r) = with_conn(app, |c| sync::push_routine(c, *id))? else { return Ok(()) };
            let Some(ev) = r.event_id else { return Ok(()) };
            let done = with_conn(app, |c| sync::routine_done(c, *id, date))?;
            let (Some(from), Some(to)) = (sync::local_rfc3339(date, "00:00"), sync::local_rfc3339(&sync::add_days(date, 1), "00:00")) else { return Ok(()) };
            if let Some(day) = api.instances(sanctum, &ev, &from, &to)?.first() {
                let id = day["id"].as_str().unwrap_or_default();
                api.patch_event(sanctum, id, &serde_json::json!({ "summary": sync::titled(&r.title, done) }))?;
            }
            Ok(())
        }
        Job::Delete(ev) => Ok(api.delete_event(sanctum, ev)?),
    }
}

/// The item was deleted here while its event was being made: its delete found no
/// event to queue, so the event goes now.
fn orphan(api: &Api, sanctum: &str, linked: bool, ev: &str) -> Result<(), Fail> {
    if linked || ev.is_empty() {
        return Ok(());
    }
    match api.delete_event(sanctum, ev) {
        Ok(()) | Err(ApiError::NotFound | ApiError::Gone) => Ok(()),
        Err(e) => Err(e.into()),
    }
}

/// Edits made in Google on the Sanctum calendar, via an incremental sync token.
fn pull(app: &AppHandle, api: &Api, sanctum: &str) -> Result<bool, Fail> {
    let token = with_conn(app, |c| db::get_setting(c, sync::K_SYNC_TOKEN))?;
    let page = match token {
        Some(t) => match api.list_events(sanctum, &[("syncToken", t)]) {
            Ok(p) => p,
            // Expired token: start over with a full listing.
            Err(ApiError::Gone) => api.list_events(sanctum, &[])?,
            Err(e) => return Err(e.into()),
        },
        None => api.list_events(sanctum, &[])?,
    };
    with_conn(app, |c| {
        let mut changed = false;
        for item in &page.items {
            // Linked first, so an event made by the last holder is edited, not made again.
            changed |= sync::adopt(c, item)?;
            changed |= sync::apply_remote(c, item)?;
        }
        if let Some(t) = &page.next_sync_token {
            db::set_setting(c, sync::K_SYNC_TOKEN, t)?;
        }
        Ok(changed)
    })
}

fn refresh_windows(app: &AppHandle, api: &Api) -> Result<(), Fail> {
    let (today, calendars, own) = with_conn(app, |c| Ok((sync::today(c), sync::selected_calendars(c)?, sync::own_event_ids(c)?)))?;
    let mut windows = vec![(sync::add_days(&today, -WINDOW_BACK), sync::add_days(&today, WINDOW_AHEAD))];
    windows.extend(shared(app).gcal.windows.locked().iter().cloned());
    for cal in &calendars {
        for (from, to) in &windows {
            let (Some(min), Some(max)) = (sync::local_rfc3339(from, "00:00"), sync::local_rfc3339(&sync::add_days(to, 1), "00:00")) else { continue };
            let q = [("singleEvents", "true".to_string()), ("orderBy", "startTime".into()), ("timeMin", min), ("timeMax", max)];
            let page = match api.list_events(cal, &q) {
                Ok(p) => p,
                Err(ApiError::NotFound) => continue,
                Err(e) => return Err(e.into()),
            };
            with_conn(app, |c| sync::store_window(c, cal, from, to, &page.items, &own))?;
        }
    }
    Ok(())
}

/// A reader lets its queue go only when another device surely writes. A lease that couldn't be
/// checked may still be this device's: its waiting pushes stay for the next pass.
fn lets_queue_go(r: &Reader) -> bool {
    !matches!(r, Reader::Unchecked(_))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_known_other_writer_makes_a_reader_drop_its_queue() {
        assert!(!lets_queue_go(&Reader::Unchecked("offline".into())));
        assert!(lets_queue_go(&Reader::Other("b".repeat(32))));
        assert!(lets_queue_go(&Reader::OtherAccount));
    }

    #[test]
    fn an_insert_reuses_an_event_already_tagged_with_the_item() {
        assert!(synced_tag(&format!("todo:{}", "a".repeat(32))));
        assert!(!synced_tag("todo:12"));
        let items = vec![
            serde_json::json!({ "id": "gone", "status": "cancelled" }),
            serde_json::json!({ "id": "day", "recurringEventId": "series" }),
            serde_json::json!({ "id": "live", "status": "confirmed" }),
        ];
        assert_eq!(tagged_event(&items).as_deref(), Some("live"));
        assert_eq!(tagged_event(&items[..2]), None);
    }

}
