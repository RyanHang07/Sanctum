//! The optional Sanctum account and accountability partner (SPEC 4.6, M6), on Supabase.
//!
//! Sign-in is Google or an email link, both through Supabase Auth with PKCE and a loopback
//! redirect to 127.0.0.1. The refresh token lives in Windows Credential Manager; the access
//! token only in memory. Everything else goes through PostgREST and Edge Functions as the
//! signed-in user, so row-level security decides what this app can see.

use crate::engine::Locked;
use crate::gcal::{oauth, secret};
use crate::Shared;
use reqwest::blocking::{Client, RequestBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State as TauriState};

/// The Supabase project, set at build time (build.rs, docs/self-hosting.md). The publishable
/// key is public by design (SPEC 6); RLS guards the data. Empty: accounts are off in this build.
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
    let t: TokenReply = res.json().map_err(|e| e.to_string())?;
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

// --- Sign-in -----------------------------------------------------------------------------

pub enum Method {
    Google,
}

fn redirect_for(state_token: &str) -> String {
    format!("http://127.0.0.1:{REDIRECT_PORT}/auth/callback?s={state_token}")
}

pub fn google_url(redirect: &str, challenge: &str) -> String {
    google_url_at(URL, redirect, challenge)
}

/// Kept apart from the build's URL so it's testable in builds without accounts (CI).
fn google_url_at(base: &str, redirect: &str, challenge: &str) -> String {
    reqwest::Url::parse_with_params(
        &format!("{base}/auth/v1/authorize"),
        &[("provider", "google"), ("redirect_to", redirect), ("code_challenge", challenge), ("code_challenge_method", "s256")],
    )
    .expect("static URL")
    .to_string()
}

#[derive(Debug, PartialEq)]
pub enum Callback {
    Code(String),
    Failed(String),
    /// Some other request (a favicon); keep waiting.
    Other,
}

/// Reads `GET /auth/callback?s=...&code=... HTTP/1.1`.
pub fn parse_callback(request_line: &str, expected: &str) -> Callback {
    let target = request_line.split_whitespace().nth(1).unwrap_or("");
    let Ok(url) = reqwest::Url::parse(&format!("http://127.0.0.1{target}")) else { return Callback::Other };
    if url.path() != "/auth/callback" {
        return Callback::Other;
    }
    let get = |k: &str| url.query_pairs().find(|(key, _)| key == k).map(|(_, v)| v.into_owned());
    if get("s").as_deref() != Some(expected) {
        return Callback::Failed("That sign-in didn't come from Sanctum. Try again.".into());
    }
    if let Some(e) = get("error_description").or_else(|| get("error")) {
        return Callback::Failed(e);
    }
    get("code").map(Callback::Code).unwrap_or(Callback::Failed("No sign-in code came back.".into()))
}

/// Text for the callback page. An error from the query string is shown there, so it's escaped
/// (security review 2026-12-01).
fn escape(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '&' => "&amp;".to_string(),
            '<' => "&lt;".to_string(),
            '>' => "&gt;".to_string(),
            '"' => "&quot;".to_string(),
            '\'' => "&#39;".to_string(),
            c => c.to_string(),
        })
        .collect()
}

fn page(heading: &str, body: &str) -> String {
    let (heading, body) = (escape(heading), escape(body));
    let html = format!(
        "<!doctype html><meta charset=utf-8><title>Sanctum</title>\
         <body style=\"margin:0;height:100vh;display:grid;place-items:center;background:#0B0D12;color:#E6E9EF;font:14px system-ui,sans-serif\">\
         <div style=\"text-align:center\"><h1 style=\"font-size:20px;margin:0 0 8px\">{heading}</h1>\
         <p style=\"margin:0;color:#8A93A6\">{body}</p></div>"
    );
    format!("HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{html}", html.len())
}

fn wait_for_code(listener: &TcpListener, expected: &str, timeout: Duration, cancel: &AtomicBool) -> Result<String, String> {
    listener.set_nonblocking(true).map_err(|e| e.to_string())?;
    let deadline = Instant::now() + timeout;
    loop {
        if cancel.load(Ordering::SeqCst) {
            return Err("Sign-in was cancelled.".into());
        }
        if Instant::now() > deadline {
            return Err("Sign-in timed out. Try again.".into());
        }
        let (mut stream, _) = match listener.accept() {
            Ok(s) => s,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
            Err(e) => return Err(e.to_string()),
        };
        let _ = stream.set_nonblocking(false);
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut line = String::new();
        let _ = BufReader::new(&stream).read_line(&mut line);
        let result = parse_callback(&line, expected);
        let reply = match &result {
            Callback::Code(_) => page("You're signed in to Sanctum.", "Close this tab and go back to Sanctum."),
            Callback::Failed(e) => page("You're not signed in.", e),
            Callback::Other => "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
        };
        let _ = stream.write_all(reply.as_bytes());
        match result {
            Callback::Code(c) => return Ok(c),
            Callback::Failed(e) => return Err(e),
            Callback::Other => continue,
        }
    }
}

fn sign_in(app: &AppHandle, method: Method) -> Result<(), String> {
    let shared = app.state::<Shared>();
    let state = &shared.cloud;
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).map_err(|_| format!("Port {REDIRECT_PORT} is busy. Close whatever uses it and try again."))?;
    let pkce = oauth::pkce();
    let expected = oauth::new_state();
    let redirect = redirect_for(&expected);
    let wait = match &method {
        Method::Google => {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_url(google_url(&redirect, &pkce.challenge), None::<&str>).map_err(|e| e.to_string())?;
            GOOGLE_WAIT
        }
    };
    let code = wait_for_code(&listener, &expected, wait, &state.cancel)?;
    let t: TokenReply = serde_json::from_value(send(
        with_key(state.http.post(format!("{URL}/auth/v1/token?grant_type=pkce"))).json(&json!({ "auth_code": code, "code_verifier": pkce.verifier })),
    )?)
    .map_err(|e| e.to_string())?;
    signed_in(app, t)
}

/// Keeps the session, then names the account: the name on Home becomes the name your partner sees.
fn signed_in(app: &AppHandle, t: TokenReply) -> Result<(), String> {
    let shared = app.state::<Shared>();
    let state = &shared.cloud;
    store(state, t)?;
    let name = Some(shared.db.locked()).and_then(|c| crate::db::get_setting(&c, "display_name").ok().flatten()).filter(|n| !n.trim().is_empty());
    if let Some(name) = name {
        let (_, me) = session(state)?;
        if let Ok((req, _)) = authed(state, state.http.patch(format!("{URL}/rest/v1/profiles_user?id=eq.{me}"))) {
            let _ = send(req.json(&json!({ "display_name": name.trim() })));
        }
    }
    // Sync paused by a lost sign-in picks up again now.
    crate::live_run::wake(app);
    Ok(())
}

// --- Email and password (phase 2.5) --------------------------------------------------------
//
// Confirmation and reset use the 6-digit code from Supabase's email, typed into Sanctum (decided
// 2026-12-01): it works when the email is read on a phone and needs no local port. Replies never
// say whether an address has an account, and neither the password nor the code is ever logged
// or echoed back.

/// What a code is for: confirming a new account, or setting a new password.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Purpose {
    Confirm,
    Reset,
}

/// Signed in, or waiting for the code sent to the address.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", tag = "step")]
pub enum PasswordStep {
    SignedIn,
    Code,
}

pub fn check_email(email: &str) -> Result<String, String> {
    let email = email.trim().to_lowercase();
    let ok = email.len() >= 5
        && !email.contains(char::is_whitespace)
        && email.split_once('@').is_some_and(|(user, host)| !user.is_empty() && host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !host.contains('@'));
    if ok {
        Ok(email)
    } else {
        Err("That doesn't look like an email address.".into())
    }
}

/// At least 8 characters; at most 72 bytes, where Supabase's hash stops reading.
pub fn check_password(password: &str) -> Result<(), String> {
    if password.chars().count() < 8 {
        return Err("Use at least 8 characters.".into());
    }
    if password.len() > 72 {
        return Err("Use at most 72 characters. Accented letters and emoji count as two or more.".into());
    }
    Ok(())
}

/// The six digits, with any spaces or dashes a paste brings along removed.
pub fn check_code(code: &str) -> Result<String, String> {
    let digits: String = code.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if digits.len() == 6 && digits.chars().all(|c| c.is_ascii_digit()) {
        Ok(digits)
    } else {
        Err("Enter the 6-digit code from the email.".into())
    }
}

/// Supabase's error code for a failed auth call, mapped to what Sanctum says. Unknown codes get a
/// plain line rather than the server's text.
pub fn auth_error(code: &str) -> String {
    match code {
        "invalid_credentials" => "That email and password don't match.",
        "otp_expired" | "otp_disabled" => "That code is wrong or expired. Send a new one.",
        "weak_password" => "Pick a stronger password: longer, and not a common one.",
        "same_password" => "Pick a password you haven't used here.",
        "over_email_send_rate_limit" | "over_request_rate_limit" => "Too many tries. Wait a minute and try again.",
        "signup_disabled" | "email_provider_disabled" => "Email sign-in is off for now. Continue with Google.",
        _ => "Sanctum's server didn't accept that. Try again.",
    }
    .into()
}

/// A failed auth reply: its `error_code`, or `None` when Supabase sent none.
fn auth_code_of(res: reqwest::blocking::Response) -> Option<String> {
    let body: Value = res.json().unwrap_or_default();
    body["error_code"].as_str().map(String::from)
}

/// POSTs an auth call; a failure comes back as its error code.
fn auth_post(state: &State, path: &str, body: Value) -> Result<Value, Option<String>> {
    let res = with_key(state.http.post(format!("{URL}/auth/v1/{path}"))).json(&body).send().map_err(|_| Some("unreachable".to_string()))?;
    if !res.status().is_success() {
        return Err(auth_code_of(res));
    }
    Ok(res.json().unwrap_or(Value::Null))
}

fn auth_message(code: Option<String>) -> String {
    match code.as_deref() {
        Some("unreachable") => "Can't reach Sanctum's server.".into(),
        Some(c) => auth_error(c),
        None => auth_error(""),
    }
}

fn not_busy(state: &State) -> Result<(), String> {
    if !configured() {
        return Err("Accounts aren't set up in this build. See docs/self-hosting.md.".into());
    }
    if state.connecting.load(Ordering::SeqCst) {
        return Err("Finish or cancel the Google sign-in first.".into());
    }
    Ok(())
}

/// A new account. Whether or not the address already has one, the reply is the same: enter the
/// code from the email (no account enumeration). Supabase sends a code only for a new address.
fn sign_up(app: &AppHandle, email: &str, password: &str) -> Result<PasswordStep, String> {
    let state = &app.state::<Shared>().cloud;
    match auth_post(state, "signup", json!({ "email": email, "password": password })) {
        // Email confirmation off on the server: the reply is already a session.
        Ok(v) if v.get("access_token").is_some() => {
            signed_in(app, serde_json::from_value(v).map_err(|e| e.to_string())?)?;
            Ok(PasswordStep::SignedIn)
        }
        Ok(_) => Ok(PasswordStep::Code),
        Err(Some(c)) if c == "user_already_exists" || c == "email_exists" => Ok(PasswordStep::Code),
        Err(c) => Err(auth_message(c)),
    }
}

/// Signs in. An account still waiting for its code gets a fresh one, and the code step.
fn sign_in_password(app: &AppHandle, email: &str, password: &str) -> Result<PasswordStep, String> {
    let state = &app.state::<Shared>().cloud;
    match auth_post(state, "token?grant_type=password", json!({ "email": email, "password": password })) {
        Ok(v) => {
            signed_in(app, serde_json::from_value(v).map_err(|e| e.to_string())?)?;
            Ok(PasswordStep::SignedIn)
        }
        Err(Some(c)) if c == "email_not_confirmed" => {
            let _ = auth_post(state, "resend", json!({ "type": "signup", "email": email }));
            Ok(PasswordStep::Code)
        }
        Err(c) => Err(auth_message(c)),
    }
}

/// Sends a code: a new confirmation code, or a reset code. Always "sent", whether or not the
/// address has an account; only a rate limit or no connection is reported.
fn send_code(state: &State, email: &str, purpose: Purpose) -> Result<(), String> {
    let reply = match purpose {
        Purpose::Confirm => auth_post(state, "resend", json!({ "type": "signup", "email": email })),
        Purpose::Reset => auth_post(state, "recover", json!({ "email": email })),
    };
    match reply {
        Err(Some(c)) if c == "unreachable" || c.starts_with("over_") => Err(auth_message(Some(c))),
        _ => Ok(()),
    }
}

fn verify(state: &State, email: &str, code: &str, purpose: Purpose) -> Result<TokenReply, String> {
    let kind = match purpose {
        Purpose::Confirm => "email",
        Purpose::Reset => "recovery",
    };
    let v = auth_post(state, "verify", json!({ "type": kind, "email": email, "token": code })).map_err(auth_message)?;
    serde_json::from_value(v).map_err(|_| auth_error(""))
}

/// Confirms a new account with its code, which signs it in.
fn confirm(app: &AppHandle, email: &str, code: &str) -> Result<(), String> {
    let t = verify(&app.state::<Shared>().cloud, email, code, Purpose::Confirm)?;
    signed_in(app, t)
}

/// The new password went in, but other sign-ins couldn't be ended.
pub const OTHERS_STILL_IN: &str = "Your new password is saved, but your other devices are still signed in. Reset it again to sign them out.";

/// Sets a new password with a reset code, then signs out every other session: whoever knew the
/// old password is out. The code proved the address, so this PC stays signed in even if the
/// password is refused, and says so.
fn reset(app: &AppHandle, email: &str, code: &str, password: &str) -> Result<(), String> {
    let state = &app.state::<Shared>().cloud;
    let t = verify(state, email, code, Purpose::Reset)?;
    let access = t.access_token.clone();
    let put = with_key(state.http.put(format!("{URL}/auth/v1/user"))).bearer_auth(&access).json(&json!({ "password": password })).send();
    let saved = match put {
        Ok(res) if res.status().is_success() => Ok(()),
        Ok(res) => Err(auth_message(auth_code_of(res))),
        Err(_) => Err(auth_message(Some("unreachable".into()))),
    };
    // The reply to the password change may carry a rotated session; the verify one still works.
    signed_in(app, t)?;
    match saved {
        Ok(()) => {
            // Checked (review E3): a reset that left the old password's sessions signed in says so.
            let out = with_key(state.http.post(format!("{URL}/auth/v1/logout?scope=others"))).bearer_auth(&access).send();
            match out {
                Ok(res) if res.status().is_success() => Ok(()),
                _ => Err(OTHERS_STILL_IN.into()),
            }
        }
        Err(e) => Err(format!("Signed in, but the new password wasn't saved. {e}")),
    }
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

/// During a seal, "no partner" doesn't replace a remembered one (review E7): a partner can't be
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

// --- Commands ----------------------------------------------------------------------------

#[tauri::command]
pub fn cloud_status(shared: TauriState<Shared>) -> Status {
    status_of(&shared.cloud)
}

fn start_sign_in(app: AppHandle, method: Method) -> Result<Status, String> {
    if !configured() {
        return Err("Accounts aren't set up in this build. See docs/self-hosting.md.".into());
    }
    let state = &app.state::<Shared>().cloud;
    // Claim first, then look at the other kind (review E4): password_call does the same in the
    // other order, so of two that start together at least one sees the other and backs out.
    if state.connecting.swap(true, Ordering::SeqCst) {
        return Err("Already signing in.".into());
    }
    if state.password_busy.load(Ordering::SeqCst) {
        state.connecting.store(false, Ordering::SeqCst);
        return Err("Already signing in.".into());
    }
    state.cancel.store(false, Ordering::SeqCst);
    *state.error.locked() = None;
    let status = status_of(state);
    let handle = app.clone();
    std::thread::spawn(move || {
        let result = sign_in(&handle, method);
        let state = &handle.state::<Shared>().cloud;
        state.connecting.store(false, Ordering::SeqCst);
        *state.error.locked() = result.err();
        emit(&handle);
    });
    emit(&app);
    Ok(status)
}

#[tauri::command]
pub fn cloud_sign_in_google(app: AppHandle) -> Result<Status, String> {
    start_sign_in(app, Method::Google)
}

/// Runs an email-and-password call off the main thread, then tells every window.
async fn password_call<T: Send + 'static>(app: AppHandle, f: impl FnOnce(&AppHandle) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let state = &app.state::<Shared>().cloud;
    not_busy(state)?;
    if state.password_busy.swap(true, Ordering::SeqCst) {
        return Err("Already signing in.".into());
    }
    // Checked again now that this call holds the flag, so a Google sign-in can't slip in between.
    if state.connecting.load(Ordering::SeqCst) {
        state.password_busy.store(false, Ordering::SeqCst);
        return Err("Finish or cancel the Google sign-in first.".into());
    }
    let joined = tauri::async_runtime::spawn_blocking(move || {
        let out = f(&app);
        app.state::<Shared>().cloud.password_busy.store(false, Ordering::SeqCst);
        emit(&app);
        out
    })
    .await;
    joined.map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cloud_sign_up(app: AppHandle, email: String, password: String) -> Result<PasswordStep, String> {
    let email = check_email(&email)?;
    check_password(&password)?;
    password_call(app, move |app| sign_up(app, &email, &password)).await
}

#[tauri::command]
pub async fn cloud_sign_in_password(app: AppHandle, email: String, password: String) -> Result<PasswordStep, String> {
    let email = check_email(&email)?;
    if password.is_empty() {
        return Err("Enter your password.".into());
    }
    password_call(app, move |app| sign_in_password(app, &email, &password)).await
}

#[tauri::command]
pub async fn cloud_send_code(app: AppHandle, email: String, purpose: Purpose) -> Result<(), String> {
    let email = check_email(&email)?;
    password_call(app, move |app| send_code(&app.state::<Shared>().cloud, &email, purpose)).await
}

#[tauri::command]
pub async fn cloud_confirm(app: AppHandle, email: String, code: String) -> Result<Status, String> {
    let email = check_email(&email)?;
    let code = check_code(&code)?;
    password_call(app, move |app| confirm(app, &email, &code).map(|_| status_of(&app.state::<Shared>().cloud))).await
}

#[tauri::command]
pub async fn cloud_reset_password(app: AppHandle, email: String, code: String, password: String) -> Result<Status, String> {
    let email = check_email(&email)?;
    let code = check_code(&code)?;
    check_password(&password)?;
    password_call(app, move |app| reset(app, &email, &code, &password).map(|_| status_of(&app.state::<Shared>().cloud))).await
}

#[tauri::command]
pub fn cloud_cancel_sign_in(shared: TauriState<Shared>) {
    shared.cloud.cancel.store(true, Ordering::SeqCst);
}

/// Never while sealed (2026-11-17), like deleting the account: the partner is part of the seal.
#[tauri::command]
pub async fn cloud_sign_out(app: AppHandle) -> Result<Status, String> {
    {
        let shared = app.state::<Shared>();
        if shared.sealed() || shared.engine.is_active() {
            return Err("Signing out waits until the seal ends.".into());
        }
    }
    // Signing out turns sync off on this PC and keeps its data (plan 3.5): joining again takes
    // a new code. Recording stops too, and the sync status clears (review E2).
    tauri::async_runtime::spawn_blocking(move || {
        crate::live_run::left(&app);
        sign_out(&app)
    })
    .await
    .map_err(|e| e.to_string())
}

/// Deletes the account for good (v0.1): profile, partner links both ways, PIN, requests, and
/// notifications, then signs this PC out. Data on this PC stays. Never while sealed: a partner
/// is part of the seal.
#[tauri::command]
pub async fn cloud_delete_account(app: AppHandle) -> Result<Status, String> {
    {
        let shared = app.state::<Shared>();
        if shared.sealed() || shared.engine.is_active() {
            return Err("Deleting the account waits until the seal ends.".into());
        }
    }
    tauri::async_runtime::spawn_blocking(move || {
        let state = &app.state::<Shared>().cloud;
        let (req, _) = authed(state, state.http.post(format!("{URL}/functions/v1/account-delete")))?;
        send(req.json(&json!({ "confirm": "delete" })))?;
        // The synced data went with the account: sync is off here, not paused (review E1).
        crate::live_run::left(&app);
        // The partner links went with the account.
        remember_partner(&app.state::<Shared>().db.locked(), &PartnerStatus::default());
        // The session died with the account; just clear what this PC kept.
        secret::clear_at(TARGET);
        *state.session.locked() = None;
        *state.error.locked() = None;
        emit(&app);
        Ok(status_of(state))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Signs this PC out of the account (the account itself stays). Also used by Start over.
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

/// Runs a partner call off the main thread; a good answer is remembered (`known`).
fn blocking(app: AppHandle, f: impl FnOnce(&State) -> Result<PartnerStatus, String> + Send + 'static) -> tauri::async_runtime::JoinHandle<Result<PartnerStatus, String>> {
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Shared>();
        known(&shared, f(&shared.cloud))
    })
}

#[tauri::command]
pub async fn cloud_partner(app: AppHandle) -> Result<PartnerStatus, String> {
    blocking(app, partner_status).await.map_err(|e| e.to_string())?
}

/// Creates a fresh single-use invite link (48 hours), replacing any unused one.
#[tauri::command]
pub async fn cloud_create_invite(app: AppHandle) -> Result<PartnerStatus, String> {
    blocking(app, |state| {
        let (req, me) = authed(state, state.http.delete(format!("{URL}/rest/v1/invites?used_at=is.null")))?;
        send(req)?;
        let (req, _) = authed(state, state.http.post(format!("{URL}/rest/v1/invites")))?;
        send(req.header("Prefer", "return=minimal").json(&json!({ "user_id": me })))?;
        partner_status(state)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Has Sanctum email the open invite link to your partner-to-be (at most 5 a day).
#[tauri::command]
pub async fn cloud_email_invite(app: AppHandle, email: String) -> Result<PartnerStatus, String> {
    blocking(app, move |state| {
        let status = partner_status(state)?;
        let link = status.invite.as_ref().map(|i| i.link.clone()).ok_or("Make an invite link first.")?;
        let token = link.rsplit('/').next().unwrap_or_default().to_string();
        let (req, _) = authed(state, state.http.post(format!("{URL}/functions/v1/invite")))?;
        send(req.json(&json!({ "action": "email", "token": token, "email": email.trim() })))?;
        partner_status(state)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn cloud_cancel_invite(app: AppHandle) -> Result<PartnerStatus, String> {
    blocking(app, |state| {
        let (req, _) = authed(state, state.http.delete(format!("{URL}/rest/v1/invites?used_at=is.null")))?;
        send(req)?;
        partner_status(state)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Asks the partner to release you; they approve on their page (SPEC 4.6).
#[tauri::command]
pub async fn cloud_request_removal(app: AppHandle, shared: TauriState<'_, Shared>, cancel: bool) -> Result<PartnerStatus, String> {
    if !cancel && shared.engine.is_active() {
        return Err("Partner changes wait until the seal ends.".into());
    }
    blocking(app, move |state| {
        let rpc = if cancel { "cancel_partner_removal" } else { "request_partner_removal" };
        let (req, _) = authed(state, state.http.post(format!("{URL}/rest/v1/rpc/{rpc}")))?;
        send(req.json(&json!({})))?;
        partner_status(state)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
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

    use super::*;

    #[test]
    fn checks_an_email_address() {
        assert_eq!(check_email("  Me@Example.com ").unwrap(), "me@example.com");
        for bad in ["", "me", "me@", "@example.com", "me@example", "me @example.com", "me@.com", "me@example.", "a@b@c.com"] {
            assert!(check_email(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn checks_a_password() {
        assert!(check_password("1234567").is_err());
        assert!(check_password("12345678").is_ok());
        // Counted in characters for the minimum, in bytes for the hash's limit.
        assert!(check_password("ééééééé").is_err());
        assert!(check_password(&"a".repeat(72)).is_ok());
        assert!(check_password(&"a".repeat(73)).is_err());
        // 40 accented letters are 80 bytes: refused, and the message says why.
        let e = check_password(&"é".repeat(40)).unwrap_err();
        assert!(e.contains("Accented letters and emoji"), "{e}");
    }

    #[test]
    fn reads_a_code_as_pasted() {
        assert_eq!(check_code("123456").unwrap(), "123456");
        assert_eq!(check_code(" 123 456 ").unwrap(), "123456");
        assert_eq!(check_code("123-456").unwrap(), "123456");
        for bad in ["12345", "1234567", "12345a", "١٢٣٤٥٦", ""] {
            assert!(check_code(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn auth_errors_never_say_whether_an_account_exists() {
        // A wrong password and an unknown address read the same; unknown codes get a plain line.
        assert_eq!(auth_error("invalid_credentials"), "That email and password don't match.");
        assert_eq!(auth_error("user_not_found"), auth_error("anything_else"));
        assert!(!auth_error("whatever").contains("whatever"));
        assert_eq!(auth_error("otp_expired"), "That code is wrong or expired. Send a new one.");
    }

    #[test]
    fn a_purpose_and_a_step_cross_the_bridge_as_words() {
        assert_eq!(serde_json::from_str::<Purpose>("\"confirm\"").unwrap(), Purpose::Confirm);
        assert_eq!(serde_json::from_str::<Purpose>("\"reset\"").unwrap(), Purpose::Reset);
        assert_eq!(serde_json::to_string(&PasswordStep::Code).unwrap(), r#"{"step":"code"}"#);
        assert_eq!(serde_json::to_string(&PasswordStep::SignedIn).unwrap(), r#"{"step":"signedIn"}"#);
    }

    #[test]
    fn the_callback_page_shows_errors_as_text() {
        let reply = page("You're not signed in.", "<script>alert(1)</script> & \"x\"");
        assert!(!reply.contains("<script>"));
        assert!(reply.contains("&lt;script&gt;alert(1)&lt;/script&gt; &amp; &quot;x&quot;"));
        assert!(reply.contains("You&#39;re not signed in."));
        // Content-Length counts the escaped page.
        let (head, body) = reply.split_once("\r\n\r\n").unwrap();
        assert!(head.contains(&format!("Content-Length: {}", body.len())));
    }

    #[test]
    fn reads_the_callback() {
        assert_eq!(parse_callback("GET /auth/callback?s=abc&code=xyz HTTP/1.1", "abc"), Callback::Code("xyz".into()));
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1", "abc"), Callback::Other);
        assert!(matches!(parse_callback("GET /auth/callback?s=evil&code=xyz HTTP/1.1", "abc"), Callback::Failed(_)));
        assert_eq!(
            parse_callback("GET /auth/callback?s=abc&error=access_denied&error_description=Email+link+is+invalid HTTP/1.1", "abc"),
            Callback::Failed("Email link is invalid".into())
        );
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
        // Review E7: during a seal, "no partner" (another account signed in) doesn't replace
        // the remembered partner; outside a seal, or with a partner, it's taken as it comes.
        let sam = || Some("Sam".to_string());
        let none = PartnerStatus::default();
        let linked = PartnerStatus { partner: Some(Partner { name: Some("Alex".into()), status: "active".into(), ..Default::default() }), ..Default::default() };
        assert!(holds_partner(true, &none, sam()));
        assert!(!holds_partner(false, &none, sam()));
        assert!(!holds_partner(true, &none, None));
        assert!(!holds_partner(true, &linked, sam()));
    }

    #[test]
    fn builds_urls() {
        let r = redirect_for("st");
        assert_eq!(r, format!("http://127.0.0.1:{REDIRECT_PORT}/auth/callback?s=st"));
        let g = google_url_at("https://ref.supabase.co", &r, "ch");
        assert!(g.starts_with("https://ref.supabase.co/auth/v1/authorize?provider=google&redirect_to=http%3A%2F%2F127.0.0.1"));
        assert!(g.ends_with("code_challenge=ch&code_challenge_method=s256"));
        assert!(invite_link("tok").ends_with("/invite/tok"));
    }
}
