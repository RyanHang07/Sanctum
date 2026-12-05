//! The optional Sanctum account and accountability partner, on Supabase.
//!
//! Sign-in is Google or an email link, both through Supabase Auth with PKCE and a loopback
//! redirect to 127.0.0.1. The refresh token lives in Windows Credential Manager; the access
//! token only in memory. Everything else goes through PostgREST and Edge Functions as the
//! signed-in user, so row-level security decides what this app can see.
//!
//! This file owns the State, the stored session and its refresh, the account's status and the
//! partner; signing in is in `sign_in`, the window's commands in `commands`.

use crate::cmd::Text;
use crate::engine::Locked;
use crate::gcal::secret;
use crate::Shared;
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

pub(crate) mod commands;
mod sign_in;

/// The Supabase project, set at build time (build.rs, docs/self-hosting.md). The publishable
/// key is public by design; RLS guards the data. Empty: accounts are off in this build.
pub const URL: &str = env!("SANCTUM_SUPABASE_URL");
pub const KEY: &str = env!("SANCTUM_SUPABASE_KEY");

pub fn configured() -> bool {
    !URL.is_empty() && !KEY.is_empty()
}
/// Fixed so it can be listed in Supabase Auth's redirect URLs.
pub const REDIRECT_PORT: u16 = 54917;
/// Where invite links point: the partner page on Vercel, or the local dev server.
pub const PARTNER_URL: &str = if env!("SANCTUM_PARTNER_URL").is_empty() { "http://localhost:5174" } else { env!("SANCTUM_PARTNER_URL") };
const TARGET: &str = if cfg!(debug_assertions) { "Sanctum/account-dev" } else { "Sanctum/account" };
pub const EVENT: &str = "sanctum://cloud";
const GOOGLE_WAIT: Duration = Duration::from_secs(300);

struct Session {
    access: String,
    expires: Instant,
    user_id: String,
    email: Option<String>,
}

pub struct State {
    pub(crate) http: Client,
    session: Mutex<Option<Session>>,
    connecting: AtomicBool,
    /// An email-and-password call is in flight; a Google sign-in waits for it, and the reverse.
    password_busy: AtomicBool,
    cancel: AtomicBool,
    error: Mutex<Option<String>>,
    /// Held while the refresh token is spent (2026-11-17): Supabase rotates it, so two refreshes
    /// at once used to send the same token twice, get a 400, and sign the user out.
    refreshing: Mutex<()>,
}

impl State {
    pub fn new() -> Self {
        let http = Client::builder().timeout(Duration::from_secs(20)).build().expect("http client");
        State { http, session: Mutex::new(None), connecting: AtomicBool::new(false), password_busy: AtomicBool::new(false), cancel: AtomicBool::new(false), error: Mutex::new(None), refreshing: Mutex::new(()) }
    }
}

#[derive(Deserialize)]
struct TokenReply {
    access_token: String,
    refresh_token: String,
    expires_in: u64,
    user: AuthUser,
}

#[derive(Deserialize)]
struct AuthUser {
    id: String,
    email: Option<String>,
}

pub(crate) fn with_key(req: RequestBuilder) -> RequestBuilder {
    req.header("apikey", KEY)
}

/// A refusal from the database itself (its access rules, a constraint), said plainly: its own
/// text names tables and policies, which mean nothing to the person reading it.
pub const REFUSED: &str = "Sanctum's server turned that down. Try again in a few minutes.";

pub(crate) fn error_text(res: reqwest::blocking::Response) -> String {
    let status = res.status();
    let body: Value = res.json().unwrap_or_default();
    error_from(status, &body)
}

/// The message to show for an error reply. The server's own sentences (`raise exception`, code
/// P0001) and sign-in errors pass through; database and PostgREST errors don't.
fn error_from(status: reqwest::StatusCode, body: &Value) -> String {
    if body["code"].as_str().is_some_and(|c| c != "P0001") {
        return REFUSED.into();
    }
    let msg = body["error"].as_str().or(body["msg"].as_str()).or(body["message"].as_str()).or(body["error_description"].as_str());
    msg.map(String::from).unwrap_or_else(|| format!("Sanctum's server said {status}."))
}

fn store(state: &State, t: TokenReply) -> Result<(), String> {
    secret::save_to(TARGET, &t.refresh_token)?;
    *state.session.locked() = Some(Session {
        access: t.access_token,
        expires: Instant::now() + Duration::from_secs(t.expires_in.saturating_sub(60)),
        user_id: t.user.id,
        email: t.user.email,
    });
    Ok(())
}

/// Runs `refresh` at most once at a time. A caller that waited re-checks `cached` first, since
/// the refresh it waited on has usually answered it.
fn single_flight<T, E>(lock: &Mutex<()>, cached: impl Fn() -> Option<T>, refresh: impl FnOnce() -> Result<T, E>) -> Result<T, E> {
    if let Some(t) = cached() {
        return Ok(t);
    }
    let _one = lock.locked();
    if let Some(t) = cached() {
        return Ok(t);
    }
    refresh()
}

fn cached_session(state: &State) -> Option<(String, String)> {
    state.session.locked().as_ref().filter(|s| Instant::now() < s.expires).map(|s| (s.access.clone(), s.user_id.clone()))
}

/// A fresh access token and the user id, refreshing (and rotating) the stored token as needed.
pub(crate) fn session(state: &State) -> Result<(String, String), String> {
    single_flight(&state.refreshing, || cached_session(state), || refresh_session(state))
}

/// Asks the server again whether this sign-in still stands, past the cached access token: a
/// password reset elsewhere ends the session at once, but its token keeps verifying until it
/// expires. The error is the sign-in error when it's gone.
pub(crate) fn recheck_session(state: &State) -> Result<(), String> {
    let _one = state.refreshing.locked();
    *state.session.locked() = None;
    refresh_session(state).map(|_| ())
}

fn refresh_session(state: &State) -> Result<(String, String), String> {
    let Some(refresh) = secret::load_from(TARGET) else { return Err("Sign in first.".into()) };
    let res = with_key(state.http.post(format!("{URL}/auth/v1/token?grant_type=refresh_token")))
        .json(&json!({ "refresh_token": refresh }))
        .send()
        .map_err(|_| "Can't reach Sanctum's server.".to_string())?;
    if res.status().as_u16() == 400 || res.status().as_u16() == 401 {
        // Revoked or rotated away: signed out. The remembered partner (settings) stays, so a
        // seal running now still treats the partner as linked.
        secret::clear_at(TARGET);
        *state.session.locked() = None;
        return Err("Your sign-in expired. Sign in again.".into());
    }
    if !res.status().is_success() {
        return Err(error_text(res));
    }
    let t: TokenReply = res.json().text()?;
    store(state, t)?;
    let s = state.session.locked();
    let s = s.as_ref().unwrap();
    Ok((s.access.clone(), s.user_id.clone()))
}

pub(crate) fn authed(state: &State, req: RequestBuilder) -> Result<(RequestBuilder, String), String> {
    let (access, user) = session(state)?;
    Ok((with_key(req).bearer_auth(access), user))
}

pub(crate) fn send(req: RequestBuilder) -> Result<Value, String> {
    let res = req.send().map_err(|_| "Can't reach Sanctum's server.".to_string())?;
    if !res.status().is_success() {
        return Err(error_text(res));
    }
    let text = res.text().unwrap_or_default();
    Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
}

// --- Status and partner ------------------------------------------------------------------

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    /// This build has a Supabase project to talk to.
    pub configured: bool,
    pub signed_in: bool,
    pub email: Option<String>,
    pub connecting: bool,
    pub error: Option<String>,
}

fn status_of(state: &State) -> Status {
    let session = state.session.locked();
    Status {
        configured: configured(),
        signed_in: configured() && (session.is_some() || secret::load_from(TARGET).is_some()),
        email: session.as_ref().and_then(|s| s.email.clone()),
        connecting: state.connecting.load(Ordering::SeqCst),
        error: state.error.locked().clone(),
    }
}

pub(crate) fn emit(app: &AppHandle) {
    let _ = app.emit(EVENT, status_of(&app.state::<Shared>().cloud));
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Partner {
    pub email: Option<String>,
    pub name: Option<String>,
    /// "active" or "removal_requested".
    pub status: String,
    pub since: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Invite {
    pub link: String,
    pub expires_at: String,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PartnerStatus {
    pub email: Option<String>,
    pub partner: Option<Partner>,
    pub invite: Option<Invite>,
    /// People who chose you as their partner.
    pub partner_of: Vec<String>,
}

pub fn invite_link(token: &str) -> String {
    format!("{}/invite/{token}", PARTNER_URL.trim_end_matches('/'))
}

fn partner_status(state: &State) -> Result<PartnerStatus, String> {
    let (access, me) = session(state)?;
    let get = |path: &str| send(with_key(state.http.get(format!("{URL}/rest/v1/{path}"))).bearer_auth(&access));
    let links = get("partnerships?select=id,user_id,partner_id,status,created_at&status=neq.ended")?;
    let links = links.as_array().cloned().unwrap_or_default();
    let ids: Vec<String> = links.iter().flat_map(|l| [l["user_id"].as_str(), l["partner_id"].as_str()]).flatten().map(String::from).collect();
    let profiles = if ids.is_empty() { Value::Array(vec![]) } else { get(&format!("profiles_user?select=id,email,display_name&id=in.({})", ids.join(",")))? };
    let profile = |id: &str| profiles.as_array().and_then(|ps| ps.iter().find(|p| p["id"] == id)).cloned().unwrap_or_default();

    let mut out = PartnerStatus { email: profile(&me)["email"].as_str().map(String::from), ..Default::default() };
    for l in &links {
        if l["user_id"] == me.as_str() {
            let p = profile(l["partner_id"].as_str().unwrap_or(""));
            out.partner = Some(Partner {
                email: p["email"].as_str().map(String::from),
                name: p["display_name"].as_str().map(String::from),
                status: l["status"].as_str().unwrap_or("active").into(),
                since: l["created_at"].as_str().unwrap_or("").into(),
            });
        } else {
            let p = profile(l["user_id"].as_str().unwrap_or(""));
            out.partner_of.push(p["display_name"].as_str().or(p["email"].as_str()).unwrap_or("Someone").into());
        }
    }
    if out.partner.is_none() {
        let now = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
        let invites = get(&format!("invites?select=token,expires_at&used_at=is.null&expires_at=gt.{now}&order=created_at.desc&limit=1"))?;
        out.invite = invites.get(0).map(|i| Invite { link: invite_link(i["token"].as_str().unwrap_or("")), expires_at: i["expires_at"].as_str().unwrap_or("").into() });
    }
    Ok(out)
}

/// Settings that remember the partner link between lookups (2026-11-17), so being offline or
/// signed out never reads as "no partner". Protected from set_setting/get_setting.
pub const K_PARTNER_LINKED: &str = "partner_linked";
pub const K_PARTNER_NAME: &str = "partner_name";

/// What a partner lookup found.
#[derive(Debug, Clone, PartialEq)]
pub enum PartnerLookup {
    /// The server says a partner is linked (active, or a removal they haven't approved yet).
    Linked(String),
    /// The server says there's no partner, or this build has no accounts.
    None,
    /// The server couldn't be asked (offline, signed out, an error): use what was remembered.
    Unknown(String),
}

fn partner_label(p: &Partner) -> String {
    p.name.clone().or(p.email.clone()).unwrap_or_else(|| "your partner".into())
}

/// Saves what the server just said about the partner link.
pub fn remember_partner(conn: &rusqlite::Connection, status: &PartnerStatus) {
    let (linked, name) = match &status.partner {
        Some(p) => ("1", partner_label(p)),
        None => ("0", String::new()),
    };
    let _ = crate::db::set_setting(conn, K_PARTNER_LINKED, linked);
    let _ = crate::db::set_setting(conn, K_PARTNER_NAME, &name);
}

/// The partner the last good lookup found, if one was linked.
pub fn remembered_partner(conn: &rusqlite::Connection) -> Option<String> {
    let get = |k: &str| crate::db::get_setting(conn, k).ok().flatten();
    (get(K_PARTNER_LINKED).as_deref() == Some("1")).then(|| get(K_PARTNER_NAME).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| "your partner".into()))
}

/// Who the partner is, three ways (2026-11-17: offline or signed out used to read as no partner,
/// so level 3 ended the seal at once, against SPEC 4.0.3). A good answer is remembered.
pub fn partner_lookup(app: &AppHandle) -> PartnerLookup {
    if !configured() {
        return PartnerLookup::None;
    }
    let shared = app.state::<Shared>();
    match partner_status(&shared.cloud) {
        Ok(status) => {
            let conn = shared.db.locked();
            if holds_partner(sealed_now(&shared), &status, remembered_partner(&conn)) {
                return PartnerLookup::Unknown(OTHER_ACCOUNT_MID_SEAL.into());
            }
            remember_partner(&conn, &status);
            status.partner.as_ref().map_or(PartnerLookup::None, |p| PartnerLookup::Linked(partner_label(p)))
        }
        Err(e) => PartnerLookup::Unknown(e),
    }
}

/// Saves a good partner answer before handing it back.
fn known(shared: &Shared, status: Result<PartnerStatus, String>) -> Result<PartnerStatus, String> {
    if let Ok(s) = &status {
        let conn = shared.db.locked();
        if !holds_partner(sealed_now(shared), s, remembered_partner(&conn)) {
            remember_partner(&conn, s);
        }
    }
    status
}

fn sealed_now(shared: &Shared) -> bool {
    shared.sealed() || shared.engine.is_active()
}

/// Why a seal still waits for the partner after "no partner" came back mid-seal.
const OTHER_ACCOUNT_MID_SEAL: &str = "This seal started with a partner. Sign in with that account, or wait until the seal ends.";

/// During a seal, "no partner" doesn't replace a remembered one: a partner can't be
/// removed mid-seal, so that answer means another account signed in, and the seal keeps its
/// partner until it ends.
fn holds_partner(sealed: bool, status: &PartnerStatus, remembered: Option<String>) -> bool {
    sealed && status.partner.is_none() && remembered.is_some()
}

/// Level 3 with a partner: files the request and emails them. Returns its id.
pub fn create_unlock_request(app: &AppHandle, reason: &str) -> Result<String, String> {
    let shared = app.state::<Shared>();
    let state = &shared.cloud;
    // The partner's approve screen shows the session and its time left.
    let view = shared.engine.view();
    let profile = view.as_ref().map(|v| v.profile_name.clone());
    let ends_at = view.as_ref().and_then(|v| chrono::DateTime::from_timestamp_millis(v.ends_at)).map(|t| t.to_rfc3339());
    let minutes_in = view.as_ref().map(|v| v.elapsed_ms / 60_000);
    let (req, me) = authed(state, state.http.post(format!("{URL}/rest/v1/unlock_requests")))?;
    let body = json!({ "user_id": me, "reason": reason, "level": 3, "profile_name": profile, "ends_at": ends_at });
    let rows = send(req.header("Prefer", "return=representation").json(&body))?;
    let id = rows.get(0).and_then(|r| r["id"].as_str()).ok_or("The request didn't come back.")?.to_string();
    if let Ok((req, _)) = authed(state, state.http.post(format!("{URL}/functions/v1/notify"))) {
        let _ = send(req.json(&json!({ "kind": "unlock_request", "detail": reason, "requestId": id, "profile": profile, "minutesIn": minutes_in })));
    }
    Ok(id)
}

/// The request's status ("pending", "approved", "denied", "expired") and the partner's note.
pub fn unlock_request_status(app: &AppHandle, id: &str) -> Result<(String, Option<String>), String> {
    let state = &app.state::<Shared>().cloud;
    let (req, _) = authed(state, state.http.get(format!("{URL}/rest/v1/unlock_requests?select=status,note&id=eq.{id}")))?;
    let rows = send(req)?;
    let row = rows.get(0).ok_or("The request is gone.")?;
    Ok((row["status"].as_str().unwrap_or("pending").to_string(), row["note"].as_str().map(String::from)))
}

pub fn cancel_unlock_request(app: &AppHandle, id: &str) {
    let state = &app.state::<Shared>().cloud;
    if let Ok((req, _)) = authed(state, state.http.post(format!("{URL}/rest/v1/rpc/cancel_unlock_request"))) {
        let _ = send(req.json(&json!({ "rid": id })));
    }
}

/// Tells the partner (if any) what happened. Best effort, off the calling thread.
pub fn notify(app: &AppHandle, kind: &'static str, detail: String) {
    if !configured() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = &app.state::<Shared>().cloud;
        if let Ok((req, _)) = authed(state, state.http.post(format!("{URL}/functions/v1/notify"))) {
            let _ = send(req.json(&json!({ "kind": kind, "detail": detail })));
        }
    });
}

/// Signs this device out of the account (the account itself stays). Also used by Start over.
pub fn sign_out(app: &AppHandle) -> Status {
    let state = &app.state::<Shared>().cloud;
    if configured() {
        if let Ok((req, _)) = authed(state, state.http.post(format!("{URL}/auth/v1/logout"))) {
            let _ = req.send();
        }
    }
    secret::clear_at(TARGET);
    *state.session.locked() = None;
    *state.error.locked() = None;
    emit(app);
    status_of(state)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_errors_never_reach_the_screen() {
        use reqwest::StatusCode as S;
        let rls = json!({ "code": "42501", "message": "new row violates row-level security policy for table \"sync_ops\"" });
        assert_eq!(error_from(S::FORBIDDEN, &rls), REFUSED);
        assert_eq!(error_from(S::BAD_REQUEST, &json!({ "code": "PGRST204", "message": "Could not find the column" })), REFUSED);
        // The server's own sentences and sign-in errors pass through.
        assert_eq!(error_from(S::BAD_REQUEST, &json!({ "code": "P0001", "message": "This pairing can't take a delivery now." })), "This pairing can't take a delivery now.");
        // Add a device's rate limit (sync_pairings_rate) reads as the server wrote it.
        assert_eq!(error_from(S::BAD_REQUEST, &json!({ "code": "P0001", "message": "Wait a moment before making another code." })), "Wait a moment before making another code.");
        assert_eq!(error_from(S::BAD_REQUEST, &json!({ "code": 400, "error_code": "weak_password", "msg": "Password is too weak" })), "Password is too weak");
    }

    #[test]
    fn refreshes_run_one_at_a_time() {
        let lock = Mutex::new(());
        let token: Mutex<Option<u32>> = Mutex::new(None);
        let refreshes = std::sync::atomic::AtomicU32::new(0);
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|s| {
            for _ in 0..8 {
                s.spawn(|| {
                    barrier.wait();
                    let got: Result<u32, ()> = single_flight(&lock, || *token.locked(), || {
                        // Spends the (rotating) refresh token: only one caller may.
                        let n = refreshes.fetch_add(1, Ordering::SeqCst) + 1;
                        std::thread::sleep(Duration::from_millis(50));
                        *token.locked() = Some(n);
                        Ok(n)
                    });
                    assert_eq!(got, Ok(1));
                });
            }
        });
        assert_eq!(refreshes.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn the_partner_link_is_remembered_between_lookups() {
        let mut conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::prepare(&mut conn).unwrap();
        assert_eq!(remembered_partner(&conn), None);
        let linked = PartnerStatus { partner: Some(Partner { name: Some("Sam".into()), status: "active".into(), ..Default::default() }), ..Default::default() };
        remember_partner(&conn, &linked);
        assert_eq!(remembered_partner(&conn).as_deref(), Some("Sam"));
        // A removal the partner hasn't approved is still a link.
        let pending = PartnerStatus { partner: Some(Partner { email: Some("sam@x.org".into()), status: "removal_requested".into(), ..Default::default() }), ..Default::default() };
        remember_partner(&conn, &pending);
        assert_eq!(remembered_partner(&conn).as_deref(), Some("sam@x.org"));
        // Only a good answer of "none" clears it.
        remember_partner(&conn, &PartnerStatus::default());
        assert_eq!(remembered_partner(&conn), None);
    }

    #[test]
    fn another_account_mid_seal_keeps_the_seals_partner() {
        // During a seal, "no partner" (another account signed in) doesn't replace
        // the remembered partner; outside a seal, or with a partner, it's taken as it comes.
        let sam = || Some("Sam".to_string());
        let none = PartnerStatus::default();
        let linked = PartnerStatus { partner: Some(Partner { name: Some("Alex".into()), status: "active".into(), ..Default::default() }), ..Default::default() };
        assert!(holds_partner(true, &none, sam()));
        assert!(!holds_partner(false, &none, sam()));
        assert!(!holds_partner(true, &none, None));
        assert!(!holds_partner(true, &linked, sam()));
    }

}
