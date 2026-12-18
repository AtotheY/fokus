use crate::{
    browser::{self, BrowserScan, BrowserWindow},
    menubar,
};
use chrono::Local;
use fokus::{hostnames, Rules};
use objc2_app_kit::{
    NSWindow, NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowOrderingMode,
};
use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::{CGDisplayBounds, CGMainDisplayID};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, HashMap},
    os::unix::net::UnixStream,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

const CHECK_INTERVAL: Duration = Duration::from_millis(300);

struct Policy {
    sites: BTreeMap<String, String>,
    end: i64,
}

impl Policy {
    fn new(sites: Vec<String>, end: i64) -> Self {
        let mut names = BTreeMap::new();
        for site in sites {
            for name in hostnames(std::slice::from_ref(&site)) {
                names.entry(name).or_insert_with(|| site.clone());
            }
            names.insert(site.clone(), site);
        }
        Self { sites: names, end }
    }

    fn site(&self, host: &str) -> Option<&str> {
        let mut name = host;
        loop {
            if let Some(site) = self.sites.get(name) {
                return Some(site);
            }
            name = name.split_once('.')?.1;
        }
    }
}

struct Monitor(mpsc::Sender<Option<Policy>>);

fn active_sites(state: &Value) -> Vec<String> {
    serde_json::from_value::<Rules>(state["rules"].clone())
        .map(|rules| rules.blocked(Local::now()))
        .unwrap_or_default()
}

pub fn update(app: &AppHandle, state: &Value) {
    if let Some(monitor) = app.try_state::<Monitor>() {
        let policy = state["sessionEnd"].as_i64().and_then(|end| {
            let sites = active_sites(state);
            (!sites.is_empty()).then(|| Policy::new(sites, end))
        });
        let _ = monitor.0.send(policy);
    }
}

#[derive(Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
struct BlockedPage {
    site: String,
    host: String,
    session_end: i64,
}

struct Cover {
    window: WebviewWindow,
    page: BlockedPage,
    frame: CGRect,
    window_frame: CGRect,
    pid: i32,
    window_id: u32,
}

#[derive(Default)]
struct Covers {
    windows: HashMap<u32, Cover>,
    next_label: u64,
    request: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayCheck {
    app_path: String,
    accessibility_allowed: bool,
    helper_connected: bool,
    session_active: bool,
    blocked_sites: usize,
    browser_windows: usize,
    readable_tabs: usize,
    matching_tabs: usize,
    visible_overlays: usize,
}

#[tauri::command]
pub async fn check_website_overlays(app: AppHandle) -> Result<OverlayCheck, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let executable = std::env::current_exe().map_err(|error| error.to_string())?;
        let app_path = executable
            .ancestors()
            .nth(3)
            .filter(|path| path.extension().is_some_and(|ext| ext == "app"))
            .unwrap_or(&executable)
            .display()
            .to_string();
        let state = UnixStream::connect(crate::socket_path())
            .ok()
            .and_then(|stream| fokus::query(stream, &serde_json::json!({"type":"status"})).ok());
        let accessibility_allowed = browser::authorized();
        let snapshot = if accessibility_allowed {
            BrowserScan::default().snapshot()
        } else {
            Default::default()
        };
        let end = state
            .as_ref()
            .and_then(|state| state["sessionEnd"].as_i64())
            .unwrap_or(0);
        let sites = state.as_ref().map(active_sites).unwrap_or_default();
        let blocked_sites = sites.len();
        let policy = Policy::new(sites, end);
        let hosts = snapshot
            .windows
            .iter()
            .filter_map(|window| window.host.as_deref());
        let windows: Vec<_> = app
            .state::<Mutex<Covers>>()
            .lock()
            .unwrap()
            .windows
            .iter()
            .map(|(&target, cover)| (target, cover.window_id))
            .collect();
        Ok(OverlayCheck {
            app_path,
            accessibility_allowed,
            helper_connected: state.as_ref().is_some_and(|state| state["ready"] == true),
            session_active: end > Local::now().timestamp(),
            blocked_sites,
            browser_windows: snapshot.visible,
            readable_tabs: hosts.clone().count(),
            matching_tabs: hosts.filter(|host| policy.site(host).is_some()).count(),
            visible_overlays: browser::ordered_overlays(&windows),
        })
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn request_website_break(window: WebviewWindow) -> Result<(), String> {
    let app = window.app_handle();
    let state = app.state::<Mutex<Covers>>();
    let mut covers = state.lock().unwrap();
    let site = covers
        .windows
        .values()
        .find(|cover| cover.window.label() == window.label())
        .map(|cover| cover.page.site.clone())
        .ok_or("The website block has ended.")?;
    covers.request = Some(site);
    drop(covers);
    menubar::show(app, "website-break");
    Ok(())
}

#[tauri::command]
pub async fn close_blocked_tab(window: WebviewWindow) -> Result<(), String> {
    let app = window.app_handle();
    let (pid, window_frame) = {
        let state = app.state::<Mutex<Covers>>();
        let covers = state.lock().unwrap();
        covers
            .windows
            .values()
            .find(|cover| cover.window.label() == window.label())
            .map(|cover| (cover.pid, cover.window_frame))
            .ok_or("The website block has ended.")?
    };
    if crate::sandbox().is_some() {
        return Ok(());
    }
    tauri::async_runtime::spawn_blocking(move || browser::close_tab(pid, window_frame))
        .await
        .map_err(|error| error.to_string())?
}

#[tauri::command]
pub fn take_website_request(app: AppHandle) -> Option<String> {
    app.state::<Mutex<Covers>>().lock().unwrap().request.take()
}

pub fn install(app: &AppHandle) {
    app.manage(Mutex::new(Covers::default()));
    if crate::sandbox().is_some() {
        return;
    }
    let (tx, rx) = mpsc::channel::<Option<Policy>>();
    app.manage(Monitor(tx));
    let handle = app.clone();
    std::thread::spawn(move || {
        let mut scan = BrowserScan::default();
        let mut policy: Option<Policy> = None;
        let mut showed_cover = false;
        let queued = Arc::new(AtomicBool::new(false));
        loop {
            if policy
                .as_ref()
                .is_some_and(|policy| policy.end <= Local::now().timestamp())
            {
                policy = None;
            }
            let authorized = policy.is_some() && browser::authorized();
            let pages = if authorized {
                let policy = policy.as_ref().unwrap();
                scan.snapshot()
                    .windows
                    .into_iter()
                    .filter_map(|window| {
                        let host = window.host.as_ref()?;
                        let site = policy.site(host)?;
                        let page = BlockedPage {
                            site: site.into(),
                            host: host.clone(),
                            session_end: policy.end,
                        };
                        Some((window, page))
                    })
                    .collect::<Vec<_>>()
            } else {
                Vec::new()
            };
            if (showed_cover || !pages.is_empty()) && !queued.swap(true, Ordering::AcqRel) {
                showed_cover = !pages.is_empty();
                let app = handle.clone();
                let pending = queued.clone();
                if handle
                    .run_on_main_thread(move || {
                        reconcile(&app, pages);
                        pending.store(false, Ordering::Release);
                    })
                    .is_err()
                {
                    break;
                }
            }

            let next = if policy.is_some() {
                let interval = if authorized {
                    CHECK_INTERVAL
                } else {
                    Duration::from_secs(2)
                };
                match rx.recv_timeout(interval) {
                    Ok(policy) => Some(policy),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => None,
                }
            } else if showed_cover {
                // A previously queued UI update may still need to remove its covers.
                match rx.recv_timeout(CHECK_INTERVAL) {
                    Ok(policy) => Some(policy),
                    Err(mpsc::RecvTimeoutError::Timeout) => continue,
                    Err(mpsc::RecvTimeoutError::Disconnected) => None,
                }
            } else {
                rx.recv().ok()
            };
            let Some(next) = next else { break };
            policy = rx.try_iter().last().unwrap_or(next);
        }
    });
}

fn reconcile(app: &AppHandle, pages: Vec<(BrowserWindow, BlockedPage)>) {
    let state = app.state::<Mutex<Covers>>();
    let mut covers = state.lock().unwrap();
    covers.windows.retain(|id, cover| {
        let keep = pages.iter().any(|(window, _)| window.id == *id);
        if !keep {
            if let Ok(ptr) = cover.window.ns_window() {
                unsafe { &*ptr.cast::<NSWindow>() }.orderOut(None);
            }
            let _ = cover.window.destroy();
        }
        keep
    });
    for (target, page) in pages {
        if !covers.windows.contains_key(&target.id) {
            covers.next_label += 1;
            let label = format!("website-cover-{}", covers.next_label);
            match create_cover(app, label, &target, &page) {
                Ok(cover) => {
                    covers.windows.insert(target.id, cover);
                }
                Err(error) => {
                    eprintln!("Could not open a website overlay: {error}");
                }
            }
        }
        if let Some(cover) = covers.windows.get_mut(&target.id) {
            if cover.page != page && cover.window.eval(page_script(&page, true)).is_ok() {
                cover.page = page;
            }
            place_cover(cover, &target);
        }
    }
}

fn page_script(page: &BlockedPage, update: bool) -> String {
    let json = serde_json::to_string(page).expect("website page serialization");
    let mut script = format!("window.nomoreWebsiteOverlay = {json};");
    if update {
        script.push_str("window.dispatchEvent(new Event('nomore-website-overlay'));");
    }
    script
}

fn create_cover(
    app: &AppHandle,
    label: String,
    target: &BrowserWindow,
    page: &BlockedPage,
) -> tauri::Result<Cover> {
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::App("index.html".into()))
        .title("Nomore website block")
        .visible(false)
        .focused(false)
        .focusable(false)
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .accept_first_mouse(true)
        .initialization_script(page_script(page, false))
        .build()?;
    let ptr = window.ns_window()?;
    let native = unsafe { &*ptr.cast::<NSWindow>() };
    native.setExcludedFromWindowsMenu(true);
    native.setHidesOnDeactivate(false);
    native.setMovable(false);
    native.setAnimationBehavior(NSWindowAnimationBehavior::None);
    let mut behavior = NSWindowCollectionBehavior::CanJoinAllSpaces
        | NSWindowCollectionBehavior::FullScreenAuxiliary
        | NSWindowCollectionBehavior::Stationary
        | NSWindowCollectionBehavior::IgnoresCycle;
    if objc2::available!(macos = 13.0) {
        behavior |= NSWindowCollectionBehavior::CanJoinAllApplications;
    }
    native.setCollectionBehavior(behavior);
    native.setFrame_display(screen_frame(target.frame), true);
    Ok(Cover {
        window_id: native.windowNumber() as u32,
        window,
        page: page.clone(),
        frame: target.frame,
        window_frame: target.window_frame,
        pid: target.pid,
    })
}

fn screen_frame(rect: CGRect) -> CGRect {
    let height = CGDisplayBounds(CGMainDisplayID()).size.height;
    CGRect::new(
        CGPoint::new(rect.origin.x, height - rect.origin.y - rect.size.height),
        rect.size,
    )
}

fn place_cover(cover: &mut Cover, target: &BrowserWindow) {
    cover.pid = target.pid;
    cover.window_frame = target.window_frame;
    let Ok(ptr) = cover.window.ns_window() else {
        return;
    };
    let native = unsafe { &*ptr.cast::<NSWindow>() };
    if cover.frame != target.frame {
        native.setFrame_display(screen_frame(target.frame), true);
        cover.frame = target.frame;
    }
    if native.level() != target.level as isize {
        native.setLevel(target.level as isize);
    }
    // Ordering at the browser's own level lets other windows cover it normally.
    native.orderWindow_relativeTo(NSWindowOrderingMode::Above, target.id as isize);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn routes_aliases_and_subdomains_to_the_matching_unlock_target() {
        let policy = Policy::new(
            vec![
                "reddit.com".into(),
                "example.com".into(),
                "m.example.com".into(),
            ],
            100,
        );
        assert_eq!(policy.site("old.reddit.com"), Some("reddit.com"));
        assert_eq!(policy.site("sub.redd.it"), Some("reddit.com"));
        assert_eq!(policy.site("a.m.example.com"), Some("m.example.com"));
        assert_eq!(policy.site("www.example.com"), Some("example.com"));
        assert_eq!(policy.site("notexample.com"), None);
        assert_eq!(policy.site("example.com.other.net"), None);
    }
}
