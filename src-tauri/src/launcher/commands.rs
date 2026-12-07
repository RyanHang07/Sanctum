//! Launching a profile's apps and pages, for the window (see crate::cmd for the layout).

use crate::apps::commands::installed_apps;
use crate::cmd::Text;
use crate::profiles::commands::with_db;
use crate::{apps, launcher, profiles, winutil, Shared};
use std::collections::HashSet;
use tauri::{AppHandle, Manager};

#[tauri::command]
pub async fn launch_profile(app: AppHandle, id: i64) -> Result<launcher::LaunchReport, String> {
    tauri::async_runtime::spawn_blocking(move || launch(&app, id))
        .await
        .text()?
}

fn launch(app: &AppHandle, id: i64) -> Result<launcher::LaunchReport, String> {
    use launcher::Step;
    use tauri_plugin_opener::OpenerExt;

    let shared = app.state::<Shared>();
    let profile = with_db(&shared, |c| profiles::get(c, id))?;
    let procs = launcher::running_processes();
    let running: HashSet<String> = procs.iter().map(|(n, _)| n.clone()).collect();

    // A saved path wins while it still exists; otherwise look the exe up in the app scan, and on
    // a Mac then ask Launch Services, which finds an app by bundle id in any folder (Slice 4).
    let mut scanned: Option<Vec<apps::InstalledApp>> = None;
    let steps = launcher::plan(&profile.rules, &running, |r| {
        if let Some(p) = r.path.as_ref().filter(|p| std::path::Path::new(p).exists()) {
            return Some(p.clone());
        }
        let list = scanned.get_or_insert_with(|| installed_apps(&shared, false));
        let found = list.iter().find(|a| a.exe == r.value).map(|a| a.launch.clone());
        #[cfg(target_os = "macos")]
        let found = found.or_else(|| crate::macapps::app_path_for(&r.value));
        found
    });

    let mut report = launcher::LaunchReport::default();
    for step in steps {
        match step {
            Step::Focus { label, exe } => {
                let pids: Vec<u32> = procs.iter().filter(|(n, _)| *n == exe).map(|(_, p)| *p).collect();
                winutil::focus_process_window(&pids);
                report.focused.push(label);
            }
            Step::OpenApp { label, target, rule_id } => match app.opener().open_path(&target, None::<&str>) {
                Ok(()) => {
                    let _ = with_db(&shared, |c| profiles::set_rule_path(c, rule_id, &target));
                    report.opened.push(label);
                }
                Err(_) => report.failed.push(label),
            },
            Step::OpenUrl { label, url } => match app.opener().open_url(&url, None::<&str>) {
                Ok(()) => report.opened.push(label),
                Err(_) => report.failed.push(label),
            },
            Step::Missing { label } => report.missing.push(label),
        }
    }
    Ok(report)
}
