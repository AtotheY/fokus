use fokus::MacApp;
use objc2_app_kit::NSWorkspace;
use serde_json::Value;
use std::{collections::BTreeMap, fs, path::Path, process::Command, sync::Mutex};
use tauri::{AppHandle, Manager};

#[derive(Default)]
pub struct BlockedApp(Mutex<Option<String>>);

#[tauri::command]
pub fn take_blocked_app(app: AppHandle) -> Option<String> {
    app.state::<BlockedApp>().0.lock().unwrap().take()
}

fn validate_quittable_app(id: &str) -> Result<String, String> {
    let bundle_id = id.strip_prefix("app:").unwrap_or(id).trim();
    if bundle_id.is_empty()
        || bundle_id.eq_ignore_ascii_case("io.github.rezayov.nomore")
        || bundle_id.eq_ignore_ascii_case("com.apple.finder")
    {
        return Err("That app cannot be quit from Nomore.".into());
    }
    Ok(bundle_id.to_owned())
}

#[tauri::command]
pub async fn quit_blocked_app(app: AppHandle, id: String) -> Result<(), String> {
    let bundle_id = validate_quittable_app(&id)?;
    let key = format!("app:{bundle_id}");
    {
        let state = app.state::<BlockedApp>();
        let mut blocked = state.0.lock().unwrap();
        if blocked.as_deref() == Some(id.as_str()) || blocked.as_deref() == Some(key.as_str()) {
            *blocked = None;
        }
    }
    if crate::sandbox().is_some() {
        return Ok(());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    app.run_on_main_thread(move || {
        let workspace = NSWorkspace::sharedWorkspace();
        let mut any_failed = false;
        for running in workspace.runningApplications().iter() {
            let matches = running
                .bundleIdentifier()
                .is_some_and(|current| current.to_string().eq_ignore_ascii_case(&bundle_id));
            if matches && !running.isTerminated() && !running.terminate() {
                any_failed = true;
            }
        }
        let result = if any_failed {
            Err("macOS could not quit this app.".into())
        } else {
            Ok(())
        };
        let _ = tx.send(result);
    })
    .map_err(|e| e.to_string())?;
    rx.recv().map_err(|e| e.to_string())?
}

fn collect(dir: &Path, apps: &mut BTreeMap<String, MacApp>, depth: u8) {
    let Ok(files) = fs::read_dir(dir) else { return };
    for entry in files.flatten() {
        let path = entry.path();
        if path.extension().and_then(|v| v.to_str()) == Some("app") {
            let Ok(info) = plist::Value::from_file(path.join("Contents/Info.plist")) else {
                continue;
            };
            let Some(info) = info.as_dictionary() else {
                continue;
            };
            let Some(id) = info
                .get("CFBundleIdentifier")
                .and_then(plist::Value::as_string)
            else {
                continue;
            };
            if id == "io.github.rezayov.nomore" || id == "com.apple.finder" {
                continue;
            }
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            apps.entry(id.into()).or_insert(MacApp {
                id: id.into(),
                name,
            });
        } else if depth > 0 && entry.file_type().is_ok_and(|f| f.is_dir()) {
            collect(&path, apps, depth - 1)
        }
    }
}
#[tauri::command]
pub async fn installed_apps() -> Result<Vec<MacApp>, String> {
    tauri::async_runtime::spawn_blocking(|| {
        let mut apps = BTreeMap::new();
        collect(Path::new("/Applications"), &mut apps, 1);
        collect(Path::new("/System/Applications"), &mut apps, 1);
        if let Some(home) = std::env::var_os("HOME") {
            collect(&Path::new(&home).join("Applications"), &mut apps, 1);
        }
        let mut apps: Vec<_> = apps.into_values().collect();
        apps.sort_by_key(|a| a.name.to_lowercase());
        apps
    })
    .await
    .map_err(|e| e.to_string())
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventSourceSecondsSinceLastEventType(state_id: i32, event_type: u32) -> f64;
}

pub fn foreground_usage() -> Option<String> {
    const COMBINED_SESSION_STATE: i32 = 0;
    const ANY_INPUT_EVENT: u32 = u32::MAX;
    let idle_seconds = unsafe {
        CGEventSourceSecondsSinceLastEventType(COMBINED_SESSION_STATE, ANY_INPUT_EVENT)
    };
    if !(0.0..120.0).contains(&idle_seconds)
        || crate::foreground::display_is_asleep()
        || crate::foreground::screen_is_locked()
    {
        return None;
    }
    objc2::rc::autoreleasepool(|_| {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let bundle = front.bundleIdentifier()?.to_string();
        (front.processIdentifier() != std::process::id() as i32).then_some(bundle)
    })
}

pub fn protect(app: &AppHandle, ids: &Value) {
    let Some(ids) = ids.as_array() else { return };
    if ids.is_empty() || crate::sandbox().is_some() {
        return;
    }
    let ids = ids.clone();
    let handle = app.clone();
    let _ = app.run_on_main_thread(move || {
        let Some(front) = NSWorkspace::sharedWorkspace().frontmostApplication() else {
            return;
        };
        let Some(id) = front.bundleIdentifier() else {
            return;
        };
        let key = format!("app:{id}");
        if let Some(target) = ids.iter().filter_map(Value::as_str).find(|id| id.eq_ignore_ascii_case(&key)) {
            front.hide();
            *handle.state::<BlockedApp>().0.lock().unwrap() = Some(target.to_owned());
            crate::menubar::show(&handle, "blocked-app");
        }
    });
}

#[tauri::command]
pub fn open_game(url: String) -> Result<(), String> {
    let url = url::Url::parse(&url).map_err(|_| "Enter a complete game URL.")?;
    if !matches!(url.scheme(), "https" | "http")
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Choose an http or https game link.".into());
    }
    Command::new("/usr/bin/open")
        .arg(url.as_str())
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_protected_and_empty_app_ids_for_quit() {
        assert!(validate_quittable_app("").is_err());
        assert!(validate_quittable_app("app:").is_err());
        assert!(validate_quittable_app("io.github.rezayov.nomore").is_err());
        assert!(validate_quittable_app("app:io.github.rezayov.nomore").is_err());
        assert!(validate_quittable_app("com.apple.finder").is_err());
        assert!(validate_quittable_app("app:com.apple.finder").is_err());
        assert_eq!(
            validate_quittable_app("app:org.example.social").unwrap(),
            "org.example.social"
        );
        assert_eq!(
            validate_quittable_app("org.example.social").unwrap(),
            "org.example.social"
        );
    }
}
