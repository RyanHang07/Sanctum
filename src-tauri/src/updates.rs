//! Releases (decided 2026-09-30): unsigned NSIS installers on GitHub Releases, updated
//! in place by tauri-plugin-updater (updates are signed with the project's updater key, so
//! only published builds install). Crash reports stay local: a panic writes a log under app
//! data, and Setup copies a diagnostics summary to paste into a GitHub issue.
//!
//! One-click updates (decided 2026-10-29): Sanctum checks a little after start and every
//! 6 hours, downloads a new version in the background, and says it's ready; one click installs
//! it and restarts. Never while sealed (the restart would drop enforcement for a moment).

use crate::cmd::Text;
use crate::engine::Locked;
use crate::{db, Shared};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// A downloaded update, waiting for its click.
pub const EV_READY: &str = "sanctum://update-ready";
const FIRST_CHECK: Duration = Duration::from_secs(45);
const EVERY: Duration = Duration::from_secs(6 * 3600);

pub const REPO: &str = "https://github.com/ryanhang07/sanctum";
const MAX_LOGS: usize = 5;

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    pub notes: Option<String>,
}

fn friendly(e: impl std::fmt::Display) -> String {
    let e = e.to_string();
    if e.contains("404") || e.to_lowercase().contains("could not fetch") {
        "No published release to check against yet.".into()
    } else {
        format!("Couldn't check for updates: {e}")
    }
}

/// The downloaded update, if one is waiting.
#[derive(Default)]
pub struct Ready {
    inner: Mutex<Option<(Update, Vec<u8>)>>,
}

impl Ready {
    fn info(&self) -> Option<UpdateInfo> {
        self.inner.locked().as_ref().map(|(u, _)| UpdateInfo { version: u.version.clone(), notes: u.body.clone() })
    }
}

/// Checks, and downloads anything new. Returns what's ready, if anything.
async fn fetch(app: &AppHandle) -> Result<Option<UpdateInfo>, String> {
    let ready = &app.state::<Shared>().update;
    let Some(update) = app.updater().map_err(friendly)?.check().await.map_err(friendly)? else {
        return Ok(ready.info());
    };
    if ready.info().is_some_and(|r| r.version == update.version) {
        return Ok(ready.info());
    }
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| format!("The update didn't download: {e}"))?;
    *ready.inner.locked() = Some((update, bytes));
    let info = ready.info();
    if let Some(i) = &info {
        let _ = app.emit(EV_READY, i);
    }
    Ok(info)
}

/// The quiet check: a little after start, then every 6 hours. Release builds only.
pub fn spawn_background(app: AppHandle) {
    if cfg!(debug_assertions) {
        return;
    }
    let _ = std::thread::Builder::new().name("sanctum-updates".into()).spawn(move || {
        std::thread::sleep(FIRST_CHECK);
        loop {
            let _ = tauri::async_runtime::block_on(fetch(&app));
            std::thread::sleep(EVERY);
        }
    });
}

/// What's downloaded and waiting (the window asks when it opens).
#[tauri::command(async)]
pub fn update_ready(shared: State<Shared>) -> Option<UpdateInfo> {
    shared.update.info()
}

const UPDATE_WAITS: &str = "Updates wait until the seal ends.";

/// Checked right before installing, and held through it (2026-11-17): the check used to be at
/// the start, before a download, so a seal started meanwhile was cut by the restart.
fn install_gate(engine: &crate::engine::Engine, sealed: bool) -> Result<crate::engine::Claim<'_>, String> {
    let claim = engine.begin_start().map_err(|_| UPDATE_WAITS.to_string())?;
    if sealed || engine.is_active() {
        return Err(UPDATE_WAITS.into());
    }
    Ok(claim)
}

#[cfg(test)]
mod gate_tests {
    use super::*;

    #[test]
    fn an_update_never_installs_while_a_seal_starts_or_runs() {
        let engine = crate::engine::Engine::new();
        assert!(install_gate(&engine, true).is_err(), "sealed");
        // A start is underway: refused.
        let start = engine.begin_start().unwrap();
        assert_eq!(install_gate(&engine, false).err().as_deref(), Some(UPDATE_WAITS));
        drop(start);
        // Idle: allowed, and no seal can start until the install is done.
        let held = install_gate(&engine, false).unwrap();
        assert!(engine.begin_start().is_err());
        drop(held);
        assert!(engine.begin_start().is_ok());
    }
}

/// The one click: installs what's downloaded (or downloads it now) and restarts.
#[tauri::command]
pub async fn update_apply(app: AppHandle) -> Result<(), String> {
    if app.state::<Shared>().sealed() {
        return Err(UPDATE_WAITS.into());
    }
    if app.state::<Shared>().update.info().is_none() && fetch(&app).await?.is_none() {
        return Err("Sanctum is up to date.".into());
    }
    let shared = app.state::<Shared>();
    // No seal may start between this check and the restart.
    let _claim = install_gate(&shared.engine, shared.sealed())?;
    let taken = shared.update.inner.locked().take();
    let Some((update, bytes)) = taken else { return Err("Sanctum is up to date.".into()) };
    update.install(bytes).map_err(|e| format!("The update didn't install: {e}"))?;
    app.restart();
}

/// Check now (Setup › About): also downloads what it finds, so the next click is instant.
#[tauri::command]
pub async fn update_check(app: AppHandle) -> Result<Option<UpdateInfo>, String> {
    fetch(&app).await
}

/// Downloads, installs, and restarts. Never while sealed: the restart would drop the seal's
/// enforcement for a few seconds and look like tampering.
#[tauri::command]
pub async fn update_install(app: AppHandle) -> Result<(), String> {
    if app.state::<Shared>().sealed() {
        return Err(UPDATE_WAITS.into());
    }
    let Some(update) = app.updater().map_err(friendly)?.check().await.map_err(friendly)? else {
        return Err("Sanctum is up to date.".into());
    };
    // Downloaded first, then checked again and held through the install (2026-11-17).
    let bytes = update.download(|_, _| {}, || {}).await.map_err(|e| format!("The update didn't download: {e}"))?;
    let shared = app.state::<Shared>();
    let _claim = install_gate(&shared.engine, shared.sealed())?;
    update.install(bytes).map_err(|e| format!("The update didn't install: {e}"))?;
    app.restart();
}

/// The site's pages the app links to.
const SITE_PAGES: &[&str] = &["privacy", "terms", "legal", "docs", "docs/extension", "changelog", "partner"];

/// A page on Sanctum's site, opened in your theme's light or dark. Only the site's own pages.
pub fn site_url(page: &str, scheme: &str) -> Option<String> {
    let page = page.trim_matches('/');
    SITE_PAGES.contains(&page).then(|| {
        let scheme = if scheme == "light" { "light" } else { "dark" };
        format!("{}/{page}?theme={scheme}", crate::cloud::PARTNER_URL.trim_end_matches('/'))
    })
}

#[tauri::command]
pub fn open_site(app: AppHandle, page: String, scheme: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    let url = site_url(&page, &scheme).ok_or("That page isn't on Sanctum's site.")?;
    app.opener().open_url(url, None::<&str>).text()
}

#[tauri::command]
pub fn app_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

// --- Crash logs ---

pub fn logs_dir(app_data: &Path) -> PathBuf {
    app_data.join("logs")
}

/// Writes panics to `<app data>\logs\crash-<time>.log`, keeping the last few.
pub fn install_panic_hook(app_data: &Path) {
    let dir = logs_dir(app_data);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::create_dir_all(&dir);
        let now = chrono::Local::now();
        let thread = std::thread::current().name().unwrap_or("unnamed").to_string();
        let text = format!(
            "Sanctum {} crashed at {}\nthread: {thread}\n{info}\n\n{}",
            env!("CARGO_PKG_VERSION"),
            now.to_rfc3339(),
            std::backtrace::Backtrace::force_capture()
        );
        let _ = std::fs::write(dir.join(format!("crash-{}.log", now.format("%Y%m%d-%H%M%S"))), text);
        prune(&dir);
        previous(info);
    }));
}

fn crash_logs(dir: &Path) -> Vec<PathBuf> {
    let mut logs: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|r| r.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("crash-"))).collect())
        .unwrap_or_default();
    logs.sort();
    logs
}

fn prune(dir: &Path) {
    let logs = crash_logs(dir);
    for old in logs.iter().take(logs.len().saturating_sub(MAX_LOGS)) {
        let _ = std::fs::remove_file(old);
    }
}

/// A plain-text summary for bug reports. Nothing personal: no titles, sites, or emails.
#[tauri::command(async)]
pub fn diagnostics(app: AppHandle, shared: State<Shared>) -> Result<String, String> {
    let app_data = app.path().app_data_dir().text()?;
    let mut out = vec![
        format!("Sanctum {}{}", env!("CARGO_PKG_VERSION"), if cfg!(debug_assertions) { " (dev build)" } else { "" }),
        format!("{}: {}", if cfg!(target_os = "macos") { "macOS" } else { "Windows" }, sysinfo::System::long_os_version().unwrap_or_default()),
    ];
    {
        let conn = shared.db.locked();
        if let Ok(s) = db::status(&conn) {
            out.push(format!("Database: schema {} of {}, {}", s.version, db::MIGRATIONS.len(), if s.ready { "ready" } else { "NOT ready" }));
        }
        let g = crate::guard::status(&conn);
        out.push(format!("Protection: {}", if !g.installed { "off" } else if g.running { "on" } else { "installed, not running" }));
    }
    out.push(format!("Sealed: {}", shared.sealed()));
    out.push(format!(
        "Configured: Google Calendar {}, account {}",
        if crate::gcal::oauth::CLIENT_ID.is_empty() { "no" } else { "yes" },
        if crate::cloud::configured() { "yes" } else { "no" }
    ));
    let logs = crash_logs(&logs_dir(&app_data));
    match logs.last() {
        Some(last) => {
            let text = std::fs::read_to_string(last).unwrap_or_default();
            let head: String = text.lines().take(40).collect::<Vec<_>>().join("\n");
            out.push(format!("Crash logs: {} (latest below)\n\n{head}", logs.len()));
        }
        None => out.push("Crash logs: none".into()),
    }
    out.push(format!("Report at {REPO}/issues"));
    Ok(out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_only_the_sites_own_pages_in_your_light_or_dark() {
        let url = site_url("privacy", "light").unwrap();
        assert!(url.ends_with("/privacy?theme=light"), "{url}");
        assert!(site_url("/legal/", "sepia").unwrap().ends_with("/legal?theme=dark"));
        assert!(site_url("docs/extension", "dark").unwrap().ends_with("/docs/extension?theme=dark"));
        assert!(site_url("https://evil.example", "dark").is_none());
        assert!(site_url("../admin", "dark").is_none());
    }

    #[test]
    fn keeps_the_last_few_crash_logs() {
        let dir = std::env::temp_dir().join(format!("sanctum-logs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for i in 0..8 {
            std::fs::write(dir.join(format!("crash-2026093{}-000000.log", i)), "x").unwrap();
        }
        std::fs::write(dir.join("other.txt"), "keep").unwrap();
        prune(&dir);
        let left = crash_logs(&dir);
        assert_eq!(left.len(), MAX_LOGS);
        assert!(left[0].ends_with("crash-20260933-000000.log"));
        assert!(dir.join("other.txt").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
