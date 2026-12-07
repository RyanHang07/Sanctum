//! What names an app (Mac support, Slice 1, 2026-12-07). Windows names an app by its lowercase
//! exe name ("discord.exe"); a Mac by the lowercase bundle id of the outermost .app a process
//! runs from ("com.hnc.discord", so its helper processes count as Discord too).
//!
//! Both kinds are valid on both OSes: distractions, profiles and rules sync between devices, so
//! a Mac's id reaches Windows and the other way round. An id only matches on its own OS, except
//! where the catalog (src/data/catalog.json) knows the app on both: an item's exe names and Mac
//! ids are one app, so flagging Discord on either seals it on both. Mirrored by src/lib/appId.ts.

use std::collections::HashMap;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
}

/// The OS this build runs on.
pub const fn this_os() -> Os {
    if cfg!(target_os = "macos") {
        Os::Mac
    } else {
        Os::Windows
    }
}

/// Which OS an app id belongs to, or None if it isn't one. Expects a normalized id: an exe name
/// with no path, or a bundle id of two or more segments of a-z, 0-9, "-" and "_", at most 255
/// characters. ".exe" wins: "com.example.exe" is a Windows name. Exe names may have spaces
/// ("Discord PTB.exe"), as before.
pub fn os_of(id: &str) -> Option<Os> {
    if id.ends_with(".exe") {
        let ok = id.len() > 4 && !id.contains(['/', '\\', ':']) && id == id.to_lowercase();
        return ok.then_some(Os::Windows);
    }
    let segment = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_');
    let ok = id.len() <= 255 && id.split('.').count() >= 2 && id.split('.').all(segment);
    ok.then_some(Os::Mac)
}

/// A typed or reported app id, trimmed and lowercased, if it is one.
pub fn normalize(raw: &str) -> Option<String> {
    let id = raw.trim().to_lowercase();
    os_of(&id).map(|_| id)
}

/// One catalog app: its label and its names on each OS.
struct Group {
    label: String,
    ids: Vec<String>,
}

/// The catalog's apps, and each id's group.
fn catalog() -> &'static (Vec<Group>, HashMap<String, usize>) {
    static CATALOG: OnceLock<(Vec<Group>, HashMap<String, usize>)> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let json: serde_json::Value = serde_json::from_str(include_str!("../../src/data/catalog.json")).unwrap_or_default();
        let mut groups = Vec::new();
        let mut index = HashMap::new();
        for (key, it) in json["items"].as_object().into_iter().flatten() {
            let mut ids: Vec<String> = Vec::new();
            for field in ["app", "macApp"] {
                ids.extend(it[field].as_str().and_then(normalize));
            }
            for field in ["apps", "macApps"] {
                ids.extend(it[field].as_array().into_iter().flatten().filter_map(|v| v.as_str()).filter_map(normalize));
            }
            if ids.is_empty() {
                continue;
            }
            for id in &ids {
                index.insert(id.clone(), groups.len());
            }
            groups.push(Group { label: it["label"].as_str().unwrap_or(key).to_string(), ids });
        }
        (groups, index)
    })
}

fn group(id: &str) -> Option<&'static Group> {
    let (groups, index) = catalog();
    index.get(id).map(|&i| &groups[i])
}

/// Every id the catalog knows as the same app, this one included. Just [id] when it isn't known.
pub fn aliases(id: &str) -> Vec<String> {
    group(id).map(|g| g.ids.clone()).unwrap_or_else(|| vec![id.to_string()])
}

/// Whether two ids are the same app.
pub fn same_app(a: &str, b: &str) -> bool {
    a == b || group(a).is_some_and(|g| g.ids.iter().any(|i| i == b))
}

/// The id this OS knows the app by: itself if it's this OS's kind, else its catalog alias for
/// this OS, else None (a custom app from the other OS).
pub fn on_os(id: &str, os: Os) -> Option<String> {
    if os_of(id) == Some(os) {
        return Some(id.to_string());
    }
    group(id)?.ids.iter().find(|i| os_of(i) == Some(os)).cloned()
}

/// Whether the catalog lists this as a Mac app id (typed text that looks like a domain is an app
/// only then).
pub fn is_catalog_mac_id(id: &str) -> bool {
    os_of(id) == Some(Os::Mac) && group(id).is_some()
}

/// A name for people: the catalog's label, else the exe without ".exe" or the bundle id's last
/// segment, capitalized.
pub fn label(id: &str) -> String {
    if let Some(g) = group(id) {
        return g.label.clone();
    }
    let stem = match os_of(id) {
        Some(Os::Mac) => id.rsplit('.').next().unwrap_or(id),
        _ => id.trim_end_matches(".exe"),
    };
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exe_names_are_windows_and_bundle_ids_are_mac() {
        assert_eq!(os_of("discord.exe"), Some(Os::Windows));
        assert_eq!(os_of("a.exe"), Some(Os::Windows));
        assert_eq!(os_of("com.hnc.discord"), Some(Os::Mac));
        assert_eq!(os_of("notion.id"), Some(Os::Mac));
        assert_eq!(os_of("org.mozilla.firefox"), Some(Os::Mac));
        assert_eq!(os_of("io.gitlab.librewolf-community"), Some(Os::Mac));
        assert_eq!(os_of("com.example.my_app"), Some(Os::Mac));
        // ".exe" wins over looking like a bundle id.
        assert_eq!(os_of("com.example.exe"), Some(Os::Windows));
    }

    #[test]
    fn anything_else_is_not_an_app() {
        for id in [
            "", ".exe", "discord", "com", ".com.x", "com.x.", "com..x", "com.hnc discord", "c:\\apps\\a.exe", "apps/a.exe", "com.x/y", "com.hnc.Discord",
            "über.app.x",
        ] {
            assert_eq!(os_of(id), None, "{id:?}");
        }
        assert_eq!(os_of(&format!("com.{}", "a".repeat(260))), None);
    }

    #[test]
    fn normalizing_trims_and_folds_case_and_checks() {
        assert_eq!(normalize("  Discord.EXE ").as_deref(), Some("discord.exe"));
        assert_eq!(normalize("com.hnc.Discord").as_deref(), Some("com.hnc.discord"));
        assert_eq!(normalize("C:\\Apps\\a.exe"), None);
        assert_eq!(normalize("not an app"), None);
        assert_eq!(normalize(""), None);
    }

    #[test]
    fn the_catalog_links_an_apps_names_on_both_oses() {
        let mut a = aliases("discord.exe");
        a.sort();
        assert_eq!(a, ["com.hnc.discord", "discord.exe"]);
        let mut a = aliases("com.microsoft.vscode");
        a.sort();
        assert_eq!(a, ["code.exe", "com.microsoft.vscode"]);
        assert_eq!(aliases("custom.exe"), ["custom.exe"]);
        assert_eq!(aliases("com.example.custom"), ["com.example.custom"]);
        assert!(same_app("discord.exe", "com.hnc.discord"));
        assert!(same_app("com.hnc.discord", "discord.exe"));
        assert!(same_app("custom.exe", "custom.exe"));
        assert!(!same_app("discord.exe", "steam.exe"));
        assert!(!same_app("discord.exe", "com.valvesoftware.steam"));
    }

    #[test]
    fn every_catalog_app_has_a_name_on_both_oses() {
        for exe in ["code.exe", "notion.exe", "zoom.exe", "discord.exe", "spotify.exe", "steam.exe"] {
            let mac = on_os(exe, Os::Mac).unwrap_or_else(|| panic!("{exe} has no Mac id"));
            assert_eq!(os_of(&mac), Some(Os::Mac), "{mac}");
            assert!(is_catalog_mac_id(&mac), "{mac}");
            assert_eq!(on_os(&mac, Os::Windows).as_deref(), Some(exe));
        }
    }

    #[test]
    fn an_id_on_its_own_os_is_itself_and_a_custom_app_from_the_other_is_none() {
        assert_eq!(on_os("custom.exe", Os::Windows).as_deref(), Some("custom.exe"));
        assert_eq!(on_os("custom.exe", Os::Mac), None);
        assert_eq!(on_os("com.example.custom", Os::Mac).as_deref(), Some("com.example.custom"));
        assert_eq!(on_os("com.example.custom", Os::Windows), None);
        assert!(!is_catalog_mac_id("com.example.custom"));
        assert!(!is_catalog_mac_id("discord.exe"));
    }

    #[test]
    fn labels_read_as_names() {
        assert_eq!(label("code.exe"), "VS Code");
        assert_eq!(label("com.microsoft.vscode"), "VS Code");
        assert_eq!(label("com.hnc.discord"), "Discord");
        assert_eq!(label("obsidian.exe"), "Obsidian");
        assert_eq!(label("com.example.focusapp"), "Focusapp");
        assert_eq!(label("md.obsidian"), "Obsidian");
    }
}
