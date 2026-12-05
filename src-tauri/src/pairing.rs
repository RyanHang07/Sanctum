//! Pairing a device and handing it the first copy (docs/decisions/2026-12-01-cross-device-sync.md,
//! 2.3). Both devices are signed in to the same account. The device that syncs shows a 6-digit code;
//! the joining device types it. The two run SPAKE2 through a `pairings` row, so the code itself is
//! never sent, and one wrong code burns the pairing. No approval step (decided 2026-12-01): the
//! code works once and lasts 5 minutes.
//!
//! Everything here talks to the server through [`Server`], so the whole flow runs in tests
//! against an in-memory one; `sync_server.rs` is the Supabase side.

use crate::cmd::Text;
use crate::snapshot;
use crate::vault::{self, Key, Stored};
use rand::Rng;
use serde::{Deserialize, Serialize};
use spake2::{Ed25519Group, Identity, Password, Spake2};

pub const PAIRING_MS: i64 = 5 * 60_000;
/// A join snapshot nobody collected is deleted after this (decided 2026-12-01).
pub const JOIN_SNAPSHOT_MS: i64 = 24 * 3_600_000;
/// How often a device that syncs refreshes the recovery snapshot.
pub const RECOVERY_EVERY_MS: i64 = 20 * 3_600_000;

pub const NO_PAIRING: &str = "That code didn't work. Make a new one on the device that syncs.";
/// The syncing device's side of a wrong code: the proof from the joining device didn't match, so
/// nothing was sent and the pairing is burned.
pub const WRONG_CODE: &str = "The code was typed wrong on the other device. Nothing was sent.";

/// Length of a SPAKE2 Ed25519 message; anything after it in `spake_b` is the joining device's proof.
const SPAKE_MSG: usize = 33;

/// Key confirmation: the joining device proves it holds the same handshake key, so the syncing device
/// can tell a wrong code before it uploads anything.
fn proof(shared: &[u8]) -> Key {
    vault::derive(shared, "sanctum pairing confirm v1")
}

/// Same length and same bytes, without stopping at the first difference.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}
pub const DOWNLOAD_FAILED: &str = "Your synced data couldn't be downloaded. Nothing on this device changed.";
pub const ALREADY_SYNCS: &str = "Your account already syncs. Join it from Setup › My Account instead.";
pub const NO_VAULT: &str = "This account doesn't sync yet.";
pub const NO_RECOVERY_COPY: &str = "There's no recovery copy of your data yet.";

/// The account's vault row: its key epoch, the vault key wrapped by the recovery key, and the
/// standing recovery snapshot (encrypted under the vault key).
#[derive(Clone, Debug, PartialEq)]
pub struct VaultRow {
    pub epoch: i64,
    pub recovery_wrapped: Vec<u8>,
    pub recovery_snapshot: Option<SnapshotRef>,
    pub recovery_at: Option<i64>,
    /// The recovery key's public key, sealed under the vault key (keys.rs). None on a
    /// vault made before key pairs.
    pub recovery_public: Option<Vec<u8>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapshotRef {
    pub id: String,
    pub chunks: usize,
    /// When the copy was made, by the clock of the device that made it. Bound into the copy's
    /// encryption, so it can't be changed without the vault key.
    #[serde(default)]
    pub made_at: i64,
    /// The recovery copy covers every change up to this op id: the server may delete
    /// those once every active device has read them. Inside the copy, the same cursor is its own.
    #[serde(default)]
    pub cursor: i64,
    /// The device that made the copy, and its last batch then: its own batches up to there are in
    /// the copy too.
    #[serde(default)]
    pub device: String,
    #[serde(default)]
    pub sent: i64,
    /// The vault key epoch the copy is sealed under. A copy from before a removal is read with
    /// the older key, walked back from the current one (keys.rs).
    #[serde(default = "first_epoch")]
    pub epoch: i64,
}

/// The server refused a copy sealed under a key older than the account's. The same
/// words as `sync_vaults_lock` raises.
#[cfg_attr(not(test), allow(dead_code))]
pub const STALE_KEY: &str = "The sync key changed since this device last checked. It tries again with the new one.";

fn first_epoch() -> i64 {
    1
}

#[derive(Clone, Debug, PartialEq)]
pub struct PairingRow {
    pub id: String,
    pub spake_a: Vec<u8>,
    pub spake_b: Option<Vec<u8>>,
    pub joining_name: Option<String>,
    pub wrapped: Option<Vec<u8>>,
    pub expires_at: i64,
    pub used_at: Option<i64>,
}

/// The server, as pairing sees it. Rows are the signed-in user's only (row-level security).
/// Writes that the SQL locks (answer once, deliver once) fail the same way here.
pub trait Server {
    fn user_id(&self) -> &str;
    fn vault(&self) -> Result<Option<VaultRow>, String>;
    /// Fails if the account already has one.
    fn create_vault(&self, row: &VaultRow) -> Result<(), String>;
    /// Points the vault at a new recovery snapshot, but only while `expected` is still the
    /// current one. False when another device refreshed it first.
    fn set_recovery_snapshot(&self, snap: &SnapshotRef, expected: Option<&str>, at: i64) -> Result<bool, String>;
    fn create_pairing(&self, id: &str, spake_a: &[u8], expires_at: i64) -> Result<(), String>;
    /// The newest pairing nobody answered or used. Whether it expired is the server's call
    /// (`answer_pairing` fails), so a device whose clock is off still finds it.
    fn waiting_pairing(&self) -> Result<Option<PairingRow>, String>;
    /// Uses up every pairing still waiting for its code.
    fn burn_waiting(&self, now: i64) -> Result<(), String>;
    fn pairing(&self, id: &str) -> Result<Option<PairingRow>, String>;
    /// Fails if the pairing was already answered, used or expired.
    fn answer_pairing(&self, id: &str, spake_b: &[u8], joining_name: &str, now: i64) -> Result<(), String>;
    /// Fails unless answered and not yet delivered.
    fn deliver(&self, id: &str, wrapped: &[u8]) -> Result<(), String>;
    fn burn(&self, id: &str, now: i64) -> Result<(), String>;
    /// Pairings that expired before `before`, for cleanup.
    fn stale_pairings(&self, before: i64) -> Result<Vec<String>, String>;
    fn delete_pairing(&self, id: &str) -> Result<(), String>;
    /// Storage, under the user's own folder.
    fn put(&self, path: &str, bytes: &[u8]) -> Result<(), String>;
    fn get(&self, path: &str) -> Result<Vec<u8>, String>;
    fn delete(&self, paths: &[String]) -> Result<(), String>;
    /// Everything under `prefix/` (a join snapshot whose chunk count only its delivery knows).
    fn delete_folder(&self, prefix: &str) -> Result<(), String>;
    /// A wrapped key from the account's key history (keys.rs); none before the first removal.
    fn key_row(&self, _epoch: i64, _holder: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }
}

/// What a copy is for. Its folder on the server, and part of what its encryption is bound to.
#[derive(Clone, Copy)]
enum Kind {
    Join,
    Recovery,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Join => "join",
            Kind::Recovery => "recovery",
        }
    }
    fn paths(self, snap: &SnapshotRef) -> Vec<String> {
        (0..snap.chunks).map(|i| format!("{}/{}/{i}", self.name(), snap.id)).collect()
    }
}

fn new_id() -> String {
    vault::hex(&rand::random::<[u8; 16]>())
}

/// A join snapshot is filed under its pairing's id, so an uncollected one can be found and
/// deleted without opening the delivery.
fn label<'a>(server: &'a dyn Server, kind: Kind, snap_id: &'a str, made_at: i64) -> snapshot::Label<'a> {
    snapshot::Label { user_id: server.user_id(), purpose: kind.name(), id: snap_id, made_at }
}

fn upload(server: &dyn Server, stored: &Stored, id: String, kind: Kind, plain: &[u8], made_at: i64) -> Result<SnapshotRef, String> {
    let chunks = snapshot::encrypt(&stored.key, &label(server, kind, &id, made_at), plain);
    let snap = SnapshotRef { id, chunks: chunks.len(), made_at, cursor: 0, device: String::new(), sent: 0, epoch: stored.epoch };
    for (path, c) in kind.paths(&snap).iter().zip(&chunks) {
        server.put(path, c)?;
    }
    Ok(snap)
}

fn download(server: &dyn Server, stored: &Stored, snap: &SnapshotRef, kind: Kind) -> Result<Vec<u8>, String> {
    let key = crate::keys::key_at(stored, snap.epoch, &|e| server.key_row(e, crate::keys::BACK)).map_err(|_| DOWNLOAD_FAILED.to_string())?;
    let key: &[u8; 32] = &key;
    let chunks = kind.paths(snap).iter().map(|p| server.get(p)).collect::<Result<Vec<_>, _>>().map_err(|_| DOWNLOAD_FAILED.to_string())?;
    snapshot::decrypt(key, &label(server, kind, &snap.id, snap.made_at), &chunks).map_err(|_| DOWNLOAD_FAILED.to_string())
}

// --- The first device ---

/// Turns sync on for an account that has never synced: a new vault key, wrapped by a new
/// recovery key on the server. Returns this device's copy and the recovery key to show once.
#[cfg(test)]
pub fn create_vault(server: &dyn Server) -> Result<(Stored, String), String> {
    if server.vault()?.is_some() {
        return Err(ALREADY_SYNCS.into());
    }
    let fresh = new_vault(server.user_id());
    create_vault_from(server, &fresh)?;
    Ok((fresh.stored, fresh.recovery_key))
}

/// A new vault key and recovery key for `user_id`, made before anything reaches the server.
pub fn new_vault(user_id: &str) -> vault::Pending {
    let (key, recovery) = (vault::random_key(), vault::random_key());
    vault::Pending { stored: Stored { user_id: user_id.to_string(), epoch: 1, key }, recovery_key: vault::recovery_text(&recovery) }
}

/// The account's vault is the one `fresh` made: a retry after a lost reply, not another device's.
fn is_ours(row: &VaultRow, fresh: &vault::Pending) -> bool {
    row.epoch == 1
        && vault::parse_recovery(&fresh.recovery_key)
            .and_then(|r| vault::unwrap_with_recovery(&row.recovery_wrapped, &r, &fresh.stored.user_id, 1))
            .is_ok_and(|k| *k == *fresh.stored.key)
}

/// Creates the account's vault from `fresh`. Safe to retry with the same `fresh`: a vault it
/// already made (the reply was lost) counts as done; anyone else's is [`ALREADY_SYNCS`].
pub fn create_vault_from(server: &dyn Server, fresh: &vault::Pending) -> Result<(), String> {
    if let Some(row) = server.vault()? {
        return if is_ours(&row, fresh) { Ok(()) } else { Err(ALREADY_SYNCS.into()) };
    }
    let recovery = vault::parse_recovery(&fresh.recovery_key)?;
    let key = &fresh.stored.key;
    let user = server.user_id();
    let row = VaultRow {
        epoch: 1,
        recovery_wrapped: vault::wrap_for_recovery(key, &recovery, user, 1),
        recovery_snapshot: None,
        recovery_at: None,
        recovery_public: Some(crate::keys::sealed_recovery_public(key, user, 1, &crate::keys::recovery_public_for(&recovery))),
    };
    match server.create_vault(&row) {
        Ok(()) => Ok(()),
        Err(e) => match server.vault() {
            Ok(Some(r)) if is_ours(&r, fresh) => Ok(()),
            _ => Err(e),
        },
    }
}

/// Replaces the recovery snapshot when the last one is older than [`RECOVERY_EVERY_MS`] (or
/// `force`). `plain` is a stripped snapshot, made only when it's due (`recovery_due`).
pub fn recovery_due(server: &dyn Server, now: i64) -> Result<bool, String> {
    let row = server.vault()?.ok_or(NO_VAULT)?;
    Ok(row.recovery_at.map_or(true, |at| now - at >= RECOVERY_EVERY_MS))
}

/// Where the database `plain` was made from stood in the account's change batches.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Covers {
    pub device: String,
    /// Read through, from the other devices.
    pub cursor: i64,
    /// Sent through, from this device.
    pub sent: i64,
}

/// True when this copy is now the recovery copy.
pub fn refresh_recovery(server: &dyn Server, stored: &Stored, plain: &[u8], covers: &Covers, now: i64) -> Result<bool, String> {
    let old = server.vault()?.ok_or(NO_VAULT)?.recovery_snapshot;
    let mut snap = upload(server, stored, new_id(), Kind::Recovery, plain, now)?;
    snap.cursor = covers.cursor;
    snap.sent = covers.sent;
    snap.device = covers.device.clone();
    let set = server.set_recovery_snapshot(&snap, old.as_ref().map(|s| s.id.as_str()), now);
    if set.is_err() {
        let _ = server.delete(&Kind::Recovery.paths(&snap));
    }
    if !set? {
        // Another device refreshed it meanwhile. Its copy stands, and this one would be left behind
        // with nothing pointing at it.
        let _ = server.delete(&Kind::Recovery.paths(&snap));
        return Ok(false);
    }
    if let Some(old) = old {
        // Best effort: a leftover is only ciphertext, replaced next time.
        let _ = server.delete(&Kind::Recovery.paths(&old));
    }
    Ok(true)
}

/// A device away past compaction catches up from the recovery copy, which it opens with its own key.
pub fn own_copy(server: &dyn Server, stored: &Stored) -> Result<Arrived, String> {
    let row = server.vault()?.ok_or(NO_VAULT)?;
    let snapshot = row.recovery_snapshot.ok_or(NO_RECOVERY_COPY)?;
    Ok(Arrived { stored: stored.clone(), snapshot, from: "your other devices".into(), recovery: true })
}

// --- The device that syncs: Add a device ---

/// The code on screen and the handshake waiting for the joining device.
pub struct Offer {
    pub id: String,
    pub code: String,
    pub expires_at: i64,
    state: Spake2<Ed25519Group>,
}

fn ids(user_id: &str) -> (Identity, Identity) {
    (Identity::new(format!("sanctum syncing pc|{user_id}").as_bytes()), Identity::new(format!("sanctum joining pc|{user_id}").as_bytes()))
}

/// `expires_at` is by this device's clock, for the countdown; the server keeps its own.
pub fn offer(server: &dyn Server, now: i64) -> Result<Offer, String> {
    let code = format!("{:06}", rand::rng().random_range(0..1_000_000));
    let (a, b) = ids(server.user_id());
    let (state, msg) = Spake2::<Ed25519Group>::start_a(&Password::new(code.as_bytes()), &a, &b);
    let id = new_id();
    // One code per account at a time. An older one still on another device's screen would take the
    // joining device's answer instead, and fail as a wrong code.
    server.burn_waiting(now)?;
    server.create_pairing(&id, &msg, now + PAIRING_MS)?;
    // Old pairings go by the server's clock (the new row's), so a device whose clock runs a day
    // ahead can't sweep away a copy another device is about to collect.
    if let Ok(Some(row)) = server.pairing(&id) {
        sweep(server, row.expires_at - PAIRING_MS);
    }
    Ok(Offer { id, code, expires_at: now + PAIRING_MS, state })
}

#[derive(Debug, PartialEq)]
pub enum Answered {
    Waiting,
    /// The joining device's name.
    By(String),
    /// Cancelled on the joining device, replaced by a newer code, or swept.
    Gone,
}

pub fn answered(server: &dyn Server, offer: &Offer) -> Result<Answered, String> {
    let Some(row) = server.pairing(&offer.id)? else { return Ok(Answered::Gone) };
    Ok(match (row.spake_b.is_some(), row.used_at.is_some()) {
        (_, true) => Answered::Gone,
        (true, false) => Answered::By(row.joining_name.unwrap_or_else(|| "A new device".into())),
        (false, false) => Answered::Waiting,
    })
}

/// Cancel on either device, or a delivery that failed: the other side finds out on its next check
/// instead of waiting out the clock.
pub fn withdraw(server: &dyn Server, id: &str, now: i64) {
    let _ = server.burn(id, now);
}

/// What the joining device gets, encrypted under the handshake key.
#[derive(Serialize, Deserialize)]
struct Delivery {
    vault: String,
    epoch: i64,
    snapshot: SnapshotRef,
    from: String,
}

fn delivery_context(user_id: &str, pairing_id: &str) -> Vec<u8> {
    format!("sanctum pairing v1|{user_id}|{pairing_id}").into_bytes()
}

/// Finishes the handshake and hands over the vault key and the first copy. `plain` is this device's
/// stripped snapshot. A wrong code fails the joining device's proof: nothing is uploaded and the
/// error is `WRONG_CODE`. If the delivery fails, the pairing is withdrawn and the uploaded copy
/// deleted, so neither waits on the other.
pub fn deliver(server: &dyn Server, offer: Offer, stored: &Stored, this_pc: &str, plain: &[u8], now: i64) -> Result<(), String> {
    let id = offer.id.clone();
    let result = deliver_once(server, offer, stored, this_pc, plain, now);
    if result.is_err() {
        let _ = server.delete_folder(&format!("join/{id}"));
        withdraw(server, &id, now);
    }
    result
}

fn deliver_once(server: &dyn Server, offer: Offer, stored: &Stored, this_pc: &str, plain: &[u8], now: i64) -> Result<(), String> {
    let row = server.pairing(&offer.id)?.ok_or(NO_PAIRING)?;
    if row.used_at.is_some() {
        return Err(NO_PAIRING.into());
    }
    let answer_b = row.spake_b.ok_or(NO_PAIRING)?;
    if answer_b.len() <= SPAKE_MSG {
        return Err(WRONG_CODE.into());
    }
    let (msg_b, tag) = answer_b.split_at(SPAKE_MSG);
    let shared = offer.state.finish(msg_b).map_err(|_| WRONG_CODE.to_string())?;
    if !same(proof(&shared).as_ref(), tag) {
        return Err(WRONG_CODE.into());
    }
    let key = vault::derive(&shared, "sanctum pairing delivery v1");
    let snap = upload(server, stored, offer.id.clone(), Kind::Join, plain, now)?;
    let delivery = Delivery { vault: vault::hex(stored.key.as_ref()), epoch: stored.epoch, snapshot: snap, from: this_pc.to_string() };
    let body = zeroize::Zeroizing::new(serde_json::to_vec(&delivery).text()?);
    server.deliver(&offer.id, &vault::seal(&key, &delivery_context(server.user_id(), &offer.id), &body))
}

/// Deletes pairings and join snapshots nobody collected within a day.
pub fn sweep(server: &dyn Server, now: i64) {
    let Ok(stale) = server.stale_pairings(now - JOIN_SNAPSHOT_MS) else { return };
    for id in stale {
        if server.delete_folder(&format!("join/{id}")).is_ok() {
            let _ = server.delete_pairing(&id);
        }
    }
}

// --- The joining device ---

pub struct Answer {
    pub id: String,
    key: Key,
    /// By this device's clock: when to stop waiting for a delivery.
    deadline: i64,
}

/// Answers the newest waiting pairing with the code typed here.
pub fn answer(server: &dyn Server, code: &str, this_pc: &str, now: i64) -> Result<Answer, String> {
    let code: String = code.chars().filter(char::is_ascii_digit).collect();
    if code.len() != 6 {
        return Err("The code has 6 digits.".into());
    }
    let row = server.waiting_pairing()?.ok_or(NO_PAIRING)?;
    let (a, b) = ids(server.user_id());
    let (state, msg) = Spake2::<Ed25519Group>::start_b(&Password::new(code.as_bytes()), &a, &b);
    let shared = state.finish(&row.spake_a).map_err(|_| NO_PAIRING.to_string())?;
    debug_assert_eq!(msg.len(), SPAKE_MSG);
    let mut reply = msg;
    reply.extend_from_slice(proof(&shared).as_ref());
    server.answer_pairing(&row.id, &reply, this_pc, now).map_err(|_| NO_PAIRING.to_string())?;
    // The other device has at most the pairing's 5 minutes to notice, plus as long again to upload.
    Ok(Answer { id: row.id, key: vault::derive(&shared, "sanctum pairing delivery v1"), deadline: now + 2 * PAIRING_MS })
}

/// What arrived: the vault key and where the first copy is. Shown on the join screen before
/// anything is downloaded.
pub struct Arrived {
    pub stored: Stored,
    pub snapshot: SnapshotRef,
    pub from: String,
    recovery: bool,
}

/// Checks whether the other device delivered. A delivery this device can't open means the code was
/// wrong: the pairing is burned and the error names the other device.
pub fn arrived(server: &dyn Server, answer: &Answer, now: i64) -> Result<Option<Arrived>, String> {
    let row = server.pairing(&answer.id)?.ok_or(NO_PAIRING)?;
    let Some(wrapped) = row.wrapped else {
        // Withdrawn on the other device, or it never came. `deadline` is this device's own clock, so a
        // clock that's off doesn't end the wait early.
        if row.used_at.is_some() || now > answer.deadline {
            return Err(NO_PAIRING.into());
        }
        return Ok(None);
    };
    let _ = server.burn(&answer.id, now);
    let body = vault::open(&answer.key, &delivery_context(server.user_id(), &answer.id), &wrapped).map_err(|_| NO_PAIRING.to_string())?;
    let body = zeroize::Zeroizing::new(body);
    let d: Delivery = serde_json::from_slice(&body).map_err(|_| NO_PAIRING.to_string())?;
    let raw = zeroize::Zeroizing::new(vault::unhex(&d.vault).ok_or(NO_PAIRING)?);
    let key = vault::to_key(&raw).ok_or(NO_PAIRING)?;
    Ok(Some(Arrived { stored: Stored { user_id: server.user_id().to_string(), epoch: d.epoch, key }, snapshot: d.snapshot, from: d.from, recovery: false }))
}

/// With no device left: the recovery key opens the vault, and the recovery snapshot is the copy.
pub fn recover(server: &dyn Server, recovery_text: &str) -> Result<Arrived, String> {
    let recovery = vault::parse_recovery(recovery_text)?;
    let row = server.vault()?.ok_or(NO_VAULT)?;
    let key = vault::unwrap_recovery_any(&row.recovery_wrapped, &recovery, server.user_id(), row.epoch)?;
    let snapshot = row.recovery_snapshot.ok_or(NO_RECOVERY_COPY)?;
    Ok(Arrived { stored: Stored { user_id: server.user_id().to_string(), epoch: row.epoch, key }, snapshot, from: "your recovery copy".into(), recovery: true })
}

/// Downloads and decrypts the first copy. Nothing on this device changes here.
pub fn fetch(server: &dyn Server, arrived: &Arrived) -> Result<Vec<u8>, String> {
    if !arrived.recovery {
        return download(server, &arrived.stored, &arrived.snapshot, Kind::Join);
    }
    let first = download(server, &arrived.stored, &arrived.snapshot, Kind::Recovery);
    if first.is_ok() {
        return first;
    }
    // A device that still syncs may have replaced the recovery copy since the key was entered.
    match server.vault().ok().flatten().and_then(|r| r.recovery_snapshot) {
        Some(newer) if newer != arrived.snapshot => download(server, &arrived.stored, &newer, Kind::Recovery),
        _ => first,
    }
}

/// After a join: the join snapshot is deleted (decided 2026-12-01). The recovery copy stays.
pub fn joined(server: &dyn Server, arrived: &Arrived) {
    if !arrived.recovery {
        let _ = server.delete(&Kind::Join.paths(&arrived.snapshot));
    }
}

/// Cancel on the join screen: nothing here changed; the snapshot goes.
pub fn cancel(server: &dyn Server, arrived: &Arrived) {
    joined(server, arrived);
}

#[cfg(test)]
pub mod fake {
    //! The server in memory, with the same write locks the SQL migration puts on `pairings`.
    use super::*;
    use std::collections::HashMap;
    use std::sync::Mutex;

    type Hook = Box<dyn FnOnce(&Fake) + Send>;

    #[derive(Default)]
    pub struct Fake {
        pub user: String,
        pub vault: Mutex<Option<VaultRow>>,
        pub pairings: Mutex<Vec<PairingRow>>,
        pub files: Mutex<HashMap<String, Vec<u8>>>,
        /// The server's own clock, when a test sets one apart from the devices'.
        pub clock: Mutex<Option<i64>>,
        /// Runs once, just before the next recovery pointer moves: another device getting in between.
        pub before_recovery_set: Mutex<Option<Hook>>,
        /// Runs once, just before the next delivery is written (after its upload).
        pub before_deliver: Mutex<Option<Hook>>,
        /// The next vault creation commits, then its reply is lost.
        pub lose_create_reply: Mutex<bool>,
        /// The next new pairing is refused with this sentence, as sync_pairings_rate refuses one.
        pub refuse_pairing: Mutex<Option<String>>,
    }

    impl Fake {
        pub fn new(user: &str) -> Self {
            Fake { user: user.into(), ..Default::default() }
        }
        fn at(&self, pc_now: i64) -> i64 {
            self.clock.lock().unwrap().unwrap_or(pc_now)
        }
    }

    impl Server for Fake {
        fn user_id(&self) -> &str {
            &self.user
        }
        fn vault(&self) -> Result<Option<VaultRow>, String> {
            Ok(self.vault.lock().unwrap().clone())
        }
        fn create_vault(&self, row: &VaultRow) -> Result<(), String> {
            let mut v = self.vault.lock().unwrap();
            if v.is_some() {
                return Err("duplicate key".into());
            }
            *v = Some(row.clone());
            if std::mem::take(&mut *self.lose_create_reply.lock().unwrap()) {
                return Err("Can't reach Sanctum's server.".into());
            }
            Ok(())
        }
        fn set_recovery_snapshot(&self, snap: &SnapshotRef, expected: Option<&str>, at: i64) -> Result<bool, String> {
            let hook = self.before_recovery_set.lock().unwrap().take();
            if let Some(hook) = hook {
                hook(self);
            }
            let mut v = self.vault.lock().unwrap();
            let row = v.as_mut().ok_or("no vault")?;
            // As sync_vaults_lock: a copy sealed under an older key (a removed device holds it) is refused.
            if snap.epoch != row.epoch {
                return Err(STALE_KEY.into());
            }
            if row.recovery_snapshot.as_ref().map(|s| s.id.as_str()) != expected {
                return Ok(false);
            }
            row.recovery_snapshot = Some(snap.clone());
            row.recovery_at = Some(self.at(at));
            Ok(true)
        }
        fn create_pairing(&self, id: &str, spake_a: &[u8], expires_at: i64) -> Result<(), String> {
            if let Some(refused) = self.refuse_pairing.lock().unwrap().take() {
                return Err(refused);
            }
            let expires_at = self.clock.lock().unwrap().map_or(expires_at, |t| t + PAIRING_MS);
            self.pairings.lock().unwrap().push(PairingRow { id: id.into(), spake_a: spake_a.to_vec(), spake_b: None, joining_name: None, wrapped: None, expires_at, used_at: None });
            Ok(())
        }
        fn waiting_pairing(&self) -> Result<Option<PairingRow>, String> {
            Ok(self.pairings.lock().unwrap().iter().rev().find(|p| p.spake_b.is_none() && p.used_at.is_none()).cloned())
        }
        fn burn_waiting(&self, now: i64) -> Result<(), String> {
            let now = self.at(now);
            for p in self.pairings.lock().unwrap().iter_mut().filter(|p| p.spake_b.is_none() && p.used_at.is_none()) {
                p.used_at = Some(now);
            }
            Ok(())
        }
        fn pairing(&self, id: &str) -> Result<Option<PairingRow>, String> {
            Ok(self.pairings.lock().unwrap().iter().find(|p| p.id == id).cloned())
        }
        fn answer_pairing(&self, id: &str, spake_b: &[u8], name: &str, now: i64) -> Result<(), String> {
            let mut ps = self.pairings.lock().unwrap();
            let p = ps.iter_mut().find(|p| p.id == id).ok_or("none")?;
            if p.spake_b.is_some() || p.used_at.is_some() || p.expires_at <= self.at(now) {
                return Err("locked".into());
            }
            p.spake_b = Some(spake_b.to_vec());
            p.joining_name = Some(name.into());
            Ok(())
        }
        fn deliver(&self, id: &str, wrapped: &[u8]) -> Result<(), String> {
            let hook = self.before_deliver.lock().unwrap().take();
            if let Some(hook) = hook {
                hook(self);
            }
            let mut ps = self.pairings.lock().unwrap();
            let p = ps.iter_mut().find(|p| p.id == id).ok_or("none")?;
            if p.spake_b.is_none() || p.wrapped.is_some() || p.used_at.is_some() {
                return Err("locked".into());
            }
            p.wrapped = Some(wrapped.to_vec());
            Ok(())
        }
        fn burn(&self, id: &str, now: i64) -> Result<(), String> {
            let now = self.at(now);
            let mut ps = self.pairings.lock().unwrap();
            if let Some(p) = ps.iter_mut().find(|p| p.id == id && p.used_at.is_none()) {
                p.used_at = Some(now);
            }
            Ok(())
        }
        fn stale_pairings(&self, before: i64) -> Result<Vec<String>, String> {
            Ok(self.pairings.lock().unwrap().iter().filter(|p| p.expires_at < before).map(|p| p.id.clone()).collect())
        }
        fn delete_pairing(&self, id: &str) -> Result<(), String> {
            self.pairings.lock().unwrap().retain(|p| p.id != id);
            Ok(())
        }
        fn put(&self, path: &str, bytes: &[u8]) -> Result<(), String> {
            self.files.lock().unwrap().insert(path.into(), bytes.to_vec());
            Ok(())
        }
        fn get(&self, path: &str) -> Result<Vec<u8>, String> {
            self.files.lock().unwrap().get(path).cloned().ok_or_else(|| "not found".into())
        }
        fn delete(&self, paths: &[String]) -> Result<(), String> {
            let mut f = self.files.lock().unwrap();
            for p in paths {
                f.remove(p);
            }
            Ok(())
        }
        fn delete_folder(&self, prefix: &str) -> Result<(), String> {
            self.files.lock().unwrap().retain(|k, _| !k.starts_with(&format!("{prefix}/")));
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::Fake;
    use super::*;

    const DATA: &[u8] = b"the sender's stripped database";

    fn syncing(server: &Fake) -> Stored {
        create_vault(server).unwrap().0
    }

    #[test]
    fn the_right_code_hands_over_the_key_and_the_first_copy() {
        let server = Fake::new("u1");
        let desk = syncing(&server);
        let offer = offer(&server, 0).unwrap();
        assert_eq!(offer.code.len(), 6);
        assert_eq!(answered(&server, &offer).unwrap(), Answered::Waiting);

        let ans = answer(&server, &offer.code, "LAPTOP", 1_000).unwrap();
        assert!(arrived(&server, &ans, 1_000).unwrap().is_none(), "nothing yet");
        assert_eq!(answered(&server, &offer).unwrap(), Answered::By("LAPTOP".into()));
        deliver(&server, offer, &desk, "DESK", DATA, 1_500).unwrap();

        let got = arrived(&server, &ans, 2_000).unwrap().unwrap();
        assert_eq!((got.from.as_str(), *got.stored.key, got.stored.epoch), ("DESK", *desk.key, 1));
        assert_eq!(fetch(&server, &got).unwrap(), DATA);
        // Only ciphertext on the server.
        assert!(server.files.lock().unwrap().values().all(|f| !f.windows(DATA.len()).any(|w| w == DATA)));
        joined(&server, &got);
        assert!(server.files.lock().unwrap().is_empty(), "the join snapshot is deleted");
        assert!(server.pairing(&ans.id).unwrap().unwrap().used_at.is_some(), "the pairing is used up");
    }

    #[test]
    fn a_code_refused_by_the_rate_limit_says_why() {
        let server = Fake::new("u1");
        syncing(&server);
        // The server's sentence (P0001, cloud::error_from lets it through) reaches Add a device as it is.
        *server.refuse_pairing.lock().unwrap() = Some("Wait a moment before making another code.".into());
        assert_eq!(offer(&server, 0).err().unwrap(), "Wait a moment before making another code.");
        assert!(server.pairings.lock().unwrap().is_empty(), "no code was made");
        assert!(offer(&server, 31_000).is_ok(), "the next try, later, makes one");
    }

    #[test]
    fn a_wrong_code_fails_once_and_burns_the_pairing() {
        let server = Fake::new("u1");
        let desk = syncing(&server);
        let offer = offer(&server, 0).unwrap();
        let wrong = if offer.code == "000000" { "111111" } else { "000000" };
        let ans = answer(&server, wrong, "THIEF", 1_000).unwrap();
        // The proof doesn't match: the syncing device says so and sends nothing.
        assert_eq!(deliver(&server, offer, &desk, "DESK", DATA, 1_500).err().unwrap(), WRONG_CODE);
        assert!(server.files.lock().unwrap().keys().all(|k| !k.starts_with("join/")), "nothing uploaded");
        assert!(server.pairing(&ans.id).unwrap().unwrap().wrapped.is_none(), "nothing delivered");
        assert_eq!(arrived(&server, &ans, 2_000).err().unwrap(), NO_PAIRING);
        assert!(server.pairing(&ans.id).unwrap().unwrap().used_at.is_some());
        // No second try on the same pairing, with any code.
        assert_eq!(answer(&server, "123456", "THIEF", 3_000).err().unwrap(), NO_PAIRING);
    }

    #[test]
    fn an_answer_without_its_proof_gets_nothing() {
        let server = Fake::new("u1");
        let desk = syncing(&server);
        let offer = offer(&server, 0).unwrap();
        let id = offer.id.clone();
        // A bare handshake message, as a build without key confirmation would send.
        let (a, b) = ids(server.user_id());
        let (_, msg) = Spake2::<Ed25519Group>::start_b(&Password::new(offer.code.as_bytes()), &a, &b);
        server.answer_pairing(&id, &msg, "OLD", 1_000).unwrap();
        assert_eq!(deliver(&server, offer, &desk, "DESK", DATA, 1_500).err().unwrap(), WRONG_CODE);
        assert!(server.pairing(&id).unwrap().unwrap().wrapped.is_none());
    }

    #[test]
    fn turning_sync_on_survives_a_lost_reply_and_keeps_its_recovery_key() {
        // The vault was made, the reply was lost, and the recovery key with it.
        let server = Fake::new("u1");
        let fresh = new_vault("u1");
        *server.lose_create_reply.lock().unwrap() = true;
        // The vault landed but the reply didn't: still done, with this device's own key.
        create_vault_from(&server, &fresh).unwrap();
        // A retry with the kept keys goes on; the recovery key still opens the vault.
        create_vault_from(&server, &fresh).unwrap();
        let row = server.vault().unwrap().unwrap();
        let rec = vault::parse_recovery(&fresh.recovery_key).unwrap();
        assert_eq!(*vault::unwrap_with_recovery(&row.recovery_wrapped, &rec, "u1", 1).unwrap(), *fresh.stored.key);
    }

    #[test]
    fn a_recovery_copy_under_an_old_key_is_refused() {
        // A device that hadn't picked up the new key would upload a copy a removed device can read.
        let server = Fake::new("u1");
        let old = create_vault(&server).unwrap().0;
        server.vault.lock().unwrap().as_mut().unwrap().epoch = 2;
        let covers = Covers::default();
        assert_eq!(refresh_recovery(&server, &old, b"data", &covers, 1_000).err().unwrap(), STALE_KEY);
        assert!(server.vault().unwrap().unwrap().recovery_snapshot.is_none());
        assert!(server.files.lock().unwrap().is_empty(), "its chunks don't stay behind");
    }

    #[test]
    fn a_pairing_is_answered_once_and_expires() {
        let server = Fake::new("u1");
        syncing(&server);
        let offer = offer(&server, 0).unwrap();
        answer(&server, &offer.code, "LAPTOP", 1_000).unwrap();
        assert_eq!(answer(&server, &offer.code, "OTHER", 1_500).err().unwrap(), NO_PAIRING, "already answered");

        let late = super::offer(&server, 10_000).unwrap();
        assert_eq!(answer(&server, &late.code, "LAPTOP", 10_000 + PAIRING_MS).err().unwrap(), NO_PAIRING, "expired");
        assert_eq!(answer(&server, "12345", "LAPTOP", 0).err().unwrap(), "The code has 6 digits.");
        // A day later, old pairings and any snapshot nobody collected are swept when a new code
        // is made.
        server.put(&format!("join/{}/0", late.id), b"x").unwrap();
        server.put("recovery/r/0", b"x").unwrap();
        super::offer(&server, 10_000 + PAIRING_MS + JOIN_SNAPSHOT_MS + 1).unwrap();
        assert_eq!(server.pairings.lock().unwrap().len(), 1);
        assert_eq!(server.files.lock().unwrap().keys().collect::<Vec<_>>(), vec!["recovery/r/0"]);
    }

    #[test]
    fn another_accounts_pairing_never_matches() {
        // Row-level security keeps other accounts' rows out of reach. Even a leaked row is no
        // use: the handshake and the delivery are bound to the account.
        let mine = Fake::new("u1");
        let desk = syncing(&mine);
        let offer = offer(&mine, 0).unwrap();
        let theirs = Fake::new("u2");
        theirs.pairings.lock().unwrap().extend(mine.pairings.lock().unwrap().clone());
        let ans = answer(&theirs, &offer.code, "X", 1).unwrap();
        mine.pairings.lock().unwrap()[0] = theirs.pairings.lock().unwrap()[0].clone();
        // The handshake is bound to the account, so the proof fails and nothing is sent.
        assert_eq!(deliver(&mine, offer, &desk, "DESK", DATA, 1_500).err().unwrap(), WRONG_CODE);
        theirs.pairings.lock().unwrap()[0] = mine.pairings.lock().unwrap()[0].clone();
        assert_eq!(arrived(&theirs, &ans, 2).err().unwrap(), NO_PAIRING);
    }

    #[test]
    fn the_recovery_key_restores_from_the_recovery_copy() {
        let server = Fake::new("u1");
        let (desk, recovery) = create_vault(&server).unwrap();
        assert_eq!(create_vault(&server).err().unwrap(), ALREADY_SYNCS);
        // Another device's new key never claims this account's vault.
        assert_eq!(create_vault_from(&server, &new_vault("u1")).err().unwrap(), ALREADY_SYNCS);
        assert!(recovery_due(&server, 0).unwrap());
        assert_eq!(recover(&server, &recovery).err().unwrap(), NO_RECOVERY_COPY);

        refresh_recovery(&server, &desk, b"monday", &Covers::default(), 0).unwrap();
        assert!(!recovery_due(&server, RECOVERY_EVERY_MS - 1).unwrap());
        assert!(recovery_due(&server, RECOVERY_EVERY_MS).unwrap());
        refresh_recovery(&server, &desk, b"tuesday", &Covers::default(), RECOVERY_EVERY_MS).unwrap();
        assert_eq!(server.files.lock().unwrap().len(), 1, "the old recovery copy is replaced");

        let got = recover(&server, &recovery).unwrap();
        assert_eq!(*got.stored.key, *desk.key);
        assert_eq!(fetch(&server, &got).unwrap(), b"tuesday");
        joined(&server, &got);
        assert_eq!(server.files.lock().unwrap().len(), 1, "the recovery copy stays");
        assert_eq!(recover(&server, &vault::recovery_text(&vault::random_key())).err().unwrap(), "That recovery key doesn't match this account.");
    }
}

#[cfg(test)]
mod two_pcs {
    //! Two (or three) devices on one account, each with its own database, sharing one server: the
    //! edge cases and races the flow above invites, played out end to end.
    use super::fake::Fake;
    use super::*;
    use crate::{db, snapshot};
    use rusqlite::Connection;
    use std::path::PathBuf;

    const MIN: i64 = 60_000;
    const DAY: i64 = 24 * 60 * MIN;

    struct Pc {
        name: &'static str,
        conn: Connection,
        file: Option<PathBuf>,
    }

    impl Drop for Pc {
        fn drop(&mut self) {
            if let Some(f) = self.file.take() {
                drop(std::mem::replace(&mut self.conn, Connection::open_in_memory().unwrap()));
                let _ = std::fs::remove_file(f);
            }
        }
    }

    fn pc(name: &'static str, sql: &str) -> Pc {
        let mut conn = Connection::open_in_memory().unwrap();
        db::prepare(&mut conn).unwrap();
        conn.execute_batch(sql).unwrap();
        Pc { name, conn, file: None }
    }

    fn scratch(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("sanctum-two-pcs-{}-{tag}-{}.db", std::process::id(), new_id()))
    }

    fn stripped(p: &Pc) -> Vec<u8> {
        snapshot::make(&p.conn, &scratch(p.name), None).unwrap()
    }

    /// What "Replace this device's data" does to the joining device's database.
    fn join(p: &mut Pc, plain: &[u8]) {
        let kept = snapshot::kept_settings(&p.conn).unwrap();
        let path = scratch(p.name);
        std::fs::write(&path, plain).unwrap();
        crate::backup::check_backup(&path).unwrap();
        let joined = db::open(&path).unwrap();
        snapshot::finish_join(&joined, &kept).unwrap();
        drop(std::mem::replace(&mut p.conn, joined));
        if let Some(old) = p.file.replace(path) {
            let _ = std::fs::remove_file(old);
        }
    }

    fn setting(p: &Pc, key: &str) -> Option<String> {
        p.conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| r.get(0)).ok()
    }

    fn todos(p: &Pc) -> String {
        p.conn.query_row("SELECT group_concat(title) FROM todos", [], |r| r.get(0)).unwrap()
    }

    fn desk() -> Pc {
        pc(
            "DESK",
            "INSERT INTO todos (title, created_at, updated_at) VALUES ('Desk todo', 0, 0);
             INSERT INTO settings (key, value) VALUES ('theme', 'dusk'), ('emergency_used_at', '777'), ('emergency_used_uptime', '777:5');",
        )
    }

    fn laptop() -> Pc {
        pc(
            "LAPTOP",
            "INSERT INTO todos (title, created_at, updated_at) VALUES ('Laptop todo', 0, 0);
             INSERT INTO settings (key, value) VALUES ('theme', 'light'), ('emergency_used_at', '999'), ('emergency_used_uptime', '999:1'),
               ('partner_name', 'Alex');",
        )
    }

    fn copy(key: &Stored) -> Stored {
        Stored { user_id: key.user_id.clone(), epoch: key.epoch, key: key.key.clone() }
    }

    /// Pairs `to` from `from` and returns what arrived, not yet joined.
    fn pair(server: &Fake, from: &Pc, key: &Stored, to: &Pc, now: i64) -> Arrived {
        let o = offer(server, now).unwrap();
        let a = answer(server, &o.code, to.name, now + 1_000).unwrap();
        assert_eq!(answered(server, &o).unwrap(), Answered::By(to.name.into()));
        deliver(server, o, key, from.name, &stripped(from), now + 2_000).unwrap();
        arrived(server, &a, now + 3_000).unwrap().unwrap()
    }

    #[test]
    fn a_joining_pc_takes_the_data_and_the_unlock_time_and_can_pass_them_on() {
        let server = Fake::new("u1");
        let desk = desk();
        let mut laptop = laptop();
        let laptop_id = setting(&laptop, crate::sync::K_DEVICE);
        let key = create_vault(&server).unwrap().0;

        let got = pair(&server, &desk, &key, &laptop, 0);
        assert_eq!(got.from, "DESK");
        join(&mut laptop, &fetch(&server, &got).unwrap());
        joined(&server, &got);

        assert_eq!(todos(&laptop), "Desk todo", "nothing of the laptop's own survives");
        assert_eq!(setting(&laptop, "theme").as_deref(), Some("dusk"));
        assert_eq!(setting(&laptop, "emergency_used_at").as_deref(), Some("777"), "the unlock time of the PC that started the sync");
        assert_eq!(setting(&laptop, "emergency_used_uptime"), None, "its uptime means nothing on another PC");
        assert_eq!(setting(&laptop, "partner_name").as_deref(), Some("Alex"), "this PC's own setting");
        assert_eq!(setting(&laptop, crate::sync::K_DEVICE), laptop_id, "still itself");
        assert_ne!(setting(&laptop, crate::sync::K_DEVICE), setting(&desk, crate::sync::K_DEVICE));
        assert!(server.files.lock().unwrap().is_empty());

        // The laptop now holds the same key and can add a third device.
        let mut tablet = pc("TABLET", "");
        let next = pair(&server, &laptop, &got.stored, &tablet, 10 * MIN);
        assert_eq!((next.from.as_str(), *next.stored.key), ("LAPTOP", *key.key));
        join(&mut tablet, &fetch(&server, &next).unwrap());
        assert_eq!(todos(&tablet), "Desk todo");
        assert_eq!(setting(&tablet, "emergency_used_at").as_deref(), Some("777"));
    }

    #[test]
    fn a_newer_code_on_another_pc_retires_the_older_one() {
        // Both devices sync and both press Add a device. Two live codes would let the joining device's
        // answer land on the wrong pairing and fail as a wrong code.
        let server = Fake::new("u1");
        let (office, laptop) = (pc("OFFICE", ""), laptop());
        let key = create_vault(&server).unwrap().0;
        let old = offer(&server, 0).unwrap();
        let new = offer(&server, 1_000).unwrap();
        assert_eq!(answered(&server, &old).unwrap(), Answered::Gone, "the desk's screen says its code expired");
        assert_eq!(answered(&server, &new).unwrap(), Answered::Waiting);

        let a = answer(&server, &new.code, laptop.name, 2_000).unwrap();
        deliver(&server, new, &key, office.name, &stripped(&office), 3_000).unwrap();
        assert_eq!(arrived(&server, &a, 4_000).unwrap().unwrap().from, "OFFICE");
        // The desk's retired code finds nothing to answer.
        assert_eq!(answer(&server, &old.code, laptop.name, 5_000).err().unwrap(), NO_PAIRING);
    }

    #[test]
    fn cancelling_on_either_pc_ends_the_other_pcs_wait_at_once() {
        let server = Fake::new("u1");
        let laptop = laptop();
        create_vault(&server).unwrap();

        // The device that syncs closes the dialog after the code was typed.
        let o = offer(&server, 0).unwrap();
        let a = answer(&server, &o.code, laptop.name, 1_000).unwrap();
        withdraw(&server, &o.id, 1_500);
        assert_eq!(arrived(&server, &a, 2_000).err().unwrap(), NO_PAIRING, "not after 10 minutes");

        // The joining device cancels while waiting: the device that syncs has nothing to deliver to.
        let o = offer(&server, 10 * MIN).unwrap();
        let a = answer(&server, &o.code, laptop.name, 10 * MIN + 1_000).unwrap();
        withdraw(&server, &a.id, 10 * MIN + 1_500);
        assert_eq!(answered(&server, &o).unwrap(), Answered::Gone);
    }

    #[test]
    fn a_delivery_refused_after_its_upload_leaves_nothing_behind() {
        // The joining device cancels while the copy is uploading.
        let server = Fake::new("u1");
        let (desk, laptop) = (desk(), laptop());
        let key = create_vault(&server).unwrap().0;
        let o = offer(&server, 0).unwrap();
        let a = answer(&server, &o.code, laptop.name, 1_000).unwrap();
        let id = a.id.clone();
        *server.before_deliver.lock().unwrap() = Some(Box::new(move |s: &Fake| withdraw(s, &id, 1_500)));
        assert_eq!(deliver(&server, o, &key, desk.name, &stripped(&desk), 2_000).err().unwrap(), "locked");
        assert!(server.files.lock().unwrap().is_empty(), "the uploaded copy is deleted, not left for a day");
        assert_eq!(arrived(&server, &a, 3_000).err().unwrap(), NO_PAIRING);
    }

    #[test]
    fn clocks_that_disagree_still_pair_and_never_sweep_a_fresh_copy() {
        let server = Fake::new("u1");
        let (desk, laptop) = (desk(), laptop());
        let key = create_vault(&server).unwrap().0;
        let t = 1_000 * DAY;
        *server.clock.lock().unwrap() = Some(t);
        // The desk runs an hour slow and the laptop an hour fast.
        let (slow, fast) = (t - 60 * MIN, t + 60 * MIN);
        let o = offer(&server, slow).unwrap();
        let a = answer(&server, &o.code, laptop.name, fast).unwrap();
        assert!(arrived(&server, &a, fast + 10_000).unwrap().is_none(), "still waiting, not given up");
        deliver(&server, o, &key, desk.name, &stripped(&desk), slow + 20_000).unwrap();
        let got = arrived(&server, &a, fast + 30_000).unwrap().unwrap();

        // A third device with its clock two days ahead makes a code while the laptop sits on the
        // replace screen. The sweep goes by the server's clock, so the copy stays.
        offer(&server, t + 2 * DAY).unwrap();
        assert!(fetch(&server, &got).is_ok());

        // A day later by the server, an uncollected copy is swept, and joining says so without
        // touching this device.
        *server.clock.lock().unwrap() = Some(t + DAY + 10 * MIN);
        offer(&server, t).unwrap();
        assert_eq!(fetch(&server, &got).err().unwrap(), DOWNLOAD_FAILED);
    }

    #[test]
    fn two_pcs_refreshing_the_recovery_copy_at_once_leave_exactly_one() {
        let server = Fake::new("u1");
        let (key, recovery) = create_vault(&server).unwrap();
        refresh_recovery(&server, &key, b"monday", &Covers::default(), 0).unwrap();
        // The office's refresh lands between the desk's upload and its pointer move.
        let office_key = copy(&key);
        *server.before_recovery_set.lock().unwrap() = Some(Box::new(move |s: &Fake| {
            refresh_recovery(s, &office_key, b"office", &Covers::default(), DAY).unwrap();
        }));
        refresh_recovery(&server, &key, b"desk", &Covers::default(), DAY).unwrap();

        let files = server.files.lock().unwrap().keys().cloned().collect::<Vec<_>>();
        assert_eq!(files.len(), 1, "no orphaned copy: {files:?}");
        let got = recover(&server, &recovery).unwrap();
        assert_eq!(fetch(&server, &got).unwrap(), b"office", "the first to move the pointer wins");
        assert!(files[0].contains(&got.snapshot.id));
    }

    #[test]
    fn a_recovery_copy_replaced_mid_recovery_still_restores() {
        let server = Fake::new("u1");
        let (key, recovery) = create_vault(&server).unwrap();
        refresh_recovery(&server, &key, b"monday", &Covers::default(), 0).unwrap();
        let got = recover(&server, &recovery).unwrap();
        // The last device left refreshes before this one downloads; monday's copy is gone.
        refresh_recovery(&server, &key, b"tuesday", &Covers::default(), DAY).unwrap();
        assert_eq!(fetch(&server, &got).unwrap(), b"tuesday");
    }

    #[test]
    fn a_delivery_cant_be_moved_to_another_pairing_or_altered() {
        let server = Fake::new("u1");
        let (desk, laptop) = (desk(), laptop());
        let key = create_vault(&server).unwrap().0;
        let first = pair(&server, &desk, &key, &laptop, 0);
        let wrapped = server.pairings.lock().unwrap()[0].wrapped.clone().unwrap();
        joined(&server, &first);

        // Someone with the account's session copies an old delivery into a new pairing.
        let _o = offer(&server, 10 * MIN).unwrap();
        let a = answer(&server, &_o.code, laptop.name, 10 * MIN + 1_000).unwrap();
        server.deliver(&a.id, &wrapped).unwrap();
        assert_eq!(arrived(&server, &a, 10 * MIN + 2_000).err().unwrap(), NO_PAIRING);

        // Or flips a bit in a real one.
        let o = offer(&server, 20 * MIN).unwrap();
        let a = answer(&server, &o.code, laptop.name, 20 * MIN + 1_000).unwrap();
        deliver(&server, o, &key, desk.name, &stripped(&desk), 20 * MIN + 2_000).unwrap();
        {
            let mut ps = server.pairings.lock().unwrap();
            let w = ps.iter_mut().find(|p| p.id == a.id).unwrap().wrapped.as_mut().unwrap();
            let last = w.len() - 1;
            w[last] ^= 1;
        }
        assert_eq!(arrived(&server, &a, 20 * MIN + 3_000).err().unwrap(), NO_PAIRING);
    }

    #[test]
    fn a_second_confirm_after_joining_finds_nothing_to_download() {
        let server = Fake::new("u1");
        let (desk, mut laptop) = (desk(), laptop());
        let key = create_vault(&server).unwrap().0;
        let got = pair(&server, &desk, &key, &laptop, 0);
        join(&mut laptop, &fetch(&server, &got).unwrap());
        joined(&server, &got);
        assert_eq!(fetch(&server, &got).err().unwrap(), DOWNLOAD_FAILED);
        assert_eq!(todos(&laptop), "Desk todo");
    }
}
