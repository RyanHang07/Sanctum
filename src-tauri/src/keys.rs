//! Removing a device and moving the account to a new vault key (docs/decisions/2026-12-01-cross-device-sync.md
//! 3.3 and 3.5b). Each device publishes an X25519 public key, sealed under the vault key so the server
//! can't swap in its own. Removing a device makes the next epoch's key and wraps it:
//! - to each device that stays, bound to the old key, so only a device that held the old key and holds
//!   its own secret can open it, and the server can forge neither;
//! - to the recovery key's public key;
//! - and the old key under the new one ("back"), so the newest key reads anything older.
//!
//! The removed device holds only the old key, and the server ends its sign-in in the same call
//! (`sync_remove`). A device that hadn't published a key under the current epoch gets no wrap: it
//! joins again with a code (decided 2026-12-02).

use crate::vault::{self, Key, Stored};
use std::collections::HashMap;

/// The holder of the previous epoch's key, sealed under this epoch's.
pub const BACK: &str = "back";

pub const BEHIND: &str = "This device needs the newest sync key first. Try again in a minute.";
pub const SELF: &str = "This device can't remove itself. Remove it from another device.";
pub const GONE: &str = "That device isn't syncing with this account.";
pub const NO_OLDER_KEY: &str = "This change was sealed with a key this device can't find.";

/// A row of the account's device list, as key handling needs it.
#[derive(Clone, Debug, Default)]
pub struct DeviceKeyRow {
    pub id: String,
    pub name: String,
    pub public_key: Option<Vec<u8>>,
    pub key_epoch: Option<i64>,
    pub revoked: bool,
    /// The device's live note while it's sealed (live_seal.rs), and how long ago it was written
    /// by the server's clock.
    pub live: Option<Vec<u8>>,
    pub live_age_ms: Option<i64>,
}

#[derive(Clone, Debug, Default)]
pub struct VaultKeys {
    pub epoch: i64,
    /// The recovery key's public key, sealed under the current vault key. None on a vault made
    /// before key pairs existed: the first removal there makes a new recovery key.
    pub recovery_public: Option<Vec<u8>>,
}

/// The server, as key handling sees it. Rows are the signed-in user's only.
pub trait Keys {
    fn user_id(&self) -> &str;
    fn vault_keys(&self) -> Result<Option<VaultKeys>, String>;
    fn key_row(&self, epoch: i64, holder: &str) -> Result<Option<Vec<u8>>, String>;
    /// Every device row, removed ones included.
    fn device_rows(&self) -> Result<Vec<DeviceKeyRow>, String>;
    fn publish_key(&self, device: &str, sealed: &[u8], epoch: i64) -> Result<(), String>;
    /// Marks `target` removed, ends its sign-in, stores the wraps and moves the vault to
    /// `new_epoch`, all at once. Fails if another device moved the epoch first.
    fn remove(&self, target: &str, new_epoch: i64, recovery_wrapped: &[u8], recovery_public: &[u8], wraps: &[(String, Vec<u8>)]) -> Result<(), String>;
}

fn device_public_context(user_id: &str, device: &str, epoch: i64) -> Vec<u8> {
    format!("sanctum device public v1|{user_id}|{device}|{epoch}").into_bytes()
}

fn recovery_public_context(user_id: &str, epoch: i64) -> Vec<u8> {
    format!("sanctum recovery public v1|{user_id}|{epoch}").into_bytes()
}

fn epoch_key_context(user_id: &str, epoch: i64, device: &str) -> Vec<u8> {
    format!("sanctum epoch key v1|{user_id}|{epoch}|{device}").into_bytes()
}

fn back_context(user_id: &str, epoch: i64) -> Vec<u8> {
    format!("sanctum epoch back v1|{user_id}|{epoch}").into_bytes()
}

fn as_public(bytes: &[u8]) -> Option<[u8; 32]> {
    bytes.try_into().ok()
}

/// This device's public key as it goes on its device row.
pub fn sealed_public(stored: &Stored, device: &str, secret: &[u8; 32]) -> Vec<u8> {
    vault::seal(&stored.key, &device_public_context(&stored.user_id, device, stored.epoch), &vault::public_of(secret))
}

/// A device's public key, if it published one under the current key.
fn current_public(stored: &Stored, row: &DeviceKeyRow) -> Option<[u8; 32]> {
    if row.key_epoch != Some(stored.epoch) {
        return None;
    }
    let sealed = row.public_key.as_ref()?;
    vault::open(&stored.key, &device_public_context(&stored.user_id, &row.id, stored.epoch), sealed).ok().and_then(|p| as_public(&p))
}

pub fn sealed_recovery_public(key: &[u8; 32], user_id: &str, epoch: i64, public: &[u8; 32]) -> Vec<u8> {
    vault::seal(key, &recovery_public_context(user_id, epoch), public)
}

/// The recovery key's public half, for a new vault.
pub fn recovery_public_for(recovery: &[u8; 32]) -> [u8; 32] {
    vault::public_of(&vault::recovery_secret(recovery))
}

/// The previous epoch's key, sealed under the new one (the "back" row).
pub fn seal_back(new: &[u8; 32], user_id: &str, epoch: i64, old: &[u8; 32]) -> Vec<u8> {
    vault::seal(new, &back_context(user_id, epoch), old)
}

/// The key of an older `epoch`, walked back from this device's current one. `back(e)` is the server's
/// "back" row for epoch `e`.
pub fn key_at(stored: &Stored, epoch: i64, back: &dyn Fn(i64) -> Result<Option<Vec<u8>>, String>) -> Result<Key, String> {
    if epoch == stored.epoch {
        return Ok(stored.key.clone());
    }
    if epoch > stored.epoch || epoch < 1 {
        return Err(NO_OLDER_KEY.into());
    }
    let mut key = stored.key.clone();
    for e in (epoch + 1..=stored.epoch).rev() {
        let sealed = back(e)?.ok_or(NO_OLDER_KEY)?;
        let plain = zeroize::Zeroizing::new(vault::open(&key, &back_context(&stored.user_id, e), &sealed).map_err(|_| NO_OLDER_KEY.to_string())?);
        key = vault::to_key(&plain).ok_or(NO_OLDER_KEY)?;
    }
    Ok(key)
}

/// Older keys for one pass, each walked back once.
pub struct Keyring<'a> {
    stored: &'a Stored,
    back: &'a dyn Fn(i64) -> Result<Option<Vec<u8>>, String>,
    cache: HashMap<i64, Key>,
}

impl<'a> Keyring<'a> {
    pub fn new(stored: &'a Stored, back: &'a dyn Fn(i64) -> Result<Option<Vec<u8>>, String>) -> Self {
        Keyring { stored, back, cache: HashMap::new() }
    }

    /// `Ok(None)` when no key for `epoch` exists; `Err` when the server couldn't be asked, so the
    /// caller retries instead of skipping what that key opens.
    pub fn at(&mut self, epoch: i64) -> Result<Option<Key>, String> {
        if let Some(k) = self.cache.get(&epoch) {
            return Ok(Some(k.clone()));
        }
        match key_at(self.stored, epoch, self.back) {
            Ok(k) => {
                self.cache.insert(epoch, k.clone());
                Ok(Some(k))
            }
            Err(e) if e == NO_OLDER_KEY => Ok(None),
            Err(e) => Err(e),
        }
    }
}

/// Where this device stands against the account's key.
pub enum Standing {
    /// On the current key.
    Current,
    /// Another device removed one; here is the new key.
    Moved(Stored),
    /// This device was removed from sync.
    Removed,
    /// A device was removed before this one had published a key: it joins again with a code.
    CutOff,
}

pub struct Check {
    pub standing: Standing,
    /// This device's public key isn't on its row under the current key yet.
    pub publish: bool,
    /// This device has no device row at all: adding it failed when sync was turned on or joined.
    pub missing: bool,
    /// The device list as read, for the other devices' live seals (live_seal.rs).
    pub rows: Vec<DeviceKeyRow>,
}

/// Checked on every full pass: picks up a newer key, and notices removal.
pub fn check(keys: &dyn Keys, stored: &Stored, device: &str, secret: &[u8; 32]) -> Result<Check, String> {
    let v = keys.vault_keys()?.ok_or(crate::pairing::NO_VAULT)?;
    let rows = keys.device_rows()?;
    let this = rows.iter().find(|r| r.id == device);
    if this.is_some_and(|r| r.revoked) {
        return Ok(Check { standing: Standing::Removed, publish: false, missing: false, rows });
    }
    let mut now = stored.clone();
    let mut standing = Standing::Current;
    if v.epoch > stored.epoch {
        for e in stored.epoch + 1..=v.epoch {
            let Some(w) = keys.key_row(e, device)? else { return Ok(Check { standing: Standing::CutOff, publish: false, missing: this.is_none(), rows }) };
            // A wrap this device can't open (its secret was lost) is the same as none.
            let Ok(plain) = vault::unwrap_from(secret, Some(&now.key), &epoch_key_context(&stored.user_id, e, device), &w) else {
                return Ok(Check { standing: Standing::CutOff, publish: false, missing: false, rows });
            };
            now = Stored { user_id: stored.user_id.clone(), epoch: e, key: vault::to_key(&plain).ok_or(vault::BROKEN)? };
        }
        standing = Standing::Moved(now.clone());
    }
    let publish = this.map_or(true, |r| current_public(&now, r) != Some(vault::public_of(secret)));
    let missing = this.is_none();
    Ok(Check { standing, publish, missing, rows })
}

/// True when removing any other device now would leave this one without the new key.
pub fn lacks_key(stored: &Stored, row: &DeviceKeyRow) -> bool {
    current_public(stored, row).is_none()
}

/// The devices a removal of `target` would leave without the new key: they haven't published one
/// under the current key. This device and the removed one aren't listed.
pub fn cut_off_by(rows: &[DeviceKeyRow], stored: &Stored, this: &str, target: &str) -> Vec<String> {
    rows.iter().filter(|r| !r.revoked && r.id != this && r.id != target && current_public(stored, r).is_none()).map(|r| r.name.clone()).collect()
}

pub struct Rotated {
    pub stored: Stored,
    /// A vault made before key pairs had no recovery public key: the removal made a new
    /// recovery key, shown once like the first.
    pub recovery_key: Option<String>,
    pub cut_off: Vec<String>,
}

/// Removes `target` and moves the account to the next key.
pub fn rotate(keys: &dyn Keys, stored: &Stored, this: &str, secret: &[u8; 32], target: &str) -> Result<Rotated, String> {
    if target == this {
        return Err(SELF.into());
    }
    let v = keys.vault_keys()?.ok_or(crate::pairing::NO_VAULT)?;
    if v.epoch != stored.epoch {
        return Err(BEHIND.into());
    }
    let rows = keys.device_rows()?;
    if !rows.iter().any(|r| r.id == target && !r.revoked) {
        return Err(GONE.into());
    }
    let user = &stored.user_id;
    let epoch = stored.epoch + 1;
    let new = vault::random_key();
    let mut wraps = vec![(BACK.to_string(), seal_back(&new, user, epoch, &stored.key))];
    wraps.push((this.to_string(), vault::wrap_to(&vault::public_of(secret), Some(&stored.key), &epoch_key_context(user, epoch, this), new.as_ref())?));
    let cut_off = cut_off_by(&rows, stored, this, target);
    for r in rows.iter().filter(|r| !r.revoked && r.id != this && r.id != target) {
        if let Some(public) = current_public(stored, r) {
            wraps.push((r.id.clone(), vault::wrap_to(&public, Some(&stored.key), &epoch_key_context(user, epoch, &r.id), new.as_ref())?));
        }
    }
    let known = v.recovery_public.as_ref().and_then(|s| vault::open(&stored.key, &recovery_public_context(user, stored.epoch), s).ok()).and_then(|p| as_public(&p));
    let (recovery_public, recovery_key) = match known {
        Some(p) => (p, None),
        None => {
            let r = vault::random_key();
            (recovery_public_for(&r), Some(vault::recovery_text(&r)))
        }
    };
    let recovery_wrapped = vault::wrap_for_recovery_public(&new, &recovery_public, user, epoch)?;
    let sealed_public = sealed_recovery_public(&new, user, epoch, &recovery_public);
    keys.remove(target, epoch, &recovery_wrapped, &sealed_public, &wraps)?;
    // A device that joined between the read above and the removal got no new key either (review
    // C5): read again and name it too. If that read fails, the names from before stand.
    let cut_off = match keys.device_rows() {
        Ok(after) => after
            .iter()
            .filter(|r| !r.revoked && r.id != this && r.id != target && !wraps.iter().any(|(h, _)| *h == r.id))
            .map(|r| r.name.clone())
            .collect(),
        Err(_) => cut_off,
    };
    Ok(Rotated { stored: Stored { user_id: user.clone(), epoch, key: new }, recovery_key, cut_off })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// The server in memory, with sync_remove's rules.
    #[derive(Default)]
    struct Server {
        user: String,
        vault: Mutex<VaultKeys>,
        keys: Mutex<HashMap<(i64, String), Vec<u8>>>,
        rows: Mutex<Vec<DeviceKeyRow>>,
        /// A device whose join lands just before the next removal does.
        joins_first: Mutex<Option<DeviceKeyRow>>,
    }

    impl Keys for Server {
        fn user_id(&self) -> &str {
            &self.user
        }
        fn vault_keys(&self) -> Result<Option<VaultKeys>, String> {
            Ok(Some(self.vault.lock().unwrap().clone()))
        }
        fn key_row(&self, epoch: i64, holder: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.keys.lock().unwrap().get(&(epoch, holder.to_string())).cloned())
        }
        fn device_rows(&self) -> Result<Vec<DeviceKeyRow>, String> {
            Ok(self.rows.lock().unwrap().clone())
        }
        fn publish_key(&self, device: &str, sealed: &[u8], epoch: i64) -> Result<(), String> {
            let mut rows = self.rows.lock().unwrap();
            let r = rows.iter_mut().find(|r| r.id == device).ok_or("no row")?;
            r.public_key = Some(sealed.to_vec());
            r.key_epoch = Some(epoch);
            Ok(())
        }
        fn remove(&self, target: &str, new_epoch: i64, _rw: &[u8], rp: &[u8], wraps: &[(String, Vec<u8>)]) -> Result<(), String> {
            if let Some(row) = self.joins_first.lock().unwrap().take() {
                self.rows.lock().unwrap().push(row);
            }
            let mut v = self.vault.lock().unwrap();
            if new_epoch != v.epoch + 1 {
                return Err("Another device changed the sync key first. Try again.".into());
            }
            if wraps.iter().any(|(h, _)| h == target) {
                return Err("The removed device can't get the new key.".into());
            }
            self.rows.lock().unwrap().iter_mut().filter(|r| r.id == target).for_each(|r| r.revoked = true);
            let mut keys = self.keys.lock().unwrap();
            for (h, w) in wraps {
                keys.insert((new_epoch, h.clone()), w.clone());
            }
            v.epoch = new_epoch;
            v.recovery_public = Some(rp.to_vec());
            Ok(())
        }
    }

    struct Pc {
        id: String,
        secret: Key,
        stored: Stored,
    }

    fn account(names: &[&str]) -> (Server, Vec<Pc>, Key) {
        let recovery = vault::random_key();
        let key = vault::random_key();
        let stored = Stored { user_id: "u1".into(), epoch: 1, key: key.clone() };
        let server = Server { user: "u1".into(), ..Default::default() };
        *server.vault.lock().unwrap() = VaultKeys { epoch: 1, recovery_public: Some(sealed_recovery_public(&key, "u1", 1, &recovery_public_for(&recovery))) };
        let pcs: Vec<Pc> = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let id = format!("{:032x}", i + 1);
                server.rows.lock().unwrap().push(DeviceKeyRow { id: id.clone(), name: n.to_string(), ..Default::default() });
                Pc { id, secret: vault::random_key(), stored: stored.clone() }
            })
            .collect();
        (server, pcs, recovery)
    }

    fn publish(server: &Server, pc: &Pc) {
        server.publish_key(&pc.id, &sealed_public(&pc.stored, &pc.id, &pc.secret), pc.stored.epoch).unwrap();
    }

    #[test]
    fn removing_a_pc_hands_the_new_key_to_those_that_stay_and_not_to_it() {
        let (server, mut pcs, recovery) = account(&["Desk", "Laptop", "Old PC"]);
        for pc in &pcs {
            publish(&server, pc);
        }
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[2].id).unwrap();
        assert_eq!((r.stored.epoch, r.recovery_key.is_none(), r.cut_off.len()), (2, true, 0));
        pcs[0].stored = r.stored.clone();

        // The laptop picks the key up on its next pass, and republishes under it.
        let c = check(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret).unwrap();
        let Standing::Moved(got) = c.standing else { panic!("moved") };
        assert_eq!((got.epoch, *got.key), (2, *r.stored.key));
        assert!(c.publish);
        // The removed device is told so, and nothing on the server opens for it.
        assert!(matches!(check(&server, &pcs[2].stored, &pcs[2].id, &pcs[2].secret).unwrap().standing, Standing::Removed));
        let w = server.key_row(2, &pcs[1].id).unwrap().unwrap();
        assert!(vault::unwrap_from(&pcs[2].secret, Some(&pcs[2].stored.key), &epoch_key_context("u1", 2, &pcs[1].id), &w).is_err());
        assert!(server.key_row(2, &pcs[2].id).unwrap().is_none());
        // The recovery key opens the new epoch.
        let v = server.vault_keys().unwrap().unwrap();
        let p = vault::open(&r.stored.key, &recovery_public_context("u1", 2), v.recovery_public.as_ref().unwrap()).unwrap();
        assert_eq!(p, recovery_public_for(&recovery));
        // The newest key still reads the old one.
        let back = |e: i64| server.key_row(e, BACK);
        assert_eq!(*key_at(&r.stored, 1, &back).unwrap(), *pcs[1].stored.key);
    }

    #[test]
    fn a_pc_with_no_published_key_is_cut_off_and_told_so() {
        let (server, pcs, _) = account(&["Desk", "Laptop", "Old PC"]);
        publish(&server, &pcs[0]);
        let rows = server.device_rows().unwrap();
        assert_eq!(cut_off_by(&rows, &pcs[0].stored, &pcs[0].id, &pcs[2].id), vec!["Laptop".to_string()]);
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[2].id).unwrap();
        assert_eq!(r.cut_off, vec!["Laptop".to_string()]);
        assert!(matches!(check(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret).unwrap().standing, Standing::CutOff));
    }

    #[test]
    fn a_device_that_joins_during_a_removal_is_named_as_cut_off() {
        // Its row lands after the removal read the list, so the new key skips it.
        let (server, pcs, _) = account(&["Desk", "Laptop", "Old PC"]);
        for pc in &pcs {
            publish(&server, pc);
        }
        let tablet = Pc { id: format!("{:032x}", 9), secret: vault::random_key(), stored: pcs[0].stored.clone() };
        *server.joins_first.lock().unwrap() = Some(DeviceKeyRow { id: tablet.id.clone(), name: "Tablet".into(), ..Default::default() });
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[2].id).unwrap();
        assert_eq!(r.cut_off, vec!["Tablet".to_string()], "the laptop got the key; the tablet didn't and is named");
        assert!(matches!(check(&server, &tablet.stored, &tablet.id, &tablet.secret).unwrap().standing, Standing::CutOff));
        assert!(matches!(check(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret).unwrap().standing, Standing::Moved(_)));
    }

    #[test]
    fn a_pc_whose_device_row_never_landed_is_told_to_add_it() {
        // Turning sync on could fail after the vault but before the row.
        let (server, pcs, _) = account(&["Desk"]);
        server.rows.lock().unwrap().clear();
        let c = check(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret).unwrap();
        assert!(c.missing && c.publish && matches!(c.standing, Standing::Current));
        server.rows.lock().unwrap().push(DeviceKeyRow { id: pcs[0].id.clone(), name: "Desk".into(), ..Default::default() });
        publish(&server, &pcs[0]);
        let c = check(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret).unwrap();
        assert!(!c.missing && !c.publish);
    }

    #[test]
    fn a_key_the_server_swapped_in_isnt_used() {
        let (server, pcs, _) = account(&["Desk", "Laptop"]);
        publish(&server, &pcs[0]);
        // The server can't seal a public key under the vault key, so its own is ignored.
        let fake = vault::random_key();
        server.publish_key(&pcs[1].id, &vault::seal(&vault::random_key(), b"x", &vault::public_of(&fake)), 1).unwrap();
        let rows = server.device_rows().unwrap();
        assert_eq!(cut_off_by(&rows, &pcs[0].stored, &pcs[0].id, "none"), vec!["Laptop".to_string()]);
        // Nor can it hand a device a key of its own making: the wrap must be bound to the old key.
        let forged = vault::wrap_to(&vault::public_of(&pcs[1].secret), None, &epoch_key_context("u1", 2, &pcs[1].id), vault::random_key().as_ref()).unwrap();
        server.keys.lock().unwrap().insert((2, pcs[1].id.clone()), forged);
        server.vault.lock().unwrap().epoch = 2;
        assert!(matches!(check(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret).unwrap().standing, Standing::CutOff));
    }

    #[test]
    fn a_removal_needs_the_current_key_and_another_pc() {
        let (server, pcs, _) = account(&["Desk", "Laptop", "Tablet"]);
        for pc in &pcs {
            publish(&server, pc);
        }
        assert_eq!(rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[0].id).err().unwrap(), SELF);
        assert_eq!(rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, "nobody").err().unwrap(), GONE);
        // Two devices removing at once: the second is behind and must pick up the key first.
        rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[2].id).unwrap();
        assert_eq!(rotate(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret, &pcs[0].id).err().unwrap(), BEHIND);
    }

    #[test]
    fn a_pc_away_for_two_removals_walks_forward_through_both() {
        let (server, mut pcs, _) = account(&["Desk", "Laptop", "A", "B"]);
        for pc in &pcs {
            publish(&server, pc);
        }
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[2].id).unwrap();
        pcs[0].stored = r.stored;
        publish(&server, &pcs[0]);
        // The laptop is away, so its key is still epoch 1's: the second removal can't reach it.
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[3].id).unwrap();
        assert_eq!(r.cut_off, vec!["Laptop".to_string()]);
        assert!(matches!(check(&server, &pcs[1].stored, &pcs[1].id, &pcs[1].secret).unwrap().standing, Standing::CutOff));
        // The newest key reads back through both.
        let back = |e: i64| server.key_row(e, BACK);
        assert_eq!(*key_at(&r.stored, 1, &back).unwrap(), *pcs[1].stored.key);
    }

    #[test]
    fn a_vault_without_a_recovery_public_key_gets_a_new_recovery_key() {
        let (server, pcs, _) = account(&["Desk", "Laptop"]);
        server.vault.lock().unwrap().recovery_public = None;
        publish(&server, &pcs[0]);
        publish(&server, &pcs[1]);
        let r = rotate(&server, &pcs[0].stored, &pcs[0].id, &pcs[0].secret, &pcs[1].id).unwrap();
        let text = r.recovery_key.expect("a new recovery key");
        let recovery = vault::parse_recovery(&text).unwrap();
        let v = server.vault_keys().unwrap().unwrap();
        let p = vault::open(&r.stored.key, &recovery_public_context("u1", 2), v.recovery_public.as_ref().unwrap()).unwrap();
        assert_eq!(p, recovery_public_for(&recovery));
    }
}
