//! Setup › Devices and the first-run join step (docs/decisions/2026-12-01-cross-device-sync.md,
//! phase 2): turn sync on, add a device with a 6-digit code, join with one, or come back with the
//! recovery key. Hidden from release builds until live sync ships (decided 2026-12-01); debug
//! builds show it for testing.

use crate::cmd::Text;
use crate::engine::Locked;
use crate::pairing::{self, Answer, Arrived, Offer};
use crate::snapshot::{self, Counts};
use crate::sync_server::{Device, Supabase};
use crate::{backup, db, engine, vault, Shared};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

/// This device's name on the Devices list. Starts as the Windows computer name. Stays on this device.
pub const K_NAME: &str = "device_name";

const SEALED: &str = "This device is sealed. Joining waits until the seal ends.";
const NO_BACKUP: &str = "This device's data couldn't be backed up, so nothing was replaced.";
const UNFINISHED: &str = "Joining didn't finish. This device's data is back as it was.";
const NEWER: &str = "Your synced data is from a newer Sanctum. Update this device first, then join.";
const NOT_SYNCING: &str = "Turn on sync on this device first.";
const NOTHING_ARRIVED: &str = "Enter the code from your other device first.";

/// The pairing in progress on this device, between calls.
#[derive(Default)]
pub struct State {
    offer: Mutex<Option<Offer>>,
    answer: Mutex<Option<Answer>>,
    arrived: Mutex<Option<Arrived>>,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    /// This device holds the account's vault key.
    pub syncing: bool,
    /// The account syncs somewhere (so this device joins rather than starts).
    pub account_syncs: bool,
    pub this_pc: String,
    pub this_id: String,
    pub devices: Vec<Device>,
    /// The categories switched off for the account, as stored (History's own switch is kept
    /// while Focus is off, so it comes back as it was).
    pub off: Vec<String>,
    pub error: Option<String>,
}

fn now() -> i64 {
    crate::session::now_ms()
}

pub(crate) fn this_pc(conn: &rusqlite::Connection) -> (String, String) {
    let id = db::get_setting(conn, crate::sync::K_DEVICE).ok().flatten().unwrap_or_default();
    let name = db::get_setting(conn, K_NAME).ok().flatten().filter(|n| !n.trim().is_empty()).unwrap_or_else(windows_name);
    (id, name)
}

/// A computer's own name as the device's name (Mac support, Slice 0): trimmed, without the
/// ".local" a Mac's host name ends in; None when nothing is left.
///
/// Curly apostrophes, spaces and any script are kept: "Ryan’s MacBook Pro".
pub(crate) fn clean_host_name(raw: &str) -> Option<String> {
    let name = raw.trim();
    let name = match name.len().checked_sub(".local".len()) {
        Some(cut) if name.is_char_boundary(cut) && name[cut..].eq_ignore_ascii_case(".local") => name[..cut].trim_end(),
        _ => name,
    };
    (!name.is_empty()).then(|| name.to_string())
}

/// This computer's own name, or "This device". Windows: COMPUTERNAME. A Mac has none, so it
/// reads the name set in System Settings › General › Sharing, then the host name.
fn windows_name() -> String {
    #[cfg(target_os = "macos")]
    let raw = std::process::Command::new("scutil")
        .args(["--get", "ComputerName"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|n| clean_host_name(&n))
        .or_else(|| std::process::Command::new("hostname").output().ok().and_then(|o| String::from_utf8(o.stdout).ok()));
    #[cfg(not(target_os = "macos"))]
    let raw = std::env::var("COMPUTERNAME").ok();
    raw.and_then(|n| clean_host_name(&n)).unwrap_or_else(|| "This device".into())
}

fn server(app: &AppHandle) -> Result<Supabase, String> {
    Supabase::connect(&app.state::<Shared>().cloud)
}

fn status(app: &AppHandle) -> Status {
    let shared = app.state::<Shared>();
    let (this_id, this_pc, off) = {
        let conn = shared.db.locked();
        let (id, name) = this_pc(&conn);
        (id, name, stored_off(&conn))
    };
    let mut out = Status { this_pc, this_id, off, ..Default::default() };
    let server = match server(app) {
        Ok(s) => s,
        Err(_) => return out,
    };
    out.signed_in = true;
    use pairing::Server;
    out.syncing = vault::load(server.user_id()).is_some();
    match server.vault() {
        Ok(v) => out.account_syncs = v.is_some(),
        Err(e) => out.error = Some(e),
    }
    if out.syncing {
        match server.devices() {
            Ok(d) => out.devices = d,
            Err(e) => out.error = Some(e),
        }
        // Which devices a removal would cut off: they haven't published a key under the current one.
        if let (Some(stored), Ok(rows)) = (vault::load(server.user_id()), crate::keys::Keys::device_rows(&server)) {
            for d in out.devices.iter_mut().filter(|d| d.id != out.this_id) {
                d.needs_code = rows.iter().find(|r| r.id == d.id).map_or(true, |r| crate::keys::lacks_key(&stored, r));
            }
        }
    }
    out
}

fn stored_off(conn: &rusqlite::Connection) -> Vec<String> {
    crate::sync::stored_off(conn).unwrap_or_default().into_iter().map(|c| c.id().to_string()).collect()
}

/// Turns a category on or off for the whole account (decided 2026-12-02). The switch is a
/// synced setting, so every device follows it; changes made while one is off wait and go when it's
/// back on.
#[tauri::command]
pub async fn devices_set_category(app: AppHandle, id: String, on: bool) -> Result<Status, String> {
    let Some(category) = crate::sync::Category::from_id(&id) else {
        return Err("That isn't something Sanctum syncs.".into());
    };
    blocking(move || {
        {
            let shared = app.state::<Shared>();
            let conn = shared.db.locked();
            // This switch alone: another device flipping a different one at the same time keeps its flip.
            db::set_setting(&conn, &crate::sync::off_key(category), if on { "0" } else { "1" }).text()?;
        }
        crate::live_run::wake(&app);
        Ok(status(&app))
    })
    .await
}

/// The stripped copy of this device's data that another device starts from.
fn stripped(app: &AppHandle) -> Result<Vec<u8>, String> {
    stripped_at(app).map(|(plain, _)| plain)
}

/// The stripped copy, and where it stands in the account's change batches.
fn stripped_at(app: &AppHandle) -> Result<(Vec<u8>, pairing::Covers), String> {
    let shared = app.state::<Shared>();
    // The tracker's lock is let go before the database's, the order the tracker itself uses.
    let open = shared.activity.tracker.locked().open_row();
    let scratch = std::env::temp_dir().join(format!("sanctum-sync-{}-{}.db", std::process::id(), now()));
    // Only the copy needs the database; stripping and reading it happen after the lock is let
    // go, so the window's commands don't wait on them (race review 2026-12-04).
    let covers = {
        let conn = shared.db.locked();
        let covers = crate::live::covers(&conn).text()?;
        snapshot::copy(&conn, &scratch)?;
        covers
    };
    Ok((snapshot::finish(&scratch, open)?, covers))
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.text()?
}

#[tauri::command]
pub async fn devices_status(app: AppHandle) -> Status {
    blocking(move || Ok(status(&app))).await.unwrap_or_default()
}

/// Renames this device, here and on the account's device list.
#[tauri::command]
pub async fn devices_rename(app: AppHandle, name: String) -> Result<Status, String> {
    let name = name.trim().chars().take(80).collect::<String>();
    if name.is_empty() {
        return Err("Give this device a name.".into());
    }
    blocking(move || {
        let id = {
            let shared = app.state::<Shared>();
            let conn = shared.db.locked();
            db::set_setting(&conn, K_NAME, &name).text()?;
            this_pc(&conn).0
        };
        if let Ok(server) = server(&app) {
            use pairing::Server;
            if vault::load(server.user_id()).is_some() {
                server.register_device(&id, &name)?;
            }
        }
        Ok(status(&app))
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Started {
    pub recovery_key: String,
}

/// The first device on an account turns sync on: a new vault and the recovery key, shown once.
#[tauri::command]
pub async fn devices_start_sync(app: AppHandle) -> Result<Started, String> {
    blocking(move || {
        let server = server(&app)?;
        use pairing::Server as _;
        // The keys are made and kept here before the vault exists, so a failure at any step
        // below can be retried without losing the recovery key or the account.
        let fresh = match vault::load_pending(server.user_id()) {
            Some(p) => p,
            None => {
                if server.vault()?.is_some() {
                    return Err(pairing::ALREADY_SYNCS.into());
                }
                let p = pairing::new_vault(server.user_id());
                vault::save_pending(&p)?;
                p
            }
        };
        if let Err(e) = pairing::create_vault_from(&server, &fresh) {
            if e == pairing::ALREADY_SYNCS {
                vault::forget_pending();
            }
            return Err(e);
        }
        vault::save(&fresh.stored)?;
        let (id, name) = this_pc(&app.state::<Shared>().db.locked());
        // The sync loop adds the row on its next pass if this fails (keep_key).
        if let Err(e) = server.register_device(&id, &name) {
            eprintln!("sync: couldn't add this device yet: {e}");
        }
        // The recovery copy starts now, not a day from now.
        if let Ok((plain, covers)) = stripped_at(&app) {
            let _ = pairing::refresh_recovery(&server, &fresh.stored, &plain, &covers, now());
        }
        vault::forget_pending();
        Ok(Started { recovery_key: fresh.recovery_key })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemovedPc {
    /// A vault made before key pairs gets a new recovery key with its first removal; shown once.
    pub recovery_key: Option<String>,
    /// Devices that didn't get the new key and join again with a code.
    pub cut_off: Vec<String>,
}

/// Removes another device (decided 2026-12-02): it's signed out and stops syncing, keeps its data, and
/// the account moves to a new key that it can't open.
#[tauri::command]
pub async fn devices_remove(app: AppHandle, id: String) -> Result<RemovedPc, String> {
    blocking(move || {
        use crate::keys::{self, Keys, Standing};
        let server = server(&app)?;
        let stored = vault::load(Keys::user_id(&server)).ok_or(NOT_SYNCING)?;
        let secret = vault::device_secret()?;
        let this = this_pc(&app.state::<Shared>().db.locked()).0;
        // A key another removal moved to first is picked up before this one.
        let stored = match keys::check(&server, &stored, &this, &secret)?.standing {
            Standing::Current => stored,
            Standing::Moved(s) => {
                vault::save(&s)?;
                s
            }
            Standing::Removed | Standing::CutOff => return Err(crate::live_run::REMOVED.into()),
        };
        let r = keys::rotate(&server, &stored, &this, &secret, &id)?;
        // The removal is done on the server. If this device can't keep the new key now, its next sync
        // picks it up from there.
        let _ = vault::save(&r.stored);
        let _ = server.publish_key(&this, &keys::sealed_public(&r.stored, &this, &secret), r.stored.epoch);
        // The recovery copy moves to the new key at once.
        if let Ok((plain, covers)) = stripped_at(&app) {
            let _ = pairing::refresh_recovery(&server, &r.stored, &plain, &covers, now());
        }
        crate::live_run::wake(&app);
        Ok(RemovedPc { recovery_key: r.recovery_key, cut_off: r.cut_off })
    })
    .await
}

/// "Download as JSON": the recovery key as a JSON file in Documents\Sanctum. Returns its path.
#[tauri::command(async)]
pub fn devices_save_recovery_key(app: AppHandle, key: String) -> Result<String, String> {
    vault::parse_recovery(&key)?;
    let dir = backup::folder(&app, "")?;
    let path = dir.join("Sanctum recovery key.json");
    let body = serde_json::json!({
        "app": "Sanctum",
        "kind": "recovery key",
        "recoveryKey": key,
        "savedAt": chrono::Local::now().to_rfc3339(),
        "about": "With this key and your Sanctum account, a new device gets your synced data back when no other device is left. Keep it somewhere safe, away from this device. Anyone with it and your account can read your data.",
    });
    let text = serde_json::to_string_pretty(&body).text()?;
    std::fs::write(&path, text).map_err(|e| format!("Couldn't save the file: {e}"))?;
    Ok(path.display().to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CodeShown {
    pub code: String,
    pub expires_at: i64,
}

/// Add a device: a 6-digit code for 5 minutes.
#[tauri::command]
pub async fn devices_offer(app: AppHandle) -> Result<CodeShown, String> {
    blocking(move || {
        let server = server(&app)?;
        use pairing::Server;
        vault::load(server.user_id()).ok_or(NOT_SYNCING)?;
        let offer = pairing::offer(&server, now())?;
        let shown = CodeShown { code: offer.code.clone(), expires_at: offer.expires_at };
        if let Some(old) = app.state::<State>().offer.locked().replace(offer) {
            pairing::withdraw(&server, &old.id, now());
        }
        Ok(shown)
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "state")]
pub enum OfferState {
    Waiting,
    /// Someone typed the code; their copy is on its way.
    Sent { name: String },
    /// The code was typed wrong there: nothing was sent and the code is used up.
    Wrong { name: String },
    Expired,
    None,
}

/// Checked while the code is on screen. Once the other device answers, this device hands over the key
/// and a fresh copy of its data (no approval step, decided 2026-12-01).
#[tauri::command]
pub async fn devices_offer_poll(app: AppHandle) -> Result<OfferState, String> {
    blocking(move || {
        let state = app.state::<State>();
        let mut slot = state.offer.locked();
        let Some(offer) = slot.as_ref() else { return Ok(OfferState::None) };
        let server = server(&app)?;
        let name = match pairing::answered(&server, offer)? {
            pairing::Answered::By(name) => name,
            // Cancelled on the other device, or replaced by a newer code: this one is done.
            pairing::Answered::Gone => {
                *slot = None;
                return Ok(OfferState::Expired);
            }
            pairing::Answered::Waiting => {
                if now() > offer.expires_at {
                    *slot = None;
                    return Ok(OfferState::Expired);
                }
                return Ok(OfferState::Waiting);
            }
        };
        let offer = slot.take().expect("checked above");
        drop(slot);
        use pairing::Server;
        // Anything failing from here withdraws the pairing, so the other device hears at once.
        // The key now, not as last stored: a removal since would hand the new device an old key.
        let this = this_pc(&app.state::<Shared>().db.locked()).0;
        let ready = vault::load(server.user_id())
            .ok_or_else(|| NOT_SYNCING.to_string())
            .and_then(|s| crate::live_run::current_key(&app, &server, &s, &this))
            .and_then(|s| Ok((s, stripped(&app)?)));
        let (stored, plain) = match ready {
            Ok(r) => r,
            Err(e) => {
                pairing::withdraw(&server, &offer.id, now());
                return Err(e);
            }
        };
        let (_, this_name) = this_pc(&app.state::<Shared>().db.locked());
        match pairing::deliver(&server, offer, &stored, &this_name, &plain, now()) {
            Ok(()) => Ok(OfferState::Sent { name }),
            Err(e) if e == pairing::WRONG_CODE => Ok(OfferState::Wrong { name }),
            Err(e) => Err(e),
        }
    })
    .await
}

/// Closing the dialog withdraws the code, so a device that already typed it hears at once.
#[tauri::command]
pub async fn devices_offer_cancel(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        if let Some(offer) = app.state::<State>().offer.locked().take() {
            if let Ok(server) = server(&app) {
                pairing::withdraw(&server, &offer.id, now());
            }
        }
        Ok(())
    })
    .await
}

/// Join: the code typed on this device.
#[tauri::command]
pub async fn devices_join_code(app: AppHandle, code: String) -> Result<(), String> {
    blocking(move || {
        let server = server(&app)?;
        let (_, name) = this_pc(&app.state::<Shared>().db.locked());
        let answer = pairing::answer(&server, &code, &name, now())?;
        let state = app.state::<State>();
        *state.answer.locked() = Some(answer);
        state.arrived.locked().take();
        Ok(())
    })
    .await
}

/// What the join screen shows before anything is downloaded.
#[derive(Serialize)]
// rename_all names the variants only; rename_all_fields names their fields.
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase", tag = "state")]
pub enum JoinState {
    Waiting,
    /// `empty`: "This device has no data of its own yet."
    /// `made_at`: when the copy was made, so an old one put back in place shows its age.
    Ready { from: String, made_at: i64, counts: Counts, empty: bool },
    None,
}

#[tauri::command]
pub async fn devices_join_poll(app: AppHandle) -> Result<JoinState, String> {
    blocking(move || {
        let state = app.state::<State>();
        let mut slot = state.answer.locked();
        let Some(answer) = slot.as_ref() else {
            return Ok(match state.arrived.locked().as_ref() {
                Some(a) => ready(a, counts(&app)?),
                None => JoinState::None,
            });
        };
        let server = server(&app)?;
        let got = pairing::arrived(&server, answer, now());
        let got = match got {
            Ok(None) => return Ok(JoinState::Waiting),
            Ok(Some(a)) => a,
            Err(e) => {
                *slot = None;
                return Err(e);
            }
        };
        *slot = None;
        let shown = ready(&got, counts(&app)?);
        *state.arrived.locked() = Some(got);
        Ok(shown)
    })
    .await
}

fn ready(a: &Arrived, counts: Counts) -> JoinState {
    JoinState::Ready { from: a.from.clone(), made_at: a.snapshot.made_at, empty: counts.is_empty(), counts }
}

fn counts(app: &AppHandle) -> Result<Counts, String> {
    snapshot::counts(&app.state::<Shared>().db.locked()).text()
}

/// "Use a recovery key": with no device left, the recovery copy is the first copy.
#[tauri::command]
pub async fn devices_recover(app: AppHandle, key: String) -> Result<JoinState, String> {
    blocking(move || {
        let server = server(&app)?;
        let got = pairing::recover(&server, &key)?;
        let shown = ready(&got, counts(&app)?);
        let state = app.state::<State>();
        state.answer.locked().take();
        *state.arrived.locked() = Some(got);
        Ok(shown)
    })
    .await
}

/// Cancel on the join screen: nothing on this device changes, and the waiting copy is deleted.
#[tauri::command]
pub async fn devices_join_cancel(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let state = app.state::<State>();
        let answer = state.answer.locked().take();
        let arrived = state.arrived.locked().take();
        if answer.is_none() && arrived.is_none() {
            return Ok(());
        }
        let server = server(&app)?;
        // Still waiting: the device that syncs is told not to send.
        if let Some(a) = answer {
            pairing::withdraw(&server, &a.id, now());
        }
        if let Some(a) = arrived {
            pairing::cancel(&server, &a);
        }
        Ok(())
    })
    .await
}

/// "Replace this device's data": downloads the copy, backs this device up, and replaces everything here.
/// No merge (decided 2026-12-01). The window reloads after, as Restore does.
#[tauri::command]
pub async fn devices_join_confirm(app: AppHandle) -> Result<(), String> {
    let handle = app.clone();
    blocking(move || {
        let state = app.state::<State>();
        let mut slot = state.arrived.locked();
        let arrived = slot.as_ref().ok_or(NOTHING_ARRIVED)?;
        let server = server(&app)?;
        take_copy(&app, &server, arrived, "before joining")?;
        let (id, name) = this_pc(&app.state::<Shared>().db.locked());

        // This device syncs now. Its Google Calendar starts disconnected until live sync (2.4).
        let saved = vault::save(&arrived.stored);
        let _ = server.register_device(&id, &name);
        pairing::joined(&server, arrived);
        // Gone before the lock is let go, so a second click can't join again from a deleted copy.
        slot.take();
        let _ = crate::gcal::sign_out(&app);
        saved.map_err(|_| "Your data is here, but this device couldn't keep its sync key. Join again from Setup › My Account.".to_string())
    })
    .await?;
    handle.state::<State>().arrived.locked().take();
    Ok(())
}

/// A device away past compaction (decided 2026-12-02): backs this device up, then takes the recovery copy
/// as a join does. What changed here while away stays in that backup and isn't sent.
#[tauri::command]
pub async fn sync_catch_up(app: AppHandle) -> Result<(), String> {
    blocking(move || {
        let server = server(&app)?;
        let stored = vault::load(crate::pairing::Server::user_id(&server)).ok_or(NOT_SYNCING)?;
        let device = this_pc(&app.state::<Shared>().db.locked()).0;
        // A removal while this device was away moved the key the copy is sealed with.
        let stored = crate::live_run::current_key(&app, &server, &stored, &device)?;
        let copy = hold_copy(&server, &stored, &device)?;
        take_copy(&app, &server, &copy, "before catching up")?;
        // Read as far as the copy goes: without it, a compaction before the first
        // pass would mark this device missed again. The ack also binds its sign-in to its row.
        let cursor = crate::live::cursor(&app.state::<Shared>().db.locked()).text()?;
        crate::live::Ops::ack(&server, &device, cursor)?;
        crate::live::Ops::caught_up(&server, &device)?;
        let _ = crate::gcal::sign_out(&app);
        crate::live_run::caught_up(&app);
        Ok(())
    })
    .await
}

/// The recovery copy, with this device marked seen at the copy's place first, so no compaction can
/// delete what comes after the copy before this device reads it. A copy replaced while
/// that happened is taken instead.
fn hold_copy(server: &Supabase, stored: &vault::Stored, device: &str) -> Result<Arrived, String> {
    for _ in 0..3 {
        let copy = pairing::own_copy(server, stored)?;
        crate::live::hold_place(server, device, copy.snapshot.cursor)?;
        if pairing::own_copy(server, stored)?.snapshot == copy.snapshot {
            return Ok(copy);
        }
    }
    Err(pairing::DOWNLOAD_FAILED.into())
}

/// Downloads a copy, backs this device up ("Backup <stamp> <label>"), and replaces this device's data
/// with it, keeping this device's own settings. The window reloads after, as Restore does.
fn take_copy(app: &AppHandle, server: &Supabase, arrived: &Arrived, label: &str) -> Result<(), String> {
    let shared = app.state::<Shared>();
    if shared.sealed() || shared.engine.is_active() {
        return Err(SEALED.into());
    }
    // Download and check first: nothing here has changed yet.
    let plain = pairing::fetch(server, arrived)?;
    let incoming = std::env::temp_dir().join(format!("sanctum-join-{}-{}.db", std::process::id(), now()));
    let _cleanup = Remove(incoming.clone());
    std::fs::write(&incoming, &plain).map_err(|_| pairing::DOWNLOAD_FAILED.to_string())?;
    drop(plain);
    check_copy(&incoming)?;

    let _claim = shared.engine.begin_start().map_err(|_| SEALED.to_string())?;
    if shared.sealed() {
        return Err(SEALED.into());
    }
    let mut conn = shared.db.locked();
    if shared.engine.is_active() {
        return Err(SEALED.into());
    }
    let dir = backup::folder(app, "Backups").map_err(|_| NO_BACKUP.to_string())?;
    swap_in(&mut conn, &shared.db_path, &incoming, &dir, label)?;
    shared.replaced();
    drop(conn);
    engine::load_quiet(app);
    engine::load_pause(app);
    shared.unlock.clear();
    shared.activity.mark_dirty();
    Ok(())
}

/// A downloaded copy is a Sanctum database this version can open.
fn check_copy(incoming: &std::path::Path) -> Result<(), String> {
    backup::check_backup(incoming).map(|_| ()).map_err(|e| if e.contains("newer") { NEWER.to_string() } else { pairing::DOWNLOAD_FAILED.to_string() })
}

/// The swap itself: backs the database at `path` up into `backups` ("Backup <stamp> <label>"),
/// then replaces it with the checked copy at `incoming`, keeping this device's own settings. Returns
/// the backup's path. If the backup can't be made, nothing is replaced; if the swap fails, the
/// data here is put back.
fn swap_in(conn: &mut rusqlite::Connection, path: &std::path::Path, incoming: &std::path::Path, backups: &std::path::Path, label: &str) -> Result<PathBuf, String> {
    let kept = snapshot::kept_settings(conn).map_err(|_| NO_BACKUP.to_string())?;
    let safety = backups.join(format!("{}{} {label}.{}", backup::BACKUP_PREFIX, backup::stamp(chrono::Local::now()), backup::BACKUP_EXT));
    backup::snapshot(conn, &safety).map_err(|_| NO_BACKUP.to_string())?;
    db::replace(
        conn,
        path,
        |to| std::fs::copy(incoming, to).map(|_| ()).text(),
        |c| snapshot::finish_join(c, &kept),
    )
    .map_err(|e| if e.contains("couldn't put your data back") { e } else { UNFINISHED.to_string() })?;
    Ok(safety)
}

/// Deletes a temp file when dropped.
struct Remove(PathBuf);

impl Drop for Remove {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Keeps the standing recovery copy about a day old while this device syncs (decided 2026-12-01).
pub fn spawn_recovery(app: AppHandle) {
    // The server's recovery_at is compared with this device's clock. If that clock runs far ahead,
    // every check would look due, so this device also waits an hour between its own uploads.
    let mut last: Option<std::time::Instant> = None;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(15 * 60));
        if last.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(3600)) {
            continue;
        }
        let Ok(server) = server(&app) else { continue };
        use pairing::Server;
        let Some(stored) = vault::load(server.user_id()) else { continue };
        let device = this_pc(&app.state::<Shared>().db.locked()).0;
        // Sealed with the current key, never one a removed device still holds.
        let Ok(stored) = crate::live_run::current_key(&app, &server, &stored, &device) else { continue };
        // A device away past compaction has missed changes: its copy would set the others back.
        if crate::live::behind(&server, &device).unwrap_or(true) {
            continue;
        }
        if !pairing::recovery_due(&server, now()).unwrap_or(false) {
            continue;
        }
        last = Some(std::time::Instant::now());
        if let Ok((plain, covers)) = stripped_at(&app) {
            match pairing::refresh_recovery(&server, &stored, &plain, &covers, now()) {
                // The new copy covers more: what every device has read and it covers can go.
                Ok(true) => {
                    if let Err(e) = crate::live::Ops::compact(&server) {
                        eprintln!("compaction: {e}");
                    }
                }
                Ok(false) => {}
                Err(e) => eprintln!("recovery copy: {e}"),
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;
    use std::path::Path;

    // Mac support, Slice 0 (2026-12-06): a Mac has no COMPUTERNAME, so every Mac was "This device".
    #[test]
    fn a_host_name_becomes_a_device_name() {
        assert_eq!(clean_host_name("Ryans-MacBook-Pro.local").as_deref(), Some("Ryans-MacBook-Pro"));
        assert_eq!(clean_host_name("  DESK-PC  ").as_deref(), Some("DESK-PC"));
        assert_eq!(clean_host_name("studio.local\n").as_deref(), Some("studio"));
        // Only a trailing ".local", and only the suffix.
        assert_eq!(clean_host_name("local.lab").as_deref(), Some("local.lab"));
        assert_eq!(clean_host_name("my.local.box").as_deref(), Some("my.local.box"));
        assert_eq!(clean_host_name("Studio.LOCAL").as_deref(), Some("Studio"));
    }

    #[test]
    fn a_computer_name_keeps_its_apostrophes_spaces_and_script() {
        assert_eq!(clean_host_name("Ryan\u{2019}s MacBook Pro").as_deref(), Some("Ryan\u{2019}s MacBook Pro"));
        assert_eq!(clean_host_name("王的 Mac mini").as_deref(), Some("王的 Mac mini"));
    }

    #[test]
    fn an_empty_name_is_none() {
        for raw in ["", "   ", ".local", " .local ", "\n"] {
            assert_eq!(clean_host_name(raw), None, "{raw:?}");
        }
    }

    /// The macOS runner has a computer name, so a Mac is never "This device".
    #[cfg(target_os = "macos")]
    #[test]
    fn a_mac_names_itself() {
        let name = windows_name();
        assert_ne!(name, "This device");
        assert!(!name.ends_with(".local"), "{name}");
    }

    #[test]
    fn the_join_screen_gets_its_fields_in_camel_case() {
        let ready = JoinState::Ready { from: "Desk".into(), made_at: 5, counts: Counts::default(), empty: false };
        let json = serde_json::to_value(&ready).unwrap();
        assert_eq!(json["state"], "ready");
        assert_eq!(json["madeAt"], 5, "{json}");
        assert_eq!(json["counts"]["journalDays"], 0, "{json}");
    }

    /// A folder of its own per test, removed after.
    struct Dir(PathBuf);

    impl Dir {
        fn new(name: &str) -> Self {
            let d = std::env::temp_dir().join(format!("sanctum-take-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&d);
            std::fs::create_dir_all(d.join("Backups")).unwrap();
            Dir(d)
        }
    }

    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn one<T: rusqlite::types::FromSql>(c: &Connection, sql: &str) -> T {
        c.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    /// This device: a todo of its own, a synced setting and one that stays here.
    fn joiner(dir: &Path) -> (Connection, PathBuf) {
        let path = dir.join("sanctum.db");
        let c = db::open(&path).unwrap();
        c.execute_batch(
            "INSERT INTO todos (title, created_at, updated_at) VALUES ('Mine', 0, 0);
             INSERT INTO settings (key, value) VALUES ('theme', 'light'), ('partner_name', 'Alex');",
        )
        .unwrap();
        (c, path)
    }

    /// The other device's stripped copy, as it arrives.
    fn copy(dir: &Path) -> PathBuf {
        let src = db::open(&dir.join("sender.db")).unwrap();
        src.execute_batch(
            "INSERT INTO todos (title, created_at, updated_at) VALUES ('Theirs', 0, 0);
             INSERT INTO settings (key, value) VALUES ('theme', 'dusk'), ('partner_name', 'Sam');",
        )
        .unwrap();
        let bytes = snapshot::make(&src, &dir.join("scratch.db"), None).unwrap();
        let incoming = dir.join("incoming.db");
        std::fs::write(&incoming, bytes).unwrap();
        incoming
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok()?.file_name().into_string().ok())
            .filter(|n| n.contains(".old-") || n.ends_with(".replacing"))
            .collect()
    }

    #[test]
    fn taking_a_copy_backs_this_device_up_then_swaps_keeping_its_own_settings() {
        let dir = Dir::new("swap");
        let (mut conn, path) = joiner(&dir.0);
        let device: String = one(&conn, "SELECT value FROM settings WHERE key = 'device_id'");
        let incoming = copy(&dir.0);
        check_copy(&incoming).unwrap();

        let safety = swap_in(&mut conn, &path, &incoming, &dir.0.join("Backups"), "before joining").unwrap();
        let get = |c: &Connection, k: &str| c.query_row("SELECT value FROM settings WHERE key = ?1", [k], |r| r.get::<_, String>(0)).ok();
        assert_eq!(one::<String>(&conn, "SELECT group_concat(title) FROM todos"), "Theirs", "the copy replaced this device's rows");
        assert_eq!(get(&conn, "theme").as_deref(), Some("dusk"), "synced settings come with the copy");
        assert_eq!(get(&conn, "partner_name").as_deref(), Some("Alex"), "this device's own stay");
        assert_eq!(get(&conn, "device_id"), Some(device), "still this device");

        // The backup holds this device as it was, under the label.
        let name = safety.file_name().unwrap().to_string_lossy().to_string();
        assert!(name.starts_with(backup::BACKUP_PREFIX) && name.ends_with(&format!(" before joining.{}", backup::BACKUP_EXT)), "{name}");
        let b = Connection::open(&safety).unwrap();
        assert_eq!(one::<String>(&b, "SELECT group_concat(title) FROM todos"), "Mine");
        assert!(leftovers(&dir.0).is_empty(), "no swap files left: {:?}", leftovers(&dir.0));
        // The live database is the one on disk, not a copy held in memory.
        drop(conn);
        let reopened = db::open(&path).unwrap();
        assert_eq!(one::<String>(&reopened, "SELECT group_concat(title) FROM todos"), "Theirs");
    }

    #[test]
    fn a_copy_that_isnt_sanctums_or_is_from_a_newer_version_is_refused() {
        let dir = Dir::new("check");
        let junk = dir.0.join("junk.db");
        std::fs::write(&junk, b"not a database").unwrap();
        assert_eq!(check_copy(&junk).unwrap_err(), pairing::DOWNLOAD_FAILED);

        let newer = dir.0.join("newer.db");
        let c = db::open(&newer).unwrap();
        c.pragma_update(None, "user_version", db::latest_version() as i64 + 1).unwrap();
        drop(c);
        assert_eq!(check_copy(&newer).unwrap_err(), NEWER);
    }

    #[test]
    fn without_a_backup_nothing_is_replaced() {
        let dir = Dir::new("nobackup");
        let (mut conn, path) = joiner(&dir.0);
        let incoming = copy(&dir.0);
        let err = swap_in(&mut conn, &path, &incoming, &dir.0.join("missing folder"), "before joining").unwrap_err();
        assert_eq!(err, NO_BACKUP);
        assert_eq!(one::<String>(&conn, "SELECT group_concat(title) FROM todos"), "Mine");
        assert!(leftovers(&dir.0).is_empty());
    }

    #[test]
    fn a_swap_that_fails_part_way_puts_this_devices_data_back() {
        let dir = Dir::new("fail");
        let (mut conn, path) = joiner(&dir.0);
        // The copy is gone by the time it's put in place.
        let err = swap_in(&mut conn, &path, &dir.0.join("vanished.db"), &dir.0.join("Backups"), "before joining").unwrap_err();
        assert_eq!(err, UNFINISHED);
        assert_eq!(one::<String>(&conn, "SELECT group_concat(title) FROM todos"), "Mine", "the connection is back on this device's data");
        assert!(leftovers(&dir.0).is_empty(), "{:?}", leftovers(&dir.0));
    }
}
