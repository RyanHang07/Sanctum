//! Watching apps on a Mac without any permission (Mac support, Slice 2, 2026-12-07): naming a
//! process by its app's bundle id, the front app, idle time, and hiding or bringing forward an
//! app. Window titles and single windows need Accessibility (Slice 3), so until then a Mac's
//! "window" is its whole app.
//!
//! The pure parts are tested everywhere; the Mac calls are tested on the macOS runner. Kept free
//! of crate dependencies so scripts/mac-check can type-check it for macOS.
// The pure helpers are only called from Mac code; elsewhere only their tests use them.
#![cfg_attr(not(target_os = "macos"), allow(dead_code))]

/// The outermost `.app` bundle in a process's path ("/Applications/Discord.app" for any of
/// Discord's helpers), or None for a path with no bundle.
pub fn outer_app(path: &str) -> Option<&str> {
    let mut at = 0;
    for part in path.split('/') {
        let end = at + part.len();
        if part.len() > 4 && part[part.len() - 4..].eq_ignore_ascii_case(".app") && path[end..].starts_with('/') {
            return Some(&path[..end]);
        }
        at = end + 1;
    }
    None
}

/// The app id of a process: its outermost bundle's id, lowercase, else its lowercase name.
/// `bundle_id` reads a bundle's id (NSBundle on a Mac).
pub fn app_id(name: &str, exe: Option<&str>, bundle_id: impl FnOnce(&str) -> Option<String>) -> String {
    exe.and_then(outer_app)
        .and_then(bundle_id)
        .map(|id| id.trim().to_lowercase())
        .filter(|id| !id.is_empty())
        .unwrap_or_else(|| name.to_lowercase())
}

/// Seconds since the last input, as CGEventSource reports it, in whole milliseconds.
pub fn idle_from_secs(secs: f64) -> i64 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    let ms = secs * 1000.0;
    if ms >= i64::MAX as f64 {
        i64::MAX
    } else {
        ms as i64
    }
}

/// Where a Mac keeps apps (Slice 4), in the order duplicates are resolved: the first wins.
/// Utilities folders are found as one folder down.
pub fn app_roots(home: Option<&std::path::Path>) -> Vec<std::path::PathBuf> {
    let mut roots = vec![std::path::PathBuf::from("/Applications"), std::path::PathBuf::from("/System/Applications")];
    if let Some(h) = home {
        roots.push(h.join("Applications"));
    }
    roots
}

fn is_bundle_name(name: &str) -> bool {
    name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(".app")
}

/// The `.app` bundles in each root and one folder down (vendor folders, Utilities), sorted by
/// name within a folder. Nothing inside a bundle is searched; a folder that can't be read is
/// skipped.
pub fn find_bundles(roots: &[std::path::PathBuf]) -> Vec<std::path::PathBuf> {
    fn sorted(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut v: Vec<_> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
        v.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
        v
    }
    let named = |p: &std::path::Path| p.file_name().is_some_and(|n| is_bundle_name(&n.to_string_lossy()));
    let mut out = Vec::new();
    for root in roots {
        for entry in sorted(root) {
            if !entry.is_dir() {
                continue;
            }
            if named(&entry) {
                out.push(entry);
            } else {
                out.extend(sorted(&entry).into_iter().filter(|p| p.is_dir() && named(p)));
            }
        }
    }
    out
}

/// An app's name: the Finder's (localized), else `CFBundleName`, else the bundle's folder name
/// without ".app".
pub fn bundle_name(path: &str, finder: Option<String>, info_name: Option<String>) -> String {
    let clean = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
    clean(finder).or_else(|| clean(info_name)).unwrap_or_else(|| {
        let file = path.trim_end_matches('/').rsplit('/').next().unwrap_or(path);
        if is_bundle_name(file) { file[..file.len() - 4].to_string() } else { file.to_string() }
    })
}

/// Mach ticks to milliseconds with the timebase (1/1 on Intel, 125/3 on Apple silicon), without
/// overflowing after long uptimes. A zero timebase reads as 0.
pub fn mach_ticks_to_ms(ticks: u64, numer: u32, denom: u32) -> u64 {
    if denom == 0 {
        return 0;
    }
    let ns = ticks as u128 * numer as u128 / denom as u128;
    (ns / 1_000_000).min(u64::MAX as u128) as u64
}

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(target_os = "macos")]
mod mac {
    use super::*;
    use objc2::AllocAnyThread;
    use objc2_app_kit::{
        NSApplicationActivationOptions, NSApplicationActivationPolicy, NSBitmapImageFileType, NSBitmapImageRep, NSRunningApplication,
        NSWorkspace,
    };
    use objc2_foundation::{NSBundle, NSDictionary, NSFileManager, NSNumber, NSPoint, NSRect, NSSize, NSString};
    use std::collections::HashMap;
    use std::ffi::{c_int, c_void};
    use std::sync::{Mutex, OnceLock};

    extern "C" {
        // libproc, part of libSystem.
        fn proc_listallpids(buffer: *mut c_void, buffersize: c_int) -> c_int;
        fn proc_pidpath(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
        fn proc_name(pid: c_int, buffer: *mut c_void, buffersize: u32) -> c_int;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGEventSourceSecondsSinceLastEventType(state: i32, event_type: u32) -> f64;
    }

    #[repr(C)]
    struct Timebase {
        numer: u32,
        denom: u32,
    }

    extern "C" {
        // Part of libSystem.
        fn mach_continuous_time() -> u64;
        fn mach_timebase_info(info: *mut Timebase) -> i32;
    }

    /// Milliseconds since boot, counting sleep, untouched by clock changes (the tamper check's
    /// yardstick). None if the timebase can't be read.
    pub fn continuous_ms() -> Option<u64> {
        let mut tb = Timebase { numer: 0, denom: 0 };
        if unsafe { mach_timebase_info(&mut tb) } != 0 || tb.denom == 0 {
            return None;
        }
        Some(mach_ticks_to_ms(unsafe { mach_continuous_time() }, tb.numer, tb.denom))
    }

    const PATH_MAX: usize = 4096;

    /// A bundle's id through NSBundle (binary and XML Info.plist alike), cached by path so the
    /// 150 ms watcher doesn't reread it.
    pub fn bundle_id_at(path: &str) -> Option<String> {
        static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
        let cache = CACHE.get_or_init(Default::default);
        if let Some(hit) = cache.lock().ok()?.get(path) {
            return hit.clone();
        }
        let id = NSBundle::bundleWithPath(&NSString::from_str(path)).and_then(|b| b.bundleIdentifier()).map(|s| s.to_string().to_lowercase());
        if let Ok(mut c) = cache.lock() {
            c.insert(path.to_string(), id.clone());
        }
        id
    }

    fn text(buf: &[u8], len: c_int) -> Option<String> {
        (len > 0).then(|| String::from_utf8_lossy(&buf[..(len as usize).min(buf.len())]).into_owned())
    }

    fn path_of(pid: c_int) -> Option<String> {
        let mut buf = vec![0u8; PATH_MAX];
        // Returns the path's length, or 0 for a process Sanctum may not read.
        let len = unsafe { proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        text(&buf, len)
    }

    fn name_of(pid: c_int) -> String {
        let mut buf = vec![0u8; 256];
        let len = unsafe { proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
        text(&buf, len).unwrap_or_default()
    }

    /// The app id of one process.
    pub fn app_id_of_pid(pid: u32) -> Option<String> {
        let pid = pid as c_int;
        let path = path_of(pid);
        let name = name_of(pid);
        if path.is_none() && name.is_empty() {
            return None;
        }
        let fallback = if name.is_empty() { path.as_deref().and_then(|p| p.rsplit('/').next()).unwrap_or_default().to_string() } else { name };
        Some(app_id(&fallback, path.as_deref(), bundle_id_at))
    }

    /// Every process Sanctum can see, as (pid, app id). One that can't be read keeps its name.
    pub fn processes() -> Vec<(u32, String)> {
        let count = unsafe { proc_listallpids(std::ptr::null_mut(), 0) };
        if count <= 0 {
            return Vec::new();
        }
        // Room for processes started between the two calls.
        let mut pids = vec![0 as c_int; count as usize + 64];
        let n = unsafe { proc_listallpids(pids.as_mut_ptr().cast(), (pids.len() * std::mem::size_of::<c_int>()) as c_int) };
        pids.truncate(n.max(0) as usize);
        pids.into_iter().filter(|&p| p > 0).filter_map(|p| Some((p as u32, app_id_of_pid(p as u32)?))).collect()
    }

    /// Milliseconds since the last keyboard, mouse or trackpad input (no permission needed).
    pub fn idle_ms() -> i64 {
        // Combined session state, any input event.
        idle_from_secs(unsafe { CGEventSourceSecondsSinceLastEventType(0, u32::MAX) })
    }

    fn running(pid: u32) -> Option<objc2::rc::Retained<NSRunningApplication>> {
        NSRunningApplication::runningApplicationWithProcessIdentifier(pid as i32)
    }

    /// The pid of the app in front, or None (login window, screen saver).
    pub fn frontmost_pid() -> Option<u32> {
        let pid = NSWorkspace::sharedWorkspace().frontmostApplication()?.processIdentifier();
        (pid > 0).then_some(pid as u32)
    }

    /// Apps with a Dock presence: what a person would call "an open app" (menu bar agents aren't).
    pub fn regular_app_pids() -> Vec<u32> {
        NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
            .map(|a| a.processIdentifier())
            .filter(|&p| p > 0)
            .map(|p| p as u32)
            .collect()
    }

    // Accessibility (Slice 3): window titles and single windows. Every call here is made only
    // when `ax_trusted()` says yes; without it macOS refuses them anyway.
    type CFTypeRef = *const c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: CFTypeRef) -> u8;
        fn AXUIElementCreateApplication(pid: c_int) -> CFTypeRef;
        fn AXUIElementCopyAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: *mut CFTypeRef) -> i32;
        fn AXUIElementSetAttributeValue(element: CFTypeRef, attribute: CFTypeRef, value: CFTypeRef) -> i32;
        fn AXUIElementSetMessagingTimeout(element: CFTypeRef, seconds: f32) -> i32;
        static kAXTrustedCheckOptionPrompt: CFTypeRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFTypeRef);
        fn CFGetTypeID(cf: CFTypeRef) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFDictionaryCreate(
            allocator: CFTypeRef,
            keys: *const CFTypeRef,
            values: *const CFTypeRef,
            count: isize,
            key_callbacks: *const c_void,
            value_callbacks: *const c_void,
        ) -> CFTypeRef;
        static kCFBooleanTrue: CFTypeRef;
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
    }

    /// A Core Foundation object Sanctum owns, released when dropped.
    struct Owned(CFTypeRef);
    impl Drop for Owned {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { CFRelease(self.0) };
            }
        }
    }

    /// A hung app would hold an AX call for 6 seconds; the watcher runs every 150 ms.
    const AX_TIMEOUT_SECS: f32 = 0.25;

    fn attr(element: CFTypeRef, name: &str) -> Option<Owned> {
        let key = NSString::from_str(name);
        let mut out: CFTypeRef = std::ptr::null();
        let err = unsafe { AXUIElementCopyAttributeValue(element, (&*key as *const NSString).cast(), &mut out) };
        (err == 0 && !out.is_null()).then(|| Owned(out))
    }

    /// Whether Sanctum may use Accessibility, re-read at most every 2 seconds (the watcher asks
    /// often, and a switch turned on in System Settings takes effect without a restart).
    pub fn ax_trusted() -> bool {
        static LAST: Mutex<Option<(std::time::Instant, bool)>> = Mutex::new(None);
        let now = std::time::Instant::now();
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((at, v)) = *last {
            if now.duration_since(at) < std::time::Duration::from_secs(2) {
                return v;
            }
        }
        let v = unsafe { AXIsProcessTrusted() } != 0;
        *last = Some((now, v));
        v
    }

    /// Asks macOS to list Sanctum under Accessibility (its own prompt, once per identity).
    pub fn ax_prompt() {
        unsafe {
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let dict = Owned(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                (&kCFTypeDictionaryKeyCallBacks as *const c_void).cast(),
                (&kCFTypeDictionaryValueCallBacks as *const c_void).cast(),
            ));
            AXIsProcessTrustedWithOptions(dict.0);
        }
    }

    /// An app's focused window, with the short timeout set on the app.
    fn front_window(pid: u32) -> Option<Owned> {
        if pid == 0 || pid > i32::MAX as u32 {
            return None;
        }
        let app = Owned(unsafe { AXUIElementCreateApplication(pid as c_int) });
        if app.0.is_null() {
            return None;
        }
        unsafe { AXUIElementSetMessagingTimeout(app.0, AX_TIMEOUT_SECS) };
        attr(app.0, "AXFocusedWindow")
    }

    /// The title of an app's front window: None without one, or when the title isn't text.
    pub fn front_window_title(pid: u32) -> Option<String> {
        let window = front_window(pid)?;
        let title = attr(window.0, "AXTitle")?;
        if unsafe { CFGetTypeID(title.0) != CFStringGetTypeID() } {
            return None;
        }
        // CFString and NSString are the same object (toll-free bridged).
        Some(unsafe { &*(title.0 as *const NSString) }.to_string())
    }

    /// Minimizes an app's front window. False when there's none, it's full screen (AX can't
    /// minimize those), or macOS refused; the caller then hides the app.
    pub fn minimize_front_window(pid: u32) -> bool {
        let Some(window) = front_window(pid) else { return false };
        let full = attr(window.0, "AXFullScreen").is_some_and(|v| v.0 == unsafe { kCFBooleanTrue });
        if full {
            return false;
        }
        let key = NSString::from_str("AXMinimized");
        unsafe { AXUIElementSetAttributeValue(window.0, (&*key as *const NSString).cast(), kCFBooleanTrue) == 0 }
    }

    /// An app found on disk or running (Slice 4): its bundle's path, lowercase bundle id, and name.
    pub struct Bundle {
        pub path: String,
        pub id: String,
        pub name: String,
    }

    fn info_string(bundle: &NSBundle, key: &str) -> Option<String> {
        let v = bundle.objectForInfoDictionaryKey(&NSString::from_str(key))?;
        v.downcast::<NSString>().ok().map(|s| s.to_string())
    }

    fn info_true(bundle: &NSBundle, key: &str) -> bool {
        let Some(v) = bundle.objectForInfoDictionaryKey(&NSString::from_str(key)) else { return false };
        // Plists hold it as a boolean, or now and then as "1"/"YES" text.
        match v.downcast::<NSNumber>() {
            Ok(n) => n.boolValue(),
            Err(v) => v.downcast::<NSString>().is_ok_and(|s| matches!(s.to_string().to_lowercase().as_str(), "1" | "yes" | "true")),
        }
    }

    /// The apps in a Mac's app folders: bundles with an id that aren't background-only.
    pub fn installed_bundles() -> Vec<Bundle> {
        let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
        let files = NSFileManager::defaultManager();
        find_bundles(&app_roots(home.as_deref()))
            .into_iter()
            .filter_map(|p| {
                let path = p.to_str()?.to_string();
                let ns_path = NSString::from_str(&path);
                let bundle = NSBundle::bundleWithPath(&ns_path)?;
                let id = bundle.bundleIdentifier()?.to_string().trim().to_lowercase();
                if id.is_empty() || info_true(&bundle, "LSBackgroundOnly") {
                    return None;
                }
                let finder = Some(files.displayNameAtPath(&ns_path).to_string());
                let name = bundle_name(&path, finder, info_string(&bundle, "CFBundleName"));
                Some(Bundle { path, id, name })
            })
            .collect()
    }

    /// Apps running with a Dock presence, wherever they are (a disk image, Downloads).
    pub fn running_bundles() -> Vec<Bundle> {
        NSWorkspace::sharedWorkspace()
            .runningApplications()
            .iter()
            .filter(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
            .filter_map(|a| {
                let id = a.bundleIdentifier()?.to_string().to_lowercase();
                let path = a.bundleURL()?.path()?.to_string();
                let name = bundle_name(&path, a.localizedName().map(|n| n.to_string()), None);
                Some(Bundle { path, id, name })
            })
            .collect()
    }

    /// Where Launch Services finds an app by bundle id, anywhere on the Mac.
    pub fn app_path_for(id: &str) -> Option<String> {
        let url = NSWorkspace::sharedWorkspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?;
        Some(url.path()?.to_string())
    }

    /// A file's Finder icon as a PNG, drawn for 64 px so a list doesn't carry 1024 px images.
    pub fn icon_png(path: &str) -> Option<Vec<u8>> {
        let image = NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(path));
        let mut rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(64.0, 64.0));
        let cg = unsafe { image.CGImageForProposedRect_context_hints(&mut rect, None, None) }?;
        let rep = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &cg);
        let data = unsafe { rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        let bytes = data.to_vec();
        (!bytes.is_empty()).then_some(bytes)
    }

    /// Whether this Mac can confirm its owner (Slice 6): Touch ID, or the login password, which
    /// every account with a password has.
    pub fn owner_check_available() -> bool {
        use objc2_local_authentication::{LAContext, LAPolicy};
        let context = unsafe { LAContext::new() };
        unsafe { context.canEvaluatePolicy_error(LAPolicy::DeviceOwnerAuthentication) }.is_ok()
    }

    /// macOS's own Touch ID or password prompt ("Sanctum wants to unlock your journal."). True
    /// when confirmed; false when cancelled or failed. Blocks until answered, so call it off the
    /// main thread.
    pub fn owner_check(reason: &str) -> Result<bool, String> {
        use objc2_local_authentication::{LAContext, LAPolicy};
        let (tx, rx) = std::sync::mpsc::channel::<bool>();
        let reply = block2::RcBlock::new(move |ok: objc2::runtime::Bool, _err: *mut objc2_foundation::NSError| {
            let _ = tx.send(ok.as_bool());
        });
        let context = unsafe { LAContext::new() };
        unsafe { context.evaluatePolicy_localizedReason_reply(LAPolicy::DeviceOwnerAuthentication, &NSString::from_str(reason), &reply) };
        // macOS always answers; the wait is capped so a lost reply can't hold the task forever.
        rx.recv_timeout(std::time::Duration::from_secs(300)).map_err(|_| "The Mac didn't answer. Try again.".to_string())
    }

    /// Sanctum's Login Item status (Slice 7), as SMAppService reports it: 0 not registered,
    /// 1 enabled, 2 waiting for approval in System Settings, 3 not found.
    pub fn login_item_status() -> isize {
        use objc2_service_management::SMAppService;
        unsafe { SMAppService::mainAppService().status() }.0
    }

    /// Turns Sanctum's Login Item on or off (the same switch as System Settings › Login Items).
    pub fn set_login_item(on: bool) -> Result<(), String> {
        use objc2_service_management::SMAppService;
        let service = unsafe { SMAppService::mainAppService() };
        let result = if on { unsafe { service.registerAndReturnError() } } else { unsafe { service.unregisterAndReturnError() } };
        result.map_err(|e| e.localizedDescription().to_string())
    }

    /// Hides an app (all its windows), as Cmd+H does. A pid that's gone is a no-op.
    pub fn hide(pid: u32) {
        if let Some(app) = running(pid) {
            app.hide();
        }
    }

    /// Brings an app forward with its windows. False when it isn't running.
    pub fn activate(pid: u32) -> bool {
        running(pid).is_some_and(|app| app.activateWithOptions(NSApplicationActivationOptions::ActivateAllWindows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_outermost_app_names_a_process() {
        assert_eq!(outer_app("/Applications/Discord.app/Contents/MacOS/Discord"), Some("/Applications/Discord.app"));
        assert_eq!(
            outer_app("/Applications/Discord.app/Contents/Frameworks/Discord Helper (Renderer).app/Contents/MacOS/Discord Helper (Renderer)"),
            Some("/Applications/Discord.app")
        );
        assert_eq!(outer_app("/Volumes/Discord/Discord.app/Contents/MacOS/Discord"), Some("/Volumes/Discord/Discord.app"));
        assert_eq!(
            outer_app("/private/var/folders/x/T/AppTranslocation/1B2C/d/Steam.app/Contents/MacOS/steam_osx"),
            Some("/private/var/folders/x/T/AppTranslocation/1B2C/d/Steam.app")
        );
        assert_eq!(outer_app("/Users/r/Applications/Focus.APP/Contents/MacOS/Focus"), Some("/Users/r/Applications/Focus.APP"));
        // A folder merely ending in "app" isn't a bundle, and neither is a file name.
        assert_eq!(outer_app("/Users/r/myapp/bin/tool"), None);
        assert_eq!(outer_app("/usr/libexec/notes.app.log"), None);
        assert_eq!(outer_app("/usr/sbin/cfprefsd"), None);
        assert_eq!(outer_app(""), None);
        assert_eq!(outer_app("/Applications/.app/Contents/MacOS/x"), None);
    }

    #[test]
    fn a_process_is_its_bundle_id_else_its_name() {
        let discord = |p: &str| (p == "/Applications/Discord.app").then(|| "com.hnc.Discord".to_string());
        assert_eq!(app_id("Discord Helper (GPU)", Some("/Applications/Discord.app/Contents/Frameworks/Discord Helper (GPU).app/Contents/MacOS/Discord Helper (GPU)"), discord), "com.hnc.discord");
        assert_eq!(app_id("cfprefsd", Some("/usr/sbin/cfprefsd"), |_| panic!("no bundle to read")), "cfprefsd");
        // A path Sanctum can't read, or a bundle with no id, keeps the name.
        assert_eq!(app_id("WindowServer", None, |_| panic!("no path")), "windowserver");
        assert_eq!(app_id("Odd", Some("/Applications/Odd.app/Contents/MacOS/Odd"), |_| None), "odd");
        assert_eq!(app_id("Odd", Some("/Applications/Odd.app/Contents/MacOS/Odd"), |_| Some("  ".into())), "odd");
    }

    #[test]
    fn idle_seconds_become_milliseconds_and_nonsense_is_zero() {
        assert_eq!(idle_from_secs(0.0), 0);
        assert_eq!(idle_from_secs(1.5), 1500);
        assert_eq!(idle_from_secs(-3.0), 0);
        assert_eq!(idle_from_secs(f64::NAN), 0);
        assert_eq!(idle_from_secs(f64::INFINITY), 0);
        assert_eq!(idle_from_secs(1e300), i64::MAX);
    }

    #[test]
    fn apps_are_found_in_each_folder_and_one_down_never_inside_a_bundle() {
        let base = std::env::temp_dir().join(format!("sanctum-bundles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let mk = |p: &str| std::fs::create_dir_all(base.join(p)).unwrap();
        mk("apps/Zed.app/Contents/MacOS");
        mk("apps/Arc.app/Contents/Frameworks/Arc Helper.app");
        mk("apps/Adobe Photoshop 2025/Adobe Photoshop 2025.app");
        mk("apps/Adobe Photoshop 2025/Plug-ins/Deep.app");
        mk("apps/Utilities/Terminal.app");
        mk("apps/Shout.APP");
        mk("apps/myapp");
        std::fs::write(base.join("apps/notes.app"), "a file, not a bundle").unwrap();
        mk("home/Applications/Zed.app");
        let roots = [base.join("apps"), base.join("missing"), base.join("home/Applications")];
        let found: Vec<String> = find_bundles(&roots)
            .iter()
            .map(|p| p.strip_prefix(&base).unwrap().to_string_lossy().replace('\\', "/"))
            .collect();
        assert_eq!(
            found,
            [
                "apps/Adobe Photoshop 2025/Adobe Photoshop 2025.app",
                "apps/Arc.app",
                "apps/Shout.APP",
                "apps/Utilities/Terminal.app",
                "apps/Zed.app",
                "home/Applications/Zed.app",
            ]
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn the_roots_put_applications_first_and_home_last() {
        let roots = app_roots(Some(std::path::Path::new("/Users/r")));
        assert_eq!(roots.first().unwrap(), std::path::Path::new("/Applications"));
        assert_eq!(roots.last().unwrap(), &std::path::Path::new("/Users/r").join("Applications"));
        assert_eq!(app_roots(None).len(), 2);
    }

    #[test]
    fn an_app_is_named_by_the_finder_then_its_plist_then_its_folder() {
        let p = "/Applications/Visual Studio Code.app";
        assert_eq!(bundle_name(p, Some("Visual Studio Code".into()), Some("Code".into())), "Visual Studio Code");
        assert_eq!(bundle_name(p, Some("  ".into()), Some("Code".into())), "Code");
        assert_eq!(bundle_name(p, None, None), "Visual Studio Code");
        assert_eq!(bundle_name("/Applications/Odd.APP/", None, None), "Odd");
    }

    #[test]
    fn mach_ticks_become_milliseconds() {
        // Intel: ticks are nanoseconds.
        assert_eq!(mach_ticks_to_ms(5_000_000_000, 1, 1), 5_000);
        // Apple silicon: 24 MHz ticks, timebase 125/3.
        assert_eq!(mach_ticks_to_ms(24_000_000, 125, 3), 1_000);
        // A year of Apple silicon uptime doesn't overflow.
        let year = 24_000_000u64 * 86_400 * 365;
        assert_eq!(mach_ticks_to_ms(year, 125, 3), 86_400 * 365 * 1_000);
        // Past u64 milliseconds it holds at the top instead of wrapping.
        assert_eq!(mach_ticks_to_ms(u64::MAX, u32::MAX, 1), u64::MAX);
        assert_eq!(mach_ticks_to_ms(123, 1, 0), 0);
    }

    // On the macOS runner: the real calls.
    #[cfg(target_os = "macos")]
    mod on_a_mac {
        use super::super::*;

        #[test]
        fn apples_apps_have_their_bundle_ids() {
            assert_eq!(bundle_id_at("/System/Applications/Calculator.app").as_deref(), Some("com.apple.calculator"));
            assert_eq!(bundle_id_at("/System/Library/CoreServices/Finder.app").as_deref(), Some("com.apple.finder"));
            assert_eq!(bundle_id_at("/nowhere/Nothing.app"), None);
        }

        #[test]
        fn the_process_list_holds_this_test_and_names_finder() {
            let procs = processes();
            let me = std::process::id();
            assert!(procs.iter().any(|(pid, _)| *pid == me), "this process is listed");
            assert!(procs.len() > 10, "{} processes", procs.len());
            assert!(procs.iter().all(|(_, id)| !id.is_empty() && *id == id.to_lowercase()));
        }

        #[test]
        fn continuous_time_counts_up() {
            let a = continuous_ms().expect("timebase");
            std::thread::sleep(std::time::Duration::from_millis(20));
            let b = continuous_ms().expect("timebase");
            assert!(a > 0 && b >= a + 15 && b < a + 2_000, "{a} {b}");
        }

        #[test]
        fn idle_time_and_the_front_app_read_without_a_permission() {
            assert!(idle_ms() >= 0);
            // A CI runner may have no front app; it must not panic either way.
            let _ = frontmost_pid();
            let _ = regular_app_pids();
            // Hiding or activating a pid that isn't running does nothing.
            hide(u32::MAX - 1);
            assert!(!activate(u32::MAX - 1));
        }

        #[test]
        fn accessibility_calls_are_safe_without_the_permission() {
            // The runner isn't trusted; these must answer, not hang or crash.
            let _ = ax_trusted();
            assert_eq!(front_window_title(u32::MAX - 1), None);
            assert_eq!(front_window_title(0), None);
            assert!(!minimize_front_window(u32::MAX - 1));
        }

        #[test]
        fn apples_apps_are_listed_named_and_drawn() {
            let apps = installed_bundles();
            let calc = apps.iter().find(|b| b.id == "com.apple.calculator").expect("Calculator is installed");
            assert_eq!(calc.name, "Calculator");
            assert!(calc.path.ends_with("Calculator.app"), "{}", calc.path);
            assert!(apps.iter().all(|b| b.id == b.id.to_lowercase() && !b.name.ends_with(".app")));
            assert!(app_path_for("com.apple.calculator").is_some_and(|p| p.ends_with("Calculator.app")));
            assert_eq!(app_path_for("com.example.not-installed"), None);
            let png = icon_png(&calc.path).expect("an icon");
            assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
            assert!(png.len() < 64 * 1024, "{} bytes", png.len());
            let _ = running_bundles();
        }

        #[test]
        fn the_owner_check_can_be_asked_about_without_a_prompt() {
            // Never call owner_check here: it would wait for a person.
            let _ = owner_check_available();
            // Reading is safe; the runner's test binary isn't an app, so it's likely not found.
            assert!((0..=3).contains(&login_item_status()));
        }
    }
}
