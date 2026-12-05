//! The sync vault (docs/decisions/2026-12-01-cross-device-sync.md): one random key per
//! account that encrypts everything sync puts on the server, so Supabase only ever holds
//! ciphertext. The key lives in Windows Credential Manager on each device that syncs, and a copy
//! wrapped by the recovery key sits on the server for the day no device is left.

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use hkdf::Hkdf;
use rand::RngCore;
use sha2::Sha256;
use zeroize::Zeroizing;

/// Dev builds keep their own entry, like their own database and sign-in.
const TARGET: &str = if cfg!(debug_assertions) { "Sanctum/vault-dev" } else { "Sanctum/vault" };
/// The first byte of every sealed box, so the format can change later.
const VERSION: u8 = 1;
const NONCE: usize = 24;
/// Crockford's base32: no I, L, O or U, so a key read aloud or retyped has nothing to confuse.
const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

pub const BROKEN: &str = "This data couldn't be decrypted. It may be damaged, or from another account.";

/// 32 random bytes, wiped from memory when dropped.
pub type Key = Zeroizing<[u8; 32]>;

pub fn random_key() -> Key {
    let mut k = Zeroizing::new([0u8; 32]);
    rand::rng().fill_bytes(k.as_mut());
    k
}

/// Encrypts `plain` under `key`. `context` is bound to the box without being stored in it
/// (which account, which file, which chunk), so a box moved anywhere else fails to open.
pub fn seal(key: &[u8; 32], context: &[u8], plain: &[u8]) -> Vec<u8> {
    let mut nonce = [0u8; NONCE];
    rand::rng().fill_bytes(&mut nonce);
    let cipher = XChaCha20Poly1305::new(key.into());
    let body = cipher.encrypt(XNonce::from_slice(&nonce), Payload { msg: plain, aad: context }).expect("encrypting in memory can't fail");
    let mut out = Vec::with_capacity(1 + NONCE + body.len());
    out.push(VERSION);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&body);
    out
}

pub fn open(key: &[u8; 32], context: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 1 + NONCE + 16 || sealed[0] != VERSION {
        return Err(BROKEN.into());
    }
    let (nonce, body) = sealed[1..].split_at(NONCE);
    XChaCha20Poly1305::new(key.into()).decrypt(XNonce::from_slice(nonce), Payload { msg: body, aad: context }).map_err(|_| BROKEN.to_string())
}

/// A key for one purpose, taken from another (a SPAKE2 secret, the recovery key).
pub fn derive(secret: &[u8], purpose: &str) -> Key {
    let mut k = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(None, secret).expand(purpose.as_bytes(), k.as_mut()).expect("32 bytes is a valid length");
    k
}

// --- The recovery key ---

/// 32 random bytes written as 52 characters in groups of four: 1234-ABCD-…
pub fn recovery_text(key: &[u8; 32]) -> String {
    let mut bits: u32 = 0;
    let mut n = 0;
    let mut chars = Vec::with_capacity(52);
    for b in key.iter() {
        bits = (bits << 8) | u32::from(*b);
        n += 8;
        while n >= 5 {
            n -= 5;
            chars.push(ALPHABET[((bits >> n) & 31) as usize]);
        }
    }
    if n > 0 {
        chars.push(ALPHABET[((bits << (5 - n)) & 31) as usize]);
    }
    chars.chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect::<Vec<_>>().join("-")
}

/// Reads a recovery key back, forgiving case, spaces, dashes and the look-alikes Crockford
/// allows (O for 0, I and L for 1).
pub fn parse_recovery(text: &str) -> Result<Key, String> {
    let bad = || "That isn't a recovery key. It has 52 letters and numbers.".to_string();
    let mut bits: u32 = 0;
    let mut n = 0;
    let mut out = Zeroizing::new([0u8; 32]);
    let mut i = 0;
    let mut count = 0;
    for c in text.chars().filter(|c| !c.is_whitespace() && *c != '-') {
        let c = match c.to_ascii_uppercase() {
            'O' => '0',
            'I' | 'L' => '1',
            c => c,
        };
        let v = ALPHABET.iter().position(|a| *a as char == c).ok_or_else(bad)? as u32;
        count += 1;
        bits = (bits << 5) | v;
        n += 5;
        if n >= 8 {
            n -= 8;
            if i == 32 {
                return Err(bad());
            }
            out[i] = (bits >> n) as u8;
            i += 1;
        }
    }
    // 52 characters carry 260 bits; the last 4 are padding and must be zero.
    if count != 52 || i != 32 || bits & ((1 << n) - 1) != 0 {
        return Err(bad());
    }
    Ok(out)
}

const RECOVERY_WRAP: &str = "sanctum recovery wrap v1";

/// The vault key, wrapped by the recovery key, for the server's `vault` row. The recovery key is
/// already 256 random bits, so no password stretching is needed.
/// The wrap is bound to its account and its key epoch, so an old wrap can't be put back beside a
/// newer epoch once phase 3 rotates keys (security review 2026-12-01).
fn wrap_context(user_id: &str, epoch: i64) -> Vec<u8> {
    format!("sanctum recovery wrap v2|{user_id}|{epoch}").into_bytes()
}

pub fn wrap_for_recovery(vault: &[u8; 32], recovery: &[u8; 32], user_id: &str, epoch: i64) -> Vec<u8> {
    seal(&derive(recovery, RECOVERY_WRAP), &wrap_context(user_id, epoch), vault)
}

pub fn unwrap_with_recovery(wrapped: &[u8], recovery: &[u8; 32], user_id: &str, epoch: i64) -> Result<Key, String> {
    let plain = Zeroizing::new(open(&derive(recovery, RECOVERY_WRAP), &wrap_context(user_id, epoch), wrapped).map_err(|_| "That recovery key doesn't match this account.".to_string())?);
    to_key(&plain).ok_or_else(|| BROKEN.to_string())
}

pub fn to_key(bytes: &[u8]) -> Option<Key> {
    let arr: [u8; 32] = bytes.try_into().ok()?;
    Some(Zeroizing::new(arr))
}

// --- This device's copy ---

/// What Credential Manager holds: the account it belongs to, the key's epoch (raised when a device
/// is removed, phase 3), and the key.
#[derive(Clone)]
pub struct Stored {
    pub user_id: String,
    pub epoch: i64,
    pub key: Key,
}

fn encode(s: &Stored) -> Zeroizing<String> {
    Zeroizing::new(format!("{}:{}:{}", s.user_id, s.epoch, hex(s.key.as_ref())))
}

fn decode(s: &str) -> Option<Stored> {
    let mut parts = s.splitn(3, ':');
    let user_id = parts.next()?.to_string();
    let epoch = parts.next()?.parse().ok()?;
    let raw = Zeroizing::new(unhex(parts.next()?)?);
    Some(Stored { user_id, epoch, key: to_key(&raw)? })
}

pub fn save(s: &Stored) -> Result<(), String> {
    crate::gcal::secret::save_to(TARGET, &encode(s))
}

/// This device's vault key, if it syncs for `user_id`. A key left from another account is ignored.
pub fn load(user_id: &str) -> Option<Stored> {
    let raw = Zeroizing::new(crate::gcal::secret::load_from(TARGET)?);
    decode(&raw).filter(|s| s.user_id == user_id)
}

/// The account this device's vault key belongs to, whichever is signed in now.
pub fn owner() -> Option<String> {
    let raw = Zeroizing::new(crate::gcal::secret::load_from(TARGET)?);
    decode(&raw).map(|s| s.user_id)
}

pub fn forget() {
    crate::gcal::secret::clear_at(TARGET);
}

/// A new vault key and its recovery key, kept here from before the account's vault is created
/// until turning sync on finishes, so a failure partway never loses either.
pub struct Pending {
    pub stored: Stored,
    pub recovery_key: String,
}

const PENDING_TARGET: &str = if cfg!(debug_assertions) { "Sanctum/vault-pending-dev" } else { "Sanctum/vault-pending" };

pub fn save_pending(p: &Pending) -> Result<(), String> {
    let raw = Zeroizing::new(format!("{}\n{}", encode(&p.stored).as_str(), p.recovery_key));
    crate::gcal::secret::save_to(PENDING_TARGET, &raw)
}

pub fn load_pending(user_id: &str) -> Option<Pending> {
    let raw = Zeroizing::new(crate::gcal::secret::load_from(PENDING_TARGET)?);
    let (stored, recovery_key) = raw.split_once('\n')?;
    decode(stored).filter(|s| s.user_id == user_id).map(|stored| Pending { stored, recovery_key: recovery_key.to_string() })
}

pub fn forget_pending() {
    crate::gcal::secret::clear_at(PENDING_TARGET);
}

// --- Key pairs ---
//
// Removing a device moves the account to a new vault key. Each device that stays gets the new key wrapped
// to its own X25519 public key; the recovery key has a public key too (derived from it), so any
// device can wrap to it without knowing it.

const DEVICE_TARGET: &str = if cfg!(debug_assertions) { "Sanctum/device-key-dev" } else { "Sanctum/device-key" };
const RECOVERY_X: &str = "sanctum recovery x25519 v1";
const WRAP: &str = "sanctum key wrap v1";

/// The public half of an X25519 secret.
pub fn public_of(secret: &[u8; 32]) -> [u8; 32] {
    curve25519_dalek::MontgomeryPoint::mul_base_clamped(*secret).to_bytes()
}

/// The shared secret, or None for a public key that gives the all-zero point (a malformed key
/// that would make the wrap guessable).
fn agree(secret: &[u8; 32], public: &[u8; 32]) -> Option<Key> {
    let shared = curve25519_dalek::MontgomeryPoint(*public).mul_clamped(*secret).to_bytes();
    (shared != [0u8; 32]).then(|| Zeroizing::new(shared))
}

fn wrap_key(shared: &[u8; 32], eph: &[u8; 32], to: &[u8; 32], bind: Option<&[u8; 32]>) -> Key {
    let mut ikm = Zeroizing::new(Vec::with_capacity(128));
    ikm.extend_from_slice(shared);
    ikm.extend_from_slice(eph);
    ikm.extend_from_slice(to);
    if let Some(b) = bind {
        ikm.extend_from_slice(b);
    }
    derive(&ikm, WRAP)
}

/// Seals `plain` so only the holder of `to`'s secret can open it. With `bind`, the opener must
/// also hold that key (the vault key being replaced): the server, which holds neither, can't make
/// a wrap a device would accept.
pub fn wrap_to(to: &[u8; 32], bind: Option<&[u8; 32]>, context: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    let eph = random_key();
    let eph_pub = public_of(&eph);
    let shared = agree(&eph, to).ok_or("That device's key is damaged.")?;
    let mut out = eph_pub.to_vec();
    out.extend(seal(&wrap_key(&shared, &eph_pub, to, bind), context, plain));
    Ok(out)
}

pub fn unwrap_from(secret: &[u8; 32], bind: Option<&[u8; 32]>, context: &[u8], wrapped: &[u8]) -> Result<Zeroizing<Vec<u8>>, String> {
    if wrapped.len() < 32 {
        return Err(BROKEN.into());
    }
    let (eph, body) = wrapped.split_at(32);
    let eph: [u8; 32] = eph.try_into().map_err(|_| BROKEN.to_string())?;
    let shared = agree(secret, &eph).ok_or(BROKEN)?;
    open(&wrap_key(&shared, &eph, &public_of(secret), bind), context, body).map(Zeroizing::new)
}

/// The recovery key's X25519 secret.
pub fn recovery_secret(recovery: &[u8; 32]) -> Key {
    derive(recovery, RECOVERY_X)
}

fn recovery_v3_context(user_id: &str, epoch: i64) -> Vec<u8> {
    format!("sanctum recovery wrap v3|{user_id}|{epoch}").into_bytes()
}

/// After a removal, the new key is wrapped to the recovery key's public key (epoch 2 on).
pub fn wrap_for_recovery_public(vault: &[u8; 32], recovery_public: &[u8; 32], user_id: &str, epoch: i64) -> Result<Vec<u8>, String> {
    wrap_to(recovery_public, None, &recovery_v3_context(user_id, epoch), vault)
}

/// The vault key from the server's recovery wrap: epoch 1 is wrapped directly by the recovery
/// key; later epochs to its public key.
pub fn unwrap_recovery_any(wrapped: &[u8], recovery: &[u8; 32], user_id: &str, epoch: i64) -> Result<Key, String> {
    if epoch <= 1 {
        return unwrap_with_recovery(wrapped, recovery, user_id, epoch);
    }
    let plain = unwrap_from(&recovery_secret(recovery), None, &recovery_v3_context(user_id, epoch), wrapped).map_err(|_| "That recovery key doesn't match this account.".to_string())?;
    to_key(&plain).ok_or_else(|| BROKEN.to_string())
}

/// This device's X25519 secret, made the first time it's needed. Kept in Credential Manager beside
/// the vault key, and kept when the vault key is forgotten (a removed device that joins again).
pub fn device_secret() -> Result<Key, String> {
    // Only "there is none" makes a new one. A read that failed, or a damaged entry, is an error:
    // a new key pair here would leave this device out of the next removal (review 2026-12-02).
    if let Some(raw) = crate::gcal::secret::read(DEVICE_TARGET)? {
        let raw = Zeroizing::new(raw);
        return unhex(&raw).and_then(|b| to_key(&b)).ok_or_else(|| "This device's key is damaged.".to_string());
    }
    let k = random_key();
    crate::gcal::secret::save_to(DEVICE_TARGET, &Zeroizing::new(hex(k.as_ref())))?;
    Ok(k)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sealed_box_opens_only_unchanged_with_its_key_and_context() {
        let key = random_key();
        let boxed = seal(&key, b"user-1|snap|0", b"hello");
        assert_eq!(open(&key, b"user-1|snap|0", &boxed).unwrap(), b"hello");
        assert!(open(&key, b"user-2|snap|0", &boxed).is_err(), "another account");
        assert!(open(&key, b"user-1|snap|1", &boxed).is_err(), "another chunk");
        assert!(open(&random_key(), b"user-1|snap|0", &boxed).is_err(), "another key");
        for i in 0..boxed.len() {
            let mut bad = boxed.clone();
            bad[i] ^= 1;
            assert!(open(&key, b"user-1|snap|0", &bad).is_err(), "byte {i} changed");
        }
        assert!(open(&key, b"user-1|snap|0", &boxed[..boxed.len() - 1]).is_err());
        assert!(open(&key, b"", &[]).is_err());
        assert_ne!(seal(&key, b"c", b"same"), seal(&key, b"c", b"same"), "a fresh nonce each time");
    }

    #[test]
    fn the_recovery_key_reads_back_however_it_was_typed() {
        for _ in 0..50 {
            let k = random_key();
            let text = recovery_text(&k);
            assert_eq!(text.len(), 52 + 12, "13 groups of four");
            assert!(text.split('-').all(|g| g.len() == 4));
            assert_eq!(*parse_recovery(&text).unwrap(), *k);
            let messy = text.to_lowercase().replace('-', " ").replace('0', "o").replace('1', "l");
            assert_eq!(*parse_recovery(&messy).unwrap(), *k);
        }
        let k = random_key();
        let text = recovery_text(&k);
        assert!(parse_recovery(&text[..text.len() - 1]).is_err(), "too short");
        assert!(parse_recovery(&format!("{text}0")).is_err(), "too long");
        assert!(parse_recovery(&text.replacen(|c: char| c.is_ascii_alphanumeric(), "U", 1)).is_err(), "U isn't in the alphabet");
        // The last character carries 4 padding bits, which must be zero.
        let mut last = text.clone();
        let tail = last.pop().unwrap();
        let v = ALPHABET.iter().position(|a| *a as char == tail).unwrap();
        last.push(ALPHABET[v | 1] as char);
        if v & 1 == 0 {
            assert!(parse_recovery(&last).is_err());
        }
    }

    #[test]
    fn the_recovery_key_unwraps_the_vault_for_its_account_only() {
        let (vault, recovery) = (random_key(), random_key());
        let wrapped = wrap_for_recovery(&vault, &recovery, "u1", 1);
        assert_eq!(*unwrap_with_recovery(&wrapped, &recovery, "u1", 1).unwrap(), *vault);
        assert_eq!(unwrap_with_recovery(&wrapped, &random_key(), "u1", 1).err().unwrap(), "That recovery key doesn't match this account.");
        assert!(unwrap_with_recovery(&wrapped, &recovery, "u2", 1).is_err());
        assert!(unwrap_with_recovery(&wrapped, &recovery, "u1", 2).is_err(), "bound to its epoch");
    }

    #[test]
    fn a_wrap_opens_only_with_its_secret_and_bound_key() {
        let (secret, bind, other) = (random_key(), random_key(), random_key());
        let to = public_of(&secret);
        let w = wrap_to(&to, Some(&bind), b"ctx", b"new key").unwrap();
        assert_eq!(&**unwrap_from(&secret, Some(&bind), b"ctx", &w).unwrap(), b"new key");
        assert!(unwrap_from(&other, Some(&bind), b"ctx", &w).is_err(), "another PC");
        assert!(unwrap_from(&secret, Some(&other), b"ctx", &w).is_err(), "without the old key");
        assert!(unwrap_from(&secret, None, b"ctx", &w).is_err());
        assert!(unwrap_from(&secret, Some(&bind), b"other", &w).is_err(), "another context");
        assert!(wrap_to(&[0u8; 32], None, b"ctx", b"x").is_err(), "a key that gives the zero point");
        assert!(unwrap_from(&secret, None, b"ctx", &w[..20]).is_err());
    }

    #[test]
    fn the_recovery_key_opens_wraps_from_every_epoch() {
        let (vault, recovery) = (random_key(), random_key());
        let v1 = wrap_for_recovery(&vault, &recovery, "u1", 1);
        assert_eq!(*unwrap_recovery_any(&v1, &recovery, "u1", 1).unwrap(), *vault);
        let public = public_of(&recovery_secret(&recovery));
        let v3 = wrap_for_recovery_public(&vault, &public, "u1", 3).unwrap();
        assert_eq!(*unwrap_recovery_any(&v3, &recovery, "u1", 3).unwrap(), *vault);
        assert!(unwrap_recovery_any(&v3, &recovery, "u1", 4).is_err(), "bound to its epoch");
        assert!(unwrap_recovery_any(&v3, &random_key(), "u1", 3).is_err());
    }

    #[test]
    fn this_pcs_copy_round_trips() {
        let s = Stored { user_id: "abc-123".into(), epoch: 2, key: random_key() };
        let back = decode(&encode(&s)).unwrap();
        assert_eq!((back.user_id.as_str(), back.epoch, *back.key), ("abc-123", 2, *s.key));
        assert!(decode("abc:2:zz").is_none());
        assert!(decode("abc:x:00").is_none());
        assert_eq!(unhex(&hex(&[0, 15, 255])).unwrap(), vec![0, 15, 255]);
    }
}
