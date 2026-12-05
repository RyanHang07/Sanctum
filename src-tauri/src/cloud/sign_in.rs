//! Signing in: Google through Supabase Auth with PKCE and the loopback callback server, and
//! email and password with the 6-digit code.

use super::{authed, configured, send, session, store, with_key, State, TokenReply, GOOGLE_WAIT, REDIRECT_PORT, URL};
use crate::cmd::Text;
use crate::engine::Locked;
use crate::gcal::oauth;
use crate::Shared;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Manager};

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
    listener.set_nonblocking(true).text()?;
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

pub(super) fn sign_in(app: &AppHandle, method: Method) -> Result<(), String> {
    let shared = app.state::<Shared>();
    let state = &shared.cloud;
    let listener = TcpListener::bind(("127.0.0.1", REDIRECT_PORT)).map_err(|_| format!("Port {REDIRECT_PORT} is busy. Close whatever uses it and try again."))?;
    let pkce = oauth::pkce();
    let expected = oauth::new_state();
    let redirect = redirect_for(&expected);
    let wait = match &method {
        Method::Google => {
            use tauri_plugin_opener::OpenerExt;
            app.opener().open_url(google_url(&redirect, &pkce.challenge), None::<&str>).text()?;
            GOOGLE_WAIT
        }
    };
    let code = wait_for_code(&listener, &expected, wait, &state.cancel)?;
    let t: TokenReply = serde_json::from_value(send(
        with_key(state.http.post(format!("{URL}/auth/v1/token?grant_type=pkce"))).json(&json!({ "auth_code": code, "code_verifier": pkce.verifier })),
    )?)
    .text()?;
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

// --- Email and password --------------------------------------------------------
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

pub(super) fn not_busy(state: &State) -> Result<(), String> {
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
pub(super) fn sign_up(app: &AppHandle, email: &str, password: &str) -> Result<PasswordStep, String> {
    let state = &app.state::<Shared>().cloud;
    match auth_post(state, "signup", json!({ "email": email, "password": password })) {
        // Email confirmation off on the server: the reply is already a session.
        Ok(v) if v.get("access_token").is_some() => {
            signed_in(app, serde_json::from_value(v).text()?)?;
            Ok(PasswordStep::SignedIn)
        }
        Ok(_) => Ok(PasswordStep::Code),
        Err(Some(c)) if c == "user_already_exists" || c == "email_exists" => Ok(PasswordStep::Code),
        Err(c) => Err(auth_message(c)),
    }
}

/// Signs in. An account still waiting for its code gets a fresh one, and the code step.
pub(super) fn sign_in_password(app: &AppHandle, email: &str, password: &str) -> Result<PasswordStep, String> {
    let state = &app.state::<Shared>().cloud;
    match auth_post(state, "token?grant_type=password", json!({ "email": email, "password": password })) {
        Ok(v) => {
            signed_in(app, serde_json::from_value(v).text()?)?;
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
pub(super) fn send_code(state: &State, email: &str, purpose: Purpose) -> Result<(), String> {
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
pub(super) fn confirm(app: &AppHandle, email: &str, code: &str) -> Result<(), String> {
    let t = verify(&app.state::<Shared>().cloud, email, code, Purpose::Confirm)?;
    signed_in(app, t)
}

/// The new password went in, but other sign-ins couldn't be ended.
pub const OTHERS_STILL_IN: &str = "Your new password is saved, but your other devices are still signed in. Reset it again to sign them out.";

/// Sets a new password with a reset code, then signs out every other session: whoever knew the
/// old password is out. The code proved the address, so this device stays signed in even if the
/// password is refused, and says so.
pub(super) fn reset(app: &AppHandle, email: &str, code: &str, password: &str) -> Result<(), String> {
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
            // Checked: a reset that left the old password's sessions signed in says so.
            let out = with_key(state.http.post(format!("{URL}/auth/v1/logout?scope=others"))).bearer_auth(&access).send();
            match out {
                Ok(res) if res.status().is_success() => Ok(()),
                _ => Err(OTHERS_STILL_IN.into()),
            }
        }
        Err(e) => Err(format!("Signed in, but the new password wasn't saved. {e}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::invite_link;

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
    fn builds_urls() {
        let r = redirect_for("st");
        assert_eq!(r, format!("http://127.0.0.1:{REDIRECT_PORT}/auth/callback?s=st"));
        let g = google_url_at("https://ref.supabase.co", &r, "ch");
        assert!(g.starts_with("https://ref.supabase.co/auth/v1/authorize?provider=google&redirect_to=http%3A%2F%2F127.0.0.1"));
        assert!(g.ends_with("code_challenge=ch&code_challenge_method=s256"));
        assert!(invite_link("tok").ends_with("/invite/tok"));
    }
}
