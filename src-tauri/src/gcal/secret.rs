//! Refresh tokens live in Windows Credential Manager (SPEC 4.3), never in SQLite: Google's
//! here, and the Sanctum account's (cloud.rs) under its own target.

/// Dev builds keep their own entry, like their own database.
const TARGET: &str = if cfg!(debug_assertions) { "Sanctum/google-dev" } else { "Sanctum/google" };

/// A tagged test build (crate::INSTANCE) keeps its own entries, so it never reads or replaces
/// the sign-in or keys of the Sanctum installed beside it.
#[cfg_attr(not(windows), allow(dead_code))]
fn named(target: &str) -> String {
    named_for(crate::INSTANCE, target)
}

#[cfg_attr(not(windows), allow(dead_code))]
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

#[cfg(not(windows))]
pub fn save(_secret: &str) -> Result<(), String> {
    Err("Google Calendar needs Windows Credential Manager.".into())
}

#[cfg(not(windows))]
pub fn load() -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn clear() {}

#[cfg(not(windows))]
pub fn save_to(_target: &str, _secret: &str) -> Result<(), String> {
    Err("Signing in needs Windows Credential Manager.".into())
}

#[cfg(not(windows))]
pub fn load_from(_target: &str) -> Option<String> {
    None
}

#[cfg(not(windows))]
pub fn clear_at(_target: &str) {}

#[cfg(not(windows))]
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
}
