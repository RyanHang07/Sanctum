//! Small Win32 helpers for the launcher and blocker. Window handles cross threads as isize.
//! A Mac gets the same through macapps.rs (Slice 2); other builds get inert stubs.

use std::collections::HashSet;

#[derive(Clone, Debug)]
pub struct Foreground {
    pub hwnd: isize,
    pub pid: u32,
    pub title: String,
}

#[cfg(windows)]
mod imp {
    use super::*;
    use windows::core::BOOL;
    use windows::Win32::Foundation::{HWND, LPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetForegroundWindow, GetWindow, GetWindowThreadProcessId, InternalGetWindowText,
        IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow, GW_OWNER, SW_MINIMIZE, SW_RESTORE,
    };

    fn pid_of(hwnd: HWND) -> u32 {
        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        pid
    }

    /// Visible, unowned top-level windows: what a person would call "an open app".
    fn is_app_window(hwnd: HWND) -> bool {
        unsafe {
            IsWindowVisible(hwnd).as_bool()
                && !GetWindow(hwnd, GW_OWNER).is_ok_and(|h| !h.is_invalid())
                && InternalGetWindowText(hwnd, &mut [0u16; 2]) > 0
        }
    }

    fn app_windows() -> Vec<HWND> {
        unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
            let out = &mut *(lparam.0 as *mut Vec<HWND>);
            if is_app_window(hwnd) {
                out.push(hwnd);
            }
            BOOL(1)
        }
        let mut out: Vec<HWND> = Vec::new();
        unsafe {
            let _ = EnumWindows(Some(visit), LPARAM(&mut out as *mut _ as isize));
        }
        out
    }

    pub fn windowed_pids() -> HashSet<u32> {
        app_windows().into_iter().map(pid_of).collect()
    }

    pub fn foreground() -> Option<Foreground> {
        unsafe {
            let hwnd = GetForegroundWindow();
            if hwnd.is_invalid() {
                return None;
            }
            // InternalGetWindowText reads the title without sending the window a message. The
            // message GetWindowText sends goes to the owning thread and waits on it: for
            // Sanctum's own window that's the main thread, which a watcher holding a lock must
            // never wait on (race review 2026-12-04).
            let mut buf = vec![0u16; 1024];
            let n = InternalGetWindowText(hwnd, &mut buf).max(0);
            Some(Foreground { hwnd: hwnd.0 as isize, pid: pid_of(hwnd), title: String::from_utf16_lossy(&buf[..n as usize]) })
        }
    }

    /// Milliseconds since the last keyboard or mouse input, system-wide.
    pub fn idle_ms() -> i64 {
        use windows::Win32::System::SystemInformation::GetTickCount;
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut info = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        unsafe {
            if !GetLastInputInfo(&mut info).as_bool() {
                return 0;
            }
            // Both are 32-bit tick counts; wrapping_sub survives the 49.7-day rollover.
            GetTickCount().wrapping_sub(info.dwTime) as i64
        }
    }

    pub fn minimize(hwnd: isize) {
        unsafe {
            let _ = ShowWindow(HWND(hwnd as *mut _), SW_MINIMIZE);
        }
    }

    /// Minimizes every app window belonging to these processes.
    pub fn minimize_windows_of(pids: &[u32]) {
        for h in app_windows().into_iter().filter(|h| pids.contains(&pid_of(*h))) {
            unsafe {
                if !IsIconic(h).as_bool() {
                    let _ = ShowWindow(h, SW_MINIMIZE);
                }
            }
        }
    }

    pub fn focus(hwnd: isize) -> bool {
        unsafe {
            let h = HWND(hwnd as *mut _);
            if IsIconic(h).as_bool() {
                let _ = ShowWindow(h, SW_RESTORE);
            }
            SetForegroundWindow(h).as_bool()
        }
    }

    pub fn focus_process_window(pids: &[u32]) -> bool {
        app_windows().into_iter().find(|h| pids.contains(&pid_of(*h))).is_some_and(|h| focus(h.0 as isize))
    }

    /// Every process as (pid, lowercase exe name). A Toolhelp snapshot: cheap enough to take
    /// several times a second, unlike a full process refresh.
    pub fn process_snapshot() -> Vec<(u32, String)> {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
        };
        let mut out = Vec::new();
        unsafe {
            let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
            let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
            if Process32FirstW(snap, &mut e).is_ok() {
                loop {
                    let end = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
                    out.push((e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..end]).to_lowercase()));
                    if Process32NextW(snap, &mut e).is_err() {
                        break;
                    }
                }
            }
            let _ = CloseHandle(snap);
        }
        out
    }
}

/// A Mac (Mac support, Slices 2 and 3, 2026-12-07): `Foreground.hwnd` holds the front app's pid,
/// so focus and cooldowns are per app. With Accessibility the title is the app's front window's
/// and minimize takes that one window; without it the title is empty and minimize hides the
/// whole app, as Cmd+H does. Focusing brings the app forward.
#[cfg(target_os = "macos")]
mod imp {
    use super::*;
    use crate::macapps;

    pub fn windowed_pids() -> HashSet<u32> {
        macapps::regular_app_pids().into_iter().collect()
    }
    pub fn foreground() -> Option<Foreground> {
        let pid = macapps::frontmost_pid()?;
        let title = if macapps::ax_trusted() { macapps::front_window_title(pid).unwrap_or_default() } else { String::new() };
        Some(Foreground { hwnd: pid as isize, pid, title })
    }
    pub fn idle_ms() -> i64 {
        macapps::idle_ms()
    }
    pub fn minimize(hwnd: isize) {
        let pid = hwnd as u32;
        if hwnd > 0 && pid != std::process::id() && !(macapps::ax_trusted() && macapps::minimize_front_window(pid)) {
            macapps::hide(pid);
        }
    }
    /// Helper processes aren't apps, so only the app's own process hides (and hides them all).
    pub fn minimize_windows_of(pids: &[u32]) {
        for &pid in pids.iter().filter(|&&p| p != std::process::id()) {
            macapps::hide(pid);
        }
    }
    pub fn focus(hwnd: isize) -> bool {
        hwnd > 0 && macapps::activate(hwnd as u32)
    }
    pub fn focus_process_window(pids: &[u32]) -> bool {
        let open = windowed_pids();
        pids.iter().filter(|p| open.contains(p)).any(|&p| macapps::activate(p))
    }
    pub fn process_snapshot() -> Vec<(u32, String)> {
        macapps::processes()
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    use super::*;
    pub fn windowed_pids() -> HashSet<u32> {
        HashSet::new()
    }
    pub fn foreground() -> Option<Foreground> {
        None
    }
    pub fn idle_ms() -> i64 {
        0
    }
    pub fn minimize(_hwnd: isize) {}
    pub fn minimize_windows_of(_pids: &[u32]) {}
    pub fn focus(_hwnd: isize) -> bool {
        false
    }
    pub fn focus_process_window(_pids: &[u32]) -> bool {
        false
    }
    pub fn process_snapshot() -> Vec<(u32, String)> {
        Vec::new()
    }
}

pub use imp::*;

/// What names a running process for the blocker and activity (Slice 2): its lowercase exe name
/// on Windows, its app's bundle id on a Mac (from the path, so helpers count as their app).
pub fn app_id(name: &str, exe: Option<&std::path::Path>) -> String {
    #[cfg(target_os = "macos")]
    return crate::macapps::app_id(name, exe.and_then(|p| p.to_str()), crate::macapps::bundle_id_at);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = exe;
        name.to_lowercase()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn a_process_is_named_by_its_app_on_each_os() {
        #[cfg(not(target_os = "macos"))]
        assert_eq!(app_id("Discord.exe", Some(Path::new("C:\\Users\\r\\Discord\\Discord.exe"))), "discord.exe");
        #[cfg(target_os = "macos")]
        {
            let calc = "/System/Applications/Calculator.app/Contents/MacOS/Calculator";
            assert_eq!(app_id("Calculator", Some(Path::new(calc))), "com.apple.calculator");
            assert_eq!(app_id("cfprefsd", Some(Path::new("/usr/sbin/cfprefsd"))), "cfprefsd");
            assert_eq!(app_id("WindowServer", None), "windowserver");
        }
    }

    /// On a Mac the front "window" is the front app; its title needs Accessibility.
    #[cfg(target_os = "macos")]
    #[test]
    fn a_macs_foreground_is_its_front_app() {
        if let Some(f) = foreground() {
            assert_eq!(f.hwnd, f.pid as isize);
            if !crate::macapps::ax_trusted() {
                assert!(f.title.is_empty(), "no title without Accessibility");
            }
        }
        assert!(idle_ms() >= 0);
        // Sanctum never hides itself.
        minimize(std::process::id() as isize);
        minimize_windows_of(&[std::process::id()]);
    }
}
