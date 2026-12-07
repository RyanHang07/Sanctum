//! Refresh tokens and keys live in the system's secret store, never in SQLite: Windows
//! Credential Manager, or the Keychain on a Mac. Google's here, the Sanctum account's (cloud/)
//! and the sync keys (vault.rs) under their own targets.

/// Dev builds keep their own entry, like their own database.
const TARGET: &str = if cfg!(debug_assertions) { "Sanctum/google-dev" } else { "Sanctum/google" };

/// A tagged test build (crate::INSTANCE) keeps its own entries, so it never reads or replaces
/// the sign-in or keys of the Sanctum installed beside it.
#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn named(target: &str) -> String {
    named_for(crate::INSTANCE, target)
}

#[cfg_attr(not(any(windows, target_os = "macos")), allow(dead_code))]
fn named_for(instance: &str, target: &str) -> String {
    if instance.is_empty() {
        target.to_string()
    } else {
        format!("{target}-{instance}")
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
pub fn save(secret: &str) -> Result<(), String> {
    save_to(TARGET, secret)
}

#[cfg(windows)]
pub fn save_to(target_name: &str, secret: &str) -> Result<(), String> {
    use windows::core::PWSTR;
    use windows::Win32::Security::Credentials::{CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};
    let mut target = wide(&named(target_name));
    let mut user = wide("Sanctum");
    let blob = secret.as_bytes();
    let cred = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        CredentialBlobSize: blob.len() as u32,
        CredentialBlob: blob.as_ptr() as *mut u8,
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        UserName: PWSTR(user.as_mut_ptr()),
        ..Default::default()
    };
    // SAFETY: every pointer in `cred` outlives the call; Windows copies the blob.
    unsafe { CredWriteW(&cred, 0) }.map_err(|e| format!("Couldn't save the sign-in: {e}"))
}

#[cfg(windows)]
pub fn load() -> Option<String> {
    load_from(TARGET)
}

#[cfg(windows)]
pub fn load_from(target_name: &str) -> Option<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
    let target = wide(&named(target_name));
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: on success Windows hands back one allocation, read here and freed with CredFree.
    unsafe {
        CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut p).ok()?;
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(p as *const _);
        String::from_utf8(bytes).ok()
    }
}

/// Like [`load_from`], but tells "there is none" (Ok(None)) apart from a read that failed (Err),
/// for a secret that must never be made again by mistake (the device key, keys.rs).
#[cfg(windows)]
pub fn read(target_name: &str) -> Result<Option<String>, String> {
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{CredFree, CredReadW, CREDENTIALW, CRED_TYPE_GENERIC};
    let target = wide(&named(target_name));
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: as in load_from.
    unsafe {
        if let Err(e) = CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut p) {
            return if e.code() == ERROR_NOT_FOUND.to_hresult() { Ok(None) } else { Err(format!("Couldn't read this device's key: {e}")) };
        }
        let c = &*p;
        let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
        CredFree(p as *const _);
        String::from_utf8(bytes).map(Some).map_err(|_| "This device's key is damaged.".to_string())
    }
}

#[cfg(windows)]
pub fn clear() {
    clear_at(TARGET)
}

#[cfg(windows)]
pub fn clear_at(target_name: &str) {
    use windows::core::PCWSTR;
    use windows::Win32::Security::Credentials::{CredDeleteW, CRED_TYPE_GENERIC};
    let target = wide(&named(target_name));
    // SAFETY: `target` is a valid NUL-terminated string for the duration of the call.
    unsafe {
        let _ = CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None);
    }
}

/// The Keychain (2026-12-06): a generic password per target, under the account "Sanctum",
/// in the login keychain. The same names as on Windows, so the targets mean the same thing.
#[cfg(target_os = "macos")]
const ACCOUNT: &str = "Sanctum";

/// No such item: errSecItemNotFound.
#[cfg(target_os = "macos")]
const NOT_FOUND: i32 = -25300;

#[cfg(target_os = "macos")]
pub fn save(secret: &str) -> Result<(), String> {
    save_to(TARGET, secret)
}

#[cfg(target_os = "macos")]
pub fn save_to(target_name: &str, secret: &str) -> Result<(), String> {
    security_framework::passwords::set_generic_password(&named(target_name), ACCOUNT, secret.as_bytes())
        .map_err(|e| format!("Couldn't save the sign-in: {e}"))
}

#[cfg(target_os = "macos")]
pub fn load() -> Option<String> {
    load_from(TARGET)
}

#[cfg(target_os = "macos")]
pub fn load_from(target_name: &str) -> Option<String> {
    read(target_name).ok().flatten()
}

/// Like [`load_from`], but tells "there is none" (Ok(None)) apart from a read that failed (Err),
/// for a secret that must never be made again by mistake (the device key, keys.rs). A locked
/// keychain or a refused prompt is a failure, not "none".
#[cfg(target_os = "macos")]
pub fn read(target_name: &str) -> Result<Option<String>, String> {
    match security_framework::passwords::get_generic_password(&named(target_name), ACCOUNT) {
        Ok(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| "This device's key is damaged.".to_string()),
        Err(e) if e.code() == NOT_FOUND => Ok(None),
        Err(e) => Err(format!("Couldn't read this device's key: {e}")),
    }
}

#[cfg(target_os = "macos")]
pub fn clear() {
    clear_at(TARGET)
}

#[cfg(target_os = "macos")]
pub fn clear_at(target_name: &str) {
    let _ = security_framework::passwords::delete_generic_password(&named(target_name), ACCOUNT);
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn save(_secret: &str) -> Result<(), String> {
    Err("Google Calendar needs a secret store (Credential Manager or the Keychain).".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn load() -> Option<String> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn clear() {}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn save_to(_target: &str, _secret: &str) -> Result<(), String> {
    Err("Signing in needs a secret store (Credential Manager or the Keychain).".into())
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn load_from(_target: &str) -> Option<String> {
    None
}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn clear_at(_target: &str) {}

#[cfg(not(any(windows, target_os = "macos")))]
pub fn read(_target: &str) -> Result<Option<String>, String> {
    Ok(None)
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_test_build_keeps_its_own_entries_and_a_normal_build_the_plain_ones() {
        assert_eq!(super::named_for("", "Sanctum/vault"), "Sanctum/vault");
        assert_eq!(super::named_for("synctest", "Sanctum/vault-dev"), "Sanctum/vault-dev-synctest");
    }

    /// On the Mac runner (macos.yml): a secret goes into the Keychain and comes back, "none"
    /// reads as none, and clearing it leaves none.
    #[cfg(target_os = "macos")]
    #[test]
    fn the_keychain_keeps_a_secret_until_it_is_cleared() {
        let target = format!("Sanctum/test-{}-{}", std::process::id(), std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
        assert_eq!(super::read(&target), Ok(None));
        super::save_to(&target, "first").unwrap();
        super::save_to(&target, "second").unwrap(); // a second save replaces the first
        assert_eq!(super::load_from(&target).as_deref(), Some("second"));
        assert_eq!(super::read(&target), Ok(Some("second".to_string())));
        super::clear_at(&target);
        assert_eq!(super::read(&target), Ok(None));
        super::clear_at(&target); // clearing again is fine
    }
}
