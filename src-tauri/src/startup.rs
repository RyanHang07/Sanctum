//! Start with Windows. Two registry values decide it, the same two Windows' own
//! Settings › Apps › Startup (and Task Manager) use:
//! - `HKCU\…\Run\Sanctum`: the command to start. Written on every launch, so an update or a
//!   reinstall that moved or dropped it is repaired the next time Sanctum runs.
//! - `HKCU\…\Explorer\StartupApproved\Run\Sanctum`: Windows' on/off switch for that entry
//!   (first byte even = on, odd = off). Sanctum's switch writes it exactly like Windows does,
//!   so turning it off leaves Sanctum listed as "Disabled" in Windows rather than gone, and
//!   either switch is reflected by the other.
//!
//! A Mac (Slice 7, 2026-12-07) uses its own Login Items switch through SMAppService, so
//! Sanctum's switch and System Settings › Login Items are one switch. It's turned on once, on
//! the first launch (on by default, as on Windows), and never again behind the person's back.

use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_autostart::ManagerExt;

#[cfg(windows)]
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Windows' StartupApproved flag: missing means on; an odd first byte means turned off.
pub fn approved(flag: Option<&[u8]>) -> bool {
    flag.and_then(|b| b.first()).map_or(true, |x| x & 1 == 0)
}

/// The 12-byte value Windows writes: 02 for on, 03 for off, then (unused) zeros.
pub fn flag(on: bool) -> Vec<u8> {
    let mut v = vec![0u8; 12];
    v[0] = if on { 0x02 } else { 0x03 };
    v
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct StartupStatus {
    /// Starts when you sign in to Windows.
    pub enabled: bool,
    /// The startup entry exists (always, once a release build has run).
    pub registered: bool,
    /// A Mac's Login Item waits for approval in System Settings › Login Items.
    pub needs_approval: bool,
}

/// What SMAppService's status means for the switch: 1 enabled, 2 waiting for approval.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn mac_status(code: isize) -> StartupStatus {
    StartupStatus { enabled: code == 1, registered: code == 1 || code == 2, needs_approval: code == 2 }
}

/// Whether this launch came from logging in. Windows passes `--autostart`; a Mac's Login Item
/// passes nothing, so a launch within 3 minutes of starting up with the item on counts.
pub fn login_launch(has_flag: bool, mac: bool, uptime_secs: u64, enabled: bool) -> bool {
    has_flag || (mac && enabled && uptime_secs < 180)
}

/// A Mac runs a downloaded app from a random read-only copy until it's moved out of
/// Downloads; paths, Accessibility and the bridge then change on every launch.
pub fn is_translocated(exe: &str) -> bool {
    exe.contains("/AppTranslocation/")
}

/// Setting key: the Mac's Login Item was turned on once, on the first launch.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
const K_MAC_LOGIN_SET: &str = "mac_login_item_set";

/// The entry's name: the product name, which is what the autostart plugin writes.
fn name(app: &AppHandle) -> String {
    app.config().product_name.clone().unwrap_or_else(|| "Sanctum".into())
}

#[cfg(windows)]
fn read_flag(name: &str) -> Option<Vec<u8>> {
    use winreg::{enums::HKEY_CURRENT_USER, RegKey};
    RegKey::predef(HKEY_CURRENT_USER).open_subkey(APPROVED).ok()?.get_raw_value(name).ok().map(|v| v.bytes.into_owned())
}

#[cfg(not(windows))]
fn read_flag(_name: &str) -> Option<Vec<u8>> {
    None
}

#[cfg(windows)]
fn write_flag(name: &str, on: bool) -> Result<(), String> {
    use crate::cmd::Text;
    use winreg::{enums::{RegType::REG_BINARY, HKEY_CURRENT_USER}, RegKey, RegValue};
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(APPROVED).text()?;
    key.set_raw_value(name, &RegValue { bytes: flag(on).into(), vtype: REG_BINARY }).text()
}

#[cfg(not(windows))]
fn write_flag(_name: &str, _on: bool) -> Result<(), String> {
    Ok(())
}

/// On every launch of a release build: (re)write the startup command with this exe's path.
/// Never touches the on/off switch, so a choice made in Windows or in Sanctum stands.
/// `conn` is this device's database at startup (None from the switch, where nothing is first).
pub fn ensure(app: &AppHandle, conn: Option<&rusqlite::Connection>) {
    if cfg!(debug_assertions) {
        return; // never point Windows at a debug binary
    }
    #[cfg(target_os = "macos")]
    {
        // The autostart plugin's LaunchAgent re-enabled itself on every launch: remove it.
        if app.autolaunch().is_enabled().unwrap_or(false) {
            let _ = app.autolaunch().disable();
        }
        if let Some(c) = conn {
            if first_login_item(crate::db::get_setting(c, K_MAC_LOGIN_SET).ok().flatten().as_deref()) && crate::macapps::set_login_item(true).is_ok() {
                let _ = crate::db::set_setting(c, K_MAC_LOGIN_SET, "1");
            }
        }
        return;
    }
    #[allow(unreachable_code)]
    {
        let _ = conn;
        let _ = app.autolaunch().enable();
    }
}

/// On by default once: only a device that never turned its Login Item on does it now.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn first_login_item(done: Option<&str>) -> bool {
    done.is_none()
}

pub fn status(app: &AppHandle) -> StartupStatus {
    #[cfg(target_os = "macos")]
    return { let _ = app; mac_status(crate::macapps::login_item_status()) };
    #[allow(unreachable_code)]
    let registered = app.autolaunch().is_enabled().unwrap_or(false);
    StartupStatus { registered, enabled: registered && approved(read_flag(&name(app)).as_deref()), needs_approval: false }
}

/// Whether this copy runs translocated (a Mac, not yet moved out of Downloads), for the
/// window's "Move Sanctum to Applications" warning. Always false on Windows.
#[tauri::command(async)]
pub fn app_translocated() -> bool {
    cfg!(target_os = "macos") && std::env::current_exe().is_ok_and(|p| is_translocated(&p.to_string_lossy()))
}

#[tauri::command]
pub fn startup_status(app: AppHandle) -> StartupStatus {
    status(&app)
}

#[tauri::command]
pub fn set_startup(app: AppHandle, on: bool) -> Result<StartupStatus, String> {
    #[cfg(target_os = "macos")]
    {
        crate::macapps::set_login_item(on)?;
        return Ok(status(&app));
    }
    #[allow(unreachable_code)]
    ensure(&app, None);
    write_flag(&name(&app), on)?;
    Ok(status(&app))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_and_writes_windows_startup_switch() {
        assert!(approved(None), "no flag: on");
        assert!(approved(Some(&flag(true))));
        assert!(!approved(Some(&flag(false))));
        // What Windows itself writes after you toggle it in Settings.
        assert!(approved(Some(&[0x06, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0])));
        assert!(!approved(Some(&[0x03, 0, 0, 0, 0x40, 0x2a, 0x1c, 0x5b, 0x9f, 0x01, 0xdb, 0x01])));
        assert!(approved(Some(&[])), "empty: treat as on");
        assert_eq!(flag(true).len(), 12);
    }

    #[test]
    fn a_macs_login_item_status_reads_as_the_switch() {
        assert_eq!(mac_status(0), StartupStatus { enabled: false, registered: false, needs_approval: false });
        assert_eq!(mac_status(1), StartupStatus { enabled: true, registered: true, needs_approval: false });
        assert_eq!(mac_status(2), StartupStatus { enabled: false, registered: true, needs_approval: true });
        assert_eq!(mac_status(3), StartupStatus { enabled: false, registered: false, needs_approval: false });
    }

    #[test]
    fn a_login_launch_is_the_flag_on_windows_and_early_uptime_on_a_mac() {
        assert!(login_launch(true, false, 9_999, false));
        assert!(!login_launch(false, false, 10, true), "Windows needs its flag");
        assert!(login_launch(false, true, 60, true));
        assert!(!login_launch(false, true, 60, false), "Login Item off: opened by hand");
        assert!(!login_launch(false, true, 600, true), "long after startup: opened by hand");
    }

    #[test]
    fn the_login_item_is_turned_on_only_the_first_time() {
        assert!(first_login_item(None));
        assert!(!first_login_item(Some("1")), "turned off later: stays off");
    }

    #[test]
    fn a_translocated_copy_is_recognized() {
        assert!(is_translocated("/private/var/folders/x/T/AppTranslocation/1B2C/d/Sanctum.app/Contents/MacOS/sanctum"));
        assert!(!is_translocated("/Applications/Sanctum.app/Contents/MacOS/sanctum"));
        assert!(!is_translocated(r"C:\Program Files\Sanctum\sanctum.exe"));
    }
}
