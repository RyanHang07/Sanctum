//! Google Calendar. A background thread syncs every two minutes (sooner when woken
//! by a local edit, a Week page asking for another range, or the window gaining focus):
//! push queued local edits to the Sanctum calendar, pull edits made there in Google, then
//! refresh the cached events of the calendars you chose.
//!
//! A device that syncs with others writes to Google only while it holds the calendar lease
//! (lease.rs); without it, it only reads your other calendars.
//!
//! This file owns the State, status, the shared helpers (database, token, client) and signing
//! out; the background pass is in `runner`, the window's commands in `commands`.

pub mod api;
pub mod lease;
pub mod oauth;
pub mod secret;
pub mod sync;
pub(crate) mod commands;
mod runner;

use crate::engine::Locked;
use crate::{db, Shared};
use api::{Api, ApiError};
use lease::{Reader, Role};
use oauth::AuthError;
use reqwest::blocking::Client;
use rusqlite::Connection;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::{Duration, Instant};
use runner::release_lease;
use sync::Job;
use tauri::{AppHandle, Emitter, Manager};

pub use runner::spawn;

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
    /// The name of the device holding the lease, when it's another.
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
    /// This device's Google account isn't the one your other devices sync with.
    pub other_account: bool,
    /// Focus and planning doesn't sync: only this device's items reach Google, and Clean up waits.
    pub focus_off: bool,
    /// This device couldn't ask which device writes to Google (offline, signed out): it only reads
    /// until it can.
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
    /// The calendar lease changed hands mid-pass: this device stops writing to Google.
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

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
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

#[cfg(test)]
mod tests {
    use super::*;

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
