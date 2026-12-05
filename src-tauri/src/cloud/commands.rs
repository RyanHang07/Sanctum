//! The account and the partner, for the window (see crate::cmd for the layout).

use super::sign_in::{check_code, check_email, check_password, confirm, not_busy, reset, send_code, sign_in, sign_in_password, sign_up, Method, PasswordStep, Purpose};
use super::{authed, configured, emit, known, partner_status, remember_partner, send, sign_out, status_of, PartnerStatus, State, Status, TARGET, URL};
use crate::cmd::Text;
use crate::engine::Locked;
use crate::gcal::secret;
use crate::Shared;
use serde_json::json;
use std::sync::atomic::Ordering;
use tauri::{AppHandle, Manager, State as TauriState};

#[tauri::command(async)]
pub fn cloud_status(shared: TauriState<Shared>) -> Status {
    status_of(&shared.cloud)
}

fn start_sign_in(app: AppHandle, method: Method) -> Result<Status, String> {
    if !configured() {
        return Err("Accounts aren't set up in this build. See docs/self-hosting.md.".into());
    }
    let state = &app.state::<Shared>().cloud;
    // Claim first, then look at the other kind: password_call does the same in the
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
    joined.text()?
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

#[tauri::command(async)]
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
    // Signing out turns sync off on this device and keeps its data: joining again takes
    // a new code. Recording stops too, and the sync status clears.
    tauri::async_runtime::spawn_blocking(move || {
        crate::live_run::left(&app);
        sign_out(&app)
    })
    .await
    .text()
}

/// Deletes the account for good: profile, partner links both ways, PIN, requests, and
/// notifications, then signs this device out. Data on this device stays. Never while sealed: a partner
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
        // The synced data went with the account: sync is off here, not paused.
        crate::live_run::left(&app);
        // The partner links went with the account.
        remember_partner(&app.state::<Shared>().db.locked(), &PartnerStatus::default());
        // The session died with the account; just clear what this device kept.
        secret::clear_at(TARGET);
        *state.session.locked() = None;
        *state.error.locked() = None;
        emit(&app);
        Ok(status_of(state))
    })
    .await
    .text()?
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
    blocking(app, partner_status).await.text()?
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
    .text()?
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
    .text()?
}

#[tauri::command]
pub async fn cloud_cancel_invite(app: AppHandle) -> Result<PartnerStatus, String> {
    blocking(app, |state| {
        let (req, _) = authed(state, state.http.delete(format!("{URL}/rest/v1/invites?used_at=is.null")))?;
        send(req)?;
        partner_status(state)
    })
    .await
    .text()?
}

/// Asks the partner to release you; they approve on their page.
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
    .text()?
}
