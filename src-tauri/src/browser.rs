//! The browser extension's side of Sanctum. Each browser starts
//! `sanctum-bridge.exe` (a copy of this exe, see bridge.rs) for its extension; the bridge
//! relays newline-delimited JSON to a localhost socket here, guarded by a token file.
//!
//! Sanctum sends the running seal's sites and keywords; the extension reports blocks (logged
//! as attempts) and the active tab's domain (never the full URL) for Activity. A browser whose
//! extension drops out mid-seal gets its windows minimized until it's back.

use crate::cmd::Text;
use crate::engine::Locked;
use crate::distractions::{self, Distraction};
use crate::{appid, db, engine, session, winutil, Shared};
use rand::RngCore;
use serde::Serialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State as TauriState};

pub const HOST_NAME: &str = "app.sanctum.bridge";
/// Fixed by the public key in extension/manifest.json.
pub const EXTENSION_ID: &str = "iiapijigajhpjklfkokmjobdfconijag";
pub const BRIDGE_EXE: &str = "sanctum-bridge.exe";
/// Connection and version changes, for Setup.
pub const EVENT: &str = "sanctum://browser";

/// A domain report older than this is stale (the heartbeat re-sends every 30s).
const DOMAIN_FRESH: Duration = Duration::from_secs(90);
/// How long a sealed browser may run without its extension before it counts.
const GRACE: Duration = Duration::from_secs(5);
/// Browsers whose extension has connected before (settings key). Only these are held to it,
/// so a browser you never set up isn't minimized.
const SEEN_KEY: &str = "browser_extension_seen";

/// Chromium browsers Sanctum registers its bridge with: name, exe, HKCU\Software subkey.
pub const BROWSERS: &[(&str, &str, &str)] = &[
    ("Comet", "comet.exe", "Perplexity\\Comet"),
    ("Chrome", "chrome.exe", "Google\\Chrome"),
    ("Edge", "msedge.exe", "Microsoft\\Edge"),
    ("Brave", "brave.exe", "BraveSoftware\\Brave-Browser"),
];

/// Chromium browsers on a Mac (Slice 5, 2026-12-07): name, bundle id, and the folder under
/// ~/Library/Application Support where each reads its NativeMessagingHosts. Comet's folder and
/// Arc's are unverified on hardware.
pub const MAC_BROWSERS: &[(&str, &str, &str)] = &[
    ("Comet", "ai.perplexity.comet", "Comet"),
    ("Chrome", "com.google.chrome", "Google/Chrome"),
    ("Edge", "com.microsoft.edgemac", "Microsoft Edge"),
    ("Brave", "com.brave.browser", "BraveSoftware/Brave-Browser"),
    ("Arc", "company.thebrowser.browser", "Arc/User Data"),
    ("Chromium", "org.chromium.chromium", "Chromium"),
];

/// Safari can't run the extension until a signed build ships a Safari Web Extension, so a seal
/// that needs the extension holds it (decided 2026-12-07).
pub const SAFARI: &str = "com.apple.safari";

/// The browsers Sanctum registers with on `os`: name, app id, and where its host goes (registry
/// key on Windows, support folder on a Mac).
pub fn browsers_for(os: appid::Os) -> &'static [(&'static str, &'static str, &'static str)] {
    match os {
        appid::Os::Windows => BROWSERS,
        appid::Os::Mac => MAC_BROWSERS,
    }
}

/// "Comet" for comet.exe or ai.perplexity.comet.
fn browser_label(exe: &str) -> &str {
    if exe == SAFARI {
        return "Safari";
    }
    BROWSERS.iter().chain(MAC_BROWSERS).find(|b| b.1 == exe).map_or(exe, |b| b.0)
}

/// The browsers held to the extension while a seal needs it: ones whose extension has
/// connected before and isn't connected now, plus Safari on a Mac, which never can.
pub fn held_browsers(os: appid::Os, seen: Vec<String>, connected: &[&str]) -> Vec<String> {
    let mut held: Vec<String> = seen.into_iter().filter(|e| !connected.contains(&e.as_str())).collect();
    if os == appid::Os::Mac && !held.iter().any(|e| e == SAFARI) {
        held.push(SAFARI.to_string());
    }
    held
}

/// Where a Chromium browser on a Mac reads Sanctum's host manifest.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_host_file(home: &Path, folder: &str) -> PathBuf {
    home.join("Library/Application Support").join(folder).join("NativeMessagingHosts").join(format!("{HOST_NAME}.json"))
}

/// Whether the host manifest at `file` names the same binary as `ours`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn manifest_matches(file: &Path, ours: &Path) -> bool {
    let read = |p: &Path| std::fs::read_to_string(p).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v["path"].as_str().map(str::to_string));
    matches!((read(file), read(ours)), (Some(a), Some(b)) if a == b)
}

/// Copies the bundled extension out of the .app (Chrome's folder picker can't open a bundle)
/// when the copy is missing or its manifest differs.
pub fn copy_extension(from: &Path, to: &Path) -> std::io::Result<()> {
    let manifest = |d: &Path| std::fs::read(d.join("manifest.json")).ok();
    if manifest(from).is_none() || manifest(from) == manifest(to) {
        return Ok(());
    }
    if to.exists() {
        std::fs::remove_dir_all(to)?;
    }
    fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let dest = to.join(e.file_name());
            if e.file_type()?.is_dir() {
                copy(&e.path(), &dest)?;
            } else {
                std::fs::copy(e.path(), dest)?;
            }
        }
        Ok(())
    }
    copy(from, to)
}

/// Where the bridge finds this Sanctum: `%APPDATA%\<identifier>\bridge(-dev).json`.
pub fn token_file(app_data: &Path) -> PathBuf {
    app_data.join(if cfg!(debug_assertions) { "bridge-dev.json" } else { "bridge.json" })
}

struct Conn {
    exe: String,
    stream: TcpStream,
    version: Option<String>,
    incognito: Option<bool>,
    /// The active tab's domain, when it was reported, and whether the tab is incognito.
    domain: Option<(String, Instant, bool)>,
}

#[derive(Default)]
struct Inner {
    next_id: u64,
    conns: HashMap<u64, Conn>,
    /// The last rules sent, for new connections.
    rules: Value,
    /// Browser exe -> when it was first seen running without its extension this seal.
    missing: HashMap<String, Instant>,
    /// Browsers already logged as an attempt for the current gap.
    logged: Vec<String>,
    /// Browsers whose extension was connected when the seal started (tamper if it goes quiet).
    at_seal: Vec<String>,
    /// The app's theme, for the sealed page and popup; Null until the window sends one.
    theme: Value,
    /// "chrome.exe@0.2.2": asked to reload once already this run. An extension loaded from some
    /// other folder comes back the same version, and asking again would reload it forever.
    asked_reload: std::collections::HashSet<String>,
}

pub struct State {
    inner: Mutex<Inner>,
    token: String,
}

impl State {
    pub fn new() -> Self {
        let mut bytes = [0u8; 24];
        rand::rng().fill_bytes(&mut bytes);
        let token = bytes.iter().map(|b| format!("{b:02x}")).collect();
        State { inner: Mutex::new(Inner { rules: json!({ "type": "rules", "sealed": false, "sites": [], "keywords": [] }), ..Default::default() }), token }
    }

    /// The active tab's domain in `exe` and whether it's incognito, when a fresh report says
    /// that browser is in front.
    pub fn active_domain(&self, exe: &str) -> Option<(String, bool)> {
        let inner = self.inner.locked();
        inner
            .conns
            .values()
            .filter(|c| c.exe == exe)
            .filter_map(|c| c.domain.as_ref())
            .filter(|(_, at, _)| at.elapsed() < DOMAIN_FRESH)
            .max_by_key(|(_, at, _)| *at)
            .map(|(d, _, private)| (d.clone(), *private))
    }
}

/// The extension this build of Sanctum ships (extension/manifest.json).
pub fn bundled_version() -> String {
    let manifest: Value = serde_json::from_str(include_str!("../../extension/manifest.json")).unwrap_or_default();
    manifest["version"].as_str().unwrap_or("0").to_string()
}

/// "0.2.2" is older than "0.3.0": the browser runs an extension from before Sanctum's update.
pub fn is_older(running: &str, bundled: &str) -> bool {
    let parts = |v: &str| v.split('.').map(|n| n.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    parts(running) < parts(bundled)
}

/// Asks extensions older than this Sanctum's to reload from disk: it's loaded unpacked
/// from Sanctum's folder, so an update has already put the new files there. Never mid-seal;
/// the seal's end tries again.
fn reload_stale(inner: &mut Inner, sealed: bool) {
    if sealed {
        return;
    }
    let bundled = bundled_version();
    let msg = json!({ "type": "reload", "version": bundled });
    let Inner { conns, asked_reload, .. } = inner;
    conns.retain(|_, c| {
        let Some(v) = c.version.as_deref().filter(|v| is_older(v, &bundled)) else { return true };
        // A bridge that can't take the line is dropped; it reconnects and hears the rules again.
        !asked_reload.insert(format!("{}@{v}", c.exe)) || send_line(&mut c.stream, &msg).is_ok()
    });
}

/// How long one line to a bridge may take (2026-11-17). Sends happen under `inner`, and the
/// engine tick waits on that lock, so a stalled bridge must fail fast and be dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(2);

fn send_line(stream: &mut TcpStream, msg: &Value) -> std::io::Result<()> {
    let mut line = msg.to_string();
    line.push('\n');
    stream.write_all(line.as_bytes())
}

/// Sends one line to every bridge, dropping any that can't take it within WRITE_TIMEOUT.
fn broadcast(inner: &mut Inner, msg: &Value) {
    inner.conns.retain(|_, c| send_line(&mut c.stream, msg).is_ok());
}

/// What the extension should enforce right now: the flagged sites and keywords while sealed.
pub fn rules_message(active: Option<&session::SessionView>, flags: &[Distraction]) -> Value {
    match active {
        Some(a) => {
            let mut msg = sealed_message(&a.profile_name, a.ends_at, flags);
            // A seal, not quiet hours: the sealed page can park a thought.
            msg["session"] = json!(true);
            // The if-then plan, shown on the sealed page.
            if let Some(p) = &a.plan {
                msg["plan"] = json!(p);
            }
            msg
        }
        None => json!({ "type": "rules", "sealed": false, "sites": [], "keywords": [] }),
    }
}

/// Rules while the Distractions list is enforced: a seal, or quiet hours ("Quiet hours").
pub fn sealed_message(profile: &str, ends_at: i64, flags: &[Distraction]) -> Value {
    let sites: Vec<Value> = flags
        .iter()
        .filter(|d| d.kind == "site")
        .map(|d| json!({ "domain": d.value, "allow": d.allow.iter().map(|x| x.prefix.clone()).collect::<Vec<_>>() }))
        .collect();
    let keywords: Vec<String> = flags.iter().filter(|d| d.kind == "keyword").map(|d| d.value.to_lowercase()).collect();
    json!({ "type": "rules", "sealed": true, "profile": profile, "endsAt": ends_at, "sites": sites, "keywords": keywords })
}

/// Pause mode's rules: not sealed, but the flagged sites ask first. Keywords aren't paused.
pub fn pause_message(flags: &[Distraction]) -> Value {
    let mut msg = sealed_message("", 0, flags);
    msg["sealed"] = json!(false);
    msg["pause"] = json!(true);
    msg["keywords"] = json!([]);
    msg.as_object_mut().map(|m| {
        m.remove("profile");
        m.remove("endsAt")
    });
    msg
}

fn needs_extension(rules: &Value) -> bool {
    rules["sealed"].as_bool() == Some(true)
        && (rules["sites"].as_array().is_some_and(|s| !s.is_empty()) || rules["keywords"].as_array().is_some_and(|k| !k.is_empty()))
}

/// Recomputes the rules from the running session and sends them to every connected browser.
/// Called whenever the seal starts, resumes, or ends.
pub fn push_rules(app: &AppHandle) {
    let shared = app.state::<Shared>();
    let view = shared.engine.view();
    let flags = Some(shared.db.locked()).and_then(|c| distractions::list(&c).ok()).unwrap_or_default();
    let quiet_until = if view.is_none() { shared.engine.quiet_until() } else { None };
    let break_until = if view.is_none() { shared.engine.break_until() } else { None };
    let msg = match (quiet_until, break_until) {
        (Some(end), _) => sealed_message("Quiet hours", end, &flags),
        (None, Some(end)) => sealed_message("Break", end, &flags),
        // Pause mode: flagged sites ask "Still want it?" before they open.
        _ if view.is_none() && shared.engine.pausing() => pause_message(&flags),
        _ => rules_message(view.as_ref(), &flags),
    };
    let mut inner = shared.browser.inner.locked();
    inner.rules = msg.clone();
    inner.missing.clear();
    inner.logged.clear();
    broadcast(&mut inner, &msg);
    inner.at_seal = if view.is_some() { inner.conns.values().map(|c| c.exe.clone()).collect() } else { Vec::new() };
    // A seal just ended: an extension that waited for it can update now.
    reload_stale(&mut inner, view.is_some());
}

fn emit_status(app: &AppHandle) {
    let _ = app.emit(EVENT, ());
}

/// Starts the localhost server and writes the token file the bridge reads.
pub fn start(app: &AppHandle, app_data: &Path) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", 0))?;
    let port = listener.local_addr()?.port();
    let token = app.state::<Shared>().browser.token.clone();
    std::fs::write(token_file(app_data), json!({ "port": port, "token": token }).to_string())?;
    let app = app.clone();
    let handshakes = Handshakes::default();
    std::thread::Builder::new().name("sanctum-browser".into()).spawn(move || {
        for stream in listener.incoming().flatten() {
            let Some(slot) = handshakes.take() else {
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            };
            let app = app.clone();
            let _ = std::thread::Builder::new().name("sanctum-browser-conn".into()).spawn(move || serve(&app, stream, slot));
        }
    })?;
    Ok(())
}

/// Connections still owing their auth line, at most this many at once (2026-11-17). Any local
/// process can connect, and each used to hold a thread for up to 10 s before saying anything.
const MAX_HANDSHAKES: usize = 8;
/// How long the bridge has to send its auth line; it sends it right after connecting.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Default)]
struct Handshakes(std::sync::Arc<std::sync::atomic::AtomicUsize>);

/// One handshake's place, given back when dropped.
struct Slot(std::sync::Arc<std::sync::atomic::AtomicUsize>);

impl Handshakes {
    fn take(&self) -> Option<Slot> {
        // Taken first, so the count is the slot's own and it gives itself back if over.
        let slot = Slot(self.0.clone());
        (slot.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst) < MAX_HANDSHAKES).then_some(slot)
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, std::sync::atomic::Ordering::SeqCst);
    }
}

fn serve(app: &AppHandle, stream: TcpStream, slot: Slot) {
    let shared = app.state::<Shared>();
    let _ = stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
    let Ok(writer) = stream.try_clone() else { return };
    let mut lines = BufReader::new(stream).lines();

    // The first line proves the bridge read our token file.
    let Some(Ok(first)) = lines.next() else { return };
    drop(slot);
    let auth: Value = serde_json::from_str(&first).unwrap_or_default();
    if auth["type"] != "auth" || auth["token"].as_str() != Some(shared.browser.token.as_str()) {
        let _ = writer.shutdown(Shutdown::Both);
        return;
    }
    let exe = auth["browser"].as_str().unwrap_or("").to_lowercase();
    // The heartbeat is every 30s; a minute of silence means it's gone.
    let _ = writer.set_read_timeout(Some(Duration::from_secs(70)));

    let id = {
        let mut inner = shared.browser.inner.locked();
        let id = inner.next_id;
        inner.next_id += 1;
        let mut w = match writer.try_clone() {
            Ok(w) => w,
            Err(_) => return,
        };
        if w.set_write_timeout(Some(WRITE_TIMEOUT)).is_err() {
            return;
        }
        let theme = inner.theme.clone();
        if send_line(&mut w, &inner.rules).is_err() || (!theme.is_null() && send_line(&mut w, &theme).is_err()) {
            let _ = writer.shutdown(Shutdown::Both);
            return;
        }
        inner.conns.insert(id, Conn { exe: exe.clone(), stream: w, version: None, incognito: None, domain: None });
        inner.missing.remove(&exe);
        inner.logged.retain(|e| *e != exe);
        id
    };
    mark_seen(&shared, &exe);
    emit_status(app);

    for line in lines {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        handle(app, &shared, id, &msg);
    }

    shared.browser.inner.locked().conns.remove(&id);
    let _ = writer.shutdown(Shutdown::Both);
    emit_status(app);
}

fn handle(app: &AppHandle, shared: &Shared, id: u64, msg: &Value) {
    match msg["type"].as_str() {
        Some("hello") => {
            let mut inner = shared.browser.inner.locked();
            if let Some(c) = inner.conns.get_mut(&id) {
                c.version = msg["version"].as_str().map(String::from);
                c.incognito = msg["incognito"].as_bool();
            }
            reload_stale(&mut inner, shared.sealed());
            drop(inner);
            emit_status(app);
        }
        Some("active") => {
            if let Some(c) = shared.browser.inner.locked().conns.get_mut(&id) {
                let private = msg["incognito"].as_bool().unwrap_or(false);
                c.domain = msg["domain"].as_str().map(|d| (d.to_lowercase(), Instant::now(), private));
            }
        }
        Some("blocked") => {
            // Only the site (or the keyword) is kept, never the page.
            let what = msg["keyword"].as_str().map(|k| format!("“{k}”")).or_else(|| msg["site"].as_str().map(String::from));
            if let Some(what) = what.filter(|w| !w.is_empty()) {
                let what: String = what.chars().take(120).collect();
                engine::record_external_attempt(app, &what, "site");
            }
        }
        Some("open-sanctum") => crate::window::show_main_window(app),
        // Pause mode: what you chose on a paused site.
        Some("paused") => {
            if let Some(site) = msg["site"].as_str() {
                engine::log_site_pause(app, site, msg["outcome"].as_str() == Some("went_on"));
            }
        }
        // A thought parked from the sealed page: a task for today. The page hears back.
        Some("park") => {
            let ok = msg["text"].as_str().is_some_and(|t| crate::focus::park_now(app, t).is_ok());
            let mut inner = shared.browser.inner.locked();
            if inner.conns.get_mut(&id).is_some_and(|c| send_line(&mut c.stream, &json!({ "type": "parked", "ok": ok })).is_err()) {
                inner.conns.remove(&id);
            }
        }
        _ => {}
    }
}

fn seen(conn: &rusqlite::Connection) -> Vec<String> {
    db::get_setting(conn, SEEN_KEY).ok().flatten().unwrap_or_default().split(',').filter(|s| !s.is_empty()).map(String::from).collect()
}

fn mark_seen(shared: &Shared, exe: &str) {
    if exe.is_empty() {
        return;
    }
    {
        let conn = shared.db.locked();
        let mut list = seen(&conn);
        if !list.iter().any(|e| e == exe) {
            list.push(exe.to_string());
            let _ = db::set_setting(&conn, SEEN_KEY, &list.join(","));
        }
    }
}

/// While a seal needs the extension, a browser that had it and now runs without it is
/// minimized, and the gap is logged once as an attempt.
pub fn spawn_watch(app: AppHandle) {
    std::thread::Builder::new()
        .name("sanctum-browser-watch".into())
        .spawn(move || {
            let mut sys = sysinfo::System::new();
            loop {
                std::thread::sleep(Duration::from_secs(1));
                engine::guarded("sanctum-browser-watch", || watch(&app, &mut sys));
            }
        })
        .expect("browser watch thread");
}

fn watch(app: &AppHandle, sys: &mut sysinfo::System) {
    use sysinfo::ProcessesToUpdate;
    let shared = app.state::<Shared>();
    let held: Vec<String> = {
        let inner = shared.browser.inner.locked();
        if !needs_extension(&inner.rules) {
            return;
        }
        let connected: Vec<&str> = inner.conns.values().map(|c| c.exe.as_str()).collect();
        let conn = shared.db.locked();
        held_browsers(appid::this_os(), seen(&conn), &connected)
    };
    if held.is_empty() {
        return;
    }
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, crate::blocker::refresh_kind());
    for exe in held {
        let pids: Vec<u32> = sys
            .processes()
            .iter()
            .filter(|(_, p)| crate::blocker::app_id(p).eq_ignore_ascii_case(&exe))
            .map(|(pid, _)| pid.as_u32())
            .collect();
        let mut inner = shared.browser.inner.locked();
        if pids.is_empty() {
            inner.missing.remove(&exe);
            continue;
        }
        let since = *inner.missing.entry(exe.clone()).or_insert_with(Instant::now);
        if since.elapsed() < GRACE {
            continue;
        }
        // Its extension was on when the seal started and the browser is still open without it.
        if inner.at_seal.contains(&exe) && since.elapsed() >= crate::tamper::EXTENSION_GRACE {
            drop(inner);
            crate::tamper::break_seal(app, "extension", format!("the {} extension was turned off", browser_label(&exe)));
            winutil::minimize_windows_of(&pids);
            continue;
        }
        let first = !inner.logged.contains(&exe);
        if first {
            inner.logged.push(exe.clone());
        }
        drop(inner);
        winutil::minimize_windows_of(&pids);
        if first {
            engine::record_external_attempt(app, &exe, "extension");
            emit_status(app);
        }
    }
}

/// Copies this exe to `<app data>\bridge\sanctum-bridge.exe` (so rebuilding Sanctum never
/// fights a bridge the browser is running), writes the host manifest, and registers it with
/// every installed Chromium browser.
pub fn register(app_data: &Path) -> std::io::Result<()> {
    let dir = app_data.join("bridge");
    std::fs::create_dir_all(&dir)?;
    let current = std::env::current_exe()?;
    // A Mac doesn't lock a running binary, so the host is the one inside the .app (Slice 5).
    let exe = if cfg!(target_os = "macos") { current.clone() } else { dir.join(BRIDGE_EXE) };
    let stale = match (std::fs::metadata(&current), std::fs::metadata(&exe)) {
        (Ok(a), Ok(b)) => a.len() != b.len() || a.modified().ok() > b.modified().ok(),
        _ => true,
    };
    if stale && exe != current {
        // In use by a running bridge: keep the old copy until next start.
        let _ = std::fs::copy(&current, &exe);
    }
    let manifest = dir.join(format!("{HOST_NAME}.json"));
    let body = json!({
        "name": HOST_NAME,
        "description": "Sanctum",
        "path": exe,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    });
    std::fs::write(&manifest, serde_json::to_string_pretty(&body)?)?;
    for (_, _, key) in browsers_for(appid::this_os()) {
        if reg::installed(key) {
            let _ = reg::set_host(key, &manifest);
        }
    }
    Ok(())
}

#[cfg(windows)]
mod reg {
    use super::HOST_NAME;
    use std::path::Path;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ};
    use winreg::RegKey;

    pub fn installed(key: &str) -> bool {
        let path = format!("Software\\{key}");
        RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(&path, KEY_READ).is_ok()
            || RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(&path, KEY_READ).is_ok()
    }

    fn host_key(key: &str) -> String {
        format!("Software\\{key}\\NativeMessagingHosts\\{HOST_NAME}")
    }

    pub fn set_host(key: &str, manifest: &Path) -> std::io::Result<()> {
        let (k, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(host_key(key))?;
        k.set_value("", &manifest.display().to_string())
    }

    pub fn registered(key: &str, manifest: &Path) -> bool {
        RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey(host_key(key))
            .and_then(|k| k.get_value::<String, _>(""))
            .is_ok_and(|v| Path::new(&v) == manifest)
    }
}

/// A Mac (Slice 5): `key` is the browser's support folder; a folder means it has run here.
#[cfg(target_os = "macos")]
mod reg {
    use std::path::{Path, PathBuf};

    fn home() -> Option<PathBuf> {
        std::env::var_os("HOME").map(PathBuf::from)
    }

    pub fn installed(folder: &str) -> bool {
        home().is_some_and(|h| h.join("Library/Application Support").join(folder).is_dir())
    }

    pub fn set_host(folder: &str, manifest: &Path) -> std::io::Result<()> {
        let file = super::mac_host_file(&home().ok_or(std::io::ErrorKind::NotFound)?, folder);
        std::fs::create_dir_all(file.parent().ok_or(std::io::ErrorKind::NotFound)?)?;
        std::fs::copy(manifest, file).map(|_| ())
    }

    pub fn registered(folder: &str, manifest: &Path) -> bool {
        home().is_some_and(|h| super::manifest_matches(&super::mac_host_file(&h, folder), manifest))
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod reg {
    use std::path::Path;
    pub fn installed(_key: &str) -> bool {
        false
    }
    pub fn set_host(_key: &str, _manifest: &Path) -> std::io::Result<()> {
        Ok(())
    }
    pub fn registered(_key: &str, _manifest: &Path) -> bool {
        false
    }
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowserInfo {
    pub name: String,
    pub exe: String,
    pub installed: bool,
    pub registered: bool,
    pub connected: bool,
    pub version: Option<String>,
    /// Whether the extension may run in private windows. None until it says hello.
    pub incognito: Option<bool>,
    /// Running without its extension during a seal that needs it.
    pub missing: bool,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct BrowserStatus {
    pub extension_dir: String,
    pub extension_id: String,
    pub browsers: Vec<BrowserInfo>,
}

/// The unpacked extension to load: the repo copy in dev builds, the installer's copy (bundle
/// resources, tauri.conf.json) in release builds.
fn extension_dir(app: &AppHandle) -> PathBuf {
    let dir = if cfg!(debug_assertions) {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("extension")
    } else {
        app.path().resource_dir().map(|r| r.join("extension")).unwrap_or_default()
    };
    // On a Mac the bundled copy is inside the .app, out of the folder picker's reach (Slice 5).
    let dir = match app.path().app_data_dir() {
        Ok(data) if cfg!(target_os = "macos") && !cfg!(debug_assertions) => {
            let out = data.join("extension");
            if copy_extension(&dir, &out).is_ok() && out.join("manifest.json").exists() {
                out
            } else {
                dir
            }
        }
        _ => dir,
    };
    let dir = dir.canonicalize().unwrap_or(dir);
    // canonicalize() adds a \\?\ prefix that people shouldn't have to paste.
    PathBuf::from(dir.display().to_string().trim_start_matches(r"\\?\"))
}

#[tauri::command(async)]
pub fn browser_status(app: AppHandle, shared: TauriState<Shared>) -> Result<BrowserStatus, String> {
    let manifest = app.path().app_data_dir().text()?.join("bridge").join(format!("{HOST_NAME}.json"));
    let inner = shared.browser.inner.locked();
    let browsers = browsers_for(appid::this_os())
        .iter()
        .map(|(name, exe, key)| {
            let conn = inner.conns.values().filter(|c| c.exe == *exe).max_by_key(|c| c.version.is_some());
            BrowserInfo {
                name: name.to_string(),
                exe: exe.to_string(),
                installed: reg::installed(key),
                registered: reg::registered(key, &manifest),
                connected: conn.is_some(),
                version: conn.and_then(|c| c.version.clone()),
                incognito: conn.and_then(|c| c.incognito),
                missing: inner.logged.iter().any(|e| e == exe),
            }
        })
        .collect::<Vec<_>>();
    let browsers = with_safari(browsers, appid::this_os(), inner.logged.iter().any(|e| e == SAFARI));
    Ok(BrowserStatus { extension_dir: extension_dir(&app).display().to_string(), extension_id: EXTENSION_ID.into(), browsers })
}

/// On a Mac, Safari joins the list as a browser the extension can't reach (never registered or
/// connected), so Setup can say it's held during seals.
pub fn with_safari(mut list: Vec<BrowserInfo>, os: appid::Os, missing: bool) -> Vec<BrowserInfo> {
    if os == appid::Os::Mac {
        list.push(BrowserInfo {
            name: "Safari".into(),
            exe: SAFARI.into(),
            installed: true,
            registered: false,
            connected: false,
            version: None,
            incognito: None,
            missing,
        });
    }
    list
}

/// The theme message for the extension: only plain `#RRGGBB` colours under simple
/// names reach its pages, whatever the window sends.
pub fn theme_message(id: &str, scheme: &str, palette: &serde_json::Map<String, Value>) -> Value {
    let name_ok = |k: &str| !k.is_empty() && k.len() <= 32 && k.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    let hex_ok = |v: &str| v.len() == 7 && v.starts_with('#') && v[1..].bytes().all(|b| b.is_ascii_hexdigit());
    let colours: serde_json::Map<String, Value> = palette
        .iter()
        .filter(|(k, v)| name_ok(k) && v.as_str().is_some_and(hex_ok))
        .take(80)
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect();
    let id: String = id.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(40).collect();
    json!({ "type": "theme", "id": id, "scheme": if scheme == "light" { "light" } else { "dark" }, "palette": colours })
}

/// The window's theme changed: every browser's sealed page and popup follow.
#[tauri::command(async)]
pub fn browser_set_theme(shared: TauriState<Shared>, id: String, scheme: String, palette: serde_json::Map<String, Value>) {
    let msg = theme_message(&id, &scheme, &palette);
    let mut inner = shared.browser.inner.locked();
    if inner.theme == msg {
        return;
    }
    inner.theme = msg.clone();
    broadcast(&mut inner, &msg);
}

#[tauri::command]
pub fn browser_open_extension_dir(app: AppHandle) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    app.opener().open_path(extension_dir(&app).display().to_string(), None::<&str>).text()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::distractions::Allow;

    #[test]
    fn a_mac_holds_safari_and_windows_holds_only_seen_browsers() {
        let seen = || vec!["com.google.chrome".to_string(), "com.brave.browser".to_string()];
        assert_eq!(held_browsers(appid::Os::Mac, seen(), &["com.google.chrome"]), ["com.brave.browser", SAFARI]);
        assert_eq!(held_browsers(appid::Os::Mac, vec![SAFARI.to_string()], &[]), [SAFARI]);
        let win = vec!["chrome.exe".to_string(), "msedge.exe".to_string()];
        assert_eq!(held_browsers(appid::Os::Windows, win, &["msedge.exe"]), ["chrome.exe"]);
        assert_eq!(browser_label(SAFARI), "Safari");
        assert_eq!(browser_label("com.microsoft.edgemac"), "Edge");
        assert_eq!(browser_label("brave.exe"), "Brave");
    }

    #[test]
    fn each_os_registers_its_own_browsers() {
        assert!(browsers_for(appid::Os::Windows).iter().all(|b| b.1.ends_with(".exe")));
        assert!(browsers_for(appid::Os::Mac).iter().all(|b| appid::os_of(b.1) == Some(appid::Os::Mac)));
        // Every Mac browser Sanctum registers with is one classify.rs counts as a browser.
        for b in MAC_BROWSERS.iter().filter(|b| b.0 != "Chromium") {
            assert!(crate::classify::BROWSERS.contains(&b.1), "{}", b.1);
        }
        let home = Path::new("/Users/r");
        assert_eq!(
            mac_host_file(home, "Google/Chrome"),
            home.join("Library/Application Support").join("Google/Chrome").join("NativeMessagingHosts").join("app.sanctum.bridge.json")
        );
    }

    #[test]
    fn safari_is_listed_only_on_a_mac() {
        assert!(with_safari(Vec::new(), appid::Os::Windows, false).is_empty());
        let mac = with_safari(Vec::new(), appid::Os::Mac, true);
        assert_eq!((mac[0].name.as_str(), mac[0].registered, mac[0].missing), ("Safari", false, true));
    }

    #[test]
    fn a_host_manifest_is_registered_only_when_it_names_this_binary() {
        let dir = std::env::temp_dir().join(format!("sanctum-host-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ours = dir.join("ours.json");
        let theirs = dir.join("theirs.json");
        std::fs::write(&ours, r#"{"path": "/Applications/Sanctum.app/Contents/MacOS/sanctum"}"#).unwrap();
        std::fs::write(&theirs, r#"{"path": "/private/var/folders/x/AppTranslocation/Sanctum.app/Contents/MacOS/sanctum"}"#).unwrap();
        assert!(manifest_matches(&ours, &ours));
        assert!(!manifest_matches(&theirs, &ours), "a moved app's old manifest is stale");
        assert!(!manifest_matches(&dir.join("missing.json"), &ours));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_extension_is_copied_out_once_per_version() {
        let dir = std::env::temp_dir().join(format!("sanctum-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (from, to) = (dir.join("bundle/extension"), dir.join("support/extension"));
        std::fs::create_dir_all(from.join("icons")).unwrap();
        std::fs::write(from.join("manifest.json"), r#"{"version":"0.5.1"}"#).unwrap();
        std::fs::write(from.join("icons/16.png"), "png").unwrap();
        copy_extension(&from, &to).unwrap();
        assert_eq!(std::fs::read_to_string(to.join("icons/16.png")).unwrap(), "png");
        // Same version: left alone (a file added there stays).
        std::fs::write(to.join("left.txt"), "x").unwrap();
        copy_extension(&from, &to).unwrap();
        assert!(to.join("left.txt").exists());
        // New version: replaced whole.
        std::fs::write(from.join("manifest.json"), r#"{"version":"0.6.0"}"#).unwrap();
        copy_extension(&from, &to).unwrap();
        assert!(!to.join("left.txt").exists());
        assert_eq!(std::fs::read_to_string(to.join("manifest.json")).unwrap(), r#"{"version":"0.6.0"}"#);
        // Nothing bundled: nothing touched.
        copy_extension(&dir.join("nowhere"), &to).unwrap();
        assert!(to.join("manifest.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_eight_connections_wait_on_their_handshake_at_once() {
        let h = Handshakes::default();
        let mut held: Vec<Slot> = (0..MAX_HANDSHAKES).map(|_| h.take().expect("a free place")).collect();
        assert!(h.take().is_none(), "the ninth is turned away");
        // One finishes its handshake (or times out): its place is free again.
        held.pop();
        assert!(h.take().is_some());
    }

    #[test]
    fn an_older_extension_is_asked_to_reload_after_an_update() {
        assert!(is_older("0.2.2", "0.3.0"));
        assert!(is_older("0.3", "0.3.1"));
        assert!(!is_older("0.3.0", "0.3.0"));
        assert!(!is_older("0.10.0", "0.9.9"), "numbers, not text");
        // Asked once per browser and version: one loaded from another folder can't loop.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        let mut inner = Inner::default();
        inner.conns.insert(1, Conn { exe: "chrome.exe".into(), stream: server, version: Some("0.0.1".into()), incognito: None, domain: None });
        reload_stale(&mut inner, true);
        assert!(inner.asked_reload.is_empty(), "never mid-seal");
        reload_stale(&mut inner, false);
        reload_stale(&mut inner, false);
        assert_eq!(inner.asked_reload.len(), 1);
        drop(inner);
        let mut got = String::new();
        std::io::Read::read_to_string(&mut &client, &mut got).unwrap();
        assert_eq!(got.matches("\"reload\"").count(), 1, "asked once: {got}");
        // The version this build ships is the manifest's.
        let manifest: Value = serde_json::from_str(include_str!("../../extension/manifest.json")).unwrap();
        assert_eq!(bundled_version(), manifest["version"].as_str().unwrap());
    }

    #[test]
    fn a_stalled_bridge_is_dropped_instead_of_hanging_the_send() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        // Connected, but never reads: its buffers fill and a blocking write would wait forever.
        let _client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        server.set_write_timeout(Some(Duration::from_millis(200))).unwrap();
        let mut inner = Inner::default();
        inner.conns.insert(1, Conn { exe: "chrome.exe".into(), stream: server, version: None, incognito: None, domain: None });
        // Loopback buffers can be large: keep sending until they're full.
        let big = json!({ "type": "rules", "pad": "x".repeat(8 * 1024 * 1024) });
        let started = Instant::now();
        for _ in 0..128 {
            broadcast(&mut inner, &big);
            if inner.conns.is_empty() {
                break;
            }
        }
        assert!(inner.conns.is_empty(), "the stalled bridge was dropped");
        assert!(started.elapsed() < Duration::from_secs(60), "and no send hung");
    }

    #[test]
    fn theme_reaches_the_extension_as_plain_colours_only() {
        let palette = json!({
            "app": "#282A36",
            "sealed-on": "#282a36",
            "scrim": "rgba(5, 6, 10, 0.66)",
            "shadow-dialog": "0 24px 64px rgba(0,0,0,.5)",
            "text": "red; background:url(x)",
            "Bad Name": "#FFFFFF",
            "sealed": "#BD93F9"
        });
        let msg = theme_message("dracula", "dark", palette.as_object().unwrap());
        assert_eq!(msg["type"], "theme");
        assert_eq!(msg["id"], "dracula");
        assert_eq!(msg["scheme"], "dark");
        let p = msg["palette"].as_object().unwrap();
        let mut keys: Vec<&str> = p.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, vec!["app", "sealed", "sealed-on"]);
        // Anything but "light" is dark; ids keep only safe characters.
        assert_eq!(theme_message("x\"<y>", "sepia", &Default::default())["scheme"], "dark");
        assert_eq!(theme_message("x\"<y>", "light", &Default::default())["id"], "xy");
    }

    fn flag(kind: &str, value: &str, allow: &[&str]) -> Distraction {
        Distraction {
            id: 0,
            kind: kind.into(),
            value: value.into(),
            label: None,
            path: None,
            allow: allow.iter().enumerate().map(|(i, p)| Allow { id: i as i64, prefix: p.to_string() }).collect(),
        }
    }

    fn view() -> session::SessionView {
        session::SessionView {
            id: 1,
            profile_id: Some(1),
            profile_name: "Deep Study".into(),
            planned_minutes: 60,
            started_at: 0,
            ends_at: 3_600_000,
            remaining_ms: 3_600_000,
            elapsed_ms: 0,
            attempts: 0,
            sealed_count: 0,
            broken: false,
            idle: false,
            task: None,
            goal: None,
            plan: None,
        }
    }

    #[test]
    fn sends_flagged_sites_with_exceptions_and_keywords() {
        let flags = vec![flag("site", "youtube.com", &["youtube.com/@mitocw"]), flag("app", "discord.exe", &[]), flag("keyword", "Shorts", &[])];
        let msg = rules_message(Some(&view()), &flags);
        assert_eq!(msg["sealed"], true);
        assert_eq!(msg["session"], true, "a seal, so the page can park a thought");
        assert!(msg.get("plan").is_none());
        let planned = rules_message(Some(&session::SessionView { plan: Some("stand up".into()), ..view() }), &flags);
        assert_eq!(planned["plan"], "stand up");
        assert_eq!(msg["profile"], "Deep Study");
        assert_eq!(msg["endsAt"], 3_600_000);
        assert_eq!(msg["sites"], json!([{ "domain": "youtube.com", "allow": ["youtube.com/@mitocw"] }]));
        assert_eq!(msg["keywords"], json!(["shorts"]));
        assert!(needs_extension(&msg));

        let open = rules_message(None, &flags);
        assert_eq!(open["sealed"], false);
        assert!(!needs_extension(&open));

        // A seal with only apps doesn't need the extension.
        assert!(!needs_extension(&rules_message(Some(&view()), &[flag("app", "discord.exe", &[])])));
    }

    #[test]
    fn token_file_is_per_build() {
        let f = token_file(Path::new("C:\\data"));
        let name = f.file_name().unwrap().to_string_lossy().to_string();
        assert!(name == "bridge-dev.json" || name == "bridge.json");
    }
}
