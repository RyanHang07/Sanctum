//! App blocking. `Blocker` keeps OS-specific code behind one trait; the
//! decision of what to close is pure and tested, the Windows side just enumerates and kills.
//! What to seal comes from the one Distractions list (distractions.rs); the profile only adds
//! what it opens, which is never closed.

use crate::appid;
use crate::distractions::Distraction;
use crate::profiles::Profile;
use crate::winutil;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

/// Never closed, whatever the rules say: Windows itself, the shell, input and accessibility
/// tools, and Sanctum (including its WebView2 processes).
const PROTECTED: &[&str] = &[
    "system", "registry", "idle", "smss.exe", "csrss.exe", "wininit.exe", "winlogon.exe", "services.exe",
    "lsass.exe", "svchost.exe", "dwm.exe", "fontdrvhost.exe", "sihost.exe", "ctfmon.exe", "conhost.exe",
    "explorer.exe", "taskmgr.exe", "searchhost.exe", "searchapp.exe", "startmenuexperiencehost.exe",
    "shellexperiencehost.exe", "textinputhost.exe", "applicationframehost.exe", "lockapp.exe",
    "runtimebroker.exe", "systemsettings.exe", "securityhealthsystray.exe", "dllhost.exe", "narrator.exe",
    "magnify.exe", "osk.exe", "tabtip.exe", "msedgewebview2.exe", "sanctum.exe", "sanctum-bridge.exe",
    // A Mac, by bundle id (Mac support, Slice 1, 2026-12-07): the desktop, the Dock, the login
    // and password prompts, settings, Activity Monitor, the menu bar's own parts, Spotlight,
    // VoiceOver, and Sanctum. Apple's other apps (Music, Messages, TV) can still be flagged.
    "com.apple.finder", "com.apple.dock", "com.apple.loginwindow", "com.apple.systempreferences", "com.apple.systemsettings",
    "com.apple.activitymonitor", "com.apple.controlcenter", "com.apple.notificationcenterui", "com.apple.spotlight",
    "com.apple.securityagent", "com.apple.voiceover", "com.apple.windowmanager", "com.apple.systemuiserver", "app.sanctum.desktop",
];

/// WebKit's helper processes draw Sanctum's own windows on a Mac.
const PROTECTED_PREFIXES: &[&str] = &["com.apple.webkit."];

/// How to refresh processes so each can be named: a Mac reads each one's path to find its app
/// (Slice 2); Windows needs only the name.
pub(crate) fn refresh_kind() -> sysinfo::ProcessRefreshKind {
    let kind = sysinfo::ProcessRefreshKind::nothing();
    if cfg!(target_os = "macos") {
        kind.with_exe(sysinfo::UpdateKind::OnlyIfNotSet)
    } else {
        kind
    }
}

/// A running process's app id (winutil::app_id).
pub(crate) fn app_id(p: &sysinfo::Process) -> String {
    winutil::app_id(&p.name().to_string_lossy(), p.exe())
}

pub fn is_protected(exe: &str) -> bool {
    PROTECTED.contains(&exe) || PROTECTED_PREFIXES.iter().any(|p| exe.starts_with(p)) || own_exe().as_deref() == Some(exe)
}

fn own_exe() -> Option<String> {
    std::env::current_exe().ok()?.file_name().map(|n| n.to_string_lossy().to_lowercase())
}

/// What a running session seals.
#[derive(Clone, Debug, Default)]
pub struct SealSet {
    /// App ids to close: exe names, bundle ids, and each catalog app's names on the other OS.
    pub apps: HashSet<String>,
    /// How many apps were flagged (each counts once, however many names it has).
    pub app_count: usize,
    /// Lowercase window-title keywords to minimize.
    pub titles: Vec<String>,
    /// Sites and links, sealed in the browser by the extension.
    pub sites: usize,
    /// Apps the profile opens are never closed, even if also flagged.
    pub opens: HashSet<String>,
}

impl SealSet {
    pub fn new(flags: &[Distraction], profile: Option<&Profile>) -> Self {
        fn of<'a>(flags: &'a [Distraction], kind: &'a str) -> impl Iterator<Item = String> + 'a {
            flags.iter().filter(move |d| d.kind == kind).map(|d| d.value.to_lowercase())
        }
        // A catalog app flagged or opened by one name is sealed or kept open by all of them, so
        // Discord flagged on Windows is sealed on a Mac (Slice 1).
        let opens = profile
            .map(|p| p.rules.iter().filter(|r| r.kind == "launch_app").flat_map(|r| appid::aliases(&r.value.to_lowercase())).collect())
            .unwrap_or_default();
        let flagged: Vec<String> = of(flags, "app").collect();
        let apps = flagged.iter().flat_map(|a| appid::aliases(a)).collect();
        SealSet { apps, app_count: flagged.len(), titles: of(flags, "keyword").collect(), sites: of(flags, "site").count(), opens }
    }

    /// Everything this seal blocks: apps, keywords, and sites.
    pub fn enforced_count(&self) -> usize {
        self.app_count + self.titles.len() + self.sites
    }
}

/// "a.exe, B.EXE; notes" -> {"a.exe", "b.exe"}: the app ids this OS can use, plus catalog apps
/// under every name, so "us.zoom.xos" in a list synced from a Mac matches zoom.exe here. Only
/// this OS's kind is kept because free text like "notes.txt" is shaped like a bundle id.
pub fn parse_exes(list: &str) -> HashSet<String> {
    list.split([',', ';', '\n'])
        .filter_map(appid::normalize)
        .filter(|id| appid::os_of(id) == Some(appid::this_os()) || appid::aliases(id).len() > 1)
        .flat_map(|id| appid::aliases(&id))
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Proc {
    pub pid: u32,
    pub exe: String,
}

/// Sanctum's own process and everything above it (in dev: the terminal, npm, cargo). Closing
/// any of them would close Sanctum.
pub fn ancestors(procs: &[Proc], parents: &HashMap<u32, u32>, me: u32) -> HashSet<u32> {
    let mut out = HashSet::from([me]);
    let mut pid = me;
    while let Some(&parent) = parents.get(&pid) {
        if !procs.iter().any(|p| p.pid == parent) || !out.insert(parent) {
            break;
        }
        pid = parent;
    }
    out
}

/// Flagged apps to close. `keep` holds pids never touched.
pub fn targets<'a>(procs: &'a [Proc], seal: &SealSet, keep: &HashSet<u32>) -> Vec<&'a Proc> {
    procs
        .iter()
        .filter(|p| !keep.contains(&p.pid) && !is_protected(&p.exe) && !seal.opens.contains(&p.exe) && seal.apps.contains(&p.exe))
        .collect()
}

pub fn title_hit<'a>(title: &str, keywords: &'a [String]) -> Option<&'a str> {
    let t = title.to_lowercase();
    keywords.iter().find(|k| !k.is_empty() && t.contains(k.as_str())).map(|k| k.as_str())
}

/// One blocked app per tick (Discord spawns several processes; that's one attempt).
#[derive(Clone, Debug, PartialEq)]
pub struct Blocked {
    pub exe: String,
    pub kind: &'static str,
    /// False when every kill failed (usually an elevated process).
    pub closed: bool,
    /// The processes that couldn't be closed, so their windows can at least be kept down.
    pub left: Vec<u32>,
}

#[derive(Clone, Debug)]
pub struct TitleHit {
    pub exe: String,
    pub title: String,
    pub keyword: String,
}

pub trait Blocker: Send {
    fn set_rules(&mut self, seal: SealSet);
    /// Closes flagged apps. Returns what was blocked this pass.
    fn block_apps(&mut self) -> Vec<Blocked>;
    /// Minimizes the foreground window if its title matches a flagged keyword.
    fn check_title(&mut self) -> Option<TitleHit>;
    /// Site blocking lives in the extension and the watchdog service.
    fn block_sites(&mut self) {}
    fn unblock_all(&mut self);
}

pub struct SystemBlocker {
    seal: Option<SealSet>,
    sys: sysinfo::System,
    title_cooldown: HashMap<isize, Instant>,
    /// The watcher's last snapshot held a flagged app, and when `block_apps` last scanned: the
    /// tick's full scan runs only when the watcher saw one, or every `SCAN_BACKSTOP` (race
    /// review 2026-12-04: three full scans a second while sealed).
    watched_running: bool,
    scanned_at: Option<Instant>,
}

/// The longest the tick goes without its own full scan while something is sealed.
const SCAN_BACKSTOP: Duration = Duration::from_secs(5);

impl SystemBlocker {
    pub fn new() -> Self {
        SystemBlocker { seal: None, sys: sysinfo::System::new(), title_cooldown: HashMap::new(), watched_running: true, scanned_at: None }
    }

    fn refresh(&mut self) -> Vec<Proc> {
        use sysinfo::ProcessesToUpdate;
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, refresh_kind());
        self.sys.processes().iter().map(|(pid, p)| Proc { pid: pid.as_u32(), exe: app_id(p) }).collect()
    }

    /// Sanctum and what runs it: never touched.
    fn keep(&self, procs: &[Proc]) -> HashSet<u32> {
        let parents: HashMap<u32, u32> =
            self.sys.processes().iter().filter_map(|(pid, p)| Some((pid.as_u32(), p.parent()?.as_u32()))).collect();
        ancestors(procs, &parents, std::process::id())
    }

    /// The exe of a running process, read fresh: outside seals and quiet hours nothing else
    /// refreshes the process list, so an app started since would have no name.
    pub fn exe_of(&mut self, pid: u32) -> Option<String> {
        use sysinfo::ProcessesToUpdate;
        let pid = sysinfo::Pid::from_u32(pid);
        self.sys.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, refresh_kind());
        self.sys.process(pid).map(app_id)
    }

    /// What the watcher's latest snapshot found: whether a flagged app is running.
    pub fn saw_watched(&mut self, running: bool) {
        self.watched_running = running;
    }

    /// The exes this seal closes (minus what the profile opens), or None when nothing is sealed.
    pub fn watch_list(&self) -> Option<HashSet<String>> {
        let seal = self.seal.as_ref()?;
        Some(seal.apps.iter().filter(|a| !seal.opens.contains(*a) && !is_protected(a)).cloned().collect())
    }

    /// The running processes of an exe (pause mode hides their windows).
    pub fn pids_of(&mut self, exe: &str) -> Vec<u32> {
        self.refresh().into_iter().filter(|p| p.exe == exe).map(|p| p.pid).collect()
    }

    /// Closes every process of an exe, never Sanctum or what runs it ("Not now" on a pause).
    pub fn close_exe(&mut self, exe: &str) {
        let procs = self.refresh();
        let keep = self.keep(&procs);
        for p in procs.iter().filter(|p| p.exe == exe && !keep.contains(&p.pid)) {
            if let Some(proc_) = self.sys.process(sysinfo::Pid::from_u32(p.pid)) {
                proc_.kill();
            }
        }
    }

    pub fn is_sealed(&self, exe: &str) -> bool {
        self.seal.as_ref().is_some_and(|s| s.apps.contains(exe))
    }

    /// Names of running apps this seal set would close right now (the pre-flight warning).
    pub fn preview(&mut self, seal: &SealSet) -> Vec<String> {
        let procs = self.refresh();
        let keep = self.keep(&procs);
        let mut exes: Vec<String> = targets(&procs, seal, &keep).into_iter().map(|p| p.exe.clone()).collect();
        exes.sort();
        exes.dedup();
        exes
    }
}

impl Blocker for SystemBlocker {
    fn set_rules(&mut self, seal: SealSet) {
        self.seal = Some(seal);
        self.title_cooldown.clear();
        self.watched_running = true;
        self.scanned_at = None;
    }

    fn block_apps(&mut self) -> Vec<Blocked> {
        let Some(seal) = self.seal.clone() else { return Vec::new() };
        if !self.watched_running && self.scanned_at.is_some_and(|t| t.elapsed() < SCAN_BACKSTOP) {
            return Vec::new();
        }
        self.scanned_at = Some(Instant::now());
        let procs = self.refresh();
        let keep = self.keep(&procs);
        let mut by_exe: BTreeMap<String, Blocked> = BTreeMap::new();
        for p in targets(&procs, &seal, &keep) {
            let killed = self.sys.process(sysinfo::Pid::from_u32(p.pid)).is_some_and(|proc_| proc_.kill());
            let entry = by_exe.entry(p.exe.clone()).or_insert(Blocked { exe: p.exe.clone(), kind: "app", closed: false, left: Vec::new() });
            entry.closed |= killed;
            if !killed {
                entry.left.push(p.pid);
            }
        }
        by_exe.into_values().collect()
    }

    fn check_title(&mut self) -> Option<TitleHit> {
        let seal = self.seal.as_ref()?;
        if seal.titles.is_empty() {
            return None;
        }
        let fg = winutil::foreground()?;
        if fg.pid == std::process::id() {
            return None;
        }
        let keyword = title_hit(&fg.title, &seal.titles)?.to_string();
        winutil::minimize(fg.hwnd);
        // One nudge per window every few seconds, even if it keeps coming back.
        let now = Instant::now();
        let recent = self.title_cooldown.get(&fg.hwnd).is_some_and(|t| now.duration_since(*t) < Duration::from_secs(4));
        self.title_cooldown.insert(fg.hwnd, now);
        if recent {
            return None;
        }
        let exe = self
            .sys
            .process(sysinfo::Pid::from_u32(fg.pid))
            .map(app_id)
            .unwrap_or_default();
        Some(TitleHit { exe, title: fg.title, keyword })
    }

    fn unblock_all(&mut self) {
        self.seal = None;
        self.title_cooldown.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profiles::Rule;

    fn proc_(pid: u32, exe: &str) -> Proc {
        Proc { pid, exe: exe.into() }
    }

    #[test]
    fn the_tick_skips_its_full_scan_until_the_watcher_sees_a_flagged_app() {
        // Race review 2026-12-04: the tick's full scan every second repeated the watcher's.
        let mut b = SystemBlocker::new();
        b.set_rules(SealSet { apps: ["sanctum-test-none.exe".to_string()].into_iter().collect(), ..SealSet::default() });
        b.block_apps();
        let first = b.scanned_at.expect("a new seal scans at once");
        b.saw_watched(false);
        b.block_apps();
        assert_eq!(b.scanned_at, Some(first), "nothing flagged running: no scan");
        b.saw_watched(true);
        b.block_apps();
        assert!(b.scanned_at.is_some_and(|t| t > first), "a flagged app running: scanned");
        // The backstop: a scan at least every SCAN_BACKSTOP whatever the watcher says.
        b.saw_watched(false);
        b.scanned_at = Instant::now().checked_sub(SCAN_BACKSTOP);
        let stale = b.scanned_at;
        b.block_apps();
        assert!(b.scanned_at > stale);
        // New rules scan at once.
        b.set_rules(SealSet::default());
        assert!(b.scanned_at.is_none() && b.watched_running);
    }

    #[cfg(windows)]
    #[test]
    fn an_app_started_since_the_last_scan_has_a_name() {
        // Pause mode names the app in front with exe_of; outside seals nothing else refreshes
        // the list, so a new app had no name and was never paused (race review 2026-12-04).
        let mut b = SystemBlocker::new();
        let mut child = std::process::Command::new("cmd").args(["/c", "ping -n 3 127.0.0.1 >nul"]).spawn().unwrap();
        assert_eq!(b.exe_of(child.id()).as_deref(), Some("cmd.exe"));
        let _ = child.kill();
        let _ = child.wait();
    }

    fn flag(id: i64, kind: &str, value: &str) -> Distraction {
        Distraction { id, kind: kind.into(), value: value.into(), label: None, path: None, allow: Vec::new() }
    }

    fn opens(exes: &[&str]) -> Profile {
        let rules = exes
            .iter()
            .map(|e| Rule { id: 0, profile_id: 1, kind: "launch_app".into(), value: e.to_string(), label: None, path: None })
            .collect();
        Profile { id: 1, name: "P".into(), default_minutes: 60, work_types: vec![], created_at: 0, rules }
    }

    #[test]
    fn closes_flagged_apps_but_never_protected_or_opened_ones() {
        let flags = vec![flag(1, "app", "discord.exe"), flag(2, "app", "explorer.exe"), flag(3, "app", "code.exe"), flag(4, "site", "youtube.com")];
        let seal = SealSet::new(&flags, Some(&opens(&["code.exe"])));
        let procs = vec![proc_(1, "discord.exe"), proc_(2, "discord.exe"), proc_(3, "explorer.exe"), proc_(4, "code.exe"), proc_(5, "notepad.exe")];
        let hit: Vec<_> = targets(&procs, &seal, &HashSet::new()).into_iter().map(|p| p.pid).collect();
        assert_eq!(hit, vec![1, 2]);
        assert_eq!(seal.enforced_count(), 4);
    }

    #[test]
    fn never_touches_sanctum_or_what_runs_it() {
        let seal = SealSet::new(&[flag(1, "app", "node.exe")], None);
        let procs = vec![proc_(5, "windowsterminal.exe"), proc_(6, "powershell.exe"), proc_(7, "node.exe"), proc_(9, "sanctum.exe")];
        // Terminal 5 > PowerShell 6 > npm 7 > Sanctum 9.
        let parents: HashMap<u32, u32> = [(9, 7), (7, 6), (6, 5), (5, 1)].into();
        let keep = ancestors(&procs, &parents, 9);
        assert_eq!(keep, HashSet::from([9, 7, 6, 5]));
        assert!(targets(&procs, &seal, &keep).is_empty());
    }

    #[test]
    fn matches_title_keywords_case_insensitively() {
        let seal = SealSet::new(&[flag(1, "keyword", "shorts"), flag(2, "site", "youtube.com")], None);
        assert_eq!(title_hit("Funny cats - YouTube SHORTS", &seal.titles), Some("shorts"));
        assert_eq!(title_hit("Graph algorithms - YouTube", &seal.titles), None);
    }

    // Mac support, Slice 1 (2026-12-07).
    #[test]
    fn a_flagged_catalog_app_is_sealed_by_its_name_on_either_os() {
        // Flagged on Windows, sealed on a Mac too, and the other way round.
        let seal = SealSet::new(&[flag(1, "app", "discord.exe"), flag(2, "app", "com.valvesoftware.steam")], None);
        for id in ["discord.exe", "com.hnc.discord", "steam.exe", "com.valvesoftware.steam"] {
            assert!(seal.apps.contains(id), "{id}");
        }
        // Counted as the two things you flagged, not four names.
        assert_eq!(seal.enforced_count(), 2);
        let procs = vec![proc_(1, "com.hnc.discord"), proc_(2, "steam.exe"), proc_(3, "com.apple.finder")];
        let hit: Vec<_> = targets(&procs, &seal, &HashSet::new()).into_iter().map(|p| p.pid).collect();
        assert_eq!(hit, vec![1, 2]);
    }

    #[test]
    fn an_app_the_profile_opens_stays_open_under_its_other_name() {
        let seal = SealSet::new(&[flag(1, "app", "com.microsoft.vscode"), flag(2, "app", "discord.exe")], Some(&opens(&["code.exe"])));
        let procs = vec![proc_(1, "com.microsoft.vscode"), proc_(2, "code.exe"), proc_(3, "com.hnc.discord")];
        let hit: Vec<_> = targets(&procs, &seal, &HashSet::new()).into_iter().map(|p| p.pid).collect();
        assert_eq!(hit, vec![3]);
    }

    #[test]
    fn a_custom_app_matches_only_its_own_name() {
        let seal = SealSet::new(&[flag(1, "app", "com.example.custom"), flag(2, "app", "custom.exe")], None);
        assert_eq!(seal.apps, HashSet::from(["com.example.custom".to_string(), "custom.exe".to_string()]));
    }

    #[test]
    fn protects_the_mac_and_sanctum_on_it() {
        for id in [
            "com.apple.finder", "com.apple.dock", "com.apple.loginwindow", "com.apple.systempreferences", "com.apple.activitymonitor",
            "com.apple.controlcenter", "com.apple.notificationcenterui", "com.apple.spotlight", "com.apple.securityagent", "com.apple.voiceover",
            "com.apple.webkit.webcontent", "com.apple.webkit.networking", "app.sanctum.desktop",
        ] {
            assert!(is_protected(id), "{id}");
        }
        // Apple's own apps can still be flagged.
        for id in ["com.apple.music", "com.apple.mobilesms", "com.apple.tv", "com.apple.safari"] {
            assert!(!is_protected(id), "{id}");
        }
    }

    // A typed list keeps the names this OS can use, plus catalog apps under both names; "notes.txt"
    // is shaped like a bundle id, so Windows reads the list exactly as before.
    #[test]
    fn app_lists_keep_this_oss_names_and_catalog_apps() {
        let set = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<HashSet<_>>();
        let got = parse_exes("Zoom.exe, us.zoom.xos; com.1password.1password\nnotes.txt, C:\\x.exe, custom.exe");
        #[cfg(not(target_os = "macos"))]
        assert_eq!(got, set(&["zoom.exe", "us.zoom.xos", "custom.exe"]));
        #[cfg(target_os = "macos")]
        assert_eq!(got, set(&["zoom.exe", "us.zoom.xos", "com.1password.1password", "notes.txt"]));
        // A catalog app named the other OS's way matches under this OS's name.
        assert!(parse_exes("discord.exe").contains("com.hnc.discord"));
    }

    #[test]
    fn protects_windows_and_sanctum() {
        for exe in ["explorer.exe", "msedgewebview2.exe", "sanctum.exe", "dwm.exe"] {
            assert!(is_protected(exe), "{exe}");
        }
        assert!(!is_protected("discord.exe"));
    }
}
