//! Opens a profile's launch set. Apps that are already running are focused
//! instead of started twice; URLs always open in the default browser.

use crate::appid::{self, Os};
use crate::profiles::Rule;
use serde::Serialize;
use std::collections::HashSet;

pub(crate) mod commands;

#[derive(Debug, PartialEq)]
pub enum Step {
    Focus { label: String, exe: String },
    OpenApp { label: String, target: String, rule_id: i64 },
    OpenUrl { label: String, url: String },
    Missing { label: String },
}

#[derive(Serialize, Default, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LaunchReport {
    pub opened: Vec<String>,
    pub focused: Vec<String>,
    /// Apps in the launch set that are not installed (or moved).
    pub missing: Vec<String>,
    pub failed: Vec<String>,
}

pub fn label(rule: &Rule) -> String {
    rule.label.clone().unwrap_or_else(|| match rule.kind.as_str() {
        "launch_url" => rule.value.split("://").nth(1).unwrap_or(&rule.value).trim_end_matches('/').to_string(),
        _ if appid::os_of(&rule.value) == Some(Os::Mac) => appid::label(&rule.value),
        _ => rule.value.trim_end_matches(".exe").to_string(),
    })
}

/// Decides what to do for each launch rule on this OS.
pub fn plan(rules: &[Rule], running: &HashSet<String>, resolve: impl FnMut(&Rule) -> Option<String>) -> Vec<Step> {
    plan_for(appid::this_os(), rules, running, resolve)
}

/// Decides what to do for each launch rule on `os`. `running` holds its lowercase app ids;
/// `resolve` finds a launch target for an app rule (saved path, else the app scan), asked with
/// the app's id on `os`. Profiles sync (Slice 1, 2026-12-07): a catalog app named by the other
/// OS's id opens under this one's, and a custom app from the other OS is left out, not missing.
pub fn plan_for(os: Os, rules: &[Rule], running: &HashSet<String>, mut resolve: impl FnMut(&Rule) -> Option<String>) -> Vec<Step> {
    rules
        .iter()
        .filter_map(|r| {
            let label = label(r);
            match r.kind.as_str() {
                "launch_url" => Some(Step::OpenUrl { label, url: r.value.clone() }),
                "launch_app" => {
                    let id = appid::on_os(&r.value, os)?;
                    // Named as this OS knows it: "notion.id" reads "Notion" on a Mac.
                    let local = Rule { value: id.clone(), ..r.clone() };
                    let label = self::label(&local);
                    if running.contains(&id) {
                        return Some(Step::Focus { label, exe: id });
                    }
                    Some(match resolve(&local) {
                        Some(target) => Step::OpenApp { label, target, rule_id: r.id },
                        None => Step::Missing { label },
                    })
                }
                _ => None,
            }
        })
        .collect()
}

/// Lowercase exe names of running processes, with their pids.
pub fn running_processes() -> Vec<(String, u32)> {
    use sysinfo::{ProcessesToUpdate, System};
    let mut sys = System::new();
    sys.refresh_processes_specifics(ProcessesToUpdate::All, true, crate::blocker::refresh_kind());
    sys.processes()
        .iter()
        .map(|(pid, p)| (crate::blocker::app_id(p), pid.as_u32()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(id: i64, kind: &str, value: &str, label: Option<&str>) -> Rule {
        Rule { id, profile_id: 1, kind: kind.into(), value: value.into(), label: label.map(Into::into), path: None }
    }

    #[test]
    fn plans_focus_open_and_missing() {
        let rules = vec![
            rule(1, "launch_app", "code.exe", Some("VS Code")),
            rule(2, "launch_app", "notion.exe", Some("Notion")),
            rule(3, "launch_url", "https://leetcode.com/problemset/", Some("LeetCode")),
            rule(4, "launch_app", "zoom.exe", None),
            rule(5, "domain", "youtube.com", None),
        ];
        let running: HashSet<String> = ["code.exe".to_string()].into();
        let steps = plan_for(Os::Windows, &rules, &running, |r| (r.value == "notion.exe").then(|| "C:\\Notion.lnk".to_string()));
        assert_eq!(
            steps,
            vec![
                Step::Focus { label: "VS Code".into(), exe: "code.exe".into() },
                Step::OpenApp { label: "Notion".into(), target: "C:\\Notion.lnk".into(), rule_id: 2 },
                Step::OpenUrl { label: "LeetCode".into(), url: "https://leetcode.com/problemset/".into() },
                Step::Missing { label: "zoom".into() },
            ]
        );
    }

    // Mac support, Slice 1 (2026-12-07): profiles sync, so a profile made on Windows opens on a
    // Mac and the other way round.
    #[test]
    fn a_catalog_app_opens_under_this_oss_name() {
        let rules = vec![rule(1, "launch_app", "code.exe", Some("VS Code")), rule(2, "launch_app", "notion.exe", None)];
        let running: HashSet<String> = ["com.microsoft.vscode".to_string()].into();
        let mut asked = Vec::new();
        let steps = plan_for(Os::Mac, &rules, &running, |r| {
            asked.push(r.value.clone());
            Some("/Applications/Notion.app".to_string())
        });
        assert_eq!(
            steps,
            vec![
                Step::Focus { label: "VS Code".into(), exe: "com.microsoft.vscode".into() },
                Step::OpenApp { label: "Notion".into(), target: "/Applications/Notion.app".into(), rule_id: 2 },
            ]
        );
        // The app scan is asked for the Mac's name of the app.
        assert_eq!(asked, ["notion.id"]);
    }

    #[test]
    fn a_custom_app_from_the_other_os_is_left_out_not_missing() {
        let rules = vec![rule(1, "launch_app", "com.example.custom", None), rule(2, "launch_app", "custom.exe", None)];
        let steps = plan_for(Os::Windows, &rules, &HashSet::new(), |_| None);
        assert_eq!(steps, vec![Step::Missing { label: "custom".into() }]);
        let steps = plan_for(Os::Mac, &rules, &HashSet::new(), |_| None);
        assert_eq!(steps, vec![Step::Missing { label: "Custom".into() }]);
    }

    #[test]
    fn a_mac_app_reads_as_its_name() {
        assert_eq!(label(&rule(1, "launch_app", "com.hnc.discord", None)), "Discord");
        assert_eq!(label(&rule(1, "launch_app", "md.obsidian", None)), "Obsidian");
    }

    #[test]
    fn labels_fall_back_to_value() {
        assert_eq!(label(&rule(1, "launch_url", "https://github.com/", None)), "github.com");
        assert_eq!(label(&rule(1, "launch_app", "steam.exe", None)), "steam");
    }
}
