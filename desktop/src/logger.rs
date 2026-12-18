use chrono::Local;
use serde::Serialize;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex, OnceLock,
    },
};

const CONFIG_FILE: &str = "debug-mode.json";
const LOG_FILE: &str = "debug.log";
const ROTATED_LOG_FILE: &str = "debug.log.1";
const MAX_LOG_BYTES: u64 = 2 * 1024 * 1024;
const MAX_MESSAGE_CHARS: usize = 2000;

static ENABLED: AtomicBool = AtomicBool::new(false);
static STATE: OnceLock<Mutex<LoggerState>> = OnceLock::new();

#[derive(Default)]
struct LoggerState {
    dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DebugLogStatus {
    pub enabled: bool,
    pub path: String,
    pub size_bytes: u64,
    pub exists: bool,
}

fn state() -> &'static Mutex<LoggerState> {
    STATE.get_or_init(|| Mutex::new(LoggerState::default()))
}

fn config_path(dir: &Path) -> PathBuf {
    dir.join(CONFIG_FILE)
}

fn log_path(dir: &Path) -> PathBuf {
    dir.join(LOG_FILE)
}

fn rotated_log_path(dir: &Path) -> PathBuf {
    dir.join(ROTATED_LOG_FILE)
}

fn load_enabled_from_dir(dir: &Path) -> bool {
    let Ok(bytes) = fs::read(config_path(dir)) else {
        return false;
    };
    serde_json::from_slice::<serde_json::Value>(&bytes)
        .ok()
        .and_then(|v| v["enabled"].as_bool())
        .unwrap_or(false)
}

fn save_enabled_to_dir(dir: &Path, enabled: bool) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = config_path(dir);
    let data = serde_json::to_vec(&serde_json::json!({ "enabled": enabled }))
        .map_err(|e| e.to_string())?;
    fokus::write_atomic(&path, &data).map_err(|e| e.to_string())
}

fn sanitize_text(input: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(input.len().min(max_chars));
    let mut count = 0usize;
    for ch in input.chars() {
        if count >= max_chars {
            out.push_str("…[truncated]");
            break;
        }
        match ch {
            '\n' => out.push_str("\\n"),
            '\r' => {}
            '\t' => out.push(' '),
            c if c.is_control() => out.push('?'),
            c => out.push(c),
        }
        count += 1;
    }
    out
}

fn format_entry(level: &str, source: &str, message: &str) -> String {
    let ts = Local::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, false);
    let lvl = match level.trim().to_ascii_uppercase().as_str() {
        "DEBUG" => "DEBUG",
        "WARN" | "WARNING" => "WARN",
        "ERROR" => "ERROR",
        _ => "INFO",
    };
    let src = sanitize_text(source.trim(), 48);
    let src = if src.is_empty() { "app" } else { src.as_str() };
    let msg = sanitize_text(message.trim(), MAX_MESSAGE_CHARS);
    format!("[{ts}] [{lvl}] [{src}] {msg}\n")
}

fn append_line(dir: &Path, line: &str) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let path = log_path(dir);
    if let Ok(meta) = fs::metadata(&path) {
        if meta.len().saturating_add(line.len() as u64) > MAX_LOG_BYTES {
            let rotated = rotated_log_path(dir);
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(&path, &rotated);
        }
    }
    let mut file = OpenOptions::new()
        .create(true)
        .mode(0o600)
        .append(true)
        .open(&path)
        .map_err(|e| e.to_string())?;
    let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
    file.write_all(line.as_bytes()).map_err(|e| e.to_string())
}

fn status_for_dir(dir: &Path) -> DebugLogStatus {
    let path = log_path(dir);
    let meta = fs::metadata(&path).ok();
    DebugLogStatus {
        enabled: ENABLED.load(Ordering::Relaxed),
        path: path.display().to_string(),
        size_bytes: meta.as_ref().map(|m| m.len()).unwrap_or(0),
        exists: meta.is_some(),
    }
}

pub fn init(dir: PathBuf) {
    let enabled = load_enabled_from_dir(&dir);
    if let Ok(mut guard) = state().lock() {
        guard.dir = Some(dir);
    }
    ENABLED.store(enabled, Ordering::Relaxed);
    if enabled {
        log(
            "INFO",
            "app",
            &format!("debug logger initialized (version={})", env!("CARGO_PKG_VERSION")),
        );
    }
}

pub fn log(level: &str, source: &str, message: &str) {
    if !ENABLED.load(Ordering::Relaxed) {
        return;
    }
    let line = format_entry(level, source, message);
    let Ok(guard) = state().lock() else {
        return;
    };
    let Some(dir) = guard.dir.as_ref() else {
        return;
    };
    let _ = append_line(dir, &line);
}

#[tauri::command]
pub fn debug_log_status(app: tauri::AppHandle) -> Result<DebugLogStatus, String> {
    let dir = crate::data(&app)?;
    Ok(status_for_dir(&dir))
}

#[tauri::command]
pub fn set_debug_mode(app: tauri::AppHandle, enabled: bool) -> Result<DebugLogStatus, String> {
    let dir = crate::data(&app)?;
    save_enabled_to_dir(&dir, enabled)?;
    if let Ok(mut guard) = state().lock() {
        guard.dir = Some(dir.clone());
    }
    if enabled {
        ENABLED.store(true, Ordering::Relaxed);
        log(
            "INFO",
            "app",
            &format!(
                "debug mode enabled (app_version={}, protocol_version={})",
                env!("CARGO_PKG_VERSION"),
                fokus::PROTOCOL_VERSION
            ),
        );
    } else {
        log("INFO", "app", "debug mode disabled");
        ENABLED.store(false, Ordering::Relaxed);
    }
    Ok(status_for_dir(&dir))
}

#[tauri::command]
pub fn write_debug_log(level: String, source: String, message: String) {
    log(&level, &source, &message);
}

#[tauri::command]
pub fn clear_debug_log(app: tauri::AppHandle) -> Result<DebugLogStatus, String> {
    let dir = crate::data(&app)?;
    if let Ok(_guard) = state().lock() {
        let _ = fs::remove_file(log_path(&dir));
        let _ = fs::remove_file(rotated_log_path(&dir));
    }
    Ok(status_for_dir(&dir))
}

#[tauri::command]
pub fn reveal_debug_log(app: tauri::AppHandle) -> Result<(), String> {
    let dir = crate::data(&app)?;
    let path = log_path(&dir);
    let mut cmd = Command::new("/usr/bin/open");
    if path.exists() {
        cmd.arg("-R").arg(&path);
    } else {
        cmd.arg(&dir);
    }
    cmd.spawn().map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "nomore-logger-test-{name}-{}-{}",
            std::process::id(),
            fastrand::u64(..)
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn sanitize_and_format_single_line() {
        let line = format_entry("warn", "ipc\nbad", "line1\nline2\r\tend");
        assert!(line.contains(" [WARN] [ipc\\nbad] line1\\nline2 end\n"));
        assert_eq!(line.matches('\n').count(), 1);
    }

    #[test]
    fn save_and_load_enabled_preference() {
        let dir = temp_dir("prefs");
        assert!(!load_enabled_from_dir(&dir));
        save_enabled_to_dir(&dir, true).unwrap();
        assert!(load_enabled_from_dir(&dir));
        save_enabled_to_dir(&dir, false).unwrap();
        assert!(!load_enabled_from_dir(&dir));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn append_and_rotate_log_file() {
        let dir = temp_dir("rotate");
        let big = "x".repeat(MAX_LOG_BYTES as usize - 10);
        append_line(&dir, &format!("{big}\n")).unwrap();
        assert!(log_path(&dir).exists());
        assert!(!rotated_log_path(&dir).exists());
        append_line(&dir, "second entry triggers rotation\n").unwrap();
        assert!(rotated_log_path(&dir).exists());
        let current = fs::read_to_string(log_path(&dir)).unwrap();
        assert_eq!(current, "second entry triggers rotation\n");
        let mode = fs::metadata(log_path(&dir)).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn sanitize_truncates_long_messages() {
        let long = "a".repeat(MAX_MESSAGE_CHARS + 50);
        let out = sanitize_text(&long, MAX_MESSAGE_CHARS);
        assert!(out.ends_with("…[truncated]"));
        assert!(out.len() < long.len());
    }
}
