let handlersInstalled = false;

function formatValue(value) {
  if (value instanceof Error) {
    return value.stack || value.message || String(value);
  }
  if (typeof value === "string") return value;
  try {
    return JSON.stringify(value);
  } catch {
    return String(value);
  }
}

export function logDebug(level, source, message) {
  const invoke = window.__TAURI__?.core?.invoke;
  if (!invoke) return;
  try {
    const result = invoke("write_debug_log", {
      level: String(level || "INFO"),
      source: String(source || "ui"),
      message: formatValue(message),
    });
    if (result && typeof result.catch === "function") {
      result.catch(() => {});
    }
  } catch {
    // Ignore logger failures so UI flows are never interrupted.
  }
}

export function installDebugErrorHandlers() {
  if (handlersInstalled || typeof window === "undefined") return;
  handlersInstalled = true;
  window.addEventListener("error", (event) => {
    const detail = event.error
      ? formatValue(event.error)
      : `${event.message || "Unknown error"} (${event.filename || ""}:${event.lineno || 0}:${event.colno || 0})`;
    logDebug("ERROR", "ui.error", detail);
  });
  window.addEventListener("unhandledrejection", (event) => {
    logDebug("ERROR", "ui.rejection", formatValue(event.reason));
  });
}
