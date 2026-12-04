//! Google Calendar (SPEC 4.3). A background thread syncs every two minutes (sooner when woken
//! by a local edit, a Week page asking for another range, or the window gaining focus):
//! push queued local edits to the Sanctum calendar, pull edits made there in Google, then
//! refresh the cached events of the calendars you chose.
//!
//! A PC that syncs with others writes to Google only while it holds the calendar lease
//! (lease.rs); without it, it only reads your other calendars.

pub mod api;
pub mod lease;
pub mod oauth;
pub mod secret;
pub mod sync;

use crate::engine::Locked;
use crate::{db, planner, Shared};
use api::{Api, ApiError};
use lease::{Leases, Reader, Role};
use oauth::AuthError;
use reqwest::blocking::Client;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use sync::Job;
use tauri::{AppHandle, Emitter, Manager};

/// Status changes, for Setup and the Week header.
pub const EVENT: &str = "sanctum://gcal";
/// Edits made in Google changed local routines or items.
pub const PLANNER_EVENT: &str = "sanctum://planner";

const POLL: Duration = Duration::from_secs(120);
const SIGN_IN_TIMEOUT: Duration = Duration::from_secs(300);
/// Always cached: last week through six weeks out.
const WINDOW_BACK: i64 = 7;
const WINDOW_AHEAD: i64 = 42;

pub struct State {
    wake: Mutex<bool>,
    cv: Condvar,
    access: Mutex<Option<(String, Instant)>>,
    /// Extra ranges Week asked for (other weeks), newest last.
    windows: Mutex<Vec<(String, String)>>,
    syncing: AtomicBool,
    connecting: AtomicBool,
    cancel: AtomicBool,
    error: Mutex<Option<String>>,
    /// The last pass's role (lease.rs); None before the first.
    role: Mutex<Option<Role>>,
    /// The name of the PC holding the lease, when it's another.
    holder_name: Mutex<Option<String>>,
}

impl State {
    pub fn new() -> Self {
        State {
            wake: Mutex::new(false),
            cv: Condvar::new(),
            access: Mutex::new(None),
            windows: Mutex::new(Vec::new()),
            syncing: AtomicBool::new(false),
            connecting: AtomicBool::new(false),
            cancel: AtomicBool::new(false),
            error: Mutex::new(None),
            role: Mutex::new(None),
            holder_name: Mutex::new(None),
        }
    }

    pub fn wake(&self) {
        *self.wake.locked() = true;
        self.cv.notify_all();
    }

    fn sleep(&self) {
        let guard = self.wake.locked();
        let (mut woken, _) = self.cv.wait_timeout_while(guard, POLL, |w| !*w).unwrap();
        *woken = false;
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// Built with an OAuth client (src-tauri/.env).
    pub configured: bool,
    pub connected: bool,
    pub email: Option<String>,
    pub needs_reconnect: bool,
    pub syncing: bool,
    pub connecting: bool,
    pub last_sync_at: Option<i64>,
    pub error: Option<String>,
    /// Another of your devices writes to Google (it holds the lease): its name, or "another
    /// device" before its name is known.
    pub synced_by: Option<String>,
    /// This PC's Google account isn't the one your other devices sync with.
    pub other_account: bool,
    /// Focus and planning doesn't sync: only this PC's items reach Google, and Clean up waits.
    pub focus_off: bool,
    /// This PC couldn't ask which device writes to Google (offline, signed out): it only reads
    /// until it can (review F9).
    pub unchecked: bool,
}

fn shared(app: &AppHandle) -> tauri::State<'_, Shared> {
    app.state::<Shared>()
}

thread_local! {
    /// The database generation this thread's sync pass started on (2026-11-17). A pass that
    /// outlives Start over or Restore used to write the old calendar ids into the new data.
    static CYCLE: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// A sync pass may touch the database only while it's still the one the pass started on.
fn same_data(started: Option<u64>, now: u64) -> Result<(), Fail> {
    match started {
        Some(g) if g != now => Err(Fail::Replaced),
        _ => Ok(()),
    }
}

fn with_conn<T>(app: &AppHandle, f: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T, Fail> {
    let s = shared(app);
    let conn = s.db.locked();
    // Checked under the lock the swap holds, so nothing lands after it.
    same_data(CYCLE.get(), s.db_generation.current())?;
    f(&conn).map_err(|e| Fail::Other(e.to_string()))
}

pub fn status(app: &AppHandle) -> Status {
    let s = shared(app);
    let (email, reconnect, last) = {
        let c = s.db.locked();
        (
            db::get_setting(&c, sync::K_ACCOUNT).ok().flatten(),
            db::get_setting(&c, sync::K_RECONNECT).ok().flatten().is_some(),
            db::get_setting(&c, sync::K_LAST_SYNC).ok().flatten().and_then(|v| v.parse::<i64>().ok()),
        )
    };
    let error = s.gcal.error.locked().clone();
    let role = s.gcal.role.locked().clone();
    let synced_by = match &role {
        Some(Role::Reader(Reader::Other(_))) => Some(s.gcal.holder_name.locked().clone().unwrap_or_else(|| "another device".into())),
        _ => None,
    };
    let syncs = matches!(role, Some(Role::Holder { .. } | Role::Reader(_)));
    let focus_off = syncs && crate::sync::off(&s.db.locked()).map(|o| o.contains(&crate::sync::Category::Focus)).unwrap_or(false);
    Status {
        synced_by,
        other_account: matches!(role, Some(Role::Reader(Reader::OtherAccount))),
        unchecked: matches!(role, Some(Role::Reader(Reader::Unchecked(_)))),
        focus_off,
        configured: oauth::configured(),
        connected: email.is_some(),
        email,
        needs_reconnect: reconnect,
        syncing: s.gcal.syncing.load(Ordering::SeqCst),
        connecting: s.gcal.connecting.load(Ordering::SeqCst),
        last_sync_at: last,
        error,
    }
}

fn emit(app: &AppHandle) {
    let _ = app.emit(EVENT, status(app));
}

/// Queues a planner change for Google and wakes the sync thread. Called with the DB locked.
pub fn queue(shared: &Shared, conn: &Connection, job: Job) {
    if sync::connected(conn) && sync::enqueue(conn, job).is_ok() {
        shared.gcal.wake();
    }
}

#[derive(Debug)]
enum Fail {
    /// The refresh token is gone: the user has to sign in again.
    Reconnect,
    /// Start over or Restore swapped the database mid-pass: nothing more is written.
    Replaced,
    /// The calendar lease changed hands mid-pass: this PC stops writing to Google.
    LeaseLost,
    Api(ApiError),
    Other(String),
}

impl From<ApiError> for Fail {
    fn from(e: ApiError) -> Self {
        Fail::Api(e)
    }
}

impl std::fmt::Display for Fail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Fail::Reconnect => write!(f, "{}", AuthError::Revoked),
            Fail::Replaced => write!(f, "Sanctum's data was replaced during the sync."),
            Fail::LeaseLost => write!(f, "Another device took over your calendar."),
            Fail::Api(e) => write!(f, "{e}"),
            Fail::Other(e) => write!(f, "{e}"),
        }
    }
}

fn http() -> Client {
    Client::builder().timeout(Duration::from_secs(20)).user_agent("Sanctum").build().unwrap_or_default()
}

/// A live access token, refreshed from the stored refresh token when it's about to expire.
fn access_token(app: &AppHandle, http: &Client) -> Result<String, Fail> {
    let s = shared(app);
    if let Some((t, exp)) = s.gcal.access.locked().clone() {
        if exp > Instant::now() + Duration::from_secs(60) {
            return Ok(t);
        }
    }
    let Some(refresh) = secret::load() else {
        mark_reconnect(app);
        return Err(Fail::Reconnect);
    };
    match oauth::refresh(http, &refresh) {
        Ok(tok) => {
            *s.gcal.access.locked() = Some((tok.access_token.clone(), Instant::now() + Duration::from_secs(tok.expires_in)));
            Ok(tok.access_token)
        }
        Err(AuthError::Revoked) => {
            mark_reconnect(app);
            Err(Fail::Reconnect)
        }
        Err(AuthError::Other(e)) => Err(Fail::Other(e)),
    }
}

fn mark_reconnect(app: &AppHandle) {
    let _ = with_conn(app, |c| db::set_setting(c, sync::K_RECONNECT, "1"));
}

/// Runs `f` with a signed-in client, retrying once with a fresh token after a 401.
fn with_api<T>(app: &AppHandle, f: impl Fn(&Api) -> Result<T, Fail>) -> Result<T, Fail> {
    let http = http();
    for attempt in 0..2 {
        let api = Api::new(&http, access_token(app, &http)?);
        match f(&api) {
            Err(Fail::Api(ApiError::Unauthorized)) if attempt == 0 => *shared(app).gcal.access.locked() = None,
            other => return other,
        }
    }
    Err(Fail::Api(ApiError::Unauthorized))
}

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
        // Another PC writes: this one lets its queue go and only reads your other calendars.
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

/// The holder's lease during a pass (3.5d). Renewed before a write once half of it has run, so a
/// long pass (a slow network, a big handover) never outlasts it; if it changed hands, or the
/// server can't say, the pass stops writing.
struct Hold {
    server: crate::sync_server::Supabase,
    device: String,
    renewed: std::cell::Cell<std::time::Instant>,
}

impl Hold {
    fn keep(&self, app: &AppHandle) -> Result<(), Fail> {
        // Disconnected mid-pass (review F8): the lease went with the disconnect, and taking it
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
struct Turn<'a>(&'a AppHandle);

impl<'a> Turn<'a> {
    fn take(app: &'a AppHandle) -> Option<Self> {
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

/// This pass's role: alone, holding the calendar lease, or reading while another PC writes.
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

/// Clean up on a PC that syncs: the lease must still be this PC's, unchanged since the last
/// pass, or the other PCs' latest events could look like leftovers.
fn lease_still_mine(app: &AppHandle) -> Result<(), String> {
    let Some(server) = crate::live_run::lease_server(app)? else { return Ok(()) };
    let device = with_conn(app, |c| Ok(db::get_setting(c, crate::sync::K_DEVICE)?.unwrap_or_default())).map_err(err)?;
    let taken = server.take(&device, lease::SECONDS);
    if with_conn(app, |c| Ok(lease::still_held(c, taken, &device))).map_err(err)? {
        Ok(())
    } else {
        Err("Another device took over your calendar. Try Clean up after the next sync.".into())
    }
}

/// Lets this PC's lease go (Google disconnected here, or the calendar removed), so another PC
/// takes it on its next pass rather than in 5 minutes.
fn release_lease(app: &AppHandle) {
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
/// holder made whose link hadn't arrived, or one an insert made before its reply was lost
/// (reviews F1, F5).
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

/// A tag by sync id ("todo:<32 hex>"), the same on every PC; old "todo:<n>" tags aren't.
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

/// The item was deleted here while its event was being made (review F6): its delete found no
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

// --- commands ---

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

#[tauri::command]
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

pub fn sign_out(app: &AppHandle) -> Result<Status, String> {
    release_lease(app);
    if let Some(t) = secret::load() {
        oauth::revoke(&http(), &t);
    }
    secret::clear();
    let st = &shared(app).gcal;
    *st.access.locked() = None;
    *st.error.locked() = None;
    st.windows.locked().clear();
    with_conn(app, sync::forget_account).map_err(err)?;
    emit(app);
    Ok(status(app))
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

/// Blocking: also Start over's first step, which stops if Google can't be reached.
pub fn remove_calendar(app: &AppHandle) -> Result<Status, String> {
    let id = with_conn(app, |c| db::get_setting(c, sync::K_SANCTUM)).map_err(err)?;
    if let Some(id) = id {
        match with_api(app, |api| Ok(api.delete_calendar(&id)?)) {
            Ok(()) | Err(Fail::Api(ApiError::NotFound | ApiError::Gone)) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
    with_conn(app, sync::unlink_all).map_err(err)?;
    sign_out(app)
}

const SYNCING: &str = "Sanctum is syncing. Try again in a moment.";

/// A reader lets its queue go only when another PC surely writes. A lease that couldn't be
/// checked may still be this PC's: its waiting pushes stay for the next pass (review F2).
pub(crate) fn lets_queue_go(r: &Reader) -> bool {
    !matches!(r, Reader::Unchecked(_))
}

/// Removing the Sanctum calendar deletes it for every PC that shares it, so on a PC that syncs
/// it runs only where the calendar is written from (review F4).
pub(crate) fn remove_allowed(role: Option<&Role>, syncs: bool, holder: Option<&str>) -> Result<(), String> {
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

/// Clean up and the lease (3.5d): on a PC that syncs with others, it runs only on the one holding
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

pub(crate) fn clean_up_allowed(role: Option<&Role>, syncs: bool, focus_off: bool, holder: Option<&str>) -> Result<(), String> {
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

#[tauri::command]
pub fn gcal_calendars(app: AppHandle) -> Result<Vec<sync::Calendar>, String> {
    with_conn(&app, sync::list_calendars).map_err(err)
}

#[tauri::command]
pub fn gcal_set_selected(app: AppHandle, id: String, selected: bool) -> Result<(), String> {
    with_conn(&app, |c| sync::set_selected(c, &id, selected)).map_err(err)?;
    shared(&app).gcal.wake();
    Ok(())
}

/// Cached events for [from, to]. A range outside the cached window is fetched in the
/// background; a `sanctum://gcal` event follows when it lands.
#[tauri::command]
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

#[tauri::command]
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
    /// Set to edit the whole recurring series this occurrence belongs to (v0.1). The date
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

/// Deletes one occurrence, or with `series_id` the whole recurring series (v0.1).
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
    fn only_a_known_other_writer_makes_a_reader_drop_its_queue() {
        assert!(!lets_queue_go(&Reader::Unchecked("offline".into())));
        assert!(lets_queue_go(&Reader::Other("b".repeat(32))));
        assert!(lets_queue_go(&Reader::OtherAccount));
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

    #[test]
    fn a_sync_pass_stops_writing_once_the_data_is_swapped() {
        let generation = db::Generation::default();
        let started = Some(generation.current());
        assert!(same_data(started, generation.current()).is_ok());
        // Commands (no pass running on their thread) are never held back.
        assert!(same_data(None, generation.current()).is_ok());
        generation.bump();
        assert!(matches!(same_data(started, generation.current()), Err(Fail::Replaced)));
        assert!(same_data(None, generation.current()).is_ok());
    }
}
