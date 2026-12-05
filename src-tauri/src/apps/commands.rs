//! Installed apps and their icons, for the window (see crate::cmd for the layout).

use crate::cmd::Text;
use crate::engine::Locked;
use crate::{apps, Shared};
use std::sync::Mutex;
use tauri::{AppHandle, Manager};

pub(crate) fn installed_apps(shared: &Shared, refresh: bool) -> Vec<apps::InstalledApp> {
    cached_scan(&shared.apps, refresh, apps::scan)
}

/// The cached app list, scanning only when asked or empty. The scan takes seconds and runs
/// outside the lock (2026-11-17): the engine tick and preview_seal read app names through it.
fn cached_scan<T: Clone>(cache: &Mutex<Option<Vec<T>>>, refresh: bool, scan: impl FnOnce() -> Vec<T>) -> Vec<T> {
    if !refresh {
        if let Some(list) = cache.locked().as_ref() {
            return list.clone();
        }
    }
    let list = scan();
    *cache.locked() = Some(list.clone());
    list
}

#[tauri::command]
pub async fn list_installed_apps(app: AppHandle, refresh: bool) -> Result<Vec<apps::InstalledApp>, String> {
    tauri::async_runtime::spawn_blocking(move || installed_apps(&app.state::<Shared>(), refresh))
        .await
        .text()
}

#[tauri::command]
pub async fn app_icon(app: AppHandle, path: String) -> Result<Option<String>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let shared = app.state::<Shared>();
        if let Some(hit) = shared.icons.locked().get(&path) {
            return hit.clone();
        }
        let icon = apps::icon_data_url(&path);
        shared.icons.locked().insert(path, icon.clone());
        icon
    })
    .await
    .text()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_app_scan_runs_outside_the_cache_lock() {
        let cache: Mutex<Option<Vec<i32>>> = Mutex::new(None);
        // While scanning, the cache can still be read (the engine tick's app names).
        let list = cached_scan(&cache, false, || {
            assert!(cache.try_lock().is_ok(), "the lock is free during the scan");
            vec![1, 2]
        });
        assert_eq!(list, vec![1, 2]);
        // Cached: no second scan unless asked.
        assert_eq!(cached_scan(&cache, false, || unreachable!()), vec![1, 2]);
        assert_eq!(cached_scan(&cache, true, || vec![3]), vec![3]);
    }
}
