use crate::{query, socket_path};
use chrono::{Local, TimeZone};
use serde_json::{json, Value};
use std::{
    os::unix::net::UnixStream,
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
use tauri::{
    menu::{Menu, MenuItem, PredefinedMenuItem},
    tray::TrayIconBuilder,
    App, AppHandle, Manager,
};

pub struct PomodoroAlarm(pub AtomicBool);

impl Default for PomodoroAlarm {
    fn default() -> Self {
        Self(AtomicBool::new(true))
    }
}

#[tauri::command]
pub fn set_pomodoro_alarm(app: AppHandle, enabled: bool) {
    app.state::<PomodoroAlarm>()
        .0
        .store(enabled, Ordering::Relaxed);
}

#[tauri::command]
pub fn play_pomodoro_alarm(kind: String) -> Result<(), String> {
    if crate::sandbox().is_some() {
        return Ok(());
    }
    ring_alarm(&kind);
    Ok(())
}

fn ring_alarm(kind: &str) {
    if crate::sandbox().is_some() {
        return;
    }
    let sound = match kind {
        "break" => "/System/Library/Sounds/Glass.aiff",
        "complete" => "/System/Library/Sounds/Ping.aiff",
        _ => "/System/Library/Sounds/Hero.aiff",
    };
    let _ = Command::new("/usr/bin/afplay").arg(sound).spawn();
}

fn notify_pomodoro(app: &AppHandle, kind: &str, message: &str) {
    if app.state::<PomodoroAlarm>().0.load(Ordering::Relaxed) {
        ring_alarm(kind);
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('fokus-pomodoro',{{detail:{{kind:{},message:{}}}}}))",
            json!(kind),
            json!(message)
        ));
    }
    if crate::sandbox().is_none() {
        let body = message.to_owned();
        std::thread::spawn(move || {
            let script = "on run argv\ndisplay notification (item 1 of argv) with title \"Nomore Pomodoro\"\nend run";
            let _ = Command::new("/usr/bin/osascript")
                .args(["-e", script, "--", &body])
                .status();
        });
    }
}

#[derive(Clone, PartialEq, Eq)]
struct PomodoroPhase {
    kind: String,
    session: u64,
    sessions: u64,
    phase_start: i64,
    phase_end: i64,
    end: i64,
}

fn read_pomodoro(state: &Value) -> Option<PomodoroPhase> {
    let pomo = state.get("pomodoro")?;
    if pomo.is_null() {
        return None;
    }
    Some(PomodoroPhase {
        kind: pomo["kind"].as_str()?.to_owned(),
        session: pomo["session"].as_u64()?,
        sessions: pomo["sessions"].as_u64()?,
        phase_start: pomo["phaseStart"].as_i64()?,
        phase_end: pomo["phaseEnd"].as_i64()?,
        end: pomo["end"].as_i64()?,
    })
}

pub struct Refresh(mpsc::SyncSender<()>);
pub fn refresh(app: &AppHandle) {
    if let Some(signal) = app.try_state::<Refresh>() {
        let _ = signal.0.try_send(());
    }
}

pub fn show(app: &AppHandle, action: &str) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = app.set_activation_policy(tauri::ActivationPolicy::Regular);
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('fokus-menu',{{detail:{}}}))",
            json!(action)
        ));
    }
}

fn clock(timestamp: i64) -> String {
    Local
        .timestamp_opt(timestamp, 0)
        .single()
        .map(|t| t.format("%-I:%M %p").to_string())
        .unwrap_or_default()
}
fn active_break_end(state: &Value, now: i64) -> Option<i64> {
    let continuous = state["continuous"] == true;
    let session_end = state["sessionEnd"].as_i64().unwrap_or(0);
    if !continuous && session_end <= now {
        return None;
    }
    let cap = if continuous { i64::MAX } else { session_end };
    let whole = state["rules"]["breakUntil"]
        .as_i64()
        .filter(|&t| t > now)
        .map(|t| t.min(cap));
    let site_min = state["rules"]["siteBreaks"]
        .as_object()
        .into_iter()
        .flat_map(|m| m.values())
        .filter_map(Value::as_i64)
        .filter(|&t| t > now)
        .map(|t| t.min(cap))
        .min();
    match (whole, site_min) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (Some(a), None) | (None, Some(a)) => Some(a),
        (None, None) => None,
    }
}

fn format_countdown(secs: i64) -> String {
    let s = secs.max(0);
    format!("{}:{:02}", s / 60, s % 60)
}

fn notify_quiet_warning(app: &AppHandle, remaining_secs: i64) {
    let msg = format!(
        "{remaining_secs} seconds left before blocking resumes. Save any drafts."
    );
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.eval(format!(
            "window.dispatchEvent(new CustomEvent('fokus-break-warning',{{detail:{{remaining:{},message:{}}}}}))",
            json!(remaining_secs),
            json!(msg)
        ));
    }
    if crate::sandbox().is_none() {
        let body = msg;
        std::thread::spawn(move || {
            let script = "on run argv\ndisplay notification (item 1 of argv) with title \"Nomore\"\nend run";
            let _ = Command::new("/usr/bin/osascript")
                .args(["-e", script, "--", &body])
                .status();
        });
    }
}

pub fn block_now(app: &AppHandle) {
    let handle = app.clone();
    std::thread::spawn(move || {
        let store = handle.state::<crate::Store>();
        let _guard = store.0.lock().unwrap();
        let Ok(stream) = UnixStream::connect(socket_path()) else {
            return;
        };
        let Ok(state) = query(stream, &json!({"type": "status"})) else {
            return;
        };
        if state["rules"]["breakUntil"].as_i64().unwrap_or(0) > state["now"].as_i64().unwrap_or(0) {
            if let Ok(s) = UnixStream::connect(socket_path()) {
                let _ = query(s, &json!({"type": "resume", "site": Value::Null}));
            }
        }
        if let Some(map) = state["rules"]["siteBreaks"].as_object() {
            let now = state["now"].as_i64().unwrap_or(0);
            for (key, val) in map {
                if val.as_i64().unwrap_or(0) > now {
                    if let Ok(s) = UnixStream::connect(socket_path()) {
                        let _ = query(s, &json!({"type": "resume", "site": key}));
                    }
                }
            }
        }
        drop(_guard);
        refresh(&handle);
        if let Some(window) = handle.get_webview_window("main") {
            let _ = window.eval("window.dispatchEvent(new CustomEvent('fokus-menu',{detail:'reopen'}))");
        }
    });
}

fn labels(state: &Value) -> (String, &'static str) {
    if state["ready"] != true || !state["problem"].is_null() {
        return ("Setup required".into(), "Open blocker setup");
    }
    let now = state["now"].as_i64().unwrap_or(0);
    let end = state["sessionEnd"].as_i64().unwrap_or_else(|| {
        let scheduled = if state["scheduled"] == true {
            state["transition"].as_i64().unwrap_or(0)
        } else {
            0
        };
        scheduled.max(state["rules"]["focusUntil"].as_i64().unwrap_or(0))
    });
    let pause = state["rules"]["breakUntil"].as_i64().unwrap_or(0);
    if state["rules"]["sites"]
        .as_array()
        .is_some_and(|s| s.is_empty())
        && state["rules"]["groups"].as_array().is_none_or(|gs| {
            gs.iter().all(|g| {
                g["sites"].as_array().is_none_or(Vec::is_empty)
                    && g["apps"].as_array().is_none_or(Vec::is_empty)
            })
        })
    {
        return ("Empty block list".into(), "Add a website");
    }
    if let Some(pomo) = read_pomodoro(state) {
        if pomo.kind == "break" {
            return (
                format!("Pomodoro break · until {}", clock(pomo.phase_end)),
                "Open Nomore",
            );
        }
        return (
            format!(
                "Pomodoro {}/{} · until {}",
                pomo.session,
                pomo.sessions,
                clock(pomo.phase_end)
            ),
            "Take a break",
        );
    }
    if let Some(break_end) = active_break_end(state, now) {
        let left = (break_end - now).max(0);
        return (
            format!(
                "Break · {} left (until {})",
                format_countdown(left),
                clock(break_end)
            ),
            "Review break",
        );
    }
    if pause > now && end > now {
        return (
            format!("Break until {}", clock(pause.min(end))),
            "Review break",
        );
    }
    if state["continuous"] == true {
        if let Some(break_end) = active_break_end(state, now) {
            let left = (break_end - now).max(0);
            return (
                format!(
                    "Break · {} left (until {})",
                    format_countdown(left),
                    clock(break_end)
                ),
                "Review break",
            );
        }
        return ("Protected continuously".into(), "Manage protection");
    }
    if end > now {
        return (format!("Session until {}", clock(end)), "Take a break");
    }
    if state["skipped"] == true {
        return ("Working hours ended early".into(), "Review working hours");
    }
    ("Off the clock".into(), "Start a session")
}

pub fn install(app: &mut App) -> tauri::Result<()> {
    let status = MenuItem::with_id(app, "menu-status", "Nomore", false, None::<&str>)?;
    let block_now_item = MenuItem::with_id(app, "menu-block-now", "Block now", false, None::<&str>)?;
    let quick = MenuItem::with_id(app, "menu-quick", "Session controls", true, None::<&str>)?;
    let open = MenuItem::with_id(app, "menu-open", "Open Nomore", true, None::<&str>)?;
    let add = MenuItem::with_id(app, "menu-add", "Add a website", true, None::<&str>)?;
    let quit = MenuItem::with_id(app, "menu-quit", "Quit Nomore", true, None::<&str>)?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let menu = Menu::with_items(
        app,
        &[&status, &block_now_item, &sep, &quick, &add, &open, &sep2, &quit],
    )?;
    let tray = TrayIconBuilder::with_id("focus")
        .icon(tauri::include_image!("./icons/status.png"))
        .icon_as_template(true)
        .tooltip("Nomore")
        .menu(&menu)
        .build(app)?;
    let (tx, rx) = mpsc::sync_channel(1);
    // Workspace retains the two observers for the lifetime of the app.
    // The callbacks only enqueue a coalesced refresh; no socket I/O on the UI thread.
    use objc2_app_kit::{
        NSWorkspace, NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidWakeNotification,
    };
    let center = NSWorkspace::sharedWorkspace().notificationCenter();
    let signal = tx.clone();
    let callback = block2::RcBlock::new(
        move |_: std::ptr::NonNull<objc2_foundation::NSNotification>| {
            let _ = signal.try_send(());
        },
    );
    unsafe {
        for name in [
            NSWorkspaceDidActivateApplicationNotification,
            NSWorkspaceDidWakeNotification,
        ] {
            let _ = center.addObserverForName_object_queue_usingBlock(
                Some(name),
                None,
                None,
                &callback,
            );
        }
    }
    app.manage(Refresh(tx));
    let handle = app.handle().clone();
    std::thread::spawn(move || {
        let mut previous = None;
        let mut previous_pomo: Option<PomodoroPhase> = None;
        let mut initialized = false;
        let mut was_strict = false;
        let mut had_break = false;
        let mut last_tray_title: Option<String> = None;
        let mut warned_break_end: Option<i64> = None;
        let mut usage_scan = crate::browser::BrowserScan::default();
        loop {
            let state = {
                let store = handle.state::<crate::Store>();
                let _guard = store.0.lock().unwrap();
                let state = UnixStream::connect(socket_path())
                    .ok()
                    .and_then(|s| query(s, &json!({"type":"status"})).ok());
                if let Some(state) = &state {
                    crate::record_strict(&handle, state);
                }
                state.unwrap_or(Value::Null)
            };
            let has_daily_limits = state["rules"]["dailyLimits"]
                .as_array()
                .is_some_and(|arr| arr.iter().any(|dl| dl["enabled"] == true));
            let track_usage = crate::sandbox().is_none()
                && state["stats"]["collectStatistics"] == true
                && state["stats"]["metrics"]["appUsage"] == true
                && (state["rules"]["groups"].as_array().is_some_and(|groups| {
                    groups.iter().any(|group| group["apps"].as_array().is_some_and(|apps| !apps.is_empty()))
                }) || state["rules"]["dailyLimits"].as_array().is_some_and(|limits| {
                    limits.iter().any(|limit| limit["enabled"] == true
                        && limit["target"].as_str().is_some_and(|key| key.starts_with("app:")))
                }));
            let usage_bundle = track_usage.then(crate::mac_apps::foreground_usage).flatten();
            if has_daily_limits && crate::sandbox().is_none() {
                let (targets, eligible) = crate::browser::frontmost_usage_targets(&mut usage_scan);
                let access = crate::browser::authorized();
                if let Ok(stream) = UnixStream::connect(socket_path()) {
                    let _ = query(
                        stream,
                        &json!({
                            "type": "dailyUsageSample",
                            "targets": targets,
                            "eligible": eligible,
                            "browserAccess": access,
                        }),
                    );
                }
            }
            crate::mac_apps::protect(&handle, &state["blockedApps"]);
            crate::website_overlay::update(&handle, &state);
            if track_usage {
                if let Ok(stream) = UnixStream::connect(socket_path()) {
                    let _ = query(stream, &json!({
                        "type": "appUsageSample",
                        "eligible": usage_bundle.is_some(),
                        "bundleId": usage_bundle,
                        "privacyRevision": state["stats"]["privacyRevision"],
                    }));
                }
            }
            let now = Local::now().timestamp();
            let current_pomo = read_pomodoro(&state);
            if initialized && current_pomo != previous_pomo {
                match (&previous_pomo, &current_pomo) {
                    (_, Some(curr)) if curr.kind == "focus" => {
                        let msg = format!(
                            "Pomodoro session {} of {} started.",
                            curr.session, curr.sessions
                        );
                        notify_pomodoro(&handle, "focus", &msg);
                    }
                    (_, Some(curr)) => {
                        let msg = format!(
                            "Break time until {}. Session {} starts next.",
                            clock(curr.phase_end),
                            curr.session + 1
                        );
                        notify_pomodoro(&handle, "break", &msg);
                    }
                    (Some(prev), None) if now >= prev.end => {
                        let msg = format!(
                            "Pomodoro complete ({} {}).",
                            prev.sessions,
                            if prev.sessions == 1 { "session" } else { "sessions" }
                        );
                        notify_pomodoro(&handle, "complete", &msg);
                    }
                    _ => {}
                }
            }
            previous_pomo = current_pomo;
            initialized = true;
            let break_end = active_break_end(&state, now);
            let has_break = break_end.is_some();
            if has_break != had_break {
                let _ = block_now_item.set_enabled(has_break);
                had_break = has_break;
            }
            let next_title = break_end.map(|end_ts| format_countdown(end_ts - now));
            if next_title != last_tray_title {
                let _ = tray.set_title(next_title.as_deref());
                last_tray_title = next_title;
            }
            if let Some(end_ts) = break_end {
                let left = end_ts - now;
                if left > 0 && left <= 30 && warned_break_end != Some(end_ts) {
                    warned_break_end = Some(end_ts);
                    notify_quiet_warning(&handle, left);
                }
            } else {
                warned_break_end = None;
            }

            let next = labels(&state);
            if previous.as_ref() != Some(&next) {
                let _ = status.set_text(&next.0);
                let _ = quick.set_text(next.1);
                previous = Some(next);
            }
            let strict = crate::strict_active(&handle);
            if strict != was_strict {
                let _ = quit.set_text(if strict {
                    "Quit Nomore (Strict mode active)"
                } else {
                    "Quit Nomore"
                });
                was_strict = strict;
            }
            let seconds = if has_break || has_daily_limits {
                1
            } else {
                let base = [
                    state["transition"].as_i64(),
                    state["sessionEnd"].as_i64(),
                    state["rules"]["focusUntil"].as_i64(),
                    state["rules"]["breakUntil"].as_i64(),
                    state["pomodoro"]["phaseEnd"].as_i64(),
                ]
                .into_iter()
                .flatten()
                .filter(|t| *t > now)
                .map(|t| (t - now) as u64)
                .fold(if track_usage { 3 } else { 60 }, u64::min);
                state["rules"]["siteBreaks"]
                    .as_object()
                    .into_iter()
                    .flat_map(|m| m.values())
                    .filter_map(Value::as_i64)
                    .filter(|t| *t > now)
                    .map(|t| (t - now) as u64)
                    .fold(base, u64::min)
            };
            if let Err(mpsc::RecvTimeoutError::Disconnected) =
                rx.recv_timeout(Duration::from_secs(seconds))
            {
                break;
            }
        }
    });
    Ok(())
}
